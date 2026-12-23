//! Schlagworte aus dem Speichern-Dialog: gehen erst an die Datei, wenn das andere Programm sie geschrieben hat
//! (nex_core::nachtragen). Beim Portal wartet ein Thread, und das Portal endet nicht vorher (`laeuft`). `--dialog` darf
//! nicht warten, denn wer es aufruft, schreibt oft erst nach dessen Ende; dort übernimmt ein eigener Prozess.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use nex_core::dateiwahl::Ergebnis;
use nex_core::nachtragen::{Nachtrag, Zeiten};
use nex_core::t;

pub const SCHALTER: &str = "--schlagworte-nachtragen";

static LAUFEN: AtomicUsize = AtomicUsize::new(0);

/// Wartet noch ein Nachtrag auf seine Datei?
pub fn laeuft() -> bool {
    LAUFEN.load(Ordering::SeqCst) > 0
}

/// Zählt mit, auch wenn der Thread mit einem Fehler endet
struct Gezaehlt;
impl Gezaehlt {
    fn neu() -> Self {
        LAUFEN.fetch_add(1, Ordering::SeqCst);
        Gezaehlt
    }
}
impl Drop for Gezaehlt {
    fn drop(&mut self) {
        LAUFEN.fetch_sub(1, Ordering::SeqCst);
    }
}

fn vorbereiten(e: &Ergebnis) -> Option<Nachtrag> {
    let pfade: Vec<PathBuf> = e.pfade.iter().map(|p| nex_core::eintrag::aus_kennung(p)).collect();
    Nachtrag::vorbereiten(&pfade, e.schlagworte.as_ref()?)
}

fn abwarten(n: Nachtrag) {
    let ausgang = n.ausfuehren(&Zeiten::default());
    if !ausgang.fehler.is_empty() {
        // Das Fenster ist längst zu
        let titel = t!("Schlagworte beim Speichern").into();
        crate::wach::bescheid(&[crate::wach::Fertig { titel, fehler: ausgang.fehler }]);
    }
}

/// `antworten` gibt dem Programm das Ergebnis; erst danach fängt es an zu schreiben, und vorher muss feststehen, was an der
/// Stelle schon lag. Kehrt gleich zurück.
pub fn begleiten(e: &Ergebnis, antworten: impl FnOnce() + Send + 'static) {
    if e.schlagworte.is_none() {
        antworten();
        return;
    }
    let (e, gezaehlt) = (e.clone(), Gezaehlt::neu());
    thread::spawn(move || {
        let _gezaehlt = gezaehlt;
        let n = vorbereiten(&e);
        antworten();
        if let Some(n) = n {
            abwarten(n);
        }
    });
}

/// Für `--dialog`: startet einen eigenen Prozess und kehrt zurück, sobald der festgehalten hat, was schon da liegt
pub fn abgeben(e: &Ergebnis) {
    if vorbereiten(e).is_none() {
        return;
    }
    let versuch = || -> std::io::Result<()> {
        let mut kind = Command::new(std::env::current_exe()?)
            .arg(SCHALTER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // Strg+C im Terminal gilt dem Aufrufer
            .process_group(0)
            .spawn()?;
        if let Some(mut ein) = kind.stdin.take() {
            ein.write_all(serde_json::to_string(e)?.as_bytes())?;
        }
        if let Some(aus) = kind.stdout.take() {
            BufReader::new(aus).read_line(&mut String::new())?;
        }
        Ok(())
    };
    if let Err(f) = versuch() {
        eprintln!("nexplorer: die Schlagworte kommen nicht an die Datei ({f})");
    }
}

/// Der Prozess dazu: Ergebnis als JSON auf der Standardeingabe
pub fn prozess() {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let n = serde_json::from_str::<Ergebnis>(&text).ok().and_then(|e| vorbereiten(&e));
    println!("bereit");
    if let Some(n) = n {
        abwarten(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antwortet_auch_ohne_schlagworte() {
        let (tx, rx) = std::sync::mpsc::channel();
        for schlagworte in [None, Some(vec![])] {
            let tx = tx.clone();
            let e = Ergebnis { pfade: vec!["/gibt/es/nicht".into()], schlagworte, ..Default::default() };
            begleiten(&e, move || tx.send(()).unwrap());
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        }
        // Nichts zu tun: Das Portal darf wieder zur Ruhe kommen
        for _ in 0..100 {
            if !laeuft() {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("zählt noch");
    }
}
