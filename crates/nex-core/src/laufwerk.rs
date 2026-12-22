//! Auf welchem Laufwerk ein Eintrag liegt: Dateisystem, Einhängepunkt, Gerät und wie viel Platz frei ist.
//! Aus `/proc/self/mountinfo` (der längste passende Einhängepunkt) und `statvfs`.

use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Laufwerk {
    /// „btrfs“, „ext4“, „fuse.kio-fuse“ …
    pub dateisystem: String,
    pub einhaengepunkt: PathBuf,
    /// „/dev/mapper/luks-…“, „//nas/daten“ …
    pub geraet: String,
    pub gesamt: u64,
    pub frei: u64,
}

/// Das Laufwerk von `pfad`. Darf nur im Hintergrund laufen: bei einem hängenden Netzlaufwerk hängt `statvfs` mit.
pub fn von(pfad: &Path) -> Option<Laufwerk> {
    let echt = fs::canonicalize(pfad).unwrap_or_else(|_| pfad.to_path_buf());
    let (einhaengepunkt, dateisystem, geraet) = einhaengung(&fs::read_to_string("/proc/self/mountinfo").ok()?, &echt)?;
    let (gesamt, frei) = platz(&echt)?;
    Some(Laufwerk { dateisystem, einhaengepunkt, geraet, gesamt, frei })
}

/// Aus dem Text von mountinfo: Einhängepunkt, Dateisystem und Quelle für `pfad`
pub fn einhaengung(mountinfo: &str, pfad: &Path) -> Option<(PathBuf, String, String)> {
    let mut bester: Option<(PathBuf, String, String)> = None;
    for zeile in mountinfo.lines() {
        // 36 35 98:0 /mnt1 /mnt/parent rw,noatime master:1 - ext3 /dev/root rw,errors=continue
        let (vorn, hinten) = zeile.split_once(" - ")?;
        let punkt = PathBuf::from(entschluesseln(vorn.split(' ').nth(4)?));
        let mut h = hinten.split(' ');
        let (art, quelle) = (h.next()?.to_string(), entschluesseln(h.next().unwrap_or("")));
        // Später eingehängt überdeckt früher Eingehängtes am selben Ort, daher >=
        if pfad.starts_with(&punkt) && bester.as_ref().is_none_or(|(b, _, _)| punkt.as_os_str().len() >= b.as_os_str().len()) {
            bester = Some((punkt, art, quelle));
        }
    }
    bester
}

/// mountinfo schreibt Leerzeichen und Ähnliches als \040
fn entschluesseln(text: &str) -> String {
    let b = text.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            aus.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            aus.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&aus).into_owned()
}

/// Gesamt und frei (für den Benutzer verfügbar), in Bytes
fn platz(pfad: &Path) -> Option<(u64, u64)> {
    let c = CString::new(pfad.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs schreibt nur in die übergebene Struktur; c lebt bis zum Ende des Aufrufs
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) != 0 {
            return None;
        }
        let block = s.f_frsize as u64;
        Some((s.f_blocks as u64 * block, s.f_bavail as u64 * block))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laengster_einhaengepunkt_gewinnt() {
        let info = "\
22 1 0:21 / / rw,relatime shared:1 - btrfs /dev/mapper/luks-abc rw,subvol=/@
40 22 0:21 /@home /home rw,relatime shared:2 - btrfs /dev/mapper/luks-abc rw,subvol=/@home
41 40 0:50 / /home/m/Mein\\040NAS rw shared:3 - fuse.kio-fuse kio-fuse rw
";
        let e = |p: &str| einhaengung(info, Path::new(p)).map(|(p, a, q)| (p.to_string_lossy().into_owned(), a, q));
        assert_eq!(e("/home/m/Bilder"), Some(("/home".into(), "btrfs".into(), "/dev/mapper/luks-abc".into())));
        assert_eq!(e("/usr/bin"), Some(("/".into(), "btrfs".into(), "/dev/mapper/luks-abc".into())));
        assert_eq!(e("/home/m/Mein NAS/x"), Some(("/home/m/Mein NAS".into(), "fuse.kio-fuse".into(), "kio-fuse".into())));
        // „/homeoffice“ liegt nicht unter „/home“
        assert_eq!(e("/homeoffice").unwrap().0, "/");
    }

    #[test]
    fn dieses_system() {
        let l = von(Path::new("/")).expect("/ ist eingehängt");
        assert_eq!(l.einhaengepunkt, PathBuf::from("/"));
        assert!(l.gesamt > 0 && l.frei <= l.gesamt);
    }
}
