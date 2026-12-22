//! Freigegebenen Speicher ans System zurückgeben. Nach großen Ordnern und geschlossenen Fenstern behält glibc sonst
//! gern über hundert Megabyte, die niemand mehr benutzt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// So lange wird gesammelt, bevor aufgeräumt wird; öfter läuft es nicht
const ABSTAND: Duration = Duration::from_secs(2);

static GEPLANT: AtomicBool = AtomicBool::new(false);

/// Beim Programmstart: Große Blöcke (die Liste eines Ordners mit Zehntausenden Dateien) holt glibc immer einzeln vom
/// System und gibt sie beim Freigeben sofort zurück. Ohne feste Schwelle hebt es sie nach dem ersten großen Block an und
/// behält danach je Lese-Thread eine ganze Liste, die auch `malloc_trim` nicht hergibt.
pub fn einrichten() {
    #[cfg(target_env = "gnu")]
    // SAFETY: mallopt setzt nur die Schwelle; gerufen wird es, bevor es weitere Threads gibt
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1 << 20);
    }
}

/// Räumt gleich auf, im Hintergrund (es dauert ein paar Millisekunden). Steht es schon an, geschieht nichts weiter.
pub fn aufraeumen() {
    if GEPLANT.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(ABSTAND);
        GEPLANT.store(false, Ordering::Relaxed);
        #[cfg(target_env = "gnu")]
        // SAFETY: malloc_trim hat keine Vorbedingungen und darf aus jedem Thread gerufen werden
        unsafe {
            libc::malloc_trim(0);
        }
    });
}
