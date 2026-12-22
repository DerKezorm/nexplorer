//! Beobachtet einen Ordner (inotify) und meldet Änderungen gebündelt.

use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Wie lange nach einer Änderung auf weitere gewartet wird, bevor sie gemeldet werden
pub const BUENDELN: Duration = Duration::from_millis(150);

/// Solange der Beobachter lebt, ruft er bei Änderungen im Ordner `bei_aenderung` auf (in einem eigenen Thread).
/// Fallen viele Änderungen kurz hintereinander an, kommt nur ein Aufruf.
pub struct Beobachter {
    _watcher: RecommendedWatcher,
}

impl Beobachter {
    pub fn starten(ordner: &Path, bei_aenderung: impl Fn() + Send + 'static) -> notify::Result<Self> {
        let (tx, rx) = mpsc::channel::<()>();
        let mut watcher = notify::recommended_watcher(move |ereignis: notify::Result<Event>| {
            if ereignis.is_ok_and(|e| zaehlt(&e.kind)) {
                let _ = tx.send(());
            }
        })?;
        watcher.watch(ordner, RecursiveMode::NonRecursive)?;
        // Endet von selbst, wenn der Watcher (und mit ihm der Sender) wegfällt
        thread::spawn(move || {
            while rx.recv().is_ok() {
                thread::sleep(BUENDELN);
                while rx.try_recv().is_ok() {}
                bei_aenderung();
            }
        });
        Ok(Self { _watcher: watcher })
    }
}

/// Lesen und Öffnen ändern nichts. Sie zu melden hieße, dass jedes Vorschaubild den Ordner neu laden lässt.
fn zaehlt(art: &EventKind) -> bool {
    match art {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    fn warten_bis(bedingung: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            if bedingung() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn meldet_aenderungen_gebuendelt_und_lesen_nicht() {
        let tmp = tempfile::tempdir().unwrap();
        let datei = tmp.path().join("da.txt");
        std::fs::write(&datei, "x").unwrap();
        let zaehler = Arc::new(AtomicUsize::new(0));
        let z = zaehler.clone();
        let _b = Beobachter::starten(tmp.path(), move || {
            z.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();

        // Das Schreiben von eben kann noch nachhallen: Startet ein anderer Test gerade ein Programm, hält das die offene
        // Datei einen Augenblick mit, und „fertig geschrieben“ kommt erst nach dem Anmelden
        thread::sleep(BUENDELN * 3);
        let vorher = zaehler.load(Ordering::SeqCst);

        // Lesen zählt nicht
        let _ = std::fs::read(&datei).unwrap();
        thread::sleep(BUENDELN * 3);
        assert_eq!(zaehler.load(Ordering::SeqCst), vorher);

        // Zehn neue Dateien auf einmal: ein Aufruf
        for i in 0..10 {
            std::fs::write(tmp.path().join(format!("neu{i}")), "y").unwrap();
        }
        assert!(warten_bis(|| zaehler.load(Ordering::SeqCst) > vorher));
        thread::sleep(BUENDELN * 3);
        // Gebündelt: einer, unter Last auch zwei, wenn die Schreibvorgänge über die Grenze eines Fensters fallen
        // (ungebündelt wären es zehn)
        let n = zaehler.load(Ordering::SeqCst) - vorher;
        assert!((1..=2).contains(&n), "{n} Aufrufe");
    }
}
