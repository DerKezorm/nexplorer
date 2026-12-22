//! „Zuletzt verwendet“ wie in Dolphin: Dateien aus `~/.local/share/recently-used.xbel` (dort tragen KDE, GNOME und
//! die meisten Programme ein, was sie geöffnet haben), Orte aus derselben Datei plus den Ordnern, die man in nexplorer
//! selbst besucht hat (`~/.local/state/nexplorer/orte`, eine Zeile je Ort: Sekunden, Tab, Pfad; neueste oben).
//!
//! Dazu, wie oft man wo ist, zum Springen (Strg+G): `~/.local/state/nexplorer/haeufig`, eine Zeile je Ordner: Punkte,
//! Tab, Sekunden, Tab, Pfad. Jeder Besuch gibt einen Punkt, und Punkte halbieren sich alle drei Wochen: Was man oft
//! und kürzlich brauchte, steht vorn, Altes verschwindet von selbst.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// So viele zeigt jede Liste höchstens
pub const HOECHSTENS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Benutzt {
    pub pfad: PathBuf,
    /// Sekunden seit 1970
    pub wann: i64,
    pub ordner: bool,
}

fn xbel_datei() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("recently-used.xbel"))
}

fn orte_datei() -> Option<PathBuf> {
    dirs::state_dir().or_else(dirs::data_dir).map(|d| d.join("nexplorer").join("orte"))
}

/// „2026-11-26T17:48:17.733000Z“ in Sekunden seit 1970 (UTC); 0, wenn es keine solche Zeit ist
fn sekunden(iso: &str) -> i64 {
    let zahl = |a: usize, b: usize| iso.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let (Some(j), Some(m), Some(t), Some(h), Some(mi), Some(s)) =
        (zahl(0, 4), zahl(5, 7), zahl(8, 10), zahl(11, 13), zahl(14, 16), zahl(17, 19))
    else {
        return 0;
    };
    // Tage seit 1970 nach Howard Hinnant (days_from_civil)
    let j = if m <= 2 { j - 1 } else { j };
    let ära = j.div_euclid(400);
    let jdä = j - ära * 400;
    let tdj = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + t - 1;
    let tdä = jdä * 365 + jdä / 4 - jdä / 100 + tdj;
    let tage = ära * 146097 + tdä - 719468;
    tage * 86400 + h * 3600 + mi * 60 + s
}

fn attribut<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let anfang = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[anfang..];
    Some(&rest[..rest.find('"')?])
}

fn entitaeten(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Die Einträge einer xbel-Datei mit file://-Adresse, wie sie drinstehen (noch ungeprüft, ob es sie gibt)
pub fn aus_xbel(text: &str) -> Vec<Benutzt> {
    let mut aus = Vec::new();
    for stueck in text.split("<bookmark ").skip(1) {
        let Some(ende) = stueck.find('>') else { continue };
        let tag = format!(" {}", &stueck[..ende]);
        let Some(adresse) = attribut(&tag, "href").map(entitaeten) else { continue };
        let Some(pfad) = adresse.strip_prefix("file://") else { continue };
        let pfad = percent_encoding::percent_decode_str(pfad).decode_utf8_lossy();
        let pfad = pfad.trim_end_matches('/');
        let pfad = if pfad.is_empty() { "/" } else { pfad };
        let wann = ["visited", "modified", "added"].iter().filter_map(|a| attribut(&tag, a)).map(sekunden).max().unwrap_or(0);
        let inhalt = &stueck[..stueck.find("</bookmark>").unwrap_or(stueck.len())];
        aus.push(Benutzt { pfad: PathBuf::from(pfad), wann, ordner: inhalt.contains("type=\"inode/directory\"") });
    }
    aus
}

/// Die selbst besuchten Orte, wie sie in der Datei stehen
fn aus_orte(text: &str) -> Vec<Benutzt> {
    text.lines()
        .filter_map(|z| z.split_once('\t'))
        .filter_map(|(s, p)| Some(Benutzt { pfad: PathBuf::from(p), wann: s.parse().ok()?, ordner: true }))
        .collect()
}

/// Neueste zuerst, jeder Pfad einmal, nur was es noch gibt (Ordner oder Datei, wie gewünscht), höchstens `grenze`
fn ordnen(mut alle: Vec<Benutzt>, ordner: bool, grenze: usize) -> Vec<Benutzt> {
    alle.sort_by_key(|b| std::cmp::Reverse(b.wann));
    let mut gesehen = HashSet::new();
    alle.into_iter()
        .filter(|b| b.ordner == ordner)
        .filter(|b| gesehen.insert(b.pfad.clone()))
        .filter(|b| if ordner { b.pfad.is_dir() } else { b.pfad.is_file() })
        .take(grenze)
        .collect()
}

fn xbel_lesen() -> Vec<Benutzt> {
    xbel_datei().and_then(|d| std::fs::read_to_string(d).ok()).map(|t| aus_xbel(&t)).unwrap_or_default()
}

/// Alles aus recently-used.xbel, ungeprüft und ungekürzt (für „Lange nicht benutzt“ im Aufräumen)
pub fn alle_eintraege() -> Vec<Benutzt> {
    xbel_lesen()
}

/// Zuletzt geöffnete Dateien, neueste zuerst
pub fn dateien() -> Vec<PathBuf> {
    ordnen(xbel_lesen(), false, HOECHSTENS).into_iter().map(|b| b.pfad).collect()
}

/// Zuletzt besuchte Orte, neueste zuerst
pub fn orte() -> Vec<PathBuf> {
    let mut alle = xbel_lesen();
    alle.extend(orte_datei().and_then(|d| std::fs::read_to_string(d).ok()).map(|t| aus_orte(&t)).unwrap_or_default());
    ordnen(alle, true, HOECHSTENS).into_iter().map(|b| b.pfad).collect()
}

fn jetzt() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Neue Liste der eigenen Orte mit `pfad` oben; None, wenn er schon oben steht (dann nichts schreiben)
fn eintragen(text: &str, pfad: &Path, wann: i64) -> Option<String> {
    let alle = aus_orte(text);
    if alle.first().is_some_and(|b| b.pfad == pfad) {
        return None;
    }
    let mut zeilen = vec![format!("{wann}\t{}", pfad.display())];
    zeilen.extend(alle.into_iter().filter(|b| b.pfad != pfad).take(HOECHSTENS - 1).map(|b| format!("{}\t{}", b.wann, b.pfad.display())));
    Some(zeilen.join("\n") + "\n")
}

/// Der Persönliche Ordner und / selbst zählen nicht, die sind ohnehin da
fn merkenswert(pfad: &Path) -> bool {
    pfad.is_absolute()
        && pfad != Path::new("/")
        // Ein früherer Stand (fassungen.rs) verschwindet mit seinem Schnappschuss
        && !pfad.components().any(|c| c.as_os_str() == ".snapshots")
        && dirs::home_dir().as_deref() != Some(pfad)
        && pfad.to_str().is_some_and(|p| !p.contains('\n'))
}

/// Lesen, ändern, schreiben: immer nur einer, sonst ginge ein Besuch verloren
static SCHREIBEN: Mutex<()> = Mutex::new(());

fn ersetzen(datei: &Path, text: &str) {
    if let Some(o) = datei.parent() {
        let _ = std::fs::create_dir_all(o);
    }
    let zwischen = datei.with_extension("neu");
    if std::fs::write(&zwischen, text).is_ok() {
        let _ = std::fs::rename(&zwischen, datei);
    }
}

/// Merkt sich einen besuchten Ordner
pub fn ort_merken(pfad: &Path) {
    if !merkenswert(pfad) {
        return;
    }
    let Some(datei) = orte_datei() else { return };
    let _einer = SCHREIBEN.lock().unwrap_or_else(|e| e.into_inner());
    let alt = std::fs::read_to_string(&datei).unwrap_or_default();
    if let Some(neu) = eintragen(&alt, pfad, jetzt()) {
        ersetzen(&datei, &neu);
    }
}

// ---- Oft besucht ----

/// Punkte halbieren sich in dieser Zeit (Sekunden)
const HALBWERT: f64 = 21.0 * 86400.0;
/// So viele merkt sich die Datei
const HAEUFIG_HOECHSTENS: usize = 300;

#[derive(Debug, Clone, PartialEq)]
struct Haeufig {
    pfad: PathBuf,
    /// Stand zur Zeit `wann`
    punkte: f64,
    wann: i64,
}

impl Haeufig {
    fn wert(&self, jetzt: i64) -> f64 {
        self.punkte * 0.5f64.powf((jetzt - self.wann).max(0) as f64 / HALBWERT)
    }
}

fn aus_haeufig(text: &str) -> Vec<Haeufig> {
    text.lines()
        .filter_map(|z| {
            let mut t = z.splitn(3, '\t');
            let punkte: f64 = t.next()?.parse().ok().filter(|p: &f64| p.is_finite() && *p > 0.0)?;
            Some(Haeufig { punkte, wann: t.next()?.parse().ok()?, pfad: PathBuf::from(t.next()?) })
        })
        .collect()
}

/// Das Häufigste zuerst, mit dem Stand von `jetzt`
fn gereiht(mut alle: Vec<Haeufig>, jetzt: i64) -> Vec<Haeufig> {
    alle.sort_by(|a, b| b.wert(jetzt).total_cmp(&a.wert(jetzt)).then_with(|| a.pfad.cmp(&b.pfad)));
    alle
}

/// Ein Besuch mehr
fn besuchen(mut alle: Vec<Haeufig>, pfad: &Path, jetzt: i64) -> Vec<Haeufig> {
    let bisher = alle.iter().position(|h| h.pfad == pfad).map_or(0.0, |i| alle.swap_remove(i).wert(jetzt));
    let neu = Haeufig { pfad: pfad.to_path_buf(), punkte: bisher + 1.0, wann: jetzt };
    let mut alle = gereiht(alle, jetzt);
    // Der neue bleibt auch dann, wenn die Liste voll ist
    alle.truncate(HAEUFIG_HOECHSTENS - 1);
    alle.push(neu);
    gereiht(alle, jetzt)
}

fn haeufig_datei() -> Option<PathBuf> {
    orte_datei().map(|d| d.with_file_name("haeufig"))
}

fn haeufig_lesen(datei: &Path) -> Vec<Haeufig> {
    match std::fs::read_to_string(datei) {
        Ok(t) => aus_haeufig(&t),
        // Zum Anfang, was schon als besucht bekannt ist
        Err(_) => std::fs::read_to_string(datei.with_file_name("orte"))
            .map(|t| aus_orte(&t).into_iter().map(|b| Haeufig { pfad: b.pfad, punkte: 1.0, wann: b.wann }).collect())
            .unwrap_or_default(),
    }
}

/// Was `haeufige` zurückgibt; frisch nach jedem Besuch und nach `haeufige_auffrischen`
static HAEUFIGE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Ob es die Ordner noch gibt, sieht das hier nach. Das kann dauern (Laufwerk im Ruhezustand), also nicht aus der
/// Oberfläche rufen. Netzlaufwerke bleiben ungeprüft: Ist der Server weg, hinge jede Frage danach.
fn vorhandene(alle: Vec<PathBuf>) -> Vec<PathBuf> {
    let netz = crate::netz::einhaengungen();
    alle.into_iter().filter(|p| crate::netz::ist_netz_in(p, &netz) || p.is_dir()).collect()
}

pub fn haeufige_auffrischen() {
    let Some(datei) = haeufig_datei() else { return };
    let liste = vorhandene(gereiht(haeufig_lesen(&datei), jetzt()).into_iter().map(|h| h.pfad).collect());
    *HAEUFIGE.lock().unwrap_or_else(|e| e.into_inner()) = liste;
    ziele_auffrischen();
}

/// Merkt sich, dass jemand in diesem Ordner war. Nur rufen, wenn er dort auch blieb: Wer sich durch vier Ordner
/// klickt, war nur im letzten.
pub fn besuch_merken(pfad: &Path) {
    if !merkenswert(pfad) {
        return;
    }
    if let Some(datei) = haeufig_datei() {
        let _einer = SCHREIBEN.lock().unwrap_or_else(|e| e.into_inner());
        let alle = besuchen(haeufig_lesen(&datei), pfad, jetzt());
        let zeilen: Vec<String> = alle.iter().map(|h| format!("{:.4}\t{}\t{}\n", h.punkte, h.wann, h.pfad.display())).collect();
        ersetzen(&datei, &zeilen.concat());
    }
    haeufige_auffrischen();
}

// ---- Letzte Ziele („Kopieren nach …“) ----

/// So viele Ziele merkt sich nexplorer
const ZIELE_HOECHSTENS: usize = 12;

/// Was `ziele` zurückgibt
static ZIELE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn ziele_datei() -> Option<PathBuf> {
    orte_datei().map(|d| d.with_file_name("ziele"))
}

/// `pfad` nach vorn, jeder nur einmal
fn ziel_eintragen(text: &str, pfad: &Path) -> String {
    let alte = text.lines().map(Path::new).filter(|p| p.is_absolute() && *p != pfad);
    std::iter::once(pfad).chain(alte).take(ZIELE_HOECHSTENS).map(|p| format!("{}\n", p.display())).collect()
}

/// Merkt sich, dass etwas in diesen Ordner kopiert oder verschoben wurde
pub fn ziel_merken(pfad: &Path) {
    if !pfad.is_absolute() || pfad.to_str().is_none_or(|p| p.contains('\n')) {
        return;
    }
    if let Some(datei) = ziele_datei() {
        let _einer = SCHREIBEN.lock().unwrap_or_else(|e| e.into_inner());
        ersetzen(&datei, &ziel_eintragen(&std::fs::read_to_string(&datei).unwrap_or_default(), pfad));
    }
    ziele_auffrischen();
}

fn ziele_auffrischen() {
    let Some(datei) = ziele_datei() else { return };
    let alle = std::fs::read_to_string(datei).unwrap_or_default();
    let liste = vorhandene(alle.lines().map(PathBuf::from).collect());
    *ZIELE.lock().unwrap_or_else(|e| e.into_inner()) = liste;
}

/// Wohin zuletzt kopiert oder verschoben wurde, das Neueste zuerst; fasst wie `haeufige` nichts an
pub fn ziele() -> Vec<PathBuf> {
    ZIELE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Oft und kürzlich besuchte Ordner, das Häufigste zuerst. Fasst nichts an, darf also aus der Oberfläche kommen.
pub fn haeufige() -> Vec<PathBuf> {
    HAEUFIGE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeiten() {
        assert_eq!(sekunden("1970-01-01T00:00:00Z"), 0);
        assert_eq!(sekunden("2026-11-26T17:48:17.733000Z"), 1795715297);
        assert_eq!(sekunden("2024-02-29T12:00:00Z"), 1709208000);
        assert_eq!(sekunden("kaputt"), 0);
    }

    #[test]
    fn oft_und_kuerzlich_besucht() {
        let tag = 86400;
        let pfade = |v: &[Haeufig]| v.iter().map(|h| h.pfad.to_str().unwrap().to_string()).collect::<Vec<_>>();
        let mut alle = Vec::new();
        for _ in 0..4 {
            alle = besuchen(alle, Path::new("/oft"), 0);
        }
        alle = besuchen(alle, Path::new("/einmal"), tag);
        assert_eq!(pfade(&alle), ["/oft", "/einmal"], "vier Besuche schlagen einen neueren");
        // Nach drei Halbwertszeiten sind von vier Punkten ein halber übrig: ein frischer Besuch steht darüber
        alle = besuchen(alle, Path::new("/neu"), 63 * tag);
        assert_eq!(pfade(&alle), ["/neu", "/oft", "/einmal"]);
        assert!((alle[1].wert(63 * tag) - 0.5).abs() < 1e-9);
        // Hin und zurück durch die Datei; Kaputtes fällt weg, Tabs im Namen bleiben
        assert_eq!(aus_haeufig("1.5\t7\t/a\tb\nNaN\t7\t/x\n-1\t7\t/x\nkaputt\n2\tx\t/x\n"),
                   [Haeufig { pfad: "/a\tb".into(), punkte: 1.5, wann: 7 }]);
    }

    #[test]
    fn volle_liste_nimmt_neues_auf() {
        let mut alle: Vec<Haeufig> =
            (0..HAEUFIG_HOECHSTENS).map(|i| Haeufig { pfad: format!("/o{i}").into(), punkte: 5.0 + i as f64, wann: 0 }).collect();
        alle = besuchen(alle, Path::new("/neu"), 0);
        assert_eq!(alle.len(), HAEUFIG_HOECHSTENS);
        assert!(alle.iter().any(|h| h.pfad == Path::new("/neu")));
        assert!(!alle.iter().any(|h| h.pfad == Path::new("/o0")), "der seltenste weicht");
    }

    #[test]
    fn haeufig_beginnt_mit_den_bekannten_orten() {
        let t = tempfile::tempdir().unwrap();
        let da = t.path().join("da");
        std::fs::create_dir(&da).unwrap();
        std::fs::write(t.path().join("orte"), format!("200\t{}\n100\t/gibt/es/nicht\n", da.display())).unwrap();
        let alle = haeufig_lesen(&t.path().join("haeufig"));
        assert_eq!(alle.len(), 2);
        assert_eq!(vorhandene(alle.into_iter().map(|h| h.pfad).collect()), [da]);
    }

    #[test]
    fn letzte_ziele_einmal_und_neueste_vorn() {
        let mut text = String::new();
        for i in 0..20 {
            text = ziel_eintragen(&text, Path::new(&format!("/z{i}")));
        }
        text = ziel_eintragen(&text, Path::new("/z15"));
        let zeilen: Vec<_> = text.lines().collect();
        assert_eq!(zeilen.len(), ZIELE_HOECHSTENS);
        assert_eq!(zeilen[..4], ["/z15", "/z19", "/z18", "/z17"]);
        assert_eq!(zeilen.iter().filter(|z| **z == "/z15").count(), 1);
        assert_eq!(ziel_eintragen("kaputt\n\n/a\n", Path::new("/b")), "/b\n/a\n");
    }

    #[test]
    fn xbel_und_eigene_orte() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path().to_string_lossy().replace(' ', "%20");
        std::fs::create_dir(t.path().join("Mein Ordner")).unwrap();
        std::fs::write(t.path().join("a&b.txt"), "x").unwrap();
        std::fs::write(t.path().join("alt.txt"), "x").unwrap();
        let xbel = format!(
            r#"<?xml version="1.0"?><xbel>
  <bookmark href="https://example.org/" visited="2026-12-01T00:00:00Z"><info><mime:mime-type type="text/html"/></info></bookmark>
  <bookmark href="file://{w}/alt.txt" added="2026-01-01T00:00:00Z" modified="2026-01-01T00:00:00Z" visited="2026-01-01T00:00:00Z"><info><mime:mime-type type="text/plain"/></info></bookmark>
  <bookmark href="file://{w}/a&amp;b.txt" added="2026-12-01T00:00:00Z" visited="2026-12-02T00:00:00Z"><info><mime:mime-type type="text/plain"/></info></bookmark>
  <bookmark href="file://{w}/weg.txt" visited="2026-12-03T00:00:00Z"><info><mime:mime-type type="text/plain"/></info></bookmark>
  <bookmark href="file://{w}/Mein%20Ordner/" visited="2026-06-01T00:00:00Z"><info><mime:mime-type type="inode/directory"/></info></bookmark>
</xbel>"#
        );
        let alle = aus_xbel(&xbel);
        assert_eq!(alle.len(), 4, "nur file://");
        assert_eq!(alle[1].pfad, t.path().join("a&b.txt"));
        assert_eq!(alle[1].wann, sekunden("2026-12-02T00:00:00Z"), "das späteste Datum zählt");
        assert!(alle[3].ordner && alle[3].pfad == t.path().join("Mein Ordner"));

        let dateien: Vec<PathBuf> = ordnen(alle.clone(), false, 10).into_iter().map(|b| b.pfad).collect();
        assert_eq!(dateien, [t.path().join("a&b.txt"), t.path().join("alt.txt")], "neueste zuerst, Verschwundenes fehlt");
        assert_eq!(ordnen(alle.clone(), false, 1).len(), 1);

        // Eigene Orte: oben der neueste, keiner doppelt; derselbe oben noch einmal schreibt nichts
        let eins = eintragen("", &t.path().join("Mein Ordner"), 100).unwrap();
        let zwei = eintragen(&eins, t.path(), 200).unwrap();
        assert!(eintragen(&zwei, t.path(), 300).is_none());
        let drei = eintragen(&zwei, &t.path().join("Mein Ordner"), 400).unwrap();
        let orte = aus_orte(&drei);
        assert_eq!(orte.iter().map(|b| b.wann).collect::<Vec<_>>(), [400, 200]);

        let mut gemischt = alle;
        gemischt.extend(orte);
        let o: Vec<PathBuf> = ordnen(gemischt, true, 10).into_iter().map(|b| b.pfad).collect();
        assert_eq!(o, [t.path().join("Mein Ordner"), t.path().to_path_buf()]);
    }
}
