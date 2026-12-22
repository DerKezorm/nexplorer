//! KDEs Dienstmenüs („Service Menus“): Einträge, die andere Programme ins Rechtsklickmenü des Dateimanagers legen,
//! etwa „In Konsole ausführen“, „Speicherbelegung anzeigen“ (Filelight) oder „Mit KDiff3 vergleichen“. Gelesen wird wie bei
//! Dolphin: `kio/servicemenus/` (und das ältere `kservices5/ServiceMenus/`) in den Datenordnern, eigene vor denen des
//! Systems, je Dateiname nur einmal. Dateien im eigenen Ordner zählen nur, wenn sie ausführbar sind (KDEs Schutz
//! gegen untergeschobene Einträge).
//!
//! Eine Datei passt, wenn jede ausgewählte Art zu `MimeType` passt (`all/all`, `all/allfiles` nur Dateien,
//! `image/*`, Eltern wie `text/plain`), keine zu `X-KDE-ExcludeMimeTypes`, die Zahl der Einträge stimmt
//! (`X-KDE-MinNumberOfUrls`, `X-KDE-MaxNumberOfUrls`, `X-KDE-RequiredNumberOfUrls`), `X-KDE-Protocols` lokale
//! Dateien erlaubt und `TryExec` ein Programm findet.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::programme::{self, abschnitt, uebersetzt, Programm, Umgebung};

/// Ein Eintrag fürs Menü
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aktion {
    /// „<Datei>#<Aktion>“: damit findet `ausfuehren` sie wieder
    pub kennung: String,
    pub name: String,
    pub symbol: String,
    pub exec: String,
    /// Arbeitsordner (`Path=`), leer: der Ordner der ersten Datei
    pub ordner: String,
    /// `X-KDE-Submenu`: Name des Untermenüs, leer: keines
    pub untermenue: String,
    /// `X-KDE-Priority=TopLevel`: gleich im Rechtsklickmenü statt unter „Aktionen“
    pub oben: bool,
    pub datei: PathBuf,
}

/// Wo gesucht wird, wichtigster zuerst; der erste ist der eigene (dort müssen Dateien ausführbar sein)
pub fn ordner(u: &Umgebung) -> Vec<PathBuf> {
    let mut aus = Vec::new();
    for daten in u.anwendungen.iter().filter_map(|a| a.parent()) {
        aus.push(daten.join("kio/servicemenus"));
        aus.push(daten.join("kservices5/ServiceMenus"));
    }
    aus
}

fn liste(wert: Option<&String>) -> Vec<String> {
    wert.map(|w| w.split([';', ',']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

fn zahl(wert: Option<&String>) -> Option<usize> {
    wert.and_then(|w| w.trim().parse().ok())
}

/// Passt eine Art (samt ihren Eltern) zu einem Muster aus `MimeType`?
fn passt(muster: &str, art: &str, eltern: &[String]) -> bool {
    match muster {
        "all/all" => true,
        "all/allfiles" => art != "inode/directory",
        m if m.ends_with("/*") => eltern.iter().any(|e| e.starts_with(&m[..m.len() - 1])),
        m => eltern.iter().any(|e| e == m),
    }
}

fn ausfuehrbar_datei(datei: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(datei).is_ok_and(|d| d.permissions().mode() & 0o111 != 0)
}

/// Die Aktionen aller Dienstmenüs, die zu dieser Auswahl passen: `arten` die verschiedenen MIME-Arten darin
/// (`inode/directory` für Ordner), `anzahl` die Zahl der Einträge. In der Reihenfolge der Dateien (nach Namen) und
/// ihrer `Actions`.
pub fn fuer(arten: &[String], anzahl: usize, u: &Umgebung) -> Vec<Aktion> {
    if arten.is_empty() || anzahl == 0 {
        return Vec::new();
    }
    let eltern: Vec<(String, Vec<String>)> = arten.iter().map(|a| (a.clone(), programme::verwandte(a, u))).collect();
    let orte = ordner(u);
    let eigen: Vec<&PathBuf> = orte.iter().take(2).collect();
    let mut gesehen = HashSet::new();
    let mut dateien = Vec::new();
    for o in &orte {
        let Ok(eintraege) = fs::read_dir(o) else { continue };
        let mut hier: Vec<PathBuf> = eintraege
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        hier.sort();
        for d in hier {
            let name = d.file_name().map(|n| n.to_os_string()).unwrap_or_default();
            if gesehen.insert(name) && (!eigen.contains(&o) || ausfuehrbar_datei(&d)) {
                dateien.push(d);
            }
        }
    }
    dateien.sort_by_key(|d| d.file_name().map(|n| n.to_ascii_lowercase()));

    let mut aus = Vec::new();
    for datei in dateien {
        let Ok(text) = fs::read_to_string(&datei) else { continue };
        let kopf = abschnitt(&text, "Desktop Entry");
        let ja = |s: &str| kopf.get(s).is_some_and(|w| w == "true");
        if kopf.get("Type").is_some_and(|t| t != "Service") || ja("Hidden") || ja("NoDisplay") {
            continue;
        }
        // Bedingungen über laufende Programme und D-Bus prüft nexplorer nicht: dann lieber gar nicht zeigen
        if kopf.contains_key("X-KDE-ShowIfRunning") || kopf.contains_key("X-KDE-ShowIfDBusCall") {
            continue;
        }
        let protokolle = liste(kopf.get("X-KDE-Protocols").or_else(|| kopf.get("X-KDE-Protocol")));
        if !protokolle.is_empty() && !protokolle.iter().any(|p| p == "file") {
            continue;
        }
        if kopf.get("TryExec").is_some_and(|t| !t.is_empty() && !programme::ausfuehrbar(t)) {
            continue;
        }
        if zahl(kopf.get("X-KDE-MinNumberOfUrls")).is_some_and(|n| anzahl < n)
            || zahl(kopf.get("X-KDE-MaxNumberOfUrls")).is_some_and(|n| anzahl > n)
        {
            continue;
        }
        let genau = liste(kopf.get("X-KDE-RequiredNumberOfUrls"));
        if !genau.is_empty() && !genau.iter().any(|n| n.parse() == Ok(anzahl)) {
            continue;
        }
        let muster = liste(kopf.get("MimeType").or_else(|| kopf.get("ServiceTypes")));
        let nicht = liste(kopf.get("X-KDE-ExcludeMimeTypes"));
        let alle_passen = eltern.iter().all(|(art, el)| {
            muster.iter().any(|m| passt(m, art, el)) && !nicht.iter().any(|m| passt(m, art, el))
        });
        if !alle_passen {
            continue;
        }
        let untermenue = uebersetzt(&kopf, "X-KDE-Submenu", &u.sprache).unwrap_or_default();
        let oben = kopf.get("X-KDE-Priority").is_some_and(|p| p == "TopLevel");
        for kennung in liste(kopf.get("Actions")) {
            if kennung == "_SEPARATOR_" {
                continue;
            }
            let werte = abschnitt(&text, &format!("Desktop Action {kennung}"));
            let Some(name) = uebersetzt(&werte, "Name", &u.sprache) else { continue };
            let Some(exec) = werte.get("Exec").filter(|e| !e.is_empty()).cloned() else { continue };
            if werte.get("NoDisplay").is_some_and(|w| w == "true")
                || werte.get("TryExec").is_some_and(|t| !t.is_empty() && !programme::ausfuehrbar(t))
            {
                continue;
            }
            aus.push(Aktion {
                kennung: format!("{}#{kennung}", datei.display()),
                name,
                symbol: werte.get("Icon").or_else(|| kopf.get("Icon")).cloned().unwrap_or_default(),
                exec,
                ordner: werte.get("Path").or_else(|| kopf.get("Path")).cloned().unwrap_or_default(),
                untermenue: untermenue.clone(),
                oben,
                datei: datei.clone(),
            });
        }
    }
    aus
}

/// Die Befehle, die eine Aktion mit diesen Dateien startet (Platzhalter wie bei „Öffnen mit“: %f, %F, %u, %U …)
pub fn befehle(a: &Aktion, pfade: &[PathBuf]) -> Vec<Vec<String>> {
    let p = Programm {
        kennung: a.kennung.clone(),
        name: a.name.clone(),
        symbol: a.symbol.clone(),
        exec: a.exec.clone(),
        ordner: a.ordner.clone(),
        terminal: false,
        mime: Vec::new(),
        versteckt: false,
        datei: a.datei.clone(),
    };
    programme::befehle(&p, pfade)
}

/// Führt eine Aktion mit den Dateien aus; Arbeitsordner wie bei KDE: `Path=` oder der Ordner der ersten Datei
pub fn ausfuehren(a: &Aktion, pfade: &[PathBuf]) -> io::Result<()> {
    let ordner = if a.ordner.is_empty() {
        pfade.first().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_else(|| "/".into())
    } else {
        PathBuf::from(&a.ordner)
    };
    for b in befehle(a, pfade) {
        programme::ausfuehren(b, &ordner)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn schreiben(datei: &Path, text: &str, ausfuehrbar: bool) {
        fs::create_dir_all(datei.parent().unwrap()).unwrap();
        fs::write(datei, text).unwrap();
        fs::set_permissions(datei, fs::Permissions::from_mode(if ausfuehrbar { 0o755 } else { 0o644 })).unwrap();
    }

    #[test]
    fn findet_passende_wie_dolphin() {
        let t = tempfile::tempdir().unwrap();
        let eigen = t.path().join("eigen");
        let system = t.path().join("system");
        let u = Umgebung {
            anwendungen: vec![eigen.join("applications"), system.join("applications")],
            mime: vec![system.join("mime")],
            sprache: "de_DE.UTF-8".into(),
            ..Default::default()
        };
        fs::create_dir_all(system.join("mime")).unwrap();
        fs::write(system.join("mime/subclasses"), "image/png application/octet-stream\n").unwrap();
        let sm = system.join("kio/servicemenus");
        // Für alles, mit Übersetzung, ganz oben
        schreiben(&sm.join("a-alles.desktop"), "[Desktop Entry]\nType=Service\nMimeType=all/all;\nX-KDE-Priority=TopLevel\nActions=senden;_SEPARATOR_;leer\n\n[Desktop Action senden]\nName=Send\nName[de]=Senden\nIcon=mail\nExec=sender %F\n\n[Desktop Action leer]\nName=Ohne Befehl\n", false);
        // Nur Dateien, nur Bilder, in einem Untermenü
        schreiben(&sm.join("b-bilder.desktop"), "[Desktop Entry]\nType=Service\nMimeType=image/*;\nX-KDE-Submenu=Bild\nX-KDE-Submenu[de]=Bild drehen\nActions=links\n\n[Desktop Action links]\nName=Links\nExec=drehen %f\n", false);
        // Nur Ordner, höchstens einer
        schreiben(&sm.join("c-ordner.desktop"), "[Desktop Entry]\nType=Service\nMimeType=inode/directory;\nX-KDE-MaxNumberOfUrls=1\nActions=platz\n\n[Desktop Action platz]\nName=Platz\nExec=platz %u\n", false);
        // Alle Dateien, aber keine Bilder; Programm fehlt
        schreiben(&sm.join("d-fehlt.desktop"), "[Desktop Entry]\nType=Service\nMimeType=all/allfiles;\nTryExec=gibt-es-nicht-xyz\nActions=x\n\n[Desktop Action x]\nName=X\nExec=x\n", false);
        schreiben(&sm.join("e-nichtbild.desktop"), "[Desktop Entry]\nType=Service\nMimeType=all/allfiles;\nX-KDE-ExcludeMimeTypes=image/*\nActions=y\n\n[Desktop Action y]\nName=Y\nExec=y %F\n", false);
        // Nur im Netz
        schreiben(&sm.join("f-netz.desktop"), "[Desktop Entry]\nType=Service\nMimeType=all/all;\nX-KDE-Protocols=smb,sftp\nActions=z\n\n[Desktop Action z]\nName=Z\nExec=z\n", false);
        // Genau zwei
        schreiben(&sm.join("g-zwei.desktop"), "[Desktop Entry]\nType=Service\nMimeType=all/allfiles;\nX-KDE-RequiredNumberOfUrls=2\nActions=v\n\n[Desktop Action v]\nName=Vergleichen\nExec=v %F\n", false);
        // Eigene: nicht ausführbar zählt nicht; gleiche Datei im System wird verdeckt
        let em = eigen.join("kio/servicemenus");
        schreiben(&em.join("h-unsicher.desktop"), "[Desktop Entry]\nType=Service\nMimeType=all/all;\nActions=u\n\n[Desktop Action u]\nName=Unsicher\nExec=u\n", false);
        schreiben(&em.join("b-bilder.desktop"), "[Desktop Entry]\nType=Service\nMimeType=image/*;\nActions=rechts\n\n[Desktop Action rechts]\nName=Rechts\nExec=drehen --rechts %f\n", true);

        let namen = |arten: &[&str], n: usize| -> Vec<String> {
            let a: Vec<String> = arten.iter().map(|s| s.to_string()).collect();
            fuer(&a, n, &u).into_iter().map(|a| a.name).collect()
        };
        assert_eq!(namen(&["image/png"], 1), ["Senden", "Rechts"]);
        assert_eq!(namen(&["inode/directory"], 1), ["Senden", "Platz"]);
        assert_eq!(namen(&["inode/directory"], 2), ["Senden"]);
        assert_eq!(namen(&["text/plain"], 1), ["Senden", "Y"]);
        assert_eq!(namen(&["text/plain"], 2), ["Senden", "Y", "Vergleichen"]);
        // Bild und Ordner zusammen: nur, was für beides gilt
        assert_eq!(namen(&["image/png", "inode/directory"], 2), ["Senden"]);

        let alle = fuer(&["image/png".to_string()], 1, &u);
        assert!(alle[0].oben && alle[0].symbol == "mail" && alle[0].untermenue.is_empty());
        let pfade = [PathBuf::from("/a/x 1.png"), PathBuf::from("/a/y.png")];
        assert_eq!(befehle(&alle[0], &pfade), [vec!["sender", "/a/x 1.png", "/a/y.png"]]);
        // %f: einmal je Datei
        assert_eq!(befehle(&alle[1], &pfade).len(), 2);

        // Untermenü mit Übersetzung (im System, sobald das eigene es nicht verdeckt)
        fs::remove_file(em.join("b-bilder.desktop")).unwrap();
        let b = fuer(&["image/jpeg".to_string()], 1, &u);
        assert_eq!((b[1].name.as_str(), b[1].untermenue.as_str(), b[1].oben), ("Links", "Bild drehen", false));
    }
}
