//! Wer benutzt etwas unter einem Ort? Für „Das Gerät wird noch benutzt“ beim Auswerfen: welche Programme dort eine
//! Datei offen haben, darin arbeiten (aktueller Ordner) oder eine Datei von dort geladen haben. Gelesen aus `/proc`,
//! also ohne lsof oder fuser; zu sehen sind die eigenen Programme (die anderer Konten verrät das System nicht).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nutzer {
    pub pid: u32,
    /// Wie das Programm heißt (Name der ausführbaren Datei, sonst `comm`)
    pub programm: String,
    /// Was es dort festhält, jedes einmal und sortiert
    pub was: Vec<PathBuf>,
    /// Arbeitet es im Ordner (Terminal, Programm von dort gestartet)?
    pub arbeitet_dort: bool,
}

/// Alle Programme, die unter `ort` etwas festhalten, nach Programmname sortiert
pub fn unter(ort: &Path) -> Vec<Nutzer> {
    unter_in(Path::new("/proc"), ort)
}

fn unter_in(proc: &Path, ort: &Path) -> Vec<Nutzer> {
    let Ok(eintraege) = std::fs::read_dir(proc) else { return Vec::new() };
    let mut liste: Vec<Nutzer> = eintraege
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| prozess(&proc.join(pid.to_string()), pid, ort))
        .collect();
    liste.sort_by(|a, b| a.programm.to_lowercase().cmp(&b.programm.to_lowercase()).then(a.pid.cmp(&b.pid)));
    liste
}

fn prozess(dir: &Path, pid: u32, ort: &Path) -> Option<Nutzer> {
    let drin = |p: &Path| p.starts_with(ort);
    let mut was = BTreeSet::new();
    let mut arbeitet_dort = false;
    if let Ok(cwd) = std::fs::read_link(dir.join("cwd")) {
        if drin(&cwd) {
            arbeitet_dort = true;
            was.insert(cwd);
        }
    }
    if let Ok(root) = std::fs::read_link(dir.join("root")) {
        if root != Path::new("/") && drin(&root) {
            was.insert(root);
        }
    }
    if let Ok(fds) = std::fs::read_dir(dir.join("fd")) {
        for fd in fds.flatten() {
            if let Ok(ziel) = std::fs::read_link(fd.path()) {
                if drin(&ziel) {
                    was.insert(ohne_geloescht(ziel));
                }
            }
        }
    }
    // Geladene Dateien (Programme und Bibliotheken von dort) halten das Laufwerk ebenso
    if let Ok(maps) = std::fs::read_to_string(dir.join("maps")) {
        for zeile in maps.lines() {
            // Adresse Rechte Versatz Gerät Inode Pfad (der Pfad darf Leerzeichen haben)
            if let Some(pfad) = zeile.splitn(6, char::is_whitespace).nth(5).map(str::trim_start) {
                if pfad.starts_with('/') && drin(Path::new(pfad)) {
                    was.insert(ohne_geloescht(PathBuf::from(pfad)));
                }
            }
        }
    }
    if was.is_empty() {
        return None;
    }
    Some(Nutzer { pid, programm: name(dir), was: was.into_iter().collect(), arbeitet_dort })
}

/// Gelöschte, aber noch offene Dateien stehen mit „ (deleted)“ da
fn ohne_geloescht(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(s) => PathBuf::from(s),
        None => p,
    }
}

fn name(dir: &Path) -> String {
    let exe = std::fs::read_link(dir.join("exe")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    let comm = std::fs::read_to_string(dir.join("comm")).ok().map(|s| s.trim().to_string());
    // Skripte laufen als python3, bash …: dann sagt comm mehr (meist der Name des Skripts)
    match (exe, comm) {
        (Some(e), Some(c)) if ["python3", "python", "bash", "sh", "perl", "node", "java"].iter().any(|x| e.starts_with(x)) => c,
        (Some(e), _) => e.trim_end_matches(" (deleted)").to_string(),
        (None, Some(c)) => c,
        (None, None) => "?".into(),
    }
}

/// Bittet ein eigenes Programm, sich zu beenden (SIGTERM, wie beim Schließen über die Leiste)
pub fn beenden(pid: u32) -> std::io::Result<()> {
    if pid == 0 || pid == std::process::id() {
        return Err(std::io::Error::other(t!("nexplorer beendet sich nicht selbst")));
    }
    // SAFETY: kill mit einer festen PID und SIGTERM berührt keinen Speicher
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    /// Ein nachgebautes /proc: Kate hat eine Datei offen, ein Terminal steht im Ordner, ein Programm daneben nicht
    #[test]
    fn findet_offene_dateien_ordner_und_geladenes() {
        let t = tempfile::tempdir().unwrap();
        let proc = t.path().join("proc");
        let ort = t.path().join("STICK");
        let woanders = t.path().join("STICK2");
        for d in [&ort, &woanders] {
            fs::create_dir_all(d.join("Ordner")).unwrap();
        }
        let p = |pid: &str| {
            let d = proc.join(pid);
            fs::create_dir_all(d.join("fd")).unwrap();
            d
        };
        let kate = p("100");
        symlink("/usr/bin/kate", kate.join("exe")).unwrap();
        symlink("/home", kate.join("cwd")).unwrap();
        symlink(ort.join("Bericht.odt"), kate.join("fd/12")).unwrap();
        symlink(ort.join("Bericht.odt"), kate.join("fd/13")).unwrap();
        symlink(format!("{} (deleted)", ort.join("alt.tmp").display()), kate.join("fd/14")).unwrap();
        let konsole = p("200");
        symlink("/usr/bin/bash", konsole.join("exe")).unwrap();
        fs::write(konsole.join("comm"), "bash\n").unwrap();
        symlink(ort.join("Ordner"), konsole.join("cwd")).unwrap();
        fs::write(
            konsole.join("maps"),
            format!("7f00-7f10 r-xp 00000000 08:01 123  {}\n7f10-7f20 r--p 0 00:00 0 [heap]\n", ort.join("mein programm").display()),
        )
        .unwrap();
        let anderes = p("300");
        symlink("/usr/bin/dolphin", anderes.join("exe")).unwrap();
        symlink(&woanders, anderes.join("cwd")).unwrap();
        fs::create_dir_all(proc.join("self")).unwrap();

        let liste = unter_in(&proc, &ort);
        assert_eq!(liste.len(), 2, "{liste:?}");
        assert_eq!(liste[0].programm, "bash");
        assert!(liste[0].arbeitet_dort);
        assert_eq!(liste[0].was, [ort.join("Ordner"), ort.join("mein programm")]);
        assert_eq!(liste[1].programm, "kate");
        assert!(!liste[1].arbeitet_dort);
        assert_eq!(liste[1].was, [ort.join("Bericht.odt"), ort.join("alt.tmp")]);
    }

    /// Im echten /proc: ein eigenes Programm, das im Ordner arbeitet und eine Datei offen hat
    #[test]
    fn echtes_programm_im_ordner() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("offen.txt"), "x").unwrap();
        let mut kind = std::process::Command::new("sh")
            .args(["-c", "exec 3<offen.txt; exec sleep 30"])
            .current_dir(t.path())
            .spawn()
            .unwrap();
        let mut gefunden = Vec::new();
        for _ in 0..50 {
            gefunden = unter(t.path());
            if gefunden.iter().any(|n| n.was.contains(&t.path().join("offen.txt"))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        beenden(kind.id()).unwrap();
        let _ = kind.wait();
        let n = gefunden.iter().find(|n| n.pid == kind.id()).expect("das Kind fehlt");
        assert!(n.arbeitet_dort);
        assert_eq!(n.programm, "sleep");
        assert_eq!(n.was, [t.path().to_path_buf(), t.path().join("offen.txt")]);
        assert!(unter(t.path()).iter().all(|n| n.pid != kind.id()), "beendet");
    }

    #[test]
    fn sich_selbst_beendet_es_nicht() {
        assert!(beenden(std::process::id()).is_err());
        assert!(beenden(0).is_err());
    }
}
