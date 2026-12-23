//! Die Favoriten der Seitenleiste für QML, gemeinsam für alle Fenster: Standardorte und eigene Ordner in der
//! gewählten Reihenfolge (`nex_core::favoriten`), gespeichert in `~/.config/nexplorer/favoriten.json`.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use nex_core::favoriten::{self, Gemerkt};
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
        type Favoriten = super::FavoritenRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// Die eingeblendeten Favoriten als JSON-Liste mit name, pfad, symbol (Lucide), eigen und fehlt
        #[qinvokable]
        fn liste(self: &Favoriten) -> QString;
        /// Oft und kürzlich besuchte Ordner, das Häufigste zuerst: JSON-Liste mit name, pfad
        #[qinvokable]
        fn haeufige(self: &Favoriten) -> QString;
        /// Wohin zuletzt kopiert oder verschoben wurde, das Neueste zuerst: JSON-Liste mit name, pfad
        #[qinvokable]
        fn ziele(self: &Favoriten) -> QString;
        /// Die Ordner der Cloud-Dienste (`nex_core::cloud`): JSON-Liste mit name, pfad, dienst
        #[qinvokable]
        fn cloud(self: &Favoriten) -> QString;
        /// Alle, auch die ausgeblendeten (zusätzlich mit an), für die Einstellungen
        #[qinvokable]
        fn alle(self: &Favoriten) -> QString;
        /// Setzt `pfad` vor `vor` (leer: ans Ende) und blendet ihn ein; ein neuer Ordner kommt dazu. Gibt zurück,
        /// ob es geklappt hat (nur Ordner und der Papierkorb).
        #[qinvokable]
        fn einreihen(self: Pin<&mut Favoriten>, pfad: &QString, vor: &QString) -> bool;
        /// Gibt es diesen Ordner („~/Bilder“, „/mnt/x“) nicht? Was im Netz liegt, gilt als da.
        #[qinvokable]
        fn ordner_fehlt(self: &Favoriten, pfad: &QString) -> bool;
        /// Eigene verschwinden, Standardorte werden ausgeblendet
        #[qinvokable]
        fn entfernen(self: Pin<&mut Favoriten>, pfad: &QString);
        #[qinvokable]
        fn zeigen(self: Pin<&mut Favoriten>, pfad: &QString, an: bool);
        /// Eigener Name, Lucide-Symbol und Farbe (#rrggbb); leer: wieder das Übliche
        #[qinvokable]
        fn gestalten(self: Pin<&mut Favoriten>, pfad: &QString, name: &QString, symbol: &QString, farbe: &QString);
        /// Zurück zu den Standardorten in der üblichen Reihenfolge
        #[qinvokable]
        fn zuruecksetzen(self: Pin<&mut Favoriten>);
        /// Liest die Ordnersymbole neu (nach „Symbol ändern“); meldet sich nur, wenn sich eines geändert hat
        #[qinvokable]
        fn auffrischen(self: Pin<&mut Favoriten>);
        /// Liest die Reihe neu, falls der Öffnen- und Speichern-Dialog oder ein anderes nexplorer sie geändert hat
        #[qinvokable]
        fn neu_lesen(self: Pin<&mut Favoriten>);
    }
}

/// Das Lucide-Symbol (wie in den nex-Apps) zu einem Freedesktop-Symbolnamen aus nex-core
fn symbol(freedesktop: &str) -> &'static str {
    match freedesktop {
        "user-home" => "house",
        "folder-desktop" => "monitor",
        "folder-documents" => "file-text",
        "folder-download" => "download",
        "folder-pictures" => "image",
        "folder-music" => "music",
        "folder-videos" => "clapperboard",
        "folder-templates" => "layout-template",
        "folder-publicshare" => "share-2",
        "folder-root" => "hard-drive",
        "user-trash" => "trash-2",
        _ => "folder",
    }
}

/// Wie ein Favorit aussieht, wenn sein Ordner ein eigenes Symbol hat (`.directory`, wie Dolphin): von nexplorer
/// gezeichnet als Lucide-Symbol in der Farbe des Ordners, sonst das Bild oder Themensymbol selbst
#[derive(Clone, Debug, Default, PartialEq)]
struct Aussehen {
    /// Lucide-Name, leer: das übliche
    symbol: String,
    /// #rrggbb, leer: Textfarbe
    farbe: String,
    /// Eigenes Bild (file://-Adresse) oder Name im Symbolthema
    bild: String,
    themenname: String,
}

fn aussehen(pfad: &str) -> Aussehen {
    if !pfad.starts_with('/') || pfad == "/" {
        return Aussehen::default();
    }
    let Some(icon) = nex_core::ordnersymbol::zum_zeigen(Path::new(pfad)) else { return Aussehen::default() };
    if let Some((symbol, farbe, _)) = crate::lucide::erkennen(&icon) {
        let symbol = if symbol.is_empty() { "folder".to_string() } else { symbol };
        return Aussehen { symbol, farbe, ..Default::default() };
    }
    if icon.starts_with('/') {
        return Aussehen { bild: format!("file://{icon}"), ..Default::default() };
    }
    // Was KDE selbst hineinschreibt (Icon=user-desktop im Schreibtisch), ist kein eigenes Symbol
    if icon.starts_with("user-") {
        return Aussehen::default();
    }
    Aussehen { themenname: icon, ..Default::default() }
}

fn speicherort() -> Option<PathBuf> {
    nex_core::netz::speicherort().and_then(|p| p.parent().map(|o| o.join("favoriten.json")))
}

/// Die Reihe aus der Datei; fehlt sie oder ist sie kaputt, ist sie leer (dann gelten die Standardorte)
fn laden(datei: &Path) -> Vec<Gemerkt> {
    gelesen(datei).unwrap_or_default()
}

/// `None`: Sie ist beschädigt. Fehlt sie, gilt die übliche Reihe (leer), denn so setzt [`qobject::Favoriten::zuruecksetzen`]
/// sie zurück.
fn gelesen(datei: &Path) -> Option<Vec<Gemerkt>> {
    if !datei.exists() {
        return Some(Vec::new());
    }
    let liste = einstellungen::liste(datei)?;
    let mut reihe: Vec<Gemerkt> = Vec::new();
    for w in &liste {
        let Some(pfad) = w.get("pfad").and_then(Value::as_str).filter(|p| p.starts_with('/') || *p == "trash:/") else {
            continue;
        };
        if reihe.iter().any(|g| g.pfad == pfad) {
            continue;
        }
        let text = |s: &str| w.get(s).and_then(Value::as_str).filter(|t| !t.is_empty()).map(String::from);
        reihe.push(Gemerkt {
            pfad: pfad.to_string(),
            an: w.get("an").and_then(Value::as_bool).unwrap_or(true),
            name: text("name"),
            symbol: text("symbol"),
            farbe: text("farbe"),
        });
    }
    Some(reihe)
}

fn sichern(datei: &Path, reihe: &[Gemerkt]) {
    let werte: Vec<Value> = reihe
        .iter()
        .map(|g| {
            let mut w = json!({ "pfad": g.pfad, "an": g.an });
            for (k, v) in [("name", &g.name), ("symbol", &g.symbol), ("farbe", &g.farbe)] {
                if let Some(v) = v {
                    w[k] = json!(v);
                }
            }
            w
        })
        .collect();
    einstellungen::sichern(datei, Value::Array(werte));
}

pub struct FavoritenRust {
    stand: i32,
    /// Die Ordnersymbole beim letzten Lesen, um nur bei einer Änderung neu zu zeichnen
    aussehen: Vec<Aussehen>,
    /// Leer, solange nichts geändert wurde: dann gelten die Standardorte, wie sie das System gerade kennt
    reihe: Vec<Gemerkt>,
}

impl Default for FavoritenRust {
    fn default() -> Self {
        Self { stand: 0, aussehen: Vec::new(), reihe: speicherort().map(|d| laden(&d)).unwrap_or_default() }
    }
}

/// JSON-Liste mit name, pfad
fn ordnerliste(pfade: &[std::path::PathBuf]) -> QString {
    let name = |p: &std::path::Path| p.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned());
    let liste: Vec<Value> = pfade.iter().map(|p| json!({ "name": name(p), "pfad": p.to_string_lossy() })).collect();
    QString::from(Value::Array(liste).to_string().as_str())
}

impl qobject::Favoriten {
    fn json(&self, nur_an: bool) -> QString {
        let werte: Vec<Value> = favoriten::alle(&self.reihe, &nex_core::orte::standard())
            .into_iter()
            .filter(|f| f.an || !nur_an)
            .map(|f| {
                let fehlt = f.pfad != "trash:/" && !Path::new(&f.pfad).is_dir();
                // Ein selbst gewähltes Symbol geht dem des Ordners vor
                let a = if let Some(s) = &f.eigenes_symbol {
                    Aussehen { symbol: s.clone(), farbe: f.eigene_farbe.clone().unwrap_or_default(), ..Default::default() }
                } else if fehlt {
                    Aussehen::default()
                } else {
                    aussehen(&f.pfad)
                };
                let lucide = if a.symbol.is_empty() { symbol(f.symbol).to_string() } else { a.symbol };
                json!({ "name": f.name, "pfad": f.pfad, "symbol": lucide, "farbe": a.farbe, "bild": a.bild,
                        "themenname": a.themenname, "eigen": f.eigen, "an": f.an, "fehlt": fehlt,
                        "ueblicherName": f.ueblicher_name, "eigenesSymbol": f.eigenes_symbol.unwrap_or_default(),
                        "eigeneFarbe": f.eigene_farbe.unwrap_or_default(), "ueblichesSymbol": symbol(f.symbol) })
            })
            .collect();
        QString::from(Value::Array(werte).to_string().as_str())
    }

    pub fn liste(&self) -> QString {
        self.json(true)
    }

    pub fn ordner_fehlt(&self, pfad: &QString) -> bool {
        let text = pfad.to_string();
        let heim = dirs::home_dir().unwrap_or_default();
        let ort = match text.strip_prefix("~/") {
            Some(rest) => heim.join(rest),
            None if text == "~" => heim,
            // Adressen („smb://…“) prüft niemand
            None if text.contains("://") => return false,
            None => PathBuf::from(&text),
        };
        !nex_core::netz::ist_netz(&ort) && !ort.is_dir()
    }

    pub fn ziele(&self) -> QString {
        ordnerliste(&nex_core::zuletzt::ziele())
    }

    pub fn haeufige(&self) -> QString {
        let liste = ordnerliste(&nex_core::zuletzt::haeufige());
        // Fürs nächste Mal nachsehen, was es noch gibt
        std::thread::spawn(nex_core::zuletzt::haeufige_auffrischen);
        liste
    }

    pub fn cloud(&self) -> QString {
        // Die Seitenleiste fragt bei jeder Änderung irgendwo; die Dienste ändern ihre Ordner selten
        static ZULETZT: std::sync::Mutex<Option<(std::time::Instant, String)>> = std::sync::Mutex::new(None);
        let mut zuletzt = ZULETZT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((wann, json)) = zuletzt.as_ref() {
            if wann.elapsed() < std::time::Duration::from_secs(5) {
                return QString::from(json.as_str());
            }
        }
        let heim = dirs::home_dir().unwrap_or_default();
        let liste: Vec<Value> = nex_core::cloud::ordner(&heim)
            .into_iter()
            .map(|w| json!({ "name": w.name, "pfad": w.pfad.to_string_lossy(), "dienst": w.dienst }))
            .collect();
        let json = Value::Array(liste).to_string();
        *zuletzt = Some((std::time::Instant::now(), json.clone()));
        QString::from(json.as_str())
    }

    pub fn alle(&self) -> QString {
        self.json(false)
    }

    pub fn neu_lesen(mut self: Pin<&mut Self>) {
        let Some(neu) = speicherort().and_then(|d| gelesen(&d)).filter(|n| *n != self.reihe) else { return };
        self.as_mut().rust_mut().reihe = neu;
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }

    /// Ändert die vollständige Reihe, wie sie jetzt in der Datei steht, und speichert sie
    fn aendern(mut self: Pin<&mut Self>, tun: impl FnOnce(&mut Vec<Gemerkt>)) {
        self.as_mut().neu_lesen();
        let mut reihe = favoriten::vervollstaendigen(&self.reihe, &nex_core::orte::standard());
        tun(&mut reihe);
        if let Some(datei) = speicherort() {
            sichern(&datei, &reihe);
        }
        self.as_mut().rust_mut().reihe = reihe;
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }

    pub fn einreihen(self: Pin<&mut Self>, pfad: &QString, vor: &QString) -> bool {
        let pfad = pfad.to_string();
        // Ordner ohne Schrägstrich am Ende (aber nicht „/“ und nicht „trash:/“)
        let pfad = if pfad.len() > 1 && pfad.starts_with('/') { pfad.trim_end_matches('/').to_string() } else { pfad };
        if pfad != "trash:/" && !Path::new(&pfad).is_dir() {
            return false;
        }
        let vor = vor.to_string();
        self.aendern(|r| favoriten::einreihen(r, &pfad, Some(vor.as_str()).filter(|v| !v.is_empty())));
        true
    }

    pub fn entfernen(self: Pin<&mut Self>, pfad: &QString) {
        let pfad = pfad.to_string();
        self.aendern(|r| favoriten::entfernen(r, &pfad, &nex_core::orte::standard()));
    }

    pub fn zeigen(self: Pin<&mut Self>, pfad: &QString, an: bool) {
        let pfad = pfad.to_string();
        self.aendern(|r| favoriten::zeigen(r, &pfad, an));
    }

    pub fn gestalten(self: Pin<&mut Self>, pfad: &QString, name: &QString, symbol: &QString, farbe: &QString) {
        let (pfad, name, symbol, farbe) = (pfad.to_string(), name.to_string(), symbol.to_string(), farbe.to_string());
        self.aendern(|r| favoriten::gestalten(r, &pfad, Some(&name), Some(&symbol), Some(&farbe)));
    }

    pub fn auffrischen(mut self: Pin<&mut Self>) {
        let jetzt: Vec<Aussehen> = favoriten::alle(&self.reihe, &nex_core::orte::standard())
            .iter()
            .filter(|f| f.an)
            .map(|f| aussehen(&f.pfad))
            .collect();
        if jetzt == self.aussehen {
            return;
        }
        let erstes_mal = self.aussehen.is_empty();
        self.as_mut().rust_mut().aussehen = jetzt;
        if !erstes_mal {
            let stand = self.stand + 1;
            self.as_mut().set_stand(stand);
        }
    }

    pub fn zuruecksetzen(mut self: Pin<&mut Self>) {
        if let Some(datei) = speicherort() {
            let _ = std::fs::remove_file(datei);
        }
        self.as_mut().rust_mut().reihe = Vec::new();
        let stand = self.stand + 1;
        self.as_mut().set_stand(stand);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speichern_und_laden() {
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("nexplorer/favoriten.json");
        let mut eigen = Gemerkt::neu("/h/Projekte", true);
        eigen.name = Some("Arbeit".into());
        eigen.symbol = Some("briefcase".into());
        eigen.farbe = Some("#ff8800".into());
        let reihe = vec![Gemerkt::neu("/h", false), Gemerkt::neu("trash:/", true), eigen];
        sichern(&datei, &reihe);
        assert_eq!(laden(&datei), reihe);
        // Doppelte und Unbrauchbares fallen weg, fehlendes „an“ heißt an
        std::fs::write(&datei, r#"[{"pfad":"/a"},{"pfad":"relativ"},{"pfad":"/a","an":false},{"an":true},3]"#).unwrap();
        assert_eq!(laden(&datei), [Gemerkt::neu("/a", true)]);
        assert!(laden(&t.path().join("fehlt.json")).is_empty());
        // Abgeschnitten (Platte war voll): Was darin stand, übersteht das nächste Sichern
        std::fs::write(&datei, r#"[{"pfad":"/a"},{"pf"#).unwrap();
        assert!(laden(&datei).is_empty());
        sichern(&datei, &reihe);
        assert_eq!(laden(&datei), reihe);
        assert_eq!(std::fs::read_to_string(datei.with_file_name("favoriten.json.kaputt")).unwrap(), r#"[{"pfad":"/a"},{"pf"#);
    }
}
