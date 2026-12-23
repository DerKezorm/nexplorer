//! Der Fortschritt am Symbol in der Fensterleiste, wie bei Dolphin und Browsern: Plasma (und das Dock von GNOME) hören
//! auf das Signal `com.canonical.Unity.LauncherEntry.Update`. Kurzes zeigt sich nicht, erst was länger als `ANLAUF`
//! dauert. Endet das Programm, verschwindet die Anzeige mit der Verbindung.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use zbus::Variant;

const ANLAUF: Duration = Duration::from_millis(1500);
const PROGRAMM: &str = "application://dev.nexapps.nexplorer.desktop";

struct Leiste {
    zuletzt: Option<u8>,
    an: Sender<Option<u8>>,
}

static LEISTE: LazyLock<Mutex<Leiste>> = LazyLock::new(|| {
    let (an, rx) = mpsc::channel();
    if cfg!(not(test)) {
        let _ = thread::Builder::new().name("fensterleiste".into()).spawn(move || {
            let mut bus = None;
            takt(&rx, ANLAUF, |prozent| senden(&mut bus, prozent));
        });
    }
    Mutex::new(Leiste { zuletzt: None, an })
});

/// Wie weit alles Laufende zusammen ist (0 bis 1); `None`: nichts läuft. Darf beliebig oft kommen.
pub fn zeigen(anteil: Option<f64>) {
    let prozent = anteil.map(|a| (a.clamp(0.0, 1.0) * 100.0) as u8);
    let mut l = LEISTE.lock().unwrap_or_else(|e| e.into_inner());
    if l.zuletzt != prozent {
        l.zuletzt = prozent;
        let _ = l.an.send(prozent);
    }
}

/// Reicht den Stand weiter, sobald es länger als `anlauf` dauert, und am Ende einmal `None`
fn takt(rx: &Receiver<Option<u8>>, anlauf: Duration, mut setzen: impl FnMut(Option<u8>)) {
    let (mut seit, mut stand, mut sichtbar) = (None::<Instant>, None, false);
    loop {
        let neu = match seit.filter(|_| !sichtbar) {
            Some(s) => match rx.recv_timeout(anlauf.saturating_sub(s.elapsed())) {
                Ok(neu) => neu,
                Err(RecvTimeoutError::Timeout) => {
                    sichtbar = true;
                    setzen(stand);
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(neu) => neu,
                Err(_) => return,
            },
        };
        stand = neu;
        if neu.is_none() {
            seit = None;
        } else if seit.is_none() {
            seit = Some(Instant::now());
        }
        if sichtbar {
            setzen(neu);
            sichtbar = neu.is_some();
        }
    }
}

fn senden(bus: &mut Option<zbus::Connection>, prozent: Option<u8>) {
    let ergebnis = zbus::block_on(async {
        if bus.is_none() {
            *bus = Some(zbus::connection::Builder::session().method_timeout(Duration::from_secs(3)).build().await?);
        }
        let werte: HashMap<&str, Variant> = HashMap::from([
            ("progress", Variant::from(f64::from(prozent.unwrap_or(0)) / 100.0)),
            ("progress-visible", Variant::from(prozent.is_some())),
        ]);
        if let Some(b) = bus.as_ref() {
            b.emit_signal(None::<&str>, "/dev/nexapps/nexplorer", "com.canonical.Unity.LauncherEntry", "Update", &(PROGRAMM, werte))
                .await?;
        }
        Ok::<(), zbus::Error>(())
    });
    if ergebnis.is_err() {
        // Ohne Bus keine Anzeige; beim nächsten Mal neu verbinden
        *bus = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ablauf(schritte: &[(Option<u8>, u64)]) -> Vec<Option<u8>> {
        let (tx, rx) = mpsc::channel();
        let faden = thread::spawn(move || {
            let mut aus = Vec::new();
            takt(&rx, Duration::from_millis(100), |p| aus.push(p));
            aus
        });
        for (p, ms) in schritte {
            tx.send(*p).unwrap();
            thread::sleep(Duration::from_millis(*ms));
        }
        drop(tx);
        faden.join().unwrap()
    }

    #[test]
    fn nur_langes_zeigt_sich() {
        assert!(ablauf(&[(Some(0), 5), (Some(50), 5), (None, 200), (Some(3), 5), (None, 200)]).is_empty());
        assert_eq!(ablauf(&[(Some(0), 5), (Some(10), 300), (Some(60), 5), (None, 5)]), [Some(10), Some(60), None]);
    }
}
