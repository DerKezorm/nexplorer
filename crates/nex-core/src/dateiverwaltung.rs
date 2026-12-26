//! nexplorer als Dateiverwaltung ein- und ausschalten: Ordner öffnen sich in nexplorer, und „Im Ordner anzeigen“
//! aus anderen Programmen (D-Bus `org.freedesktop.FileManager1`) startet ihn.
//!
//! Wie beim Dialog (`portalwahl`) stellt sich nexplorer nur vor das, was bisher galt: In `~/.config/mimeapps.list`
//! steht danach `inode/directory=dev.nexapps.nexplorer.desktop;<vorher>`. Fehlt nexplorer (deinstalliert), nimmt
//! der Desktop von selbst den Eintrag dahinter; Ausschalten nimmt genau den eigenen Eintrag wieder heraus. Dazu kommt
//! ein D-Bus-Dienst beim Benutzer, der den des Systems (etwa Dolphins) verdeckt und beim Ausschalten wieder geht.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::konfigdatei::{text_lesen, text_schreiben};
use crate::programme::{self, Umgebung};
use crate::{t, tf};

/// Die `.desktop`-Datei von nexplorer
pub const KENNUNG: &str = "dev.nexapps.nexplorer.desktop";
/// Die Dateiart für Ordner
const ORDNER: &str = "inode/directory";
const ABSCHNITT: &str = "[Default Applications]";
/// Der Name der Dienstdatei unter `dbus-1/services/`
const DIENSTDATEI: &str = "dev.nexapps.nexplorer.FileManager1.service";

/// Die Liste der Standardprogramme für Ordner in einer `mimeapps.list`: (Zeilennummer, Einträge)
fn eintrag(zeilen: &[String]) -> Option<(usize, Vec<String>)> {
    let kopf = zeilen.iter().position(|z| z.trim() == ABSCHNITT)?;
    zeilen[kopf + 1..].iter().take_while(|z| !z.trim_start().starts_with('[')).enumerate().find_map(|(i, z)| {
        let (k, w) = z.split_once('=')?;
        (k.trim() == ORDNER)
            .then(|| (kopf + 1 + i, w.split(';').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect()))
    })
}

fn text_aus(zeilen: &[String]) -> String {
    let mut t = zeilen.join("\n");
    t.push('\n');
    t
}

/// Die Datei mit nexplorer vorn. `anlegen`: auch wenn sie bisher nichts für Ordner sagt (sonst bleibt sie dann, wie
/// sie ist; so wird nur die eine Datei neu beschrieben, andere nur dort, wo sie etwas verdecken könnten).
pub fn einschalten(text: &str, anlegen: bool) -> String {
    let mut zeilen: Vec<String> = text.lines().map(str::to_string).collect();
    match eintrag(&zeilen) {
        Some((_, liste)) if liste.first().map(String::as_str) == Some(KENNUNG) => return text.to_string(),
        Some((i, liste)) => {
            let rest: Vec<String> = liste.into_iter().filter(|k| k != KENNUNG).collect();
            zeilen[i] = format!("{ORDNER}={KENNUNG};{}", rest.iter().map(|k| format!("{k};")).collect::<String>());
        }
        None if !anlegen => return text.to_string(),
        None => match zeilen.iter().position(|z| z.trim() == ABSCHNITT) {
            Some(kopf) => zeilen.insert(kopf + 1, format!("{ORDNER}={KENNUNG};")),
            None => {
                if zeilen.last().is_some_and(|z| !z.trim().is_empty()) {
                    zeilen.push(String::new());
                }
                zeilen.extend([ABSCHNITT.to_string(), format!("{ORDNER}={KENNUNG};")]);
            }
        },
    }
    text_aus(&zeilen)
}

/// Die Datei ohne nexplorer für Ordner: Steht dahinter etwas, gilt das wieder, sonst geht die Zeile weg.
/// Ein leer gewordener Abschnitt bleibt stehen (er schadet nicht, und so ändert sich nichts außer der einen Zeile).
pub fn ausschalten(text: &str) -> String {
    let mut zeilen: Vec<String> = text.lines().map(str::to_string).collect();
    let Some((i, liste)) = eintrag(&zeilen) else { return text.to_string() };
    if !liste.iter().any(|k| k == KENNUNG) {
        return text.to_string();
    }
    let rest: Vec<&String> = liste.iter().filter(|k| *k != KENNUNG).collect();
    if rest.is_empty() {
        zeilen.remove(i);
    } else {
        zeilen[i] = format!("{ORDNER}={}", rest.iter().map(|k| format!("{k};")).collect::<String>());
    }
    text_aus(&zeilen)
}

/// Der D-Bus-Dienst, der nexplorer für „Im Ordner anzeigen“ startet. `ersatz`: der Befehl des Dienstes, den er
/// verdeckt (etwa `/usr/bin/dolphin --daemon`); fehlt nexplorer später (Paket entfernt, Schalter noch an), startet
/// der statt ins Leere zu laufen.
pub fn dienst(programm: &Path, ersatz: Option<&str>) -> String {
    let p = programm.display().to_string();
    // Über die Shell nur mit einfachen Pfaden, damit kein Anführungszeichen etwas anderes bedeutet
    let schlicht = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || " /._-+=".contains(c));
    let exec = match ersatz {
        Some(e) if schlicht(e) && schlicht(&p) && !p.contains(' ') => {
            format!("/bin/sh -c 'test -x {p} && exec {p} --dienst; exec {e}'")
        }
        _ => format!("{p} --dienst"),
    };
    format!("[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec={exec}\n")
}

/// Der Befehl des ersten anderen Dienstes für `org.freedesktop.FileManager1` in diesen Ordnern
/// (`…/dbus-1/services`), in der Reihenfolge, in der D-Bus sie liest
pub fn ersatz(ordner: &[PathBuf]) -> Option<String> {
    ordner.iter().find_map(|o| {
        let mut dateien: Vec<PathBuf> = fs::read_dir(o).ok()?.flatten().map(|e| e.path()).collect();
        dateien.sort();
        dateien.into_iter().filter(|d| d.file_name().is_some_and(|n| n != DIENSTDATEI)).find_map(|d| {
            let text = fs::read_to_string(&d).ok()?;
            let werte = programme::abschnitt(&text, "D-BUS Service");
            (werte.get("Name").map(String::as_str) == Some("org.freedesktop.FileManager1"))
                .then(|| werte.get("Exec").cloned())
                .flatten()
        })
    })
}

/// Wo eingeschaltet wird; für Tests austauschbar
#[derive(Debug, Clone)]
pub struct Orte {
    pub umgebung: Umgebung,
    /// Die `mimeapps.list`-Dateien des Benutzers, die erste wird immer beschrieben (`~/.config/mimeapps.list`)
    pub eigene: Vec<PathBuf>,
    /// `~/.local/share/dbus-1/services/dev.nexapps.nexplorer.FileManager1.service`
    pub dienst: PathBuf,
    /// Die Ordner der Dienste des Systems (`/usr/share/dbus-1/services` …)
    pub systemdienste: Vec<PathBuf>,
}

impl Orte {
    pub fn system() -> Self {
        let umgebung = Umgebung::system();
        let konfig = dirs::config_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".config"));
        let daten = dirs::data_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".local/share"));
        // Alle des Benutzers unter ~/.config: die allgemeine zuerst, dann die des Desktops (kde-mimeapps.list), die
        // sonst vor ihr gilt
        let eigene = umgebung.zuordnungen.iter().filter(|p| p.parent() == Some(konfig.as_path())).cloned().collect();
        let systemdienste = std::env::var("XDG_DATA_DIRS")
            .ok()
            .filter(|w| !w.is_empty())
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into())
            .split(':')
            .filter(|t| !t.is_empty())
            .map(|t| PathBuf::from(t).join("dbus-1/services"))
            .collect();
        Orte { umgebung, eigene, dienst: daten.join("dbus-1/services").join(DIENSTDATEI), systemdienste }
    }
}

/// Öffnen Ordner gerade in nexplorer?
pub fn ist_an(o: &Orte) -> bool {
    programme::fuer(ORDNER, &o.umgebung).iter().any(|(p, standard)| *standard && p.kennung == KENNUNG)
}

/// Schaltet ein oder aus. `programm`: der Pfad, den der D-Bus-Dienst startet.
pub fn setzen(o: &Orte, ein: bool, programm: &Path) -> io::Result<()> {
    for (n, datei) in o.eigene.iter().enumerate() {
        let alt = text_lesen(datei)?;
        let neu = match (&alt, ein) {
            (None, false) => continue,
            (None, true) if n > 0 => continue,
            (a, true) => einschalten(a.as_deref().unwrap_or(""), n == 0),
            (Some(a), false) => ausschalten(a),
        };
        if alt.as_deref() != Some(neu.as_str()) {
            text_schreiben(datei, &neu)?;
        }
    }
    if ein {
        text_schreiben(&o.dienst, &dienst(programm, ersatz(&o.systemdienste).as_deref()))
    } else {
        match fs::remove_file(&o.dienst) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

// ---- Super+E (Meta+E): das Tastenkürzel der Dateiverwaltung ----
//
// Plasma gibt Meta+E dem Programm, dessen `.desktop`-Datei es mit `X-KDE-Shortcuts` verlangt, ab Werk Dolphin. Die
// Zuordnung führt kglobalaccel (unter Plasma 6 in KWin); Einschalten nimmt Meta+E Dolphin weg und gibt es nexplorer,
// Ausschalten gibt es Dolphin zurück, wenn es dort ab Werk lag. Hält ein anderes Programm Meta+E, bleibt es dort.

/// Meta+E, wie Qt Tasten zählt
pub const META_E: i32 = 0x1000_0045;
const DOLPHIN: &str = "org.kde.dolphin.desktop";

/// Was das Umhängen von kglobalaccel braucht; für Tests austauschbar
pub trait Kurzwahl {
    /// Die Tasten, die gerade „`programm` starten“
    fn tasten(&mut self, programm: &str) -> Vec<i32>;
    /// Die Tasten, die das Programm ab Werk hätte
    fn ab_werk(&mut self, programm: &str) -> Vec<i32>;
    /// Ist `taste` frei (oder schon bei diesem Programm)?
    fn frei(&mut self, taste: i32, programm: &str) -> bool;
    /// Setzt die Tasten von „`programm` starten“ (legt den Eintrag an, wenn es ihn nicht gibt)
    fn setzen(&mut self, programm: &str, tasten: &[i32]);
}

/// Meta+E an nexplorer (ein) oder zurück an Dolphin (aus)
pub fn kuerzel_umhaengen(k: &mut impl Kurzwahl, ein: bool) {
    let ohne = |v: Vec<i32>| v.into_iter().filter(|&t| t != META_E).collect::<Vec<_>>();
    let mit = |mut v: Vec<i32>| {
        v.push(META_E);
        v
    };
    let wir = k.tasten(KENNUNG);
    if ein {
        if wir.contains(&META_E) {
            return;
        }
        let dolphin = k.tasten(DOLPHIN);
        if dolphin.contains(&META_E) {
            k.setzen(DOLPHIN, &ohne(dolphin));
        }
        if k.frei(META_E, KENNUNG) {
            k.setzen(KENNUNG, &mit(wir));
        }
    } else {
        if !wir.contains(&META_E) {
            return;
        }
        k.setzen(KENNUNG, &ohne(wir));
        let dolphin = k.tasten(DOLPHIN);
        if k.ab_werk(DOLPHIN).contains(&META_E) && !dolphin.contains(&META_E) && k.frei(META_E, DOLPHIN) {
            k.setzen(DOLPHIN, &mit(dolphin));
        }
    }
}

/// Wie `kuerzel_umhaengen`, und sagt, ob Meta+E danach da liegt, wo es soll (bei einem anderen Programm bleibt es)
pub fn kuerzel_uebernehmen(k: &mut impl Kurzwahl, ein: bool) -> bool {
    kuerzel_umhaengen(k, ein);
    k.tasten(KENNUNG).contains(&META_E) == ein
}

/// Verlangt diese `.desktop`-Datei Meta+E (`X-KDE-Shortcuts=Meta+E`, auch in einer Liste)?
fn will_meta_e(text: &str) -> bool {
    programme::abschnitt(text, "Desktop Entry")
        .get("X-KDE-Shortcuts")
        .is_some_and(|w| w.split(',').any(|k| k.trim().eq_ignore_ascii_case("Meta+E")))
}

/// Die Antwort von busctl auf `ai`: `ai 2 268435525 16777264` → die Zahlen
fn zahlen(antwort: &str) -> Vec<i32> {
    let mut w = antwort.split_whitespace();
    if w.next() != Some("ai") {
        return Vec::new();
    }
    let n: usize = w.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    w.take(n).filter_map(|z| z.parse().ok()).collect()
}

/// kglobalaccel über `busctl --user` (wie ReloadConfig oben)
pub struct Kglobalaccel;

impl Kglobalaccel {
    fn rufen(methode: &str, signatur: &str, werte: &[String]) -> Option<String> {
        let aus = std::process::Command::new("busctl")
            .args(["--user", "call", "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", methode, signatur])
            .args(werte)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        aus.status.success().then(|| String::from_utf8_lossy(&aus.stdout).into_owned())
    }
    /// Die Kennung der Aktion: Programm, `_launch` (so heißt „starten“ bei Programmen), Anzeigenamen
    fn aktion(programm: &str) -> Vec<String> {
        let name = if programm == KENNUNG { "nexplorer" } else { "" };
        ["4", programm, "_launch", name, name].map(String::from).to_vec()
    }
}

impl Kurzwahl for Kglobalaccel {
    fn tasten(&mut self, programm: &str) -> Vec<i32> {
        Self::rufen("shortcut", "as", &Self::aktion(programm)).map(|a| zahlen(&a)).unwrap_or_default()
    }
    fn ab_werk(&mut self, programm: &str) -> Vec<i32> {
        let mut tasten = Self::rufen("defaultShortcut", "as", &Self::aktion(programm)).map(|a| zahlen(&a)).unwrap_or_default();
        // Einmal umgestellt, vergisst kglobalaccel die Werkseinstellung; die `.desktop`-Datei weiß sie noch
        let datei = programme::Umgebung::system().anwendungen.iter().map(|o| o.join(programm)).find(|d| d.is_file());
        if !tasten.contains(&META_E) && datei.and_then(|d| fs::read_to_string(d).ok()).is_some_and(|t| will_meta_e(&t)) {
            tasten.push(META_E);
        }
        tasten
    }
    fn frei(&mut self, taste: i32, programm: &str) -> bool {
        Self::rufen("isGlobalShortcutAvailable", "is", &[taste.to_string(), programm.to_string()])
            .is_some_and(|a| a.trim() == "b true")
    }
    fn setzen(&mut self, programm: &str, tasten: &[i32]) {
        let aktion = Self::aktion(programm);
        let mut werte = aktion.clone();
        werte.push(tasten.len().to_string());
        werte.extend(tasten.iter().map(i32::to_string));
        if programm == KENNUNG {
            // Der eigene Eintrag muss als vorhanden gelten, sonst fängt kglobalaccel die Taste nicht ab (bis zum
            // nächsten Anmelden): setShortcut mit SetPresent (2) und NoAutoloading (4)
            Self::rufen("doRegister", "as", &aktion);
            werte.push("6".into());
            Self::rufen("setShortcut", "asaiu", &werte);
        } else {
            Self::rufen("setForeignShortcut", "asai", &werte);
        }
    }
}

fn ohne_kuerzel() -> bool {
    std::env::var_os("NEXPLORER_OHNE_KUERZEL").is_some()
}

/// Öffnet Super+E nexplorer? `None`: Hier gibt es kein kglobalaccel (kein Plasma), also nichts umzustellen.
pub fn kuerzel_ist_an() -> Option<bool> {
    if ohne_kuerzel() {
        return None;
    }
    Kglobalaccel::rufen("shortcut", "as", &Kglobalaccel::aktion(KENNUNG)).map(|a| zahlen(&a).contains(&META_E))
}

/// Nur Super+E umstellen; Fehler als Satz
pub fn kuerzel_setzen(ein: bool) -> Result<(), String> {
    if !ohne_kuerzel() && !kuerzel_uebernehmen(&mut Kglobalaccel, ein) {
        return Err(t!("Super+E ließ sich nicht umstellen, wahrscheinlich nutzt es ein anderes Programm. Es steht in den \
                    Systemeinstellungen unter Tastatur › Kurzbefehle.")
            .into());
    }
    Ok(())
}

/// Ordner und Super+E zusammen, für die Befehlszeile; Fehler als Satz
pub fn umschalten(ein: bool) -> Result<(), String> {
    ordner_umschalten(ein)?;
    // Super+E öffnet dann nexplorer (oder wieder Dolphin); ohne Plasma antwortet niemand, dann bleibt es dabei
    if !ohne_kuerzel() {
        kuerzel_umhaengen(&mut Kglobalaccel, ein);
    }
    Ok(())
}

/// Nur, womit sich Ordner öffnen; Fehler als Satz
pub fn ordner_umschalten(ein: bool) -> Result<(), String> {
    let o = Orte::system();
    let programm = std::env::current_exe().map_err(|e| tf!("nexplorer findet sich selbst nicht: {e}", crate::dateiop::fehlertext(&e)))?;
    setzen(&o, ein, &programm).map_err(|e| tf!("Die Einstellung ließ sich nicht schreiben: {e}", crate::dateiop::fehlertext(&e)))?;
    if std::env::var_os("NEXPLORER_OHNE_NEUSTART").is_none() {
        // D-Bus soll den neuen (oder fehlenden) Dienst gleich kennen
        let _ = std::process::Command::new("busctl")
            .args(["--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReloadConfig"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    if ein && !ist_an(&Orte::system()) {
        return Err(t!("Eingetragen, aber der Desktop nimmt noch ein anderes Programm für Ordner. Gibt es nexplorer \
                    im Startmenü (dev.nexapps.nexplorer.desktop)?")
            .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// kglobalaccel zum Anfassen: Tasten je Programm, ab Werk Meta+E bei Dolphin
    #[derive(Default)]
    struct Probe {
        tasten: HashMap<String, Vec<i32>>,
        werk: HashMap<String, Vec<i32>>,
        gesetzt: usize,
    }
    impl Kurzwahl for Probe {
        fn tasten(&mut self, p: &str) -> Vec<i32> {
            self.tasten.get(p).cloned().unwrap_or_default()
        }
        fn ab_werk(&mut self, p: &str) -> Vec<i32> {
            self.werk.get(p).cloned().unwrap_or_default()
        }
        fn frei(&mut self, t: i32, p: &str) -> bool {
            self.tasten.iter().all(|(q, v)| q == p || !v.contains(&t))
        }
        fn setzen(&mut self, p: &str, t: &[i32]) {
            self.gesetzt += 1;
            self.tasten.insert(p.into(), t.to_vec());
        }
    }

    #[test]
    fn meta_e_wandert_zu_nexplorer_und_zurueck() {
        const ALT_D: i32 = 0x0800_0044;
        let mut k = Probe::default();
        k.tasten.insert(DOLPHIN.into(), vec![META_E, ALT_D]);
        k.werk.insert(DOLPHIN.into(), vec![META_E]);
        assert!(kuerzel_uebernehmen(&mut k, true));
        assert_eq!((k.tasten(KENNUNG), k.tasten(DOLPHIN)), (vec![META_E], vec![ALT_D]));
        // Zweimal ändert nichts
        let n = k.gesetzt;
        kuerzel_umhaengen(&mut k, true);
        assert_eq!(k.gesetzt, n);
        kuerzel_umhaengen(&mut k, false);
        assert_eq!((k.tasten(KENNUNG), k.tasten(DOLPHIN)), (vec![], vec![ALT_D, META_E]));
        let n = k.gesetzt;
        kuerzel_umhaengen(&mut k, false);
        assert_eq!(k.gesetzt, n);
    }

    #[test]
    fn meta_e_eines_anderen_bleibt_dort() {
        let mut k = Probe::default();
        k.tasten.insert("org.kde.krunner.desktop".into(), vec![META_E]);
        assert!(!kuerzel_uebernehmen(&mut k, true), "bleibt beim anderen, und das soll man erfahren");
        assert_eq!((k.tasten(KENNUNG), k.gesetzt), (vec![], 0));
        // Dolphin hatte Meta+E ab Werk nicht mehr (von Hand vergeben): Ausschalten gibt es ihm nicht
        let mut k = Probe::default();
        k.tasten.insert(KENNUNG.into(), vec![META_E]);
        kuerzel_umhaengen(&mut k, false);
        assert_eq!((k.tasten(KENNUNG), k.tasten(DOLPHIN)), (vec![], vec![]));
    }

    #[test]
    fn antworten_von_busctl() {
        assert_eq!(zahlen("ai 2 268435525 16777264\n"), vec![META_E, 16777264]);
        assert_eq!(zahlen("ai 0\n"), Vec::<i32>::new());
        assert_eq!(zahlen("b true\n"), Vec::<i32>::new());
        assert!(will_meta_e("[Desktop Entry]\nName=Dolphin\nX-KDE-Shortcuts=Meta+E\n\n[Desktop Action new]\nName=x\n"));
        assert!(will_meta_e("[Desktop Entry]\nX-KDE-Shortcuts=Ctrl+Alt+D, Meta+E\n"));
        assert!(!will_meta_e("[Desktop Entry]\nX-KDE-Shortcuts=Meta+Esc\n"));
        assert!(!will_meta_e("[Desktop Action a]\nX-KDE-Shortcuts=Meta+E\n"));
    }

    #[test]
    fn vorn_eintragen_und_genau_zurueck() {
        // Mit Eintrag: nexplorer davor, Ausschalten stellt ihn wieder her
        let alt = "[Added Associations]\ntext/plain=kate.desktop;\n\n[Default Applications]\nimage/png=gwenview.desktop;\ninode/directory=org.kde.dolphin.desktop;\n";
        let t = einschalten(alt, true);
        assert!(t.contains("inode/directory=dev.nexapps.nexplorer.desktop;org.kde.dolphin.desktop;\n"), "{t}");
        assert_eq!(ausschalten(&t), alt);
        // Ohne Eintrag: danach wieder ohne
        let alt = "[Default Applications]\nimage/png=gwenview.desktop;\n\n[Removed Associations]\nx/y=z.desktop;\n";
        let t = einschalten(alt, true);
        assert!(t.contains("[Default Applications]\ninode/directory=dev.nexapps.nexplorer.desktop;\nimage/png"), "{t}");
        assert_eq!(ausschalten(&t), alt);
        // Ohne Abschnitt und ohne Datei
        let alt = "[Added Associations]\ntext/plain=kate.desktop;\n";
        let t = einschalten(alt, true);
        assert_eq!(t, format!("{alt}\n[Default Applications]\ninode/directory={KENNUNG};\n"));
        assert_eq!(einschalten("", true), format!("[Default Applications]\ninode/directory={KENNUNG};\n"));
        assert_eq!(ausschalten(&einschalten("", true)), "[Default Applications]\n");
    }

    #[test]
    fn zweimal_schalten_aendert_nichts_und_fremdes_bleibt() {
        let alt = "[Default Applications]\ninode/directory=org.kde.dolphin.desktop;\n";
        let t = einschalten(alt, true);
        assert_eq!(einschalten(&t, true), t);
        assert_eq!(ausschalten(&ausschalten(&t)), alt);
        // Schon von Hand gesetzt (xdg-mime): bleibt beim Einschalten, Ausschalten nimmt ihn heraus
        let hand = "[Default Applications]\ninode/directory=dev.nexapps.nexplorer.desktop\n";
        assert_eq!(einschalten(hand, true), hand);
        assert_eq!(ausschalten(hand), "[Default Applications]\n");
        // Weiter hinten: rückt nach vorn, nur einmal
        let t = einschalten("[Default Applications]\ninode/directory=a.desktop;dev.nexapps.nexplorer.desktop;b.desktop\n", true);
        assert_eq!(t, "[Default Applications]\ninode/directory=dev.nexapps.nexplorer.desktop;a.desktop;b.desktop;\n");
        // Eine Datei, die nichts für Ordner sagt, bleibt ohne `anlegen` unberührt
        let kde = "[Default Applications]\nimage/png=gwenview.desktop;\n";
        assert_eq!(einschalten(kde, false), kde);
        // Ordner in einem anderen Abschnitt zählen nicht
        let anders = "[Added Associations]\ninode/directory=dev.nexapps.nexplorer.desktop;\n";
        assert_eq!(ausschalten(anders), anders);
    }

    #[test]
    fn dienst_faellt_auf_den_von_vorher_zurueck() {
        let p = Path::new("/usr/bin/nexplorer");
        assert_eq!(dienst(p, None), "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/nexplorer --dienst\n");
        // Mit seltsamen Zeichen lieber ohne Ersatz als mit falsch gedeuteter Shell
        assert!(dienst(p, Some("/opt/x'y --daemon")).ends_with("Exec=/usr/bin/nexplorer --dienst\n"));
        assert!(dienst(Path::new("/home/a b/nexplorer"), Some("/usr/bin/dolphin")).ends_with("Exec=/home/a b/nexplorer --dienst\n"));
        let t = tempfile::tempdir().unwrap();
        let o = t.path().join("services");
        fs::create_dir_all(&o).unwrap();
        fs::write(o.join("a.service"), "[D-BUS Service]\nName=org.kde.etwas\nExec=/usr/bin/etwas\n").unwrap();
        fs::write(o.join(DIENSTDATEI), "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/nexplorer --dienst\n").unwrap();
        assert_eq!(ersatz(std::slice::from_ref(&o)), None);
        fs::write(o.join("b.service"), "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/nautilus --gapplication-service\n").unwrap();
        assert_eq!(ersatz(&[t.path().join("fehlt"), o]).as_deref(), Some("/usr/bin/nautilus --gapplication-service"));
    }

    #[test]
    fn ein_und_aus_mit_dateien() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let apps = d.join("daten/applications");
        fs::create_dir_all(&apps).unwrap();
        fs::write(apps.join(KENNUNG), "[Desktop Entry]\nType=Application\nName=nexplorer\nExec=nexplorer %u\nMimeType=inode/directory;\n").unwrap();
        fs::write(apps.join("org.kde.dolphin.desktop"), "[Desktop Entry]\nType=Application\nName=Dolphin\nExec=dolphin %u\nMimeType=inode/directory;\n").unwrap();
        let konfig = d.join("konfig");
        fs::create_dir_all(&konfig).unwrap();
        // Die des Desktops nennt Dolphin; ohne sie anzufassen, verdeckte sie den Eintrag
        let kde_alt = "[Default Applications]\ninode/directory=org.kde.dolphin.desktop;\n";
        fs::write(konfig.join("kde-mimeapps.list"), kde_alt).unwrap();
        let o = Orte {
            umgebung: Umgebung {
                anwendungen: vec![apps],
                zuordnungen: vec![konfig.join("kde-mimeapps.list"), konfig.join("mimeapps.list")],
                mime: vec![],
                desktop: vec!["KDE".into()],
                sprache: String::new(),
            },
            eigene: vec![konfig.join("mimeapps.list"), konfig.join("kde-mimeapps.list")],
            dienst: d.join("daten/dbus-1/services").join(DIENSTDATEI),
            systemdienste: vec![d.join("sys/dbus-1/services")],
        };
        fs::create_dir_all(d.join("sys/dbus-1/services")).unwrap();
        fs::write(d.join("sys/dbus-1/services/org.kde.dolphin.FileManager1.service"), "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/usr/bin/dolphin --daemon\n").unwrap();
        assert!(!ist_an(&o));
        setzen(&o, true, Path::new("/usr/bin/nexplorer")).unwrap();
        assert!(ist_an(&o));
        assert_eq!(
            fs::read_to_string(&o.dienst).unwrap(),
            "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec=/bin/sh -c 'test -x /usr/bin/nexplorer && exec /usr/bin/nexplorer --dienst; exec /usr/bin/dolphin --daemon'\n"
        );
        assert!(fs::read_to_string(konfig.join("mimeapps.list")).unwrap().contains(KENNUNG));
        setzen(&o, false, Path::new("/usr/bin/nexplorer")).unwrap();
        assert!(!ist_an(&o));
        assert!(!o.dienst.exists());
        assert_eq!(fs::read_to_string(konfig.join("kde-mimeapps.list")).unwrap(), kde_alt);
        assert_eq!(fs::read_to_string(konfig.join("mimeapps.list")).unwrap(), "[Default Applications]\n");
        // Ausschalten ohne Dateien ändert nichts und legt nichts an
        fs::remove_file(konfig.join("mimeapps.list")).unwrap();
        setzen(&o, false, Path::new("/usr/bin/nexplorer")).unwrap();
        assert!(!konfig.join("mimeapps.list").exists());
        // Einschalten legt nur die allgemeine an, keine des Desktops
        fs::remove_file(konfig.join("kde-mimeapps.list")).unwrap();
        setzen(&o, true, Path::new("/usr/bin/nexplorer")).unwrap();
        assert!(ist_an(&o));
        assert!(konfig.join("mimeapps.list").exists());
        assert!(!konfig.join("kde-mimeapps.list").exists());
    }
}
