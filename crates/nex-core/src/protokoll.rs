//! Protokoll der Dateiaktionen über den Neustart hinaus: was wann wohin ging, zum Nachsehen („Wo ist die Datei von letzter
//! Woche geblieben?“). Zurücknehmen kann es nichts, das macht der Verlauf (`rueckgaengig.rs`), solange nexplorer läuft.
//!
//! Eine Zeile JSON je Auftrag in `~/.local/state/nexplorer/protokoll.jsonl`, nur für den Benutzer lesbar. Nach
//! [`TAGE`] Tagen fällt ein Eintrag weg.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::dateiop::Bericht;
use crate::eintrag::{aus_kennung, kennung};
use crate::suche::falten;

pub const TAGE: u64 = 90;
/// Mehr Einträge behält das Protokoll nicht
const HOECHSTENS: usize = 20_000;
/// So viele Dateien nennt ein Eintrag; `anzahl` sagt, wie viele es waren
const DATEIEN: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Eintrag {
    /// Millisekunden seit 1970
    pub zeit: u64,
    pub text: String,
    /// Alter und neuer Ort; einer davon kann fehlen (angelegt, gelöscht)
    #[serde(with = "orte")]
    pub dateien: Vec<(Option<PathBuf>, Option<PathBuf>)>,
    pub anzahl: usize,
    /// In den Papierkorb gelegt
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub papierkorb: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub abgebrochen: bool,
    /// Wie viele Fehler es dabei gab
    #[serde(default)]
    pub fehler: usize,
}

/// Pfade als [`kennung`]: Ein Name, der kein UTF-8 ist, ließe sonst den ganzen Eintrag ausfallen
mod orte {
    use super::*;

    type Orte = (Option<PathBuf>, Option<PathBuf>);

    pub fn serialize<S: serde::Serializer>(orte: &[Orte], s: S) -> Result<S::Ok, S::Error> {
        let text = |p: &Option<PathBuf>| p.as_deref().map(kennung);
        s.collect_seq(orte.iter().map(|(von, nach)| (text(von), text(nach))))
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Orte>, D::Error> {
        let orte = Vec::<(Option<String>, Option<String>)>::deserialize(d)?;
        Ok(orte.into_iter().map(|(v, n)| (v.map(|p| aus_kennung(&p)), n.map(|p| aus_kennung(&p)))).collect())
    }
}

static AN: AtomicBool = AtomicBool::new(true);
static SCHREIBEN: Mutex<()> = Mutex::new(());

/// Einstellung „Protokoll führen“
pub fn einschalten(an: bool) {
    AN.store(an, Ordering::Relaxed);
}

fn datei() -> Option<PathBuf> {
    dirs::state_dir().or_else(dirs::data_dir).map(|d| d.join("nexplorer/protokoll.jsonl"))
}

fn jetzt() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Aus dem Ergebnis eines Auftrags; `None`, wenn nichts geschehen ist. `geloescht`: was endgültig weg sollte.
pub fn aus_bericht(text: &str, b: &Bericht, geloescht: &[PathBuf]) -> Option<Eintrag> {
    let mut dateien: Vec<_> = if b.quellen.len() == b.ziele.len() {
        b.quellen.iter().cloned().map(Some).zip(b.ziele.iter().cloned().map(Some)).collect()
    } else {
        b.ziele.iter().map(|z| (None, Some(z.clone()))).collect()
    };
    dateien.extend(b.weggelegt.iter().map(|w| (Some(w.herkunft.clone()), None)));
    dateien.extend(geloescht.iter().filter(|p| p.symlink_metadata().is_err()).map(|p| (Some(p.clone()), None)));
    let anzahl = dateien.len().max(b.erledigt);
    if anzahl == 0 {
        return None;
    }
    dateien.truncate(DATEIEN);
    Some(Eintrag {
        zeit: jetzt(),
        text: text.to_string(),
        dateien,
        anzahl,
        papierkorb: !b.weggelegt.is_empty(),
        abgebrochen: b.abgebrochen,
        fehler: b.fehler.len(),
    })
}

/// Schreibt einen Eintrag dazu, wenn das Protokoll an ist
pub fn schreiben(e: &Eintrag) {
    if let Some(d) = datei().filter(|_| AN.load(Ordering::Relaxed)) {
        static AUFRAEUMEN: Once = Once::new();
        let _einer = SCHREIBEN.lock().unwrap_or_else(|e| e.into_inner());
        AUFRAEUMEN.call_once(|| kuerzen(&d, jetzt()));
        anhaengen(&d, e);
    }
}

fn anhaengen(datei: &Path, e: &Eintrag) {
    let Ok(mut zeile) = serde_json::to_string(e) else { return };
    zeile.push('\n');
    if let Some(o) = datei.parent() {
        let _ = fs::create_dir_all(o);
    }
    if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).mode(0o600).open(datei) {
        let _ = f.write_all(zeile.as_bytes());
    }
}

/// Nimmt heraus, was zu alt oder zu viel ist; schreibt nur, wenn es etwas zu tun gibt
fn kuerzen(datei: &Path, jetzt: u64) {
    let Ok(text) = fs::read_to_string(datei) else { return };
    let ab = jetzt.saturating_sub(TAGE * 86_400_000);
    let alle: Vec<&str> = text.lines().collect();
    let bleibt: Vec<&str> = alle
        .iter()
        .skip(alle.len().saturating_sub(HOECHSTENS))
        .filter(|z| serde_json::from_str::<Eintrag>(z).is_ok_and(|e| e.zeit >= ab))
        .copied()
        .collect();
    if bleibt.len() == alle.len() {
        return;
    }
    let neu = datei.with_extension("neu");
    let _ = fs::remove_file(&neu);
    let geschrieben = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&neu)
        .and_then(|mut f| f.write_all(bleibt.iter().map(|z| format!("{z}\n")).collect::<String>().as_bytes()));
    if geschrieben.is_ok() {
        let _ = fs::rename(&neu, datei);
    }
}

/// Das Neueste zuerst, höchstens `grenze`. Jedes Wort aus `suche` muss im Text oder in einem Pfad vorkommen.
pub fn lesen(suche: &str, grenze: usize) -> Vec<Eintrag> {
    datei().map(|d| lesen_aus(&d, suche, grenze)).unwrap_or_default()
}

fn lesen_aus(datei: &Path, suche: &str, grenze: usize) -> Vec<Eintrag> {
    let worte: Vec<String> = suche.split_whitespace().map(falten).collect();
    let text = fs::read(datei).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    let passt = |e: &Eintrag| {
        worte.is_empty() || {
            let mut heu = falten(&e.text);
            for p in e.dateien.iter().flat_map(|(a, b)| [a, b]).flatten() {
                heu.push('\n');
                heu.push_str(&falten(&p.to_string_lossy()));
            }
            worte.iter().all(|w| heu.contains(w))
        }
    };
    text.lines().rev().filter_map(|z| serde_json::from_str(z).ok()).filter(passt).take(grenze).collect()
}

/// Löscht das ganze Protokoll
pub fn leeren() {
    let _einer = SCHREIBEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = datei() {
        let _ = fs::remove_file(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn e(zeit: u64, text: &str, von: &str, nach: &str) -> Eintrag {
        Eintrag { zeit, text: text.into(), dateien: vec![(Some(von.into()), Some(nach.into()))], anzahl: 1, ..Default::default() }
    }

    #[test]
    fn auch_namen_ohne_gueltiges_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("p.jsonl");
        let alt = Path::new("/h").join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt"));
        let mut eintrag = e(1, "Verschieben", "/a", "/b");
        eintrag.dateien.push((Some(alt.clone()), None));
        anhaengen(&d, &eintrag);
        let l = lesen_aus(&d, "", 5);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].dateien, [(Some("/a".into()), Some("/b".into())), (Some(alt), None)]);
    }

    #[test]
    fn schreiben_suchen_kuerzen() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("neu/protokoll.jsonl");
        let tag = 86_400_000;
        anhaengen(&d, &e(tag, "alt", "/a", "/b"));
        anhaengen(&d, &e(100 * tag, "„Größe.pdf“ verschieben", "/heim/Größe.pdf", "/heim/Steuer/Größe.pdf"));
        fs::OpenOptions::new().append(true).open(&d).unwrap().write_all(b"kaputt\n").unwrap();
        anhaengen(&d, &e(101 * tag, "neu", "/c\nd", "/e"));
        assert_eq!(fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o600);
        let texte = |s: &str| lesen_aus(&d, s, 10).into_iter().map(|e| e.text).collect::<Vec<_>>();
        assert_eq!(texte(""), ["neu", "„Größe.pdf“ verschieben", "alt"]);
        assert_eq!(texte("STEUER größe"), ["„Größe.pdf“ verschieben"]);
        assert!(texte("steuer fehlt").is_empty());
        assert_eq!(lesen_aus(&d, "", 1).len(), 1);
        kuerzen(&d, 101 * tag);
        assert_eq!(texte(""), ["neu", "„Größe.pdf“ verschieben"]);
        assert_eq!(lesen_aus(&d, "", 1)[0].dateien[0].0, Some("/c\nd".into()));
        assert_eq!(fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn eintrag_aus_dem_ergebnis() {
        let t = tempfile::tempdir().unwrap();
        let noch_da = t.path().join("da");
        fs::write(&noch_da, "").unwrap();
        let b = |quellen: &[&str], ziele: &[&str], erledigt| Bericht {
            quellen: quellen.iter().map(Into::into).collect(),
            ziele: ziele.iter().map(Into::into).collect(),
            erledigt,
            ..Default::default()
        };
        assert_eq!(aus_bericht("x", &b(&[], &[], 0), &[]), None);
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(aus_bericht("x", &b(&["/a"], &["/b"], 1), &[]).unwrap().dateien, [(p("/a"), p("/b"))]);
        assert_eq!(aus_bericht("x", &b(&[], &["/neu"], 1), &[]).unwrap().dateien, [(None, p("/neu"))]);
        // Nur, was wirklich weg ist
        let e = aus_bericht("x", &b(&[], &[], 1), &[t.path().join("weg"), noch_da]).unwrap();
        assert_eq!((e.dateien, e.anzahl), (vec![(Some(t.path().join("weg")), None)], 1));
        let viele: Vec<String> = (0..500).map(|i| format!("/{i}")).collect();
        let viele: Vec<&str> = viele.iter().map(String::as_str).collect();
        let e = aus_bericht("x", &b(&viele, &viele, 500), &[]).unwrap();
        assert_eq!((e.dateien.len(), e.anzahl), (DATEIEN, 500));
    }
}
