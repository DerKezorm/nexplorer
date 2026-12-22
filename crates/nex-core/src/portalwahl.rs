//! nexplorer als Öffnen- und Speichern-Dialog für andere Programme ein- und ausschalten.
//!
//! xdg-desktop-portal fragt den Dialog bei dem Backend an, das in `~/.config/xdg-desktop-portal/` unter
//! `org.freedesktop.impl.portal.FileChooser` steht. Dort steht nach dem Einschalten `nexplorer;<vorher>`: Fehlt
//! `nexplorer.portal` (nexplorer deinstalliert), nimmt das Portal von selbst den Dialog von vorher. Ausschalten stellt
//! genau den Stand von vorher wieder her. Gelesen wird die Datei nur beim Start von xdg-desktop-portal, deshalb
//! startet `umschalten` es neu.
//!
//! Programme von KDE fragen das Portal nur mit `PLASMA_INTEGRATION_USE_PORTAL=1`. Das setzt eine Datei in
//! `~/.config/environment.d/`, die beim Einschalten dazukommt und beim Ausschalten geht; sie gilt ab dem nächsten
//! Anmelden.

use std::path::{Path, PathBuf};

use crate::{t, tf};

/// Der Schlüssel für den Dialog in `[preferred]`
const SCHLUESSEL: &str = "org.freedesktop.impl.portal.FileChooser";
/// Der Name des Backends (`nexplorer.portal`)
const BACKEND: &str = "nexplorer";
/// Steht über der Zeile, wenn es sie vorher nicht gab
const OHNE_VORHER: &str = "# nexplorer: vorher ohne die folgende Zeile";
/// Steht oben in einer Datei, die nexplorer selbst angelegt hat
const ANGELEGT: &str = "# Von nexplorer angelegt; beim Ausschalten in den Einstellungen wird sie wieder gelöscht.";

/// Die Datei in `~/.config/environment.d/`
const UMGEBUNG_DATEI: &str = "nexplorer-dialog.conf";
/// Die Variable, mit der Programme von KDE das Portal fragen
const UMGEBUNG_ZEILE: &str = "PLASMA_INTEGRATION_USE_PORTAL=1";
const UMGEBUNG_TEXT: &str = "# Von nexplorer angelegt: Programme von KDE zeigen damit den Öffnen- und Speichern-Dialog von nexplorer.\n\
# Gilt ab dem nächsten Anmelden; beim Ausschalten in den Einstellungen wird die Datei wieder gelöscht.\n\
PLASMA_INTEGRATION_USE_PORTAL=1\n";

/// Steht in der Datei nichts als die Variable (und Kommentare)? Nur dann geht sie beim Ausschalten.
pub fn umgebung_nur_unsere(text: &str) -> bool {
    let zeilen: Vec<&str> = text.lines().map(str::trim).filter(|z| !z.is_empty() && !z.starts_with('#')).collect();
    !zeilen.is_empty() && zeilen.iter().all(|z| *z == UMGEBUNG_ZEILE)
}

/// Die Datei, die xdg-desktop-portal im Ordner `konfig` liest: je Desktop `<desktop>-portals.conf`, sonst
/// `portals.conf`. Gibt es keine, die für den ersten Desktop (`XDG_CURRENT_DESKTOP`, klein geschrieben).
pub fn datei(konfig: &Path, desktops: &[String]) -> PathBuf {
    let eigene: Vec<PathBuf> = desktops.iter().map(|d| konfig.join(format!("{}-portals.conf", d.to_lowercase()))).collect();
    let allgemein = konfig.join("portals.conf");
    eigene
        .iter()
        .find(|p| p.is_file())
        .cloned()
        .or_else(|| allgemein.is_file().then(|| allgemein.clone()))
        .or_else(|| eigene.first().cloned())
        .unwrap_or(allgemein)
}

/// Die Einstellung des Systems, die bisher gilt (die erste nach dem eigenen Ordner), als Vorlage für eine neue Datei
pub fn grundlage(ordner: &[PathBuf], desktops: &[String]) -> Option<PathBuf> {
    ordner.iter().find_map(|o| {
        let p = datei(o, desktops);
        p.is_file().then_some(p)
    })
}

/// Die Zeilen von `[preferred]`: (erste Zeile danach, Zeile nach dem Ende)
fn bereich(zeilen: &[String]) -> Option<(usize, usize)> {
    let kopf = zeilen.iter().position(|z| z.trim() == "[preferred]")?;
    let ende = zeilen[kopf + 1..].iter().position(|z| z.trim_start().starts_with('[')).map_or(zeilen.len(), |i| kopf + 1 + i);
    Some((kopf + 1, ende))
}

/// Wert des Schlüssels in `[preferred]`, samt Zeilennummer
fn wert(zeilen: &[String], schluessel: &str) -> Option<(usize, String)> {
    let (von, bis) = bereich(zeilen)?;
    (von..bis).find_map(|i| {
        let (k, w) = zeilen[i].split_once('=')?;
        (k.trim() == schluessel).then(|| (i, w.trim().to_string()))
    })
}

fn zeilen_aus(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

fn text_aus(zeilen: &[String]) -> String {
    let mut t = zeilen.join("\n");
    t.push('\n');
    t
}

/// Gilt nexplorer laut dieser Datei?
pub fn an(text: &str) -> bool {
    wert(&zeilen_aus(text), SCHLUESSEL).is_some_and(|(_, w)| w.split(';').next().map(str::trim) == Some(BACKEND))
}

/// Die Datei mit nexplorer als Dialog. `text`: die Datei, wenn es sie gibt; `vorlage`: sonst die Einstellung des
/// Systems, die kopiert wird (damit alle anderen Portale bleiben, wie sie sind).
pub fn einschalten(text: Option<&str>, vorlage: Option<&str>) -> String {
    let neu = text.is_none();
    let mut zeilen = zeilen_aus(text.or(vorlage).unwrap_or(""));
    if !neu && an(text.unwrap_or("")) {
        return text_aus(&zeilen);
    }
    // Gibt es die Zeile schon, bleibt ihr Wert als Ersatz dahinter
    if let Some((i, w)) = wert(&zeilen, SCHLUESSEL).filter(|_| !neu) {
        zeilen[i] = format!("{SCHLUESSEL}={BACKEND};{w}");
        return text_aus(&zeilen);
    }
    // Sonst gilt bisher, was die Vorlage für den Dialog oder für alle sagt; ohne Angabe irgendeiner
    let ersatz = wert(&zeilen, SCHLUESSEL).or_else(|| wert(&zeilen, "default")).map(|(_, w)| w).unwrap_or_else(|| "*".into());
    if let Some((i, _)) = wert(&zeilen, SCHLUESSEL) {
        zeilen.remove(i);
    }
    let (von, _) = match bereich(&zeilen) {
        Some(b) => b,
        // Ohne [preferred]: der Bereich kommt mit, unter der Markierung, und geht beim Ausschalten mit
        None if !neu => {
            zeilen.extend([OHNE_VORHER.into(), "[preferred]".into(), format!("{SCHLUESSEL}={BACKEND};{ersatz}")]);
            return text_aus(&zeilen);
        }
        None => {
            zeilen.push("[preferred]".into());
            (zeilen.len(), zeilen.len())
        }
    };
    let mut einfuegen = vec![format!("{SCHLUESSEL}={BACKEND};{ersatz}")];
    if !neu {
        einfuegen.insert(0, OHNE_VORHER.into());
    }
    zeilen.splice(von..von, einfuegen);
    if neu {
        zeilen.insert(0, ANGELEGT.into());
    }
    text_aus(&zeilen)
}

/// Die Datei ohne nexplorer: wie vor dem Einschalten. `None`: Die Datei hatte nexplorer angelegt, sie kommt weg.
pub fn ausschalten(text: &str) -> Option<String> {
    let mut zeilen = zeilen_aus(text);
    if zeilen.first().map(String::as_str) == Some(ANGELEGT) {
        return None;
    }
    let Some((i, w)) = wert(&zeilen, SCHLUESSEL) else {
        return Some(text.to_string());
    };
    let mut teile = w.split(';').map(str::trim);
    if teile.next() != Some(BACKEND) {
        return Some(text.to_string());
    }
    let rest = teile.collect::<Vec<_>>().join(";");
    if i > 1 && zeilen[i - 1].trim() == "[preferred]" && zeilen[i - 2] == OHNE_VORHER {
        zeilen.drain(i - 2..=i);
    } else if i > 0 && zeilen[i - 1] == OHNE_VORHER {
        zeilen.drain(i - 1..=i);
    } else if rest.trim_matches(';').is_empty() {
        zeilen.remove(i);
    } else {
        zeilen[i] = format!("{SCHLUESSEL}={rest}");
    }
    Some(text_aus(&zeilen))
}

/// Liegt `nexplorer.portal` in einem der Datenordner (`<ordner>/xdg-desktop-portal/portals/`)?
pub fn portal_da(datenordner: &[PathBuf]) -> bool {
    datenordner.iter().any(|o| o.join("xdg-desktop-portal/portals/nexplorer.portal").is_file())
}

fn liste(variable: &str, ab_werk: &str) -> Vec<PathBuf> {
    let wert = std::env::var(variable).ok().filter(|w| !w.is_empty()).unwrap_or_else(|| ab_werk.into());
    wert.split(':').filter(|t| !t.is_empty()).map(PathBuf::from).collect()
}

fn heim() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| "/".into())
}

fn desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').filter(|d| !d.is_empty()).map(str::to_string).collect()
}

fn konfig() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| heim().join(".config"))
}

fn eigener_ordner() -> PathBuf {
    konfig().join("xdg-desktop-portal")
}

fn umgebung_datei() -> PathBuf {
    konfig().join("environment.d").join(UMGEBUNG_DATEI)
}

/// Ist der Dialog an, aber Programme von KDE kennen die Variable noch nicht (erst nach dem nächsten Anmelden)?
pub fn kde_wartet() -> bool {
    ist_an() && std::env::var("PLASMA_INTEGRATION_USE_PORTAL").ok().as_deref() != Some("1")
}

/// Legt die Datei für Programme von KDE an oder nimmt sie weg. Eine Datei, in der mehr steht, bleibt.
fn umgebung_setzen(ein: bool) -> Result<(), String> {
    let datei = umgebung_datei();
    let fehler = |e: std::io::Error| tf!("{} ließ sich nicht schreiben: {e}", datei.display(), e);
    let text = std::fs::read_to_string(&datei).ok();
    match (ein, text) {
        (true, None) => {
            if let Some(o) = datei.parent() {
                std::fs::create_dir_all(o).map_err(fehler)?;
            }
            std::fs::write(&datei, UMGEBUNG_TEXT).map_err(fehler)
        }
        (false, Some(t)) if umgebung_nur_unsere(&t) => std::fs::remove_file(&datei).map_err(fehler),
        _ => Ok(()),
    }
}

/// Die Datenordner in der Reihenfolge, in der xdg-desktop-portal sie nach `.portal`-Dateien durchsucht
pub fn datenordner() -> Vec<PathBuf> {
    let eigen = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| heim().join(".local/share"));
    std::iter::once(eigen).chain(liste("XDG_DATA_DIRS", "/usr/local/share:/usr/share")).collect()
}

/// Die Ordner der Einstellung hinter dem eigenen, wie xdg-desktop-portal sie durchgeht
fn systemordner() -> Vec<PathBuf> {
    let mut o: Vec<PathBuf> = liste("XDG_CONFIG_DIRS", "/etc/xdg").into_iter().chain([PathBuf::from("/etc")]).collect();
    o.extend(datenordner());
    o.push("/usr/share".into());
    o.into_iter().map(|p| p.join("xdg-desktop-portal")).collect()
}

/// Gilt nexplorer gerade als Dialog?
pub fn ist_an() -> bool {
    std::fs::read_to_string(datei(&eigener_ordner(), &desktops())).is_ok_and(|t| an(&t))
}

/// Ein- oder ausschalten und xdg-desktop-portal neu starten, damit es gleich gilt.
/// Fehler als Satz für die Oberfläche.
pub fn umschalten(ein: bool) -> Result<(), String> {
    if ein && !portal_da(&datenordner()) {
        return Err(t!("nexplorer.portal fehlt; es kommt mit dem Paket von nexplorer.").into());
    }
    let ziel = datei(&eigener_ordner(), &desktops());
    let text = std::fs::read_to_string(&ziel).ok();
    let fehler = |e: std::io::Error| tf!("{} ließ sich nicht schreiben: {e}", ziel.display(), e);
    if ein {
        let vorlage = grundlage(&systemordner(), &desktops()).and_then(|p| std::fs::read_to_string(p).ok());
        if let Some(o) = ziel.parent() {
            std::fs::create_dir_all(o).map_err(fehler)?;
        }
        std::fs::write(&ziel, einschalten(text.as_deref(), vorlage.as_deref())).map_err(fehler)?;
    } else if let Some(t) = text {
        match ausschalten(&t) {
            Some(neu) if neu != t => std::fs::write(&ziel, neu).map_err(fehler)?,
            Some(_) => {}
            None => std::fs::remove_file(&ziel).map_err(fehler)?,
        }
    }
    umgebung_setzen(ein)?;
    neu_starten();
    Ok(())
}

/// xdg-desktop-portal liest die Einstellung nur beim Start. `try-restart` startet es nur, wenn es läuft.
fn neu_starten() {
    if std::env::var_os("NEXPLORER_OHNE_NEUSTART").is_some() {
        return;
    }
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "try-restart", "xdg-desktop-portal.service"])
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    const KDE: &str = "[preferred]\ndefault=kde\norg.freedesktop.impl.portal.Settings=kde;gtk;\n";

    #[test]
    fn neue_datei_kopiert_das_system_und_faellt_auf_dessen_dialog_zurueck() {
        let t = einschalten(None, Some(KDE));
        assert_eq!(
            t,
            format!("{ANGELEGT}\n[preferred]\n{SCHLUESSEL}=nexplorer;kde\ndefault=kde\norg.freedesktop.impl.portal.Settings=kde;gtk;\n")
        );
        assert!(an(&t));
        assert_eq!(ausschalten(&t), None);
        // Ohne Vorlage: irgendein Dialog als Ersatz
        let t = einschalten(None, None);
        assert_eq!(t, format!("{ANGELEGT}\n[preferred]\n{SCHLUESSEL}=nexplorer;*\n"));
        // Nennt das System den Dialog eigens, gilt der
        let t = einschalten(None, Some("[preferred]\ndefault=gnome\norg.freedesktop.impl.portal.FileChooser=gtk\n"));
        assert!(t.contains(&format!("{SCHLUESSEL}=nexplorer;gtk\n")), "{t}");
        assert_eq!(t.matches(SCHLUESSEL).count(), 1, "{t}");
    }

    #[test]
    fn eigene_datei_kommt_genau_zurueck() {
        // Mit eigener Zeile für den Dialog
        let alt = "# meins\n[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=gnome;gtk\n\n[andere]\nx=1\n";
        let t = einschalten(Some(alt), Some(KDE));
        assert!(t.contains(&format!("{SCHLUESSEL}=nexplorer;gnome;gtk\n")), "{t}");
        assert!(an(&t));
        assert_eq!(ausschalten(&t).as_deref(), Some(alt));
        // Ohne: danach wieder ohne
        let alt = "[preferred]\ndefault=gtk\n\n[andere]\nx=1\n";
        let t = einschalten(Some(alt), Some(KDE));
        assert!(t.contains(&format!("{SCHLUESSEL}=nexplorer;gtk\n")), "{t}");
        assert!(!t.contains("[andere]\nx=1\norg"), "{t}");
        assert_eq!(ausschalten(&t).as_deref(), Some(alt));
        // Ohne [preferred]
        let alt = "[andere]\nx=1\n";
        let t = einschalten(Some(alt), None);
        assert!(an(&t), "{t}");
        assert_eq!(ausschalten(&t).as_deref(), Some(alt));
    }

    #[test]
    fn zweimal_schalten_aendert_nichts() {
        let t = einschalten(Some(KDE), None);
        assert_eq!(einschalten(Some(&t), None), t);
        let aus = ausschalten(&t).unwrap();
        assert_eq!(ausschalten(&aus).as_deref(), Some(aus.as_str()));
        // Fremde Einträge lässt Ausschalten stehen
        let fremd = "[preferred]\norg.freedesktop.impl.portal.FileChooser=gtk;nexplorer\n";
        assert!(!an(fremd));
        assert_eq!(ausschalten(fremd).as_deref(), Some(fremd));
    }

    #[test]
    fn umgebung_geht_nur_wenn_nichts_anderes_drinsteht() {
        assert!(umgebung_nur_unsere(UMGEBUNG_TEXT));
        assert!(umgebung_nur_unsere("PLASMA_INTEGRATION_USE_PORTAL=1\n"));
        assert!(!umgebung_nur_unsere("PLASMA_INTEGRATION_USE_PORTAL=1\nGTK_USE_PORTAL=1\n"));
        assert!(!umgebung_nur_unsere("# leer\n"));
    }

    #[test]
    fn datei_wie_das_portal_sie_sucht() {
        let o = std::env::temp_dir().join(format!("nex-portalwahl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&o);
        std::fs::create_dir_all(&o).unwrap();
        let d = vec!["ubuntu".to_string(), "GNOME".to_string()];
        assert_eq!(datei(&o, &d), o.join("ubuntu-portals.conf"));
        assert_eq!(datei(&o, &[]), o.join("portals.conf"));
        std::fs::write(o.join("portals.conf"), "").unwrap();
        assert_eq!(datei(&o, &d), o.join("portals.conf"));
        std::fs::write(o.join("gnome-portals.conf"), "").unwrap();
        assert_eq!(datei(&o, &d), o.join("gnome-portals.conf"));
        assert_eq!(grundlage(&[o.join("fehlt"), o.clone()], &d), Some(o.join("gnome-portals.conf")));
        assert_eq!(grundlage(&[o.join("fehlt")], &d), None);
        assert!(!portal_da(std::slice::from_ref(&o)));
        std::fs::create_dir_all(o.join("xdg-desktop-portal/portals")).unwrap();
        std::fs::write(o.join("xdg-desktop-portal/portals/nexplorer.portal"), "").unwrap();
        assert!(portal_da(&[o.join("fehlt"), o.clone()]));
        std::fs::remove_dir_all(&o).unwrap();
    }
}
