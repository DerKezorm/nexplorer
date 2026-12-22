//! Ordner ansehen, die nur der Administrator lesen darf (wie Dolphin mit kio-admin).
//!
//! nexplorer selbst läuft nie als root. Für einen geschützten Ordner startet es über `pkexec` sich selbst als
//! Helfer (`nexplorer --admin-helfer`); das Passwort fragt der Polkit-Dialog des Systems ab, nexplorer sieht es nie.
//! Der Helfer kann genau eines: einen Ordner auflisten. Er liest Zeile für Zeile Aufträge von stdin und schreibt je
//! eine Antwort nach stdout, beides JSON. Schließt nexplorer die Leitung, endet er; töten könnte ihn nexplorer
//! nicht, denn er gehört root.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::eintrag::{self, Art, Eintrag};
use crate::t;

/// Womit der Helfer aufgerufen wird
pub const SCHALTER: &str = "--admin-helfer";
/// Die erste Zeile des Helfers: ab da nimmt er Aufträge an
const BEREIT: &str = "bereit";

// Pfade sind Bytes, JSON-Texte UTF-8: was kein UTF-8 ist, geht als Zahlenreihe
fn pfad_json(p: &Path) -> Value {
    match p.to_str() {
        Some(s) => Value::String(s.to_owned()),
        None => Value::Array(p.as_os_str().as_bytes().iter().map(|b| json!(b)).collect()),
    }
}

fn pfad_aus(v: &Value) -> Option<PathBuf> {
    match v {
        Value::String(s) => Some(PathBuf::from(s)),
        Value::Array(a) => {
            let bytes: Option<Vec<u8>> = a.iter().map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok())).collect();
            Some(PathBuf::from(OsString::from_vec(bytes?)))
        }
        _ => None,
    }
}

fn zeit_json(t: Option<SystemTime>) -> Value {
    match t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
        Some(d) => json!([d.as_secs(), d.subsec_nanos()]),
        None => Value::Null,
    }
}

fn zeit_aus(v: &Value) -> Option<SystemTime> {
    let a = v.as_array()?;
    let s = a.first()?.as_u64()?;
    let n = u32::try_from(a.get(1)?.as_u64()?).ok()?;
    Some(UNIX_EPOCH + Duration::new(s, n))
}

pub fn eintrag_json(e: &Eintrag) -> Value {
    json!({
        "name": e.name,
        "pfad": pfad_json(&e.pfad),
        "art": match e.art { Art::Ordner => "o", Art::Datei => "d", Art::Sonstiges => "s" },
        "groesse": e.groesse,
        "geaendert": zeit_json(e.geaendert),
        "verknuepfung": e.verknuepfung,
        "ziel_fehlt": e.ziel_fehlt,
        "erstellt": zeit_json(e.erstellt),
        "zugriff": zeit_json(e.zugriff),
        "modus": e.modus,
        "uid": e.uid,
        "gid": e.gid,
        "ziel": e.ziel.as_deref().map_or(Value::Null, pfad_json),
    })
}

pub fn eintrag_aus(v: &Value) -> Option<Eintrag> {
    let zahl = |k: &str| v.get(k).and_then(Value::as_u64);
    Some(Eintrag {
        name: v.get("name")?.as_str()?.to_owned(),
        pfad: pfad_aus(v.get("pfad")?)?,
        art: match v.get("art")?.as_str()? {
            "o" => Art::Ordner,
            "d" => Art::Datei,
            _ => Art::Sonstiges,
        },
        groesse: zahl("groesse")?,
        geaendert: v.get("geaendert").and_then(zeit_aus),
        verknuepfung: v.get("verknuepfung")?.as_bool()?,
        ziel_fehlt: v.get("ziel_fehlt")?.as_bool()?,
        erstellt: v.get("erstellt").and_then(zeit_aus),
        zugriff: v.get("zugriff").and_then(zeit_aus),
        modus: u32::try_from(zahl("modus")?).ok()?,
        uid: u32::try_from(zahl("uid")?).ok()?,
        gid: u32::try_from(zahl("gid")?).ok()?,
        ziel: v.get("ziel").and_then(pfad_aus),
    })
}

/// Beantwortet einen Auftrag. Nur `{"liste": <absoluter Pfad>}` gibt es; alles andere ist ein Fehler.
pub fn beantworten(auftrag: &str) -> Value {
    let Ok(v) = serde_json::from_str::<Value>(auftrag) else {
        return json!({ "fehler": "Auftrag ist kein JSON" });
    };
    let Some(pfad) = v.get("liste").and_then(pfad_aus) else {
        return json!({ "fehler": "unbekannter Auftrag" });
    };
    if !pfad.is_absolute() {
        return json!({ "fehler": "Pfad muss absolut sein" });
    }
    match eintrag::ordner_lesen(&pfad) {
        Ok(liste) => json!({ "eintraege": liste.iter().map(eintrag_json).collect::<Vec<_>>() }),
        Err(e) => json!({ "fehler": e.to_string(), "nummer": e.raw_os_error() }),
    }
}

/// Die Schleife des Helfers: Aufträge lesen, bis die Leitung zu ist
pub fn helfer(ein: impl BufRead, mut aus: impl Write) -> io::Result<()> {
    writeln!(aus, "{BEREIT}")?;
    aus.flush()?;
    for zeile in ein.lines() {
        let zeile = zeile?;
        if zeile.trim().is_empty() {
            continue;
        }
        writeln!(aus, "{}", beantworten(&zeile))?;
        aus.flush()?;
    }
    Ok(())
}

/// Die Leitung zu einem laufenden Helfer. Fallen lassen schließt sie, dann endet er.
pub struct Verbindung {
    kind: Child,
    ein: Option<ChildStdin>,
    aus: BufReader<ChildStdout>,
}

impl Verbindung {
    /// Startet `befehl` (etwa `pkexec /pfad/nexplorer --admin-helfer`) und wartet, bis er bereit ist. Bricht man
    /// die Passwortabfrage ab, endet pkexec ohne die Zeile „bereit“: dann kommt `PermissionDenied`.
    pub fn starten(befehl: &[&Path]) -> io::Result<Verbindung> {
        let (programm, rest) = befehl.split_first().ok_or_else(|| io::Error::other(t!("kein Befehl")))?;
        let mut kind = Command::new(programm)
            .args(rest)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let ein = kind.stdin.take();
        let mut aus = BufReader::new(kind.stdout.take().ok_or_else(|| io::Error::other(t!("keine Ausgabe")))?);
        let mut erste = String::new();
        aus.read_line(&mut erste)?;
        if erste.trim() != BEREIT {
            drop(ein);
            let _ = kind.wait();
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, t!("Anmeldung als Administrator abgebrochen")));
        }
        Ok(Verbindung { kind, ein, aus })
    }

    /// Mit `pkexec` als root, dieses Programm selbst als Helfer
    pub fn als_admin() -> io::Result<Verbindung> {
        let selbst = std::env::current_exe()?;
        Self::starten(&[Path::new("pkexec"), &selbst, Path::new(SCHALTER)])
    }

    pub fn liste(&mut self, ordner: &Path) -> io::Result<Vec<Eintrag>> {
        let ein = self.ein.as_mut().ok_or_else(|| io::Error::other(t!("Leitung geschlossen")))?;
        writeln!(ein, "{}", json!({ "liste": pfad_json(ordner) }))?;
        ein.flush()?;
        let mut zeile = String::new();
        if self.aus.read_line(&mut zeile)? == 0 {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, t!("Der Helfer ist beendet.")));
        }
        let v: Value = serde_json::from_str(&zeile).map_err(io::Error::other)?;
        // Mit der Nummer des Systemfehlers sagt ihn nexplorer selbst, der Helfer kennt die Sprache nicht
        if let Some(n) = v.get("nummer").and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok()) {
            return Err(io::Error::from_raw_os_error(n));
        }
        if let Some(f) = v.get("fehler").and_then(Value::as_str) {
            return Err(io::Error::other(f.to_owned()));
        }
        let liste = v.get("eintraege").and_then(Value::as_array);
        let liste = liste.ok_or_else(|| io::Error::other(t!("Antwort ohne Einträge")))?;
        Ok(liste.iter().filter_map(eintrag_aus).collect())
    }
}

impl Drop for Verbindung {
    fn drop(&mut self) {
        // Leitung zu: der Helfer liest das Ende und hört auf
        drop(self.ein.take());
        let _ = self.kind.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn eintraege_kommen_unveraendert_an() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("Ä datei.txt"), "hallo").unwrap();
        fs::create_dir(d.join("ordner")).unwrap();
        symlink(d.join("fehlt"), d.join("kaputt")).unwrap();
        // Ein Name, der kein UTF-8 ist
        fs::write(d.join(OsString::from_vec(b"roh\xff".to_vec())), "").unwrap();
        let mut vorher = eintrag::ordner_lesen(d).unwrap();
        vorher.sort_by(|a, b| a.pfad.cmp(&b.pfad));
        let mut nachher: Vec<Eintrag> = vorher.iter().map(|e| eintrag_aus(&eintrag_json(e)).unwrap()).collect();
        nachher.sort_by(|a, b| a.pfad.cmp(&b.pfad));
        assert_eq!(vorher, nachher);
        assert_eq!(vorher.len(), 4);
    }

    #[test]
    fn helfer_listet_und_lehnt_anderes_ab() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.txt"), "x").unwrap();
        let auftraege = format!(
            "{}\n{{\"loeschen\": \"/\"}}\n{{\"liste\": \".\"}}\nkein json\n",
            json!({ "liste": tmp.path() })
        );
        let mut aus = Vec::new();
        helfer(auftraege.as_bytes(), &mut aus).unwrap();
        let text = String::from_utf8(aus).unwrap();
        let zeilen: Vec<&str> = text.lines().collect();
        assert_eq!(zeilen[0], BEREIT);
        let v: Value = serde_json::from_str(zeilen[1]).unwrap();
        assert_eq!(v["eintraege"][0]["name"], "a.txt");
        for z in &zeilen[2..] {
            assert!(serde_json::from_str::<Value>(z).unwrap().get("fehler").is_some(), "{z}");
        }
        assert_eq!(zeilen.len(), 5);
    }

    // Die Leitung mit einem Helfer, der ohne Passwort läuft: dieselbe Logik, nur ohne pkexec
    #[test]
    fn verbindung_ueber_eine_leitung() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("b.txt"), "x").unwrap();
        // Ein kleines Skript spielt den Helfer: „bereit“, dann für jeden Auftrag die Antwort aus `beantworten`
        let antwort = beantworten(&json!({ "liste": tmp.path() }).to_string()).to_string();
        let skript = tmp.path().join("helfer.sh");
        fs::write(&skript, format!("#!/bin/sh\necho bereit\nwhile read z; do echo '{antwort}'; done\n")).unwrap();
        let mut v = Verbindung::starten(&[Path::new("sh"), &skript]).unwrap();
        let liste = v.liste(tmp.path()).unwrap();
        assert!(liste.iter().any(|e| e.name == "b.txt"));
        drop(v);

        // Abgebrochene Anmeldung: der Befehl endet ohne „bereit“
        let fehler = Verbindung::starten(&[Path::new("false")]).err().unwrap();
        assert_eq!(fehler.kind(), io::ErrorKind::PermissionDenied);
    }
}
