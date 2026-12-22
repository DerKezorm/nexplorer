//! Die Schlagworte für QML: welche es gibt, in welcher Reihenfolge und Farbe. Die Schlagworte selbst stehen an den
//! Dateien (`nex_core::schlagworte`); hier steht nur, wie nexplorer sie zeigt, gespeichert in
//! `~/.config/nexplorer/schlagworte.json`. Was andere Programme (Dolphin) vergeben haben, findet `entdecken` und nimmt
//! es grau dazu.

use std::path::PathBuf;
use std::pin::Pin;
use std::thread;
use std::time::{Duration, SystemTime};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::{merk, schlagworte, sprache, suche, t};
use serde_json::{json, Value};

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
        type Schlagworte = super::SchlagworteRust;
    }

    impl cxx_qt::Threading for Schlagworte {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Alle Schlagworte als JSON-Liste mit name, farbe und symbol (leer: Etikett), in der gewählten Reihenfolge
        #[qinvokable]
        fn liste(self: &Schlagworte) -> QString;
        /// Die Farben zur Auswahl, als JSON-Liste mit name und farbe
        #[qinvokable]
        fn farben(self: &Schlagworte) -> QString;
        /// Warum `name` kein neues Schlagwort sein kann; leer, wenn es geht
        #[qinvokable]
        fn pruefen(self: &Schlagworte, name: &QString) -> QString;
        /// Nimmt ein Schlagwort in die Liste auf (leere Farbe: die nächste freie; leeres Symbol: Etikett). Gibt einen
        /// Fehler oder nichts.
        #[qinvokable]
        fn anlegen(self: Pin<&mut Schlagworte>, name: &QString, farbe: &QString, symbol: &QString) -> QString;
        #[qinvokable]
        fn farbe_setzen(self: Pin<&mut Schlagworte>, name: &QString, farbe: &QString);
        /// Ein Lucide-Symbol für das Schlagwort; leer: das übliche Etikett
        #[qinvokable]
        fn symbol_setzen(self: Pin<&mut Schlagworte>, name: &QString, symbol: &QString);
        /// Nur die Liste; die Dateien ändert `Ordnermodell.schlagwortUeberall`
        #[qinvokable]
        fn umbenennen(self: Pin<&mut Schlagworte>, alt: &QString, neu: &QString) -> QString;
        #[qinvokable]
        fn entfernen(self: Pin<&mut Schlagworte>, name: &QString);
        /// Verschiebt ein Schlagwort an eine andere Stelle der Liste
        #[qinvokable]
        fn verschieben(self: Pin<&mut Schlagworte>, name: &QString, stelle: i32);
        /// Liest die Liste neu: Der Öffnen- und Speichern-Dialog ist ein eigener Prozess und legt auch Schlagworte an
        #[qinvokable]
        fn auffrischen(self: Pin<&mut Schlagworte>);
        /// Sucht im Hintergrund, welche Schlagworte im Persönlichen Ordner vergeben sind, und nimmt fehlende auf;
        /// höchstens einmal am Tag, sonst geschieht nichts
        #[qinvokable]
        fn entdecken(self: Pin<&mut Schlagworte>);
    }
}

/// Die Farben zur Auswahl, wie Breeze sie verwendet
const FARBEN: [(&str, &str); 8] = [
    (merk!("Rot"), "#da4453"),
    (merk!("Orange"), "#f67400"),
    (merk!("Gelb"), "#f4b400"),
    (merk!("Grün"), "#27ae60"),
    (merk!("Türkis"), "#1abc9c"),
    (merk!("Blau"), "#3daee9"),
    (merk!("Lila"), "#9b59b6"),
    (merk!("Grau"), "#7f8c8d"),
];
const GRAU: &str = "#7f8c8d";

#[derive(Clone, PartialEq)]
struct Schlagwort {
    name: String,
    farbe: String,
    /// Lucide-Name, leer für das übliche Etikett
    symbol: String,
}

impl Schlagwort {
    fn json(&self) -> Value {
        json!({ "name": self.name, "farbe": self.farbe, "symbol": self.symbol })
    }
}

/// Eine Farbe, wie sie gespeichert wird: #rrggbb
fn farbe_gueltig(f: &str) -> bool {
    f.len() == 7 && f.starts_with('#') && f[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub struct SchlagworteRust {
    stand: i32,
    liste: Vec<Schlagwort>,
}

impl Default for SchlagworteRust {
    fn default() -> Self {
        Self { stand: 0, liste: laden().unwrap_or_default() }
    }
}

fn speicherort() -> Option<PathBuf> {
    nex_core::netz::speicherort().and_then(|p| p.parent().map(|o| o.join("schlagworte.json")))
}

fn laden() -> Option<Vec<Schlagwort>> {
    let text = std::fs::read_to_string(speicherort()?).ok()?;
    let Ok(Value::Array(liste)) = serde_json::from_str::<Value>(&text) else { return None };
    let liste = liste
        .iter()
        .filter_map(|w| {
            let name = w.get("name")?.as_str()?.to_string();
            let farbe = w.get("farbe").and_then(Value::as_str).filter(|f| farbe_gueltig(f)).unwrap_or(GRAU).to_string();
            let symbol = w.get("symbol").and_then(Value::as_str).unwrap_or("").to_string();
            schlagworte::gueltig(&name).then_some(Schlagwort { name, farbe, symbol })
        })
        .collect();
    Some(liste)
}

fn sichern(liste: &[Schlagwort]) {
    let Some(datei) = speicherort() else { return };
    if let Some(ordner) = datei.parent() {
        let _ = std::fs::create_dir_all(ordner);
    }
    let werte: Vec<Value> = liste.iter().map(Schlagwort::json).collect();
    let _ = std::fs::write(datei, serde_json::to_string_pretty(&werte).unwrap_or_default() + "\n");
}

/// So lange gilt, was `entdecken` gefunden hat; es geht dafür durch den ganzen Persönlichen Ordner
const ENTDECKEN_ALLE: Duration = Duration::from_secs(24 * 3600);

/// Eine leere Datei; ihre Änderungszeit sagt, wann zuletzt gesucht wurde
fn merkzeichen() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(|| heim().join(".cache")).join("nexplorer/schlagworte-gesucht")
}

/// Ist es Zeit, wieder zu suchen? Auch, wenn die Uhr inzwischen zurückgestellt wurde.
fn faellig(zuletzt: Option<SystemTime>, jetzt: SystemTime) -> bool {
    zuletzt.and_then(|z| jetzt.duration_since(z).ok()).is_none_or(|her| her >= ENTDECKEN_ALLE)
}

fn heim() -> PathBuf {
    nex_core::adresse::aus_eingabe("~", None).unwrap_or_else(|| "/".into())
}

impl qobject::Schlagworte {
    fn geaendert(mut self: Pin<&mut Self>) {
        sichern(&self.liste);
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }

    pub fn auffrischen(mut self: Pin<&mut Self>) {
        let Some(neu) = laden().filter(|n| *n != self.liste) else { return };
        self.as_mut().rust_mut().liste = neu;
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }

    fn stelle(&self, name: &str) -> Option<usize> {
        self.liste.iter().position(|s| s.name == name)
    }

    pub fn liste(&self) -> QString {
        let werte: Vec<Value> = self.liste.iter().map(Schlagwort::json).collect();
        QString::from(Value::Array(werte).to_string().as_str())
    }

    pub fn farben(&self) -> QString {
        let werte: Vec<Value> = FARBEN.iter().map(|&(n, f)| json!({ "name": sprache::t(n), "farbe": f })).collect();
        QString::from(Value::Array(werte).to_string().as_str())
    }

    pub fn pruefen(&self, name: &QString) -> QString {
        let name = name.to_string();
        let name = name.trim();
        let text = if name.is_empty() {
            ""
        } else if name.contains(',') {
            t!("Ein Schlagwort darf kein Komma enthalten.")
        } else if self.liste.iter().any(|s| suche::falten(&s.name) == suche::falten(name)) {
            t!("Dieses Schlagwort gibt es schon.")
        } else {
            ""
        };
        QString::from(text)
    }

    pub fn anlegen(mut self: Pin<&mut Self>, name: &QString, farbe: &QString, symbol: &QString) -> QString {
        self.as_mut().auffrischen();
        let fehler = self.pruefen(name);
        let text = name.to_string().trim().to_string();
        if !fehler.is_empty() || text.is_empty() {
            return if fehler.is_empty() { QString::from(t!("Bitte einen Namen eingeben.")) } else { fehler };
        }
        let farbe = match farbe.to_string() {
            f if farbe_gueltig(&f) => f,
            // Die erste Farbe, die noch keiner hat, sonst reihum
            _ => FARBEN
                .iter()
                .map(|(_, f)| *f)
                .find(|f| !self.liste.iter().any(|s| s.farbe == *f))
                .unwrap_or(FARBEN[self.liste.len() % FARBEN.len()].1)
                .to_string(),
        };
        self.as_mut().rust_mut().liste.push(Schlagwort { name: text, farbe, symbol: symbol.to_string() });
        self.geaendert();
        QString::default()
    }

    pub fn farbe_setzen(mut self: Pin<&mut Self>, name: &QString, farbe: &QString) {
        self.as_mut().auffrischen();
        let Some(i) = self.stelle(&name.to_string()) else { return };
        let farbe = farbe.to_string();
        if !farbe_gueltig(&farbe) {
            return;
        }
        self.as_mut().rust_mut().liste[i].farbe = farbe;
        self.geaendert();
    }

    pub fn symbol_setzen(mut self: Pin<&mut Self>, name: &QString, symbol: &QString) {
        self.as_mut().auffrischen();
        let Some(i) = self.stelle(&name.to_string()) else { return };
        self.as_mut().rust_mut().liste[i].symbol = symbol.to_string();
        self.geaendert();
    }

    pub fn umbenennen(mut self: Pin<&mut Self>, alt: &QString, neu: &QString) -> QString {
        self.as_mut().auffrischen();
        let neu_text = neu.to_string().trim().to_string();
        let Some(i) = self.stelle(&alt.to_string()) else { return QString::default() };
        if neu_text.is_empty() {
            return QString::from(t!("Bitte einen Namen eingeben."));
        }
        // Nur Groß- und Kleinschreibung zu ändern ist erlaubt
        let fehler = if suche::falten(&neu_text) == suche::falten(&alt.to_string()) { QString::default() } else { self.pruefen(neu) };
        if !fehler.is_empty() {
            return fehler;
        }
        self.as_mut().rust_mut().liste[i].name = neu_text;
        self.geaendert();
        QString::default()
    }

    pub fn entfernen(mut self: Pin<&mut Self>, name: &QString) {
        self.as_mut().auffrischen();
        let Some(i) = self.stelle(&name.to_string()) else { return };
        self.as_mut().rust_mut().liste.remove(i);
        self.geaendert();
    }

    pub fn verschieben(mut self: Pin<&mut Self>, name: &QString, stelle: i32) {
        self.as_mut().auffrischen();
        let Some(i) = self.stelle(&name.to_string()) else { return };
        let mut r = self.as_mut().rust_mut();
        let s = r.liste.remove(i);
        let ziel = (stelle.max(0) as usize).min(r.liste.len());
        r.liste.insert(ziel, s);
        self.geaendert();
    }

    pub fn entdecken(self: Pin<&mut Self>) {
        let zeichen = merkzeichen();
        if !faellig(std::fs::metadata(&zeichen).and_then(|m| m.modified()).ok(), SystemTime::now()) {
            return;
        }
        let faden = self.qt_thread();
        thread::spawn(move || {
            let gefunden = suche::verzeichnis(&heim(), Duration::from_secs(60)).schlagworte();
            if let Some(ordner) = zeichen.parent() {
                let _ = std::fs::create_dir_all(ordner);
            }
            let _ = std::fs::write(&zeichen, "");
            let _ = faden.queue(move |mut s| {
                s.as_mut().auffrischen();
                let neu: Vec<Schlagwort> = gefunden
                    .into_iter()
                    .filter(|(name, _)| schlagworte::gueltig(name) && s.stelle(name).is_none())
                    .map(|(name, _)| Schlagwort { name, farbe: GRAU.into(), symbol: String::new() })
                    .collect();
                if !neu.is_empty() {
                    s.as_mut().rust_mut().liste.extend(neu);
                    s.geaendert();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entdeckt_wird_einmal_am_tag() {
        let jetzt = SystemTime::now();
        let vor = |s: u64| Some(jetzt - Duration::from_secs(s));
        assert!(faellig(None, jetzt));
        assert!(!faellig(vor(0), jetzt));
        assert!(!faellig(vor(23 * 3600), jetzt));
        assert!(faellig(vor(24 * 3600), jetzt));
        // Uhr zurückgestellt: nicht warten, bis sie das Merkzeichen wieder einholt
        assert!(faellig(Some(jetzt + Duration::from_secs(3600)), jetzt));
    }
}
