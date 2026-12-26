//! Der Öffnen- und Speichern-Dialog für QML (`Dateidialog.qml`): liest den Auftrag, prüft das Namensfeld und gibt
//! das Ergebnis weiter. Die Logik steht in nex-core (`dateiwahl`); hier nur die Brücke.
//!
//! Zum Ausprobieren ohne Portal: `nexplorer --dialog oeffnen|ordner|speichern|mehrere …` (Schalter siehe
//! `Auftrag::aus_argumenten`). Gewählt: die Adressen je Zeile auf der Standardausgabe, danach `wahl id=wert` und
//! `filter Name`, Rückgabe 0; abgebrochen: Rückgabe 1.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList};
use nex_core::adresse;
use nex_core::dateiwahl::{self, Art, Auftrag, Eingabe, Ergebnis, Typfilter};
use nex_core::dateiop::fehlertext;
use nex_core::dialogordner;
use nex_core::eintrag::{aus_kennung, kennung};
use nex_core::programme::{self, Umgebung};
use nex_core::{t, tf};
use serde_json::{json, Value};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("system.h");
        fn nex_endung_bekannt(name: &QString) -> bool;
        fn nex_zieht() -> bool;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Dateiwahl = super::DateiwahlRust;
    }

    impl cxx_qt::Threading for Dateiwahl {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Der Auftrag aus der Befehlszeile (`--dialog …`) als JSON; `{"fehler": …}`, wenn er nicht stimmt
        #[qinvokable]
        fn befehlszeile(self: &Dateiwahl) -> QString;
        /// Wo der Dialog beginnt (`zuletzt`: wo dieses Programm zuletzt war)
        #[qinvokable]
        fn startordner(self: &Dateiwahl, auftrag: &QString, zuletzt: &QString) -> QString;
        /// Der Ordner, in dem der Dialog für dieses Programm immer beginnt (nex_core::dialogordner); leer: keiner
        #[qinvokable]
        fn fester_ordner(self: &Dateiwahl, programm: &QString, speichern: bool) -> QString;
        /// Legt ihn fest, leer hebt ihn auf; leer zurück, sonst was nicht ging
        #[qinvokable]
        fn fest_setzen(self: &Dateiwahl, programm: &QString, speichern: bool, ordner: &QString) -> QString;
        /// Alle festen Ordner als JSON-Liste mit programm, name, speichern, kurz (der Ordner mit ~); nach Namen
        #[qinvokable]
        fn feste_ordner(self: &Dateiwahl) -> QString;
        /// Lesbarer Name zu einer Programmkennung, sonst die Kennung selbst
        #[qinvokable]
        fn programmname(self: &Dateiwahl, programm: &QString) -> QString;
        /// Mit welchem Namen Speichern beginnt
        #[qinvokable]
        fn startname(self: &Dateiwahl, auftrag: &QString) -> QString;
        /// Der Name, wenn beim Speichern ein anderer Typ gewählt wird (Filter als JSON, `alt` darf leer sein)
        #[qinvokable]
        fn endung_tauschen(self: &Dateiwahl, name: &QString, alt: &QString, neu: &QString) -> QString;
        /// Wie viele Zeichen vorn markiert werden (der Name ohne Endung)
        #[qinvokable]
        fn stamm_laenge(self: &Dateiwahl, name: &QString) -> i32;
        /// Prüft das Namensfeld in einem Faden, denn ein Ordner im Netz kann hängen. Gibt eine Nummer; `geprueft` bringt mit
        /// ihr `{"ordner": …}` (dorthin wechseln), `{"datei": …}`, `{"fehlt": …}` (den Ordner gibt es noch nicht) oder
        /// `{"fehler": …}`. Zur Datei: `schreibbar` und, wenn es sie schon gibt, `angaben` für die Frage vor dem Ersetzen
        /// (`{"groesse": …, "zeit": ms, "symbol": "Name\nErsatz", "frei": Pfad mit freiem Namen daneben}`). Fehlt die Endung
        /// des Typs (`filter`), kommt sie dazu; der Name der Datei, die schon offen ist (`offen`), bleibt.
        #[qinvokable]
        fn pruefen(self: Pin<&mut Dateiwahl>, text: &QString, ordner: &QString, filter: &QString, offen: &QString) -> i32;
        /// Mehrere speichern (`namen`: JSON-Liste), auch in einem Faden: `{"schreibbar": bool, "da": Namen, die es dort schon
        /// gibt, "ersetzen": Pfade, "daneben": Pfade mit freien Namen}`
        #[qinvokable]
        fn mehrere_pruefen(self: Pin<&mut Dateiwahl>, ordner: &QString, namen: &QString) -> i32;
        /// Die Antwort zu einer Nummer, als JSON
        #[qsignal]
        fn geprueft(self: Pin<&mut Dateiwahl>, nummer: i32, antwort: QString);
        /// Unter welchem Namen gespeichert wird: `name`, notfalls mit der Endung des Typs
        #[qinvokable]
        fn mit_endung(self: &Dateiwahl, name: &QString, filter: &QString, offen: &QString) -> QString;
        /// Legt in einem Faden einen Ordner an, auch die darüber; `geprueft` bringt `{"fehler": …}`, leer: angelegt
        #[qinvokable]
        fn anlegen(self: Pin<&mut Dateiwahl>, ordner: &QString) -> i32;
        /// Von außen in den Dialog gezogen: wohin es geht, `{"ordner": …, "dateien": […]}`; leer: nichts von diesem Rechner
        #[qinvokable]
        fn sprungziel(self: &Dateiwahl, uris: &QStringList) -> QString;
        /// Wird gerade etwas aus diesem Programm gezogen (und nicht aus einem anderen)?
        #[qinvokable]
        fn zieht_selbst(self: &Dateiwahl) -> bool;
        /// Was die Fenster von nexplorer gerade zeigen (JSON-Liste von Pfaden); der Dialog bietet es an
        #[qinvokable]
        fn ordner_melden(self: &Dateiwahl, ordner: &QString);
        /// Fragt das laufende nexplorer nach diesen Ordnern; die Antwort kommt als `offene_ordner`
        #[qinvokable]
        fn offene_fragen(self: Pin<&mut Dateiwahl>);
        /// JSON-Liste mit name, pfad
        #[qsignal]
        fn offene_ordner(self: Pin<&mut Dateiwahl>, liste: QString);
        /// Kann eine Datei in diesem Ordner Schlagworte tragen? Im Netz und auf FAT nicht.
        #[qinvokable]
        fn schlagworte_moeglich(self: &Dateiwahl, ordner: &QString) -> bool;
        /// Ist nexplorer der Dialog für andere Programme (übers Portal)?
        #[qinvokable]
        fn portal_an(self: &Dateiwahl) -> bool;
        /// Ist `nexplorer.portal` installiert (ohne geht das Einschalten nicht)?
        #[qinvokable]
        fn portal_da(self: &Dateiwahl) -> bool;
        /// Ein- oder ausschalten; leer, sonst was nicht ging
        #[qinvokable]
        fn portal_setzen(self: &Dateiwahl, an: bool) -> QString;
        /// Dialog an, aber Programme von KDE folgen erst nach dem nächsten Anmelden?
        #[qinvokable]
        fn kde_wartet(self: &Dateiwahl) -> bool;
        /// Öffnen Ordner in nexplorer (Standard-Dateiverwaltung)?
        #[qinvokable]
        fn verwaltung_an(self: &Dateiwahl) -> bool;
        /// Ordner in nexplorer öffnen oder wieder wie vorher; leer, sonst was nicht ging
        #[qinvokable]
        fn verwaltung_setzen(self: &Dateiwahl, an: bool) -> QString;
        /// Öffnet Super+E nexplorer? 1 ja, 0 nein, -1: hier nicht umzustellen (kein Plasma)
        #[qinvokable]
        fn kuerzel_stand(self: &Dateiwahl) -> i32;
        /// Super+E zu nexplorer oder zurück; leer, sonst was nicht ging
        #[qinvokable]
        fn kuerzel_setzen(self: &Dateiwahl, an: bool) -> QString;
        /// Gewählt: `ergebnis` als JSON (nex_core::dateiwahl::Ergebnis); gibt es zur Befehlszeile aus
        #[qinvokable]
        fn fertig(self: &Dateiwahl, ergebnis: &QString);
    }
}

#[derive(Default)]
pub struct DateiwahlRust {}

fn auftrag_aus(json: &QString) -> Auftrag {
    serde_json::from_str(&json.to_string()).unwrap_or_default()
}

fn filter_aus(json: &QString) -> Option<Typfilter> {
    serde_json::from_str(&json.to_string()).ok()
}

fn erbt(typ: &str, eltern: &str) -> bool {
    crate::ordnermodell::qobject::nex_mime_erbt(&QString::from(typ), &QString::from(eltern))
}

fn schreibbar(ordner: &Path) -> bool {
    !nex_core::apfel::geschuetzt(ordner) && dateiwahl::schreibbar(ordner)
}

fn mit_endung(name: &str, filter: Option<&Typfilter>, offen: &str) -> String {
    // Nur Ziffern hinter dem Punkt sind ein Datum oder eine Version, auch wenn das System Handbuchseiten so nennt
    let bekannt = |n: &str| {
        let endung = n.rsplit('.').next().unwrap_or_default();
        !endung.chars().all(|c| c.is_ascii_digit()) && qobject::nex_endung_bekannt(&QString::from(n))
    };
    match filter {
        Some(t) if name != offen => dateiwahl::endung_ergaenzen(name.trim(), t, &erbt, &bekannt),
        _ => name.to_string(),
    }
}

/// Für die Frage vor dem Ersetzen
fn angaben(pfad: &Path) -> Value {
    let m = pfad.metadata().or_else(|_| pfad.symlink_metadata()).ok();
    let zeit = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    let name = pfad.file_name().map(|n| kennung(Path::new(n))).unwrap_or_default();
    let frei = pfad.parent().and_then(|o| dateiwahl::ziele_fuer(o, &[name], false).pop());
    json!({
        "groesse": m.map_or(0, |m| m.len()),
        "zeit": zeit.map_or(0, |z| z.as_millis() as u64),
        "symbol": crate::ordnermodell::qobject::nex_mime(&QString::from(&*pfad.to_string_lossy()), false).to_string(),
        "frei": frei.map(|p| kennung(&p)),
    })
}

fn heim() -> std::path::PathBuf {
    dirs::home_dir().unwrap_or_else(|| "/".into())
}

fn fester_ordner(programm: &str, speichern: bool) -> String {
    dialogordner::speicherort().map(|d| dialogordner::fuer(&d, programm, speichern)).unwrap_or_default()
}

/// `~/Dokumente` statt `/home/anna/Dokumente`
pub(crate) fn kurzer_ort(ordner: &str, heim: &Path) -> String {
    match Path::new(ordner).strip_prefix(heim) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => ordner.to_string(),
    }
}

fn namen_aus(json: &QString) -> Vec<String> {
    serde_json::from_str(&json.to_string()).unwrap_or_default()
}

/// Was die Fenster zeigen, als JSON-Liste (`ordner_melden`)
static OFFEN: Mutex<String> = Mutex::new(String::new());

/// Für andere Prozesse von nexplorer (dienst.rs)
pub fn offene() -> Vec<String> {
    serde_json::from_str(&OFFEN.lock().unwrap_or_else(|e| e.into_inner())).unwrap_or_default()
}

/// Wohin der Dialog springt, wenn man das hineinzieht: ein einzelner Ordner selbst, sonst der Ordner des Ersten samt
/// allem, was darin liegt
fn sprungziel(pfade: &[PathBuf]) -> Option<(PathBuf, Vec<PathBuf>)> {
    let erster = pfade.first()?;
    if pfade.len() == 1 && erster.is_dir() {
        return Some((erster.clone(), Vec::new()));
    }
    let ordner = erster.parent()?.to_path_buf();
    let dateien = pfade.iter().filter(|p| p.parent() == Some(ordner.as_path())).cloned().collect();
    Some((ordner, dateien))
}

/// Namen und Pfade für die Seitenleiste; jeder Ordner einmal, nur was als Ordner auf der Platte liegen kann
fn als_orte(pfade: Vec<String>) -> String {
    let mut gesehen = std::collections::HashSet::new();
    let liste: Vec<_> = pfade
        .into_iter()
        .filter(|p| p.starts_with('/') && gesehen.insert(p.clone()))
        .map(|p| {
            let name = Path::new(&p).file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned());
            json!({ "name": name, "pfad": p })
        })
        .collect();
    json!(liste).to_string()
}

/// Die Schalter nach `--dialog`
pub fn argumente() -> Option<Vec<String>> {
    let args: Vec<String> = std::env::args().collect();
    let stelle = args.iter().position(|a| a == "--dialog")?;
    Some(args[stelle + 1..].to_vec())
}

/// Was die Befehlszeile ausgibt
pub fn ausgabe(e: &Ergebnis, auftrag_filter: &[Typfilter]) -> String {
    let mut zeilen = e.uris();
    zeilen.extend(e.wahl.iter().map(|(id, wert)| format!("wahl {id}={wert}")));
    if let Some(f) = e.filter.and_then(|i| auftrag_filter.get(i)) {
        zeilen.push(format!("filter {}", f.name));
    }
    zeilen.join("\n")
}

impl qobject::Dateiwahl {
    pub fn portal_an(&self) -> bool {
        nex_core::portalwahl::ist_an()
    }

    pub fn portal_da(&self) -> bool {
        nex_core::portalwahl::portal_da(&nex_core::portalwahl::datenordner())
    }

    pub fn portal_setzen(&self, an: bool) -> QString {
        QString::from(&nex_core::portalwahl::umschalten(an).err().unwrap_or_default())
    }

    pub fn kde_wartet(&self) -> bool {
        nex_core::portalwahl::kde_wartet()
    }

    pub fn verwaltung_an(&self) -> bool {
        nex_core::dateiverwaltung::ist_an(&nex_core::dateiverwaltung::Orte::system())
    }

    pub fn verwaltung_setzen(&self, an: bool) -> QString {
        QString::from(&nex_core::dateiverwaltung::ordner_umschalten(an).err().unwrap_or_default())
    }

    pub fn kuerzel_stand(&self) -> i32 {
        nex_core::dateiverwaltung::kuerzel_ist_an().map_or(-1, i32::from)
    }

    pub fn kuerzel_setzen(&self, an: bool) -> QString {
        QString::from(&nex_core::dateiverwaltung::kuerzel_setzen(an).err().unwrap_or_default())
    }

    pub fn befehlszeile(&self) -> QString {
        let text = match argumente().map(|a| Auftrag::aus_argumenten(&a)) {
            Some(Ok(a)) => serde_json::to_string(&a).unwrap_or_default(),
            Some(Err(f)) => json!({ "fehler": f }).to_string(),
            None => json!({ "fehler": t!("kein --dialog") }).to_string(),
        };
        QString::from(&text)
    }

    pub fn startordner(&self, auftrag: &QString, zuletzt: &QString) -> QString {
        let a = auftrag_aus(auftrag);
        let fest = fester_ordner(&a.programm, matches!(a.art, Art::Speichern | Art::Mehrere));
        let ordner = a.startordner(&fest, &zuletzt.to_string(), &heim());
        QString::from(ordner.to_string_lossy().as_ref())
    }

    pub fn fester_ordner(&self, programm: &QString, speichern: bool) -> QString {
        QString::from(&fester_ordner(&programm.to_string(), speichern))
    }

    pub fn fest_setzen(&self, programm: &QString, speichern: bool, ordner: &QString) -> QString {
        let ging = match dialogordner::speicherort() {
            Some(d) => dialogordner::setzen(&d, &programm.to_string(), speichern, &ordner.to_string()),
            None => Err(t!("Der Persönliche Ordner fehlt.").into()),
        };
        QString::from(&ging.err().unwrap_or_default())
    }

    pub fn feste_ordner(&self) -> QString {
        let u = Umgebung::system();
        let mut alle: Vec<_> = dialogordner::speicherort()
            .map(|d| dialogordner::liste(&d))
            .unwrap_or_default()
            .into_iter()
            .map(|f| (programme::name_von(&f.programm, &u).unwrap_or_else(|| f.programm.clone()), f))
            .collect();
        alle.sort_by_key(|(name, f)| (name.to_lowercase(), f.programm.clone(), f.speichern));
        let liste: Vec<_> = alle
            .into_iter()
            .map(|(name, f)| json!({ "programm": f.programm, "name": name, "speichern": f.speichern,
                                "kurz": kurzer_ort(&f.ordner, &heim()) }))
            .collect();
        QString::from(&json!(liste).to_string())
    }

    pub fn programmname(&self, programm: &QString) -> QString {
        let kennung = programm.to_string();
        QString::from(&programme::name_von(&kennung, &Umgebung::system()).unwrap_or(kennung))
    }

    pub fn startname(&self, auftrag: &QString) -> QString {
        QString::from(&auftrag_aus(auftrag).startname())
    }

    pub fn endung_tauschen(&self, name: &QString, alt: &QString, neu: &QString) -> QString {
        let Some(neu) = filter_aus(neu) else { return name.clone() };
        let alt = filter_aus(alt);
        QString::from(&dateiwahl::endung_tauschen(&name.to_string(), alt.as_ref(), &neu, &erbt))
    }

    pub fn stamm_laenge(&self, name: &QString) -> i32 {
        dateiwahl::stamm_laenge(&name.to_string()) as i32
    }

    /// Antwortet aus einem eigenen Faden mit `geprueft`; die Nummern gelten für alle Dialoge dieses Prozesses
    fn im_faden(self: Pin<&mut Self>, tun: impl FnOnce() -> Value + Send + 'static) -> i32 {
        static ZAEHLER: AtomicI32 = AtomicI32::new(0);
        let nummer = ZAEHLER.fetch_add(1, Ordering::Relaxed) + 1;
        let faden = self.qt_thread();
        thread::spawn(move || {
            let antwort = tun().to_string();
            let _ = faden.queue(move |d: Pin<&mut qobject::Dateiwahl>| d.geprueft(nummer, QString::from(&antwort)));
        });
        nummer
    }

    pub fn pruefen(self: Pin<&mut Self>, text: &QString, ordner: &QString, filter: &QString, offen: &QString) -> i32 {
        let (text, ordner, filter, offen) = (text.to_string(), ordner.to_string(), filter_aus(filter), offen.to_string());
        self.im_faden(move || {
            let endung = |n: &str| mit_endung(n, filter.as_ref(), &offen);
            match dateiwahl::eingabe_mit_endung(&text, &aus_kennung(&ordner), &heim(), endung) {
                Eingabe::Ordner(p) => json!({ "ordner": kennung(&p) }),
                Eingabe::Datei(p) => {
                    let gibts = p.symlink_metadata().is_ok();
                    json!({ "datei": kennung(&p), "schreibbar": p.parent().is_some_and(schreibbar), "angaben": gibts.then(|| angaben(&p)) })
                }
                Eingabe::Fehlt(p) => json!({ "fehlt": kennung(&p) }),
                Eingabe::Fehler(f) => json!({ "fehler": f }),
            }
        })
    }

    pub fn mehrere_pruefen(self: Pin<&mut Self>, ordner: &QString, namen: &QString) -> i32 {
        let (ordner, namen) = (aus_kennung(&ordner.to_string()), namen_aus(namen));
        self.im_faden(move || {
            let ziele = |ersetzen| -> Vec<String> {
                dateiwahl::ziele_fuer(&ordner, &namen, ersetzen).iter().map(|p| kennung(p)).collect()
            };
            json!({ "schreibbar": schreibbar(&ordner), "da": dateiwahl::schon_da(&ordner, &namen),
                    "ersetzen": ziele(true),
                    "daneben": ziele(false) })
        })
    }

    pub fn anlegen(self: Pin<&mut Self>, ordner: &QString) -> i32 {
        let ordner = aus_kennung(&ordner.to_string());
        self.im_faden(move || {
            let fehler = std::fs::create_dir_all(ordner).err();
            let text = fehler.map(|e| tf!("Der Ordner ließ sich nicht anlegen: {e}", fehlertext(&e)));
            json!({ "fehler": text.unwrap_or_default() })
        })
    }

    pub fn mit_endung(&self, name: &QString, filter: &QString, offen: &QString) -> QString {
        QString::from(&mit_endung(&name.to_string(), filter_aus(filter).as_ref(), &offen.to_string()))
    }

    pub fn sprungziel(&self, uris: &QStringList) -> QString {
        let pfade: Vec<PathBuf> = uris.iter().filter_map(|u| adresse::aus_uri(&u.to_string())).collect();
        let text = sprungziel(&pfade).map(|(o, d)| json!({ "ordner": o, "dateien": d }).to_string());
        QString::from(&text.unwrap_or_default())
    }

    pub fn zieht_selbst(&self) -> bool {
        qobject::nex_zieht()
    }

    pub fn ordner_melden(&self, ordner: &QString) {
        *OFFEN.lock().unwrap_or_else(|e| e.into_inner()) = ordner.to_string();
    }

    pub fn offene_fragen(self: Pin<&mut Self>) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            // Läuft nexplorer nicht oder antwortet es nicht, bleibt der Abschnitt einfach weg
            let liste = crate::dienst::offene_ordner(Duration::from_secs(2));
            let _ = faden.queue(move |d: Pin<&mut qobject::Dateiwahl>| d.offene_ordner(QString::from(&als_orte(liste))));
        });
    }

    pub fn schlagworte_moeglich(&self, ordner: &QString) -> bool {
        let ordner = aus_kennung(&ordner.to_string());
        ordner.is_absolute() && !nex_core::netz::ist_netz(&ordner) && nex_core::schlagworte::moeglich(&ordner)
    }

    pub fn fertig(&self, ergebnis: &QString) {
        let e: Ergebnis = serde_json::from_str(&ergebnis.to_string()).unwrap_or_default();
        let filter = argumente().and_then(|a| Auftrag::aus_argumenten(&a).ok()).map(|a| a.filter).unwrap_or_default();
        crate::nachtrag::abgeben(&e);
        println!("{}", ausgabe(&e, &filter));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hineingezogen_springt_an_den_ort() {
        let t = tempfile::tempdir().unwrap();
        let (o, a, b) = (t.path().join("o"), t.path().join("a"), t.path().join("b"));
        std::fs::create_dir(&o).unwrap();
        std::fs::write(&a, "").unwrap();
        std::fs::write(&b, "").unwrap();
        assert_eq!(sprungziel(&[]), None);
        // Ein Ordner: hinein; eine Datei: in ihren Ordner, und sie ist ausgewählt
        assert_eq!(sprungziel(&[o.clone()]), Some((o.clone(), vec![])));
        assert_eq!(sprungziel(&[a.clone()]), Some((t.path().into(), vec![a.clone()])));
        assert_eq!(sprungziel(&[a.clone(), b.clone(), o.join("x")]), Some((t.path().into(), vec![a, b])));
    }

    #[test]
    fn heim_als_tilde() {
        let h = Path::new("/home/anna");
        for (o, k) in [("/home/anna", "~"), ("/home/anna/a b", "~/a b"), ("/home/annabell/x", "/home/annabell/x"), ("/x", "/x")] {
            assert_eq!(kurzer_ort(o, h), k);
        }
    }

    #[test]
    fn offene_ordner_einmal_und_nur_echte() {
        let v = |l: &[&str]| als_orte(l.iter().map(|s| s.to_string()).collect());
        let j: serde_json::Value = serde_json::from_str(&v(&["/a/b", "trash:/", "/", "/a/b", "nextrans:/3", ""])).unwrap();
        assert_eq!(j, json!([{ "name": "b", "pfad": "/a/b" }, { "name": "/", "pfad": "/" }]));
    }

    #[test]
    fn ausgabe_fuer_die_befehlszeile() {
        let e = Ergebnis {
            pfade: vec!["/tmp/a.txt".into(), "/tmp/b c.txt".into()],
            wahl: vec![("kodierung".into(), "utf8".into())],
            filter: Some(1),
            schlagworte: None,
        };
        let filter = vec![Typfilter::aus_text("A|*.a"), Typfilter::aus_text("Text|*.txt")];
        assert_eq!(
            ausgabe(&e, &filter),
            "file:///tmp/a.txt\nfile:///tmp/b%20c.txt\nwahl kodierung=utf8\nfilter Text"
        );
        // Ein Filter, den es nicht gibt, fehlt einfach
        let e = Ergebnis { filter: Some(5), ..e };
        assert!(!ausgabe(&e, &filter).contains("filter"));
    }
}
