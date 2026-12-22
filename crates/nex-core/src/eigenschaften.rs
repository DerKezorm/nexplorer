//! Was der Eigenschaften-Dialog zeigt: Angaben zu einem Eintrag und die Gesamtgröße von Ordnern.

use std::ffi::CStr;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Angaben zu einem einzelnen Eintrag
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Angaben {
    pub geaendert: Option<SystemTime>,
    pub zugriff: Option<SystemTime>,
    pub erstellt: Option<SystemTime>,
    /// „rwxr-xr-x“
    pub rechte: String,
    /// Rechte als Zahl, etwa 0o755
    pub modus: u32,
    pub besitzer: String,
    pub gruppe: String,
    /// Ziel einer Verknüpfung, so wie es in ihr steht
    pub ziel: Option<PathBuf>,
}

pub fn lesen(pfad: &Path) -> io::Result<Angaben> {
    let eigen = fs::symlink_metadata(pfad)?;
    let ziel = eigen.file_type().is_symlink().then(|| fs::read_link(pfad).ok()).flatten();
    // Zeiten und Rechte vom Ziel, wenn es eins gibt (wie Dolphin)
    let d = if ziel.is_some() { fs::metadata(pfad).unwrap_or(eigen) } else { eigen };
    let ziel = ziel.filter(|_| !crate::apfel::ist_verweis(pfad));
    let modus = d.permissions().mode() & 0o7777;
    Ok(Angaben {
        geaendert: d.modified().ok(),
        zugriff: d.accessed().ok(),
        erstellt: d.created().ok(),
        rechte: rechte_text(modus),
        modus,
        besitzer: benutzername(d.uid()).unwrap_or_else(|| d.uid().to_string()),
        gruppe: gruppenname(d.gid()).unwrap_or_else(|| d.gid().to_string()),
        ziel,
    })
}

/// 0o755 → „rwxr-xr-x“, mit s/t für die Sonderbits wie `ls`
pub fn rechte_text(modus: u32) -> String {
    let mut t: Vec<char> = "rwxrwxrwx"
        .chars()
        .enumerate()
        .map(|(i, c)| if modus & (0o400 >> i) != 0 { c } else { '-' })
        .collect();
    for (bit, stelle, klein, gross) in [(0o4000, 2, 's', 'S'), (0o2000, 5, 's', 'S'), (0o1000, 8, 't', 'T')] {
        if modus & bit != 0 {
            t[stelle] = if t[stelle] == 'x' { klein } else { gross };
        }
    }
    t.into_iter().collect()
}

/// Name des Benutzers (oder die Nummer), zwischengespeichert: die Liste fragt für jede Zeile
pub fn benutzer(uid: u32) -> String {
    gemerkt(&BENUTZER, uid, || benutzername(uid))
}

/// Name der Gruppe (oder die Nummer), zwischengespeichert
pub fn gruppe(gid: u32) -> String {
    gemerkt(&GRUPPEN, gid, || gruppenname(gid))
}

type Namen = std::sync::Mutex<Option<std::collections::HashMap<u32, String>>>;
static BENUTZER: Namen = std::sync::Mutex::new(None);
static GRUPPEN: Namen = std::sync::Mutex::new(None);

fn gemerkt(speicher: &Namen, nummer: u32, holen: impl FnOnce() -> Option<String>) -> String {
    let mut s = speicher.lock().unwrap_or_else(|e| e.into_inner());
    s.get_or_insert_with(Default::default)
        .entry(nummer)
        .or_insert_with(|| holen().unwrap_or_else(|| nummer.to_string()))
        .clone()
}

fn benutzername(uid: u32) -> Option<String> {
    let mut puffer = vec![0u8; 4096];
    // SAFETY: getpwuid_r schreibt nur in die übergebenen Puffer; ergebnis zeigt danach auf eintrag oder ist null
    unsafe {
        let mut eintrag: libc::passwd = std::mem::zeroed();
        let mut ergebnis = std::ptr::null_mut();
        libc::getpwuid_r(uid, &mut eintrag, puffer.as_mut_ptr().cast(), puffer.len(), &mut ergebnis);
        (!ergebnis.is_null()).then(|| CStr::from_ptr(eintrag.pw_name).to_string_lossy().into_owned())
    }
}

fn gruppenname(gid: u32) -> Option<String> {
    let mut puffer = vec![0u8; 4096];
    // SAFETY: wie bei benutzername
    unsafe {
        let mut eintrag: libc::group = std::mem::zeroed();
        let mut ergebnis = std::ptr::null_mut();
        libc::getgrgid_r(gid, &mut eintrag, puffer.as_mut_ptr().cast(), puffer.len(), &mut ergebnis);
        (!ergebnis.is_null()).then(|| CStr::from_ptr(eintrag.gr_name).to_string_lossy().into_owned())
    }
}

/// Der Name aus einer .desktop-Datei in der passenden Sprache („de_DE.UTF-8“ → Name[de_DE], Name[de], Name)
pub fn desktop_name(text: &str, sprache: &str) -> Option<String> {
    let sprache = sprache.split(['.', '@']).next().unwrap_or("");
    let kurz = sprache.split('_').next().unwrap_or("");
    let mut im_abschnitt = false;
    let (mut genau, mut grob, mut allgemein) = (None, None, None);
    for zeile in text.lines() {
        let zeile = zeile.trim();
        if zeile.starts_with('[') {
            im_abschnitt = zeile == "[Desktop Entry]";
            continue;
        }
        if !im_abschnitt {
            continue;
        }
        let Some((schluessel, wert)) = zeile.split_once('=') else { continue };
        let wert = Some(wert.trim().to_string());
        match schluessel.trim() {
            "Name" => allgemein = wert,
            s if !sprache.is_empty() && s == format!("Name[{sprache}]") => genau = wert,
            s if !kurz.is_empty() && s == format!("Name[{kurz}]") => grob = wert,
            _ => {}
        }
    }
    genau.or(grob).or(allgemein)
}

/// Zwischenstand oder Ergebnis einer Messung
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Umfang {
    /// Summe der Dateigrößen
    pub bytes: u64,
    /// Was davon auf dem Laufwerk belegt ist (ganze Blöcke; weniger bei Lücken in Dateien oder Kompression)
    pub belegt: u64,
    pub dateien: u64,
    /// Ordner darunter, ohne die gemessenen selbst
    pub ordner: u64,
    /// Einträge, die sich nicht lesen ließen
    pub unlesbar: u64,
    /// Eingehängte Netzfreigaben, Systembereiche und Ähnliches darunter, die nicht mitgezählt wurden
    pub uebersprungen: u64,
}

/// Dateisysteme auf Platten und Sticks: dort hinein misst `messen` weiter, auch über eine Einhängung hinweg
/// (/home unter /). Alles andere (Netz, FUSE wie KDEs Freigaben, /proc, /sys, RAM) bleibt draußen.
pub(crate) const AUF_DER_PLATTE: [&str; 17] = [
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "bcachefs", "zfs", "jfs", "reiserfs", "vfat", "exfat", "ntfs",
    "ntfs3", "fuseblk", "hfsplus", "udf",
];

/// Die Einhängungen aus /proc/self/mountinfo: Ort → Dateisystem
pub fn einhaengungen(mountinfo: &str) -> std::collections::HashMap<PathBuf, String> {
    // Leerzeichen und Ähnliches stehen als \040 darin
    let entschluesseln = |s: &str| {
        let mut aus = Vec::new();
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' && i + 3 < b.len() {
                if let Ok(z) = u8::from_str_radix(&s[i + 1..i + 4], 8) {
                    aus.push(z);
                    i += 4;
                    continue;
                }
            }
            aus.push(b[i]);
            i += 1;
        }
        PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(aus))
    };
    mountinfo
        .lines()
        .filter_map(|z| {
            let (vorn, hinten) = z.split_once(" - ")?;
            let ort = vorn.split(' ').nth(4)?;
            let art = hinten.split(' ').next()?;
            Some((entschluesseln(ort), art.to_string()))
        })
        .collect()
}

/// Zählt alles unter `pfade` zusammen. Verknüpfungen zählen als Datei und werden nicht verfolgt; dieselbe Datei
/// unter mehreren Namen (harte Links) zählt einmal. `melden` bekommt höchstens alle 100 ms einen Zwischenstand.
/// Mit `abbruch` lässt sich die Messung beenden; das Ergebnis ist dann unvollständig.
pub fn messen(pfade: &[PathBuf], abbruch: &AtomicBool, melden: impl FnMut(Umfang)) -> Umfang {
    let orte = einhaengungen(&fs::read_to_string("/proc/self/mountinfo").unwrap_or_default());
    messen_mit(pfade, abbruch, &orte, melden)
}

/// Wie `messen`, mit den Einhängungen von außen (für Tests)
pub fn messen_mit(
    pfade: &[PathBuf],
    abbruch: &AtomicBool,
    orte: &std::collections::HashMap<PathBuf, String>,
    mut melden: impl FnMut(Umfang),
) -> Umfang {
    let mut umfang = Umfang::default();
    let mut gesehen = std::collections::HashSet::new();
    let mut zuletzt = Instant::now();
    // Pfad, ob er gemessen werden soll (oben), und das Gerät des Ordners darüber
    let mut stapel: Vec<(PathBuf, bool, u64)> = pfade.iter().map(|p| (p.clone(), true, 0)).collect();
    while let Some((pfad, oben, oben_geraet)) = stapel.pop() {
        if abbruch.load(Ordering::Relaxed) {
            break;
        }
        let Ok(d) = fs::symlink_metadata(&pfad) else {
            umfang.unlesbar += 1;
            continue;
        };
        if d.is_dir() {
            // Über eine Einhängung hinweg nur auf Platten-Dateisysteme (ein anderes Gerät ohne Eintrag in der
            // Tabelle ist ein Teil desselben, etwa ein Btrfs-Subvolume)
            if !oben && d.dev() != oben_geraet {
                if let Some(art) = orte.get(&pfad) {
                    if !AUF_DER_PLATTE.contains(&art.as_str()) {
                        umfang.uebersprungen += 1;
                        continue;
                    }
                }
            }
            if !oben {
                umfang.ordner += 1;
            }
            match fs::read_dir(&pfad) {
                Ok(eintraege) => stapel.extend(eintraege.flatten().map(|e| (e.path(), false, d.dev()))),
                Err(_) => umfang.unlesbar += 1,
            }
        } else {
            umfang.dateien += 1;
            if d.nlink() < 2 || gesehen.insert((d.dev(), d.ino())) {
                umfang.bytes += d.len();
                umfang.belegt += d.blocks() * 512;
            }
        }
        if zuletzt.elapsed() >= Duration::from_millis(100) {
            melden(umfang);
            zuletzt = Instant::now();
        }
    }
    umfang
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programmname_in_der_sprache() {
        let text = "[Desktop Entry]\nName=Text Editor\nName[de]=Texteditor\nName[de_AT]=Editor\n[Desktop Action neu]\nName=Neu\n";
        assert_eq!(desktop_name(text, "de_DE.UTF-8").as_deref(), Some("Texteditor"));
        assert_eq!(desktop_name(text, "de_AT.UTF-8").as_deref(), Some("Editor"));
        assert_eq!(desktop_name(text, "fr_FR.UTF-8").as_deref(), Some("Text Editor"));
        assert_eq!(desktop_name("[Desktop Action x]\nName=Nein\n", "de"), None);
    }

    #[test]
    fn rechte_wie_ls() {
        assert_eq!(rechte_text(0o755), "rwxr-xr-x");
        assert_eq!(rechte_text(0o640), "rw-r-----");
        assert_eq!(rechte_text(0o4755), "rwsr-xr-x");
        assert_eq!(rechte_text(0o1777), "rwxrwxrwt");
        assert_eq!(rechte_text(0o2644), "rw-r-Sr--");
    }

    #[test]
    fn angaben_einer_datei_und_verknuepfung() {
        let tmp = tempfile::tempdir().unwrap();
        let datei = tmp.path().join("a.txt");
        fs::write(&datei, "hallo").unwrap();
        fs::set_permissions(&datei, fs::Permissions::from_mode(0o640)).unwrap();
        let a = lesen(&datei).unwrap();
        assert_eq!((a.rechte.as_str(), a.modus, a.ziel), ("rw-r-----", 0o640, None));
        assert!(!a.besitzer.is_empty() && a.geaendert.is_some());

        let link = tmp.path().join("verweis");
        std::os::unix::fs::symlink("a.txt", &link).unwrap();
        let v = lesen(&link).unwrap();
        assert_eq!(v.ziel, Some(PathBuf::from("a.txt")));
        assert_eq!(v.modus, 0o640);
    }

    #[test]
    fn misst_ordner_ohne_doppelte_und_ohne_verknuepfungen_zu_folgen() {
        let tmp = tempfile::tempdir().unwrap();
        let o = tmp.path().join("Projekt");
        fs::create_dir_all(o.join("tief/drin")).unwrap();
        fs::write(o.join("a"), vec![0u8; 1000]).unwrap();
        fs::write(o.join("tief/b"), vec![0u8; 500]).unwrap();
        fs::hard_link(o.join("a"), o.join("tief/a-hart")).unwrap();
        // Verknüpfung auf den Ordner selbst: darf keine Schleife ergeben
        std::os::unix::fs::symlink(&o, o.join("tief/drin/schleife")).unwrap();

        let u = messen(std::slice::from_ref(&o), &AtomicBool::new(false), |_| {});
        assert_eq!(u.bytes, 1500 + fs::symlink_metadata(o.join("tief/drin/schleife")).unwrap().len());
        assert_eq!((u.dateien, u.ordner, u.unlesbar), (4, 2, 0));
        // Belegt: die Blöcke, der harte Link nur einmal
        let bloecke = |p: &str| fs::symlink_metadata(o.join(p)).unwrap().blocks() * 512;
        assert_eq!(u.belegt, bloecke("a") + bloecke("tief/b") + bloecke("tief/drin/schleife"));

        let einzeln = messen(&[o.join("a"), tmp.path().join("fehlt")], &AtomicBool::new(false), |_| {});
        assert_eq!((einzeln.bytes, einzeln.dateien, einzeln.unlesbar), (1000, 1, 1));

        let halt = messen(&[o], &AtomicBool::new(true), |_| {});
        assert_eq!(halt, Umfang::default());
    }

    #[test]
    fn einhaengungen_lesen() {
        let info = "22 1 0:21 / / rw - btrfs /dev/mapper/luks rw\n\
                    25 22 0:5 / /proc rw - proc proc rw\n\
                    90 30 0:60 / /run/user/1000/kio-fuse-x rw - fuse.kio-fuse kio-fuse rw\n\
                    91 22 0:61 / /mnt/mit\\040Leer rw - cifs //nas/x rw\n";
        let o = einhaengungen(info);
        assert_eq!(o.get(Path::new("/")).map(String::as_str), Some("btrfs"));
        assert_eq!(o.get(Path::new("/run/user/1000/kio-fuse-x")).map(String::as_str), Some("fuse.kio-fuse"));
        assert_eq!(o.get(Path::new("/mnt/mit Leer")).map(String::as_str), Some("cifs"));
        // Das echte System: /proc ist proc
        let echt = einhaengungen(&fs::read_to_string("/proc/self/mountinfo").unwrap());
        assert_eq!(echt.get(Path::new("/proc")).map(String::as_str), Some("proc"));
    }

    #[test]
    fn misst_nicht_in_netz_und_systembereiche() {
        // /run ist ein RAM-Dateisystem mit weiteren darin (/run/user/…, wo auch KDE seine Netzfreigaben einhängt):
        // gemessen wird /run selbst, die Einhängungen darunter nicht
        let orte = einhaengungen(&fs::read_to_string("/proc/self/mountinfo").unwrap());
        let darunter = orte.keys().filter(|p| p.starts_with("/run") && *p != Path::new("/run")).count();
        let u = messen_mit(&[PathBuf::from("/run")], &AtomicBool::new(false), &orte, |_| {});
        if darunter > 0 {
            assert!(u.uebersprungen >= 1, "{u:?}");
        }
    }
}
