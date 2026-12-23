//! Zwei verglichene Ordner abgleichen: Was auf der einen Seite neu oder neuer ist, kommt auf die andere. Nur in eine
//! Richtung und nur dazu: gelöscht wird nichts, und was ersetzt wird, liegt danach im Papierkorb. Hat sich drüben seit dem
//! Vergleich etwas getan, bleibt es, wie es ist.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::dateiop::{self, Art, Bericht, Entscheidung, Stand, Steuerung};
use crate::vergleich::{self, Eintrag};
use crate::tf;

/// FAT und manche Netzlaufwerke merken sich die Zeit nur auf zwei Sekunden genau
pub(crate) const UNGENAU: Duration = Duration::from_secs(2);

/// Was es am Ziel beim Vergleich gab: Größe (nur Dateien) und Zeit
pub type Vorher = Option<(Option<u64>, Option<SystemTime>)>;

/// Ein Eintrag zum Hinüberkopieren, `pfad` relativ zu beiden Ordnern
#[derive(Clone, Debug, PartialEq)]
pub struct Posten {
    pub pfad: PathBuf,
    pub vorher: Vorher,
}

/// Lässt sich der Eintrag hinüberbringen, und ist es zu empfehlen? `None`: Dort gibt es nichts zu tun. `Some(false)`:
/// anders, aber drüben neuer oder gleich alt; das soll jemand selbst entscheiden.
pub fn vorschlag(e: &Eintrag, nach_rechts: bool) -> Option<bool> {
    let nur_hier = if nach_rechts { vergleich::Stand::NurLinks } else { vergleich::Stand::NurRechts };
    match e.stand {
        s if s == nur_hier => Some(true),
        // Verknüpfung gegen Datei: Welche davon die richtige ist, sagt keine Zeit
        vergleich::Stand::Anders if e.verknuepft.0 != e.verknuepft.1 => (!e.ordner).then_some(false),
        // Bei Ordnern steht der Inhalt einzeln da; ein Ordner ersetzt nie eine Datei und umgekehrt
        vergleich::Stand::Anders if !e.ordner => {
            let (hier, dort) = if nach_rechts { e.geaendert } else { (e.geaendert.1, e.geaendert.0) };
            Some(matches!((hier, dort), (Some(h), Some(d)) if h.duration_since(d).is_ok_and(|v| v > UNGENAU)))
        }
        _ => None,
    }
}

pub fn posten(e: &Eintrag, nach_rechts: bool) -> Option<Posten> {
    vorschlag(e, nach_rechts)?;
    let (groesse, zeit) = if nach_rechts { (e.groesse.1, e.geaendert.1) } else { (e.groesse.0, e.geaendert.0) };
    Some(Posten { pfad: e.pfad.clone(), vorher: (e.stand == vergleich::Stand::Anders).then_some((groesse, zeit)) })
}

pub fn ausfuehren(von: &Path, nach: &Path, posten: &[Posten], steuerung: &Steuerung, melden: &mut dyn FnMut(&Stand)) -> Bericht {
    ausfuehren_in(von, nach, posten, steuerung, melden, None)
}

fn ausfuehren_in(
    von: &Path,
    nach: &Path,
    posten: &[Posten],
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
    heim: Option<&Path>,
) -> Bericht {
    let mut je_ordner: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    let mut erwartet: HashMap<PathBuf, &Vorher> = HashMap::new();
    for p in posten {
        je_ordner.entry(nach.join(&p.pfad).parent().unwrap_or(nach).to_path_buf()).or_default().push(von.join(&p.pfad));
        erwartet.insert(nach.join(&p.pfad), &p.vorher);
    }
    let alle: Vec<PathBuf> = je_ordner.values().flatten().cloned().collect();
    let umfang = crate::eigenschaften::messen(&alle, &steuerung.abbruch, |_| {});
    let (gesamt, dateien_gesamt) = (umfang.bytes * steuerung.faktor(), umfang.dateien);
    let mut bericht = Bericht::default();
    let (mut bytes, mut dateien) = (0, 0);
    for (ordner, quellen) in je_ordner {
        if bericht.abgebrochen {
            break;
        }
        let mut letzter = (0, 0);
        let mut veraendert = Vec::new();
        let b = dateiop::uebertragen_voll(&quellen, &ordner, Art::Kopieren, steuerung, &mut |s| {
            letzter = (s.bytes, s.dateien);
            melden(&Stand { bytes: bytes + s.bytes, dateien: dateien + s.dateien, gesamt, dateien_gesamt, ..s.clone() });
        }, &mut |k| {
            let jetzt = fs::symlink_metadata(k.ziel).ok().filter(|m| !m.is_dir());
            let jetzt = jetzt.map(|m| (m.is_file().then(|| m.len()), m.modified().ok()));
            if jetzt.is_some() && erwartet.get(k.ziel).is_some_and(|v| **v == jetzt) {
                return (Entscheidung::Ersetzen, false);
            }
            let name = k.ziel.file_name().unwrap_or_default().to_string_lossy();
            veraendert.push(tf!("„{}“ hat sich seit dem Vergleich geändert und bleibt, wie es ist.", name));
            (Entscheidung::Ueberspringen, false)
        }, heim);
        bytes += letzter.0;
        dateien += letzter.1;
        bericht.anhaengen(b);
        bericht.fehler.extend(veraendert);
    }
    bericht
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn schreiben(p: &Path, inhalt: &str, vor_sekunden: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, inhalt).unwrap();
        let zeit = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 - vor_sekunden);
        fs::File::options().write(true).open(p).unwrap().set_modified(zeit).unwrap();
    }

    #[test]
    fn neues_und_neueres_hinueber_ohne_zu_loeschen() {
        let t = tempfile::tempdir().unwrap();
        let (l, r, heim) = (t.path().join("l"), t.path().join("r"), t.path().join("korb"));
        schreiben(&l.join("gleich"), "g", 5);
        schreiben(&r.join("gleich"), "g", 900);
        schreiben(&l.join("tief/neuer"), "neuer Stand", 10);
        schreiben(&r.join("tief/neuer"), "alt", 500);
        schreiben(&l.join("aelter"), "links alt", 500);
        schreiben(&r.join("aelter"), "rechts neu", 10);
        schreiben(&l.join("fast"), "x1", 100);
        schreiben(&r.join("fast"), "x2", 101);
        schreiben(&l.join("nur/hier/a"), "a", 1);
        schreiben(&r.join("nur drueben"), "b", 1);
        schreiben(&l.join("art"), "Datei", 1);
        schreiben(&r.join("art/x"), "Ordner", 100);
        schreiben(&l.join("spaeter"), "links", 10);
        schreiben(&r.join("spaeter"), "alt", 500);
        let e = vergleich::ordner(&l, &r, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let sicht = |nach_rechts| {
            let mut v: Vec<(String, bool)> =
                e.iter().filter_map(|e| Some((e.pfad.display().to_string(), vorschlag(e, nach_rechts)?))).collect();
            v.sort();
            v
        };
        let p = |n: &str, b| (n.to_string(), b);
        assert_eq!(sicht(true), [p("aelter", false), p("fast", false), p("nur", true), p("spaeter", true), p("tief/neuer", true)]);
        assert_eq!(sicht(false), [p("aelter", true), p("fast", false), p("nur drueben", true), p("spaeter", false), p("tief/neuer", false)]);

        let liste: Vec<Posten> = e.iter().filter(|e| vorschlag(e, true) == Some(true)).filter_map(|e| posten(e, true)).collect();
        // Nach dem Vergleich drüben noch geändert
        schreiben(&r.join("spaeter"), "eben erst", 0);
        let mut letzter = Stand::default();
        let b = ausfuehren_in(&l, &r, &liste, &Steuerung::default(), &mut |s| letzter = s.clone(), Some(&heim));
        assert_eq!(b.fehler, ["„spaeter“ hat sich seit dem Vergleich geändert und bleibt, wie es ist."]);
        let lies = |n: &str| fs::read_to_string(r.join(n)).unwrap();
        assert_eq!([lies("tief/neuer"), lies("nur/hier/a"), lies("spaeter")], ["neuer Stand", "a", "eben erst"]);
        assert_eq!([lies("aelter"), lies("nur drueben"), lies("art/x")], ["rechts neu", "b", "Ordner"]);
        assert_eq!((b.erledigt, b.ersetzt.len()), (2, 1));
        assert_eq!(fs::read_to_string(&b.ersetzt[0].im_papierkorb).unwrap(), "alt");
        assert_eq!((letzter.gesamt, letzter.bytes), (17, 17), "alle Ordner zusammen; Übersprungenes zählt als erledigt");
        // Danach ist die Zeit dieselbe: Ein zweiter Vergleich hat hier nichts mehr zu tun
        let e = vergleich::ordner(&l, &r, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(e.iter().all(|e| vorschlag(e, true) != Some(true)));
    }
}
