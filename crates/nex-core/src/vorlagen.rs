//! „Neu erstellen“: was sich anlegen lässt. Eine leere Textdatei immer, dazu die Vorlagen von KDE (`templates/*.desktop`)
//! und jede Datei im Vorlagenordner des Benutzers (`XDG_TEMPLATES_DIR`, etwa ~/Vorlagen).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vorlage {
    /// Im Menü, etwa „Textdatei“
    pub name: String,
    /// Vorschlag für den Namen der neuen Datei
    pub dateiname: String,
    /// Symbolname aus dem Thema, leer: nach der Dateiart
    pub symbol: String,
    /// Woraus kopiert wird; `None`: leer anlegen
    pub datei: Option<PathBuf>,
}

/// Alle Vorlagen dieses Systems
pub fn alle() -> Vec<Vorlage> {
    let mut daten: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    daten.extend(system.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    let kde: Vec<PathBuf> = daten.iter().flat_map(|d| [d.join("templates"), d.join("kf6/templates")]).collect();
    // Ohne eingerichteten Vorlagenordner nimmt dirs nichts; ~ selbst wäre falsch
    let xdg = dirs::template_dir().filter(|t| Some(t) != dirs::home_dir().as_ref());
    let sprache = std::env::var("LC_MESSAGES").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    aus(&kde, xdg.as_deref(), &sprache)
}

/// Wie [`alle`], mit vorgegebenen Orten
pub fn aus(kde: &[PathBuf], xdg: Option<&Path>, sprache: &str) -> Vec<Vorlage> {
    let mut liste = vec![Vorlage {
        name: t!("Textdatei").into(),
        dateiname: t!("Neue Textdatei.txt").into(),
        symbol: "text-plain".into(),
        datei: None,
    }];
    let mut weitere = Vec::new();
    let mut gesehen = HashSet::new();
    for ordner in kde {
        let Ok(eintraege) = fs::read_dir(ordner) else { continue };
        for e in eintraege.flatten() {
            let pfad = e.path();
            if pfad.extension().is_none_or(|x| x != "desktop") {
                continue;
            }
            // Gleiche Datei in einem späteren Ort: die frühere gilt
            if !gesehen.insert(e.file_name()) {
                continue;
            }
            if let Some(v) = kde_vorlage(&pfad, sprache) {
                weitere.push(v);
            }
        }
    }
    if let Some(ordner) = xdg {
        for e in fs::read_dir(ordner).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !e.path().is_file() {
                continue;
            }
            let stamm = Path::new(&name).file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned());
            weitere.push(Vorlage { name: stamm, dateiname: name, symbol: String::new(), datei: Some(e.path()) });
        }
    }
    weitere.sort_by_key(|v| v.name.to_lowercase());
    for v in weitere {
        if !liste.iter().any(|w| w.name.to_lowercase() == v.name.to_lowercase()) {
            liste.push(v);
        }
    }
    liste
}

/// Eine Vorlage im Format von KDE: `Type=Link`, `URL=` zeigt (meist relativ) auf die Datei, `Name`, `Icon`
fn kde_vorlage(pfad: &Path, sprache: &str) -> Option<Vorlage> {
    let text = fs::read_to_string(pfad).ok()?;
    let mut werte = std::collections::HashMap::new();
    let mut drin = false;
    for zeile in text.lines() {
        let zeile = zeile.trim();
        if zeile.starts_with('[') {
            drin = zeile == "[Desktop Entry]";
        } else if let (true, Some((s, w))) = (drin, zeile.split_once('=')) {
            werte.entry(s.trim().to_string()).or_insert_with(|| w.trim().to_string());
        }
    }
    if werte.get("Type").map(String::as_str) != Some("Link") || werte.get("Hidden").is_some_and(|h| h == "true") {
        return None;
    }
    let url = werte.get("URL")?;
    let url = url.strip_prefix("file://").unwrap_or(url);
    let datei = pfad.parent()?.join(url);
    // Nur Dateien; Ordner und „Verknüpfung zu Adresse“ (kein Ziel) gehen hier nicht
    if !datei.is_file() {
        return None;
    }
    let sprache = sprache.split(['.', '@']).next().unwrap_or("");
    let kurz = sprache.split('_').next().unwrap_or("");
    let name = [format!("Name[{sprache}]"), format!("Name[{kurz}]"), "Name".into()]
        .iter()
        .find_map(|s| werte.get(s).filter(|w| !w.is_empty()).cloned())?;
    // KDE schreibt „Textdatei …“; die Punkte setzt das Menü selbst
    let name = name.trim_end_matches('…').trim_end_matches("...").trim().to_string();
    let dateiname = datei.file_name()?.to_string_lossy().into_owned();
    Some(Vorlage { name, dateiname, symbol: werte.get("Icon").cloned().unwrap_or_default(), datei: Some(datei) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kde_und_eigene_vorlagen() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let kde = d.join("templates");
        fs::create_dir_all(kde.join(".source")).unwrap();
        fs::write(kde.join(".source/HTMLFile.html"), "<html>").unwrap();
        fs::write(kde.join("html.desktop"), "[Desktop Entry]\nType=Link\nName=HTML File...\nName[de]=HTML-Datei …\nIcon=text-html\nURL=.source/HTMLFile.html\n").unwrap();
        fs::write(kde.join("link.desktop"), "[Desktop Entry]\nType=Link\nName=Link\nURL=\n").unwrap();
        fs::write(kde.join("text.desktop"), "[Desktop Entry]\nType=Link\nName[de]=Textdatei\nName=Text\nURL=.source/HTMLFile.html\n").unwrap();
        let xdg = d.join("Vorlagen");
        fs::create_dir_all(xdg.join("Ordner")).unwrap();
        fs::write(xdg.join("Brief.odt"), "x").unwrap();
        fs::write(xdg.join(".versteckt"), "x").unwrap();

        let l = aus(&[kde], Some(&xdg), "de_DE.UTF-8");
        let namen: Vec<_> = l.iter().map(|v| (v.name.as_str(), v.dateiname.as_str())).collect();
        // Die eingebaute Textdatei bleibt die einzige mit diesem Namen; Ordner, Versteckte und Leere fallen weg
        assert_eq!(namen, [("Textdatei", "Neue Textdatei.txt"), ("Brief", "Brief.odt"), ("HTML-Datei", "HTMLFile.html")]);
        assert_eq!(l[2].symbol, "text-html");
        assert_eq!(l[1].datei.as_deref(), Some(xdg.join("Brief.odt").as_path()));
    }
}
