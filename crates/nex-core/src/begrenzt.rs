//! Fremdes mit Grenzen lesen. Was nexplorer beim bloßen Ansehen eines Ordners oder beim Suchen anfasst, hat vielleicht
//! jemand anders hineingelegt: eine Datei kann in Wahrheit eine Pipe sein (das Lesen wartet für immer) oder ein Verweis
//! auf `/dev/zero` (der Speicher läuft voll), und ein Archiv von ein paar Kilobyte kann Gigabytes auspacken.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::t;

/// So viel Arbeitsspeicher darf ein Hilfsprogramm höchstens belegen (eingeblendete Dateien zählen nicht)
const SPEICHER_GRENZE: u64 = 4 * 1024 * 1024 * 1024;

/// Liest eine gewöhnliche Datei (auch über eine Verknüpfung), höchstens `grenze` Bytes. Pipes, Geräte, Sockets und
/// Größeres sind ein Fehler.
pub fn datei(pfad: &Path, grenze: u64) -> io::Result<Vec<u8>> {
    let mut daten = Vec::new();
    File::take(oeffnen(pfad)?, grenze + 1).read_to_end(&mut daten)?;
    if daten.len() as u64 > grenze {
        return Err(io::Error::new(io::ErrorKind::InvalidData, t!("die Datei ist zu groß").to_string()));
    }
    Ok(daten)
}

/// Öffnet eine gewöhnliche Datei zum Lesen; an einer Pipe oder einem Gerät hinge schon das Öffnen
pub(crate) fn oeffnen(pfad: &Path) -> io::Result<File> {
    let zu = |text: &str| io::Error::new(io::ErrorKind::InvalidData, text.to_string());
    // Erst schauen, dann öffnen: schon das Öffnen eines Geräts kann etwas auslösen
    if !fs::metadata(pfad)?.is_file() {
        return Err(zu(t!("keine gewöhnliche Datei")));
    }
    let datei = fs::File::options().read(true).custom_flags(libc::O_NONBLOCK).open(pfad)?;
    // Noch einmal an der offenen Datei: dazwischen kann sie jemand ausgetauscht haben
    if !datei.metadata()?.is_file() {
        return Err(zu(t!("keine gewöhnliche Datei")));
    }
    Ok(datei)
}

/// Was ein Hilfsprogramm ausgegeben hat
#[derive(Debug, Default)]
pub struct Ausgabe {
    pub daten: Vec<u8>,
    /// Zu Ende gelaufen und mit 0 beendet
    pub gelungen: bool,
    /// Die Zeit war um
    pub zu_lang: bool,
}

/// Führt einen Befehl aus und nimmt höchstens `grenze` Bytes seiner Ausgabe; was mehr schreibt oder länger als
/// `sekunden` braucht, wird beendet (`timeout` aus coreutils). `None`, wenn er sich nicht starten ließ.
pub fn ausgabe(befehl: &Command, sekunden: u32, grenze: u64) -> Option<Ausgabe> {
    ausgabe_mit(befehl, None, sekunden, grenze)
}

/// Wie `ausgabe`; der Befehl bekommt `eingabe` auf der Standardeingabe (für Passwörter: dort sieht sie kein anderer
/// Prozess) und kein Terminal, an dem er stattdessen fragen könnte.
pub fn ausgabe_mit(befehl: &Command, eingabe: Option<&[u8]>, sekunden: u32, grenze: u64) -> Option<Ausgabe> {
    // Grenze und eigene Sitzung setzen vorgeschaltete Programme (util-linux), nicht `pre_exec`: Damit nähme Rust `fork`,
    // und das hält bei jedem Start die Speicherverwaltung des ganzen Programms an. Bei tausend Dokumenten hintereinander
    // stand davon das Fenster.
    let mut c = Command::new(if eingabe.is_some() { "setsid" } else { "prlimit" });
    if eingabe.is_some() {
        c.arg("prlimit");
    }
    c.arg(format!("--data={SPEICHER_GRENZE}"));
    c.args(["timeout", "-k", "5", &sekunden.to_string()]).arg(befehl.get_program()).args(befehl.get_args());
    for (k, v) in befehl.get_envs() {
        match v {
            Some(v) => c.env(k, v),
            None => c.env_remove(k),
        };
    }
    if let Some(o) = befehl.get_current_dir() {
        c.current_dir(o);
    }
    let ein = if eingabe.is_some() { Stdio::piped() } else { Stdio::null() };
    let mut kind = c.stdin(ein).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    if let (Some(mut s), Some(e)) = (kind.stdin.take(), eingabe) {
        let _ = s.write_all(e);
    }
    let mut daten = Vec::new();
    let gelesen = kind.stdout.take().map(|s| s.take(grenze + 1).read_to_end(&mut daten));
    let voll = daten.len() as u64 > grenze || !matches!(gelesen, Some(Ok(_)));
    if voll {
        daten.truncate(grenze as usize);
        // SAFETY: unser eigenes Kind, noch nicht abgeholt; `timeout` gibt das Signal weiter
        unsafe { libc::kill(kind.id() as libc::pid_t, libc::SIGTERM) };
    }
    let ende = kind.wait().ok();
    let gelungen = ende.is_some_and(|s| s.success()) && !voll;
    // 124: so meldet `timeout`, dass es beendet hat; 137, wenn es dafür zweimal brauchte
    let zu_lang = ende.is_some_and(|s| matches!(s.code(), Some(124 | 137)));
    Some(Ausgabe { daten, gelungen, zu_lang })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn nur_gewoehnliche_dateien_bis_zur_grenze() {
        let t = tempfile::tempdir().unwrap();
        let p = |n: &str| t.path().join(n);
        fs::write(p("a"), "12345").unwrap();
        assert_eq!(datei(&p("a"), 5).unwrap(), b"12345");
        assert!(datei(&p("a"), 4).is_err());
        std::os::unix::fs::symlink(p("a"), p("link")).unwrap();
        assert_eq!(datei(&p("link"), 5).unwrap(), b"12345");
        std::os::unix::fs::symlink("/dev/zero", p("null")).unwrap();
        assert!(datei(&p("null"), 5).is_err());
        assert_eq!(datei(&p("fehlt"), 5).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(Command::new("mkfifo").arg(p("pipe")).status().unwrap().success());
        assert!(datei(&p("pipe"), 5).is_err());
    }

    #[test]
    fn ausgabe_hoert_an_der_grenze_auf() {
        let mut c = Command::new("sh");
        c.args(["-c", "printf %s \"$X\""]).env("X", "hallo");
        let a = ausgabe(&c, 10, 100).unwrap();
        assert!(a.gelungen && a.daten == b"hallo");
        assert!(!ausgabe(Command::new("sh").args(["-c", "echo x; exit 3"]), 10, 100).unwrap().gelungen);
        let a = ausgabe_mit(&Command::new("cat"), Some(b"geheim\n"), 10, 100).unwrap();
        assert!(a.gelungen && !a.zu_lang && a.daten == b"geheim\n");
        // Ein eigenes Kind je Aufruf, mit Speichergrenze; mit Eingabe auch in einer eigenen Sitzung, ohne Terminal
        let lage = |ein: Option<&[u8]>| {
            let mut sh = Command::new("sh");
            sh.args(["-c", "ulimit -d; ps -o sid= -p $$"]);
            let aus = ausgabe_mit(&sh, ein, 10, 100).unwrap();
            assert!(aus.gelungen);
            let text = String::from_utf8(aus.daten).unwrap();
            let zahlen: Vec<u64> = text.split_whitespace().map(|z| z.parse().unwrap()).collect();
            (zahlen[0], zahlen[1])
        };
        // SAFETY: fragt nur nach der eigenen Sitzung
        let eigene = unsafe { libc::getsid(0) } as u64;
        assert_eq!(lage(None), (SPEICHER_GRENZE / 1024, eigene));
        let (grenze, sitzung) = lage(Some(b""));
        assert!(grenze == SPEICHER_GRENZE / 1024 && sitzung != eigene);
        assert!(!ausgabe(&Command::new("gibt-es-nicht-xyz"), 10, 100).unwrap().gelungen);
        // Endlose Ausgabe und endloses Warten kommen beide zurück
        let start = Instant::now();
        let a = ausgabe(Command::new("cat").arg("/dev/zero"), 30, 1000).unwrap();
        assert!(!a.gelungen && a.daten.len() == 1000);
        let a = ausgabe(Command::new("sleep").arg("30"), 1, 100).unwrap();
        assert!(!a.gelungen && a.zu_lang);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
