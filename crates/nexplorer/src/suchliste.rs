//! Intelligente Ordner (gespeicherte Suchen) für die Seitenleiste: ein Name, was gesucht wird, wo, und wie es aussieht (Lucide-Symbol und
//! Farbe), gespeichert in `~/.config/nexplorer/suchen.json`. Ein Klick darauf öffnet den Ordner und sucht dort neu;
//! gespeichert wird also die Frage, nicht die Treffer.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use nex_core::{suche, t};
use serde_json::{json, Value};

use crate::einstellungen;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Zählt hoch, wenn sich etwas ändert; QML hängt seine Listen daran
        #[qproperty(i32, stand)]
        type Suchen = super::SuchenRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// Alle gespeicherten Suchen als JSON-Liste mit name, text, ordner, symbol und farbe, in der gewählten
        /// Reihenfolge
        #[qinvokable]
        fn liste(self: &Suchen) -> QString;
        /// Der Suchtext zum Zeigen, in der Sprache der Oberfläche
        #[qinvokable]
        fn anzeige(self: &Suchen, text: &QString) -> QString;
        /// Ein Suchtext als Regeln (JSON: woerter, orte, oder, regeln mit m, b, w, e und t, ihrem Wort im Text)
        #[qinvokable]
        fn regeln(self: &Suchen, text: &QString) -> QString;
        /// Das Gegenstück: der Suchtext zu Regeln in derselben Form
        #[qinvokable]
        fn text_aus(self: &Suchen, regeln: &QString) -> QString;
        /// Der Name der gespeicherten Suche nach `text` in `ordner`; leer, wenn es keine gibt
        #[qinvokable]
        fn name_von(self: &Suchen, text: &QString, ordner: &QString) -> QString;
        /// Warum `name` nicht geht (`alt`: der bisherige Name beim Bearbeiten); leer, wenn es geht
        #[qinvokable]
        fn pruefen(self: &Suchen, name: &QString, alt: &QString) -> QString;
        /// Speichert eine Suche. Gibt einen Fehler oder nichts.
        #[qinvokable]
        fn anlegen(
            self: Pin<&mut Suchen>,
            name: &QString,
            text: &QString,
            ordner: &QString,
            symbol: &QString,
            farbe: &QString,
        ) -> QString;
        /// Name, Suche, Ort, Symbol und Farbe ändern. Gibt einen Fehler oder nichts.
        #[qinvokable]
        fn aendern(
            self: Pin<&mut Suchen>,
            alt: &QString,
            name: &QString,
            text: &QString,
            ordner: &QString,
            symbol: &QString,
            farbe: &QString,
        ) -> QString;
        #[qinvokable]
        fn entfernen(self: Pin<&mut Suchen>, name: &QString);
        /// Verschiebt eine Suche an eine andere Stelle der Liste
        #[qinvokable]
        fn verschieben(self: Pin<&mut Suchen>, name: &QString, stelle: i32);
        /// Liest die Liste neu, falls der Öffnen- und Speichern-Dialog oder ein anderes nexplorer sie geändert hat
        #[qinvokable]
        fn neu_lesen(self: Pin<&mut Suchen>);
        /// Die Ordner für die Texterkennung (JSON-Liste von Pfaden); leer hält sie an
        #[qinvokable]
        fn texterkennung_einstellen(self: &Suchen, ordner: &QString);
        /// Wie weit die Texterkennung ist und welche Werkzeuge da sind (JSON: gesamt, erledigt, aktuell, sprachen,
        /// fehlgeschlagen, laeuft, pdf)
        #[qinvokable]
        fn inhalt_stand(self: &Suchen) -> QString;
    }
}

pub const SYMBOL: &str = "folder-search";
const FARBE: &str = "#3daee9";

#[derive(Clone, Debug, PartialEq)]
struct Suche {
    name: String,
    /// Wie man es ins Suchfeld tippt, auch `#Schlagwort`
    text: String,
    ordner: String,
    symbol: String,
    farbe: String,
}

impl Suche {
    fn json(&self) -> Value {
        json!({ "name": self.name, "text": self.text, "ordner": self.ordner, "symbol": self.symbol, "farbe": self.farbe })
    }
}

fn farbe_gueltig(f: &str) -> bool {
    f.len() == 7 && f.starts_with('#') && f[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn speicherort() -> Option<PathBuf> {
    nex_core::netz::speicherort().and_then(|p| p.parent().map(|o| o.join("suchen.json")))
}

fn laden(datei: &Path) -> Vec<Suche> {
    gelesen(datei).unwrap_or_default()
}

/// `None`: Es gibt sie nicht, oder sie ist beschädigt
fn gelesen(datei: &Path) -> Option<Vec<Suche>> {
    let liste = einstellungen::liste(datei)?;
    let feld = |w: &Value, k: &str| w.get(k).and_then(Value::as_str).map(|s| s.trim().to_string());
    let suchen = liste
        .iter()
        .filter_map(|w| {
            let name = feld(w, "name").filter(|n| !n.is_empty())?;
            let text = feld(w, "text").filter(|t| !t.is_empty())?;
            let ordner = feld(w, "ordner").filter(|o| o.starts_with('/'))?;
            let symbol = feld(w, "symbol").filter(|s| !s.is_empty()).unwrap_or_else(|| SYMBOL.into());
            let farbe = feld(w, "farbe").filter(|f| farbe_gueltig(f)).unwrap_or_else(|| FARBE.into());
            Some(Suche { name, text, ordner, symbol, farbe })
        })
        .collect();
    Some(suchen)
}

fn sichern(datei: &Path, liste: &[Suche]) {
    einstellungen::sichern(datei, liste.iter().map(Suche::json).collect());
}

/// Warum `name` nicht geht; `alt` darf er bleiben, auch in anderer Schreibweise
fn pruefen(liste: &[Suche], name: &str, alt: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Some(t!("Bitte einen Namen eingeben."));
    }
    let gefaltet = suche::falten(name);
    let doppelt = liste.iter().any(|s| s.name != alt && suche::falten(&s.name) == gefaltet);
    doppelt.then_some(t!("Einen intelligenten Ordner mit diesem Namen gibt es schon."))
}

pub struct SuchenRust {
    stand: i32,
    liste: Vec<Suche>,
}

impl Default for SuchenRust {
    fn default() -> Self {
        Self { stand: 0, liste: speicherort().map(|d| laden(&d)).unwrap_or_default() }
    }
}

impl qobject::Suchen {
    fn geaendert(mut self: Pin<&mut Self>) {
        if let Some(datei) = speicherort() {
            sichern(&datei, &self.liste);
        }
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }

    fn stelle(&self, name: &str) -> Option<usize> {
        self.liste.iter().position(|s| s.name == name)
    }

    pub fn liste(&self) -> QString {
        let werte: Vec<Value> = self.liste.iter().map(Suche::json).collect();
        QString::from(Value::Array(werte).to_string().as_str())
    }

    pub fn neu_lesen(mut self: Pin<&mut Self>) {
        let Some(neu) = speicherort().and_then(|d| gelesen(&d)).filter(|n| *n != self.liste) else { return };
        self.as_mut().rust_mut().liste = neu;
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }

    pub fn anzeige(&self, text: &QString) -> QString {
        QString::from(nex_core::suchregeln::anzeige(&text.to_string()).as_str())
    }

    pub fn regeln(&self, text: &QString) -> QString {
        let z = nex_core::suchregeln::zerlegen(&text.to_string());
        QString::from(nex_core::suchregeln::als_json(&z).to_string().as_str())
    }

    pub fn texterkennung_einstellen(&self, ordner: &QString) {
        let liste: Vec<String> = serde_json::from_str(&ordner.to_string()).unwrap_or_default();
        let mut ordner: Vec<PathBuf> = liste.iter().filter(|o| o.starts_with('/')).map(PathBuf::from).collect();
        ordner.dedup();
        nex_core::inhalt::texterkennung_einstellen(ordner);
    }

    pub fn inhalt_stand(&self) -> QString {
        let e = nex_core::inhalt::erkennung();
        let v = json!({
            "gesamt": e.gesamt,
            "erledigt": e.erledigt,
            "aktuell": e.aktuell.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            "sprachen": e.sprachen,
            "ocr": nex_core::inhalt::ocr_sprachen().is_some(),
            "fehlgeschlagen": e.fehlgeschlagen,
            "laeuft": e.laeuft,
            "pdf": nex_core::inhalt::werkzeug_da("pdftotext"),
        });
        QString::from(v.to_string().as_str())
    }

    pub fn text_aus(&self, regeln: &QString) -> QString {
        let v: Value = serde_json::from_str(&regeln.to_string()).unwrap_or(Value::Null);
        QString::from(nex_core::suchregeln::zusammensetzen(&nex_core::suchregeln::aus_json(&v)).as_str())
    }

    pub fn name_von(&self, text: &QString, ordner: &QString) -> QString {
        let (text, ordner) = (text.to_string(), ordner.to_string());
        let s = self.liste.iter().find(|s| s.text == text.trim() && s.ordner == ordner);
        QString::from(s.map_or("", |s| s.name.as_str()))
    }

    pub fn pruefen(&self, name: &QString, alt: &QString) -> QString {
        QString::from(pruefen(&self.liste, &name.to_string(), &alt.to_string()).unwrap_or(""))
    }

    pub fn anlegen(
        mut self: Pin<&mut Self>,
        name: &QString,
        text: &QString,
        ordner: &QString,
        symbol: &QString,
        farbe: &QString,
    ) -> QString {
        self.as_mut().neu_lesen();
        let name = name.to_string().trim().to_string();
        if let Some(f) = pruefen(&self.liste, &name, "") {
            return QString::from(f);
        }
        let (text, ordner) = (text.to_string().trim().to_string(), ordner.to_string());
        if text.is_empty() || !ordner.starts_with('/') {
            return QString::from(t!("Es gibt nichts zu suchen."));
        }
        let symbol = Some(symbol.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| SYMBOL.into());
        let farbe = Some(farbe.to_string()).filter(|f| farbe_gueltig(f)).unwrap_or_else(|| FARBE.into());
        self.as_mut().rust_mut().liste.push(Suche { name, text, ordner, symbol, farbe });
        self.geaendert();
        QString::default()
    }

    pub fn aendern(
        mut self: Pin<&mut Self>,
        alt: &QString,
        name: &QString,
        text: &QString,
        ordner: &QString,
        symbol: &QString,
        farbe: &QString,
    ) -> QString {
        self.as_mut().neu_lesen();
        let alt = alt.to_string();
        let Some(i) = self.stelle(&alt) else { return QString::default() };
        let name = name.to_string().trim().to_string();
        if let Some(f) = pruefen(&self.liste, &name, &alt) {
            return QString::from(f);
        }
        let (text, ordner) = (text.to_string().trim().to_string(), ordner.to_string());
        if text.is_empty() || !ordner.starts_with('/') {
            return QString::from(t!("Es gibt nichts zu suchen."));
        }
        let mut r = self.as_mut().rust_mut();
        let s = &mut r.liste[i];
        s.name = name;
        s.text = text;
        s.ordner = ordner;
        s.symbol = Some(symbol.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| SYMBOL.into());
        if farbe_gueltig(&farbe.to_string()) {
            s.farbe = farbe.to_string();
        }
        self.geaendert();
        QString::default()
    }

    pub fn entfernen(mut self: Pin<&mut Self>, name: &QString) {
        self.as_mut().neu_lesen();
        let Some(i) = self.stelle(&name.to_string()) else { return };
        self.as_mut().rust_mut().liste.remove(i);
        self.geaendert();
    }

    pub fn verschieben(mut self: Pin<&mut Self>, name: &QString, stelle: i32) {
        self.as_mut().neu_lesen();
        let Some(i) = self.stelle(&name.to_string()) else { return };
        let mut r = self.as_mut().rust_mut();
        let s = r.liste.remove(i);
        let ziel = (stelle.max(0) as usize).min(r.liste.len());
        r.liste.insert(ziel, s);
        self.geaendert();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(name: &str) -> Suche {
        Suche { name: name.into(), text: "#Arbeit".into(), ordner: "/home/a".into(), symbol: "briefcase".into(), farbe: "#123abc".into() }
    }

    #[test]
    fn speichern_und_laden() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("konfig/suchen.json");
        let liste = vec![s("Arbeit"), s("Urlaub 2024")];
        sichern(&datei, &liste);
        assert_eq!(laden(&datei), liste);
        // Fehlt etwas Nötiges, fällt der Eintrag weg; Ungültiges wird zum Üblichen
        std::fs::write(
            &datei,
            r##"[{"name":"A","text":"x","ordner":"/h","farbe":"rot"},{"name":"B","text":"","ordner":"/h"},{"name":"C","text":"x","ordner":"h"},7]"##,
        )
        .unwrap();
        let geladen = laden(&datei);
        assert_eq!(geladen.len(), 1);
        assert_eq!((geladen[0].symbol.as_str(), geladen[0].farbe.as_str()), (SYMBOL, FARBE));
        assert!(laden(&t.path().join("fehlt.json")).is_empty());
    }

    #[test]
    fn namen_pruefen() {
        let liste = vec![s("Arbeit")];
        assert!(pruefen(&liste, "  ", "").is_some());
        assert!(pruefen(&liste, "arbeit", "").is_some(), "Schreibweise zählt nicht");
        assert!(pruefen(&liste, "ARBEIT", "Arbeit").is_none(), "der eigene Name darf bleiben");
        assert!(pruefen(&liste, "Privat", "").is_none());
    }
}
