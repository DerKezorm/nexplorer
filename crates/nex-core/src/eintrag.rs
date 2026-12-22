//! Ein Eintrag in einem Ordner und das Lesen eines ganzen Ordners.

use std::ffi::OsString;
use std::fs::{self, DirEntry, Metadata};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Ordner,
    Datei,
    /// Gerätedatei, Socket, FIFO oder eine Verknüpfung, deren Ziel fehlt
    Sonstiges,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Eintrag {
    /// Anzeigename. Bei Namen, die kein gültiges UTF-8 sind, mit Ersatzzeichen; `pfad` bleibt unverändert.
    pub name: String,
    pub pfad: PathBuf,
    /// Art des Ziels, bei Verknüpfungen also die des verknüpften Eintrags
    pub art: Art,
    /// Größe in Bytes, bei Ordnern 0
    pub groesse: u64,
    pub geaendert: Option<SystemTime>,
    pub verknuepfung: bool,
    /// Verknüpfung, deren Ziel nicht (mehr) existiert
    pub ziel_fehlt: bool,
    /// Wann die Datei entstand, falls das Dateisystem es weiß (statx)
    pub erstellt: Option<SystemTime>,
    /// Letzter Zugriff (je nach Einhängeoption nur ungefähr, etwa mit `relatime`)
    pub zugriff: Option<SystemTime>,
    /// Rechte wie `st_mode` (die unteren 12 Bits zählen)
    pub modus: u32,
    pub uid: u32,
    pub gid: u32,
    /// Wohin eine Verknüpfung zeigt, wie sie es schreibt
    pub ziel: Option<PathBuf>,
}

impl Eintrag {
    pub fn ist_ordner(&self) -> bool {
        self.art == Art::Ordner
    }

    /// Versteckt nach Unix-Brauch: Name beginnt mit einem Punkt.
    pub fn versteckt(&self) -> bool {
        self.name.starts_with('.')
    }

    /// Dateiendung ohne Punkt, klein geschrieben; leer bei Ordnern und Namen ohne Endung (auch „.bashrc“).
    pub fn endung(&self) -> String {
        if self.ist_ordner() {
            return String::new();
        }
        match self.name.rfind('.') {
            Some(0) | None => String::new(),
            Some(i) => self.name[i + 1..].to_lowercase(),
        }
    }

    /// Liest einen einzelnen Eintrag (folgt Verknüpfungen für Art, Größe und Datum).
    pub fn lesen(pfad: &Path) -> io::Result<Eintrag> {
        let eigen = fs::symlink_metadata(pfad)?;
        let name = pfad
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| pfad.to_string_lossy().into_owned());
        Ok(Self::bilden(name, pfad.to_path_buf(), eigen.file_type().is_symlink(), || Ok(eigen.clone())))
    }

    fn aus_verzeichnis(e: &DirEntry) -> Option<Eintrag> {
        let typ = e.file_type().ok()?;
        let name = e.file_name().to_string_lossy().into_owned();
        Some(Self::bilden(name, e.path(), typ.is_symlink(), || e.metadata()))
    }

    fn bilden(
        name: String,
        pfad: PathBuf,
        verknuepfung: bool,
        eigene_daten: impl FnOnce() -> io::Result<Metadata>,
    ) -> Eintrag {
        let daten = if verknuepfung { fs::metadata(&pfad) } else { eigene_daten() };
        let ziel_fehlt = verknuepfung && daten.is_err();
        let ziel = if verknuepfung && !crate::apfel::ist_verweis(&pfad) { fs::read_link(&pfad).ok() } else { None };
        // Ohne Ziel: die Angaben der Verknüpfung selbst
        let daten = daten.or_else(|_| fs::symlink_metadata(&pfad));
        let art = match &daten {
            Ok(d) if d.is_dir() && !ziel_fehlt => Art::Ordner,
            Ok(d) if d.is_file() && !ziel_fehlt => Art::Datei,
            _ => Art::Sonstiges,
        };
        let d = daten.as_ref().ok();
        Eintrag {
            name,
            pfad,
            art,
            groesse: if art == Art::Datei { d.map_or(0, Metadata::len) } else { 0 },
            geaendert: d.and_then(|d| d.modified().ok()),
            verknuepfung,
            ziel_fehlt,
            erstellt: d.and_then(|d| d.created().ok()),
            zugriff: d.and_then(|d| d.accessed().ok()),
            modus: d.map_or(0, MetadataExt::mode),
            uid: d.map_or(0, MetadataExt::uid),
            gid: d.map_or(0, MetadataExt::gid),
            ziel,
        }
    }
}

/// Liest alle Einträge eines Ordners, unsortiert. Einträge, die beim Lesen verschwinden, fehlen einfach.
pub fn ordner_lesen(ordner: &Path) -> io::Result<Vec<Eintrag>> {
    Ok(fs::read_dir(ordner)?
        .filter_map(Result::ok)
        .filter_map(|e| Eintrag::aus_verzeichnis(&e))
        .collect())
}

/// Bytes, die kein gültiges UTF-8 sind, stehen in der Kennung als U+10FE00 bis U+10FEFF (privater Bereich, wie in KDE)
const ROH: u32 = 0x10_FE00;

fn rohes_byte(c: char) -> Option<u8> {
    (c as u32).checked_sub(ROH).and_then(|n| u8::try_from(n).ok())
}

/// Der Pfad als Text für die Oberfläche, eindeutig: Gültiges UTF-8 bleibt, wie es ist, jedes andere Byte bekommt ein
/// eigenes Zeichen. Zwei verschiedene Dateien haben so nie denselben Text (mit Ersatzzeichen hießen „B\xE4r“ und
/// „B\xF6r“ gleich), und `aus_kennung` findet genau den Pfad wieder. Zum Lesen für Menschen ist `Eintrag::name` da.
pub fn kennung(pfad: &Path) -> String {
    let bytes = pfad.as_os_str().as_bytes();
    // 0xF4 beginnt jedes Zeichen ab U+100000
    if let Some(text) = pfad.to_str().filter(|_| !bytes.contains(&0xF4)) {
        return text.to_string();
    }
    let mut aus = String::with_capacity(bytes.len() + 8);
    let roh = |aus: &mut String, bytes: &[u8]| aus.extend(bytes.iter().filter_map(|b| char::from_u32(ROH + u32::from(*b))));
    for stueck in bytes.utf8_chunks() {
        for c in stueck.valid().chars() {
            // Steht eines dieser Zeichen selbst im Namen, wird auch es zerlegt: sonst wäre es nicht zu unterscheiden
            match rohes_byte(c) {
                Some(_) => roh(&mut aus, c.encode_utf8(&mut [0; 4]).as_bytes()),
                None => aus.push(c),
            }
        }
        roh(&mut aus, stueck.invalid());
    }
    aus
}

/// Der Pfad zu einer Kennung (Gegenstück zu `kennung`)
pub fn aus_kennung(text: &str) -> PathBuf {
    if !text.as_bytes().contains(&0xF4) {
        return PathBuf::from(text);
    }
    let mut bytes = Vec::with_capacity(text.len());
    for c in text.chars() {
        match rohes_byte(c) {
            Some(b) => bytes.push(b),
            None => bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    PathBuf::from(OsString::from_vec(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn kennung_ist_eindeutig_und_umkehrbar() {
        let pfad = |b: &[u8]| PathBuf::from(OsString::from_vec(b.to_vec()));
        assert_eq!(kennung(Path::new("/a/Übersicht 😀.txt")), "/a/Übersicht 😀.txt", "Gültiges bleibt lesbar");
        let namen: Vec<PathBuf> = vec![
            pfad(b"/a/B\xE4r.txt"),
            pfad(b"/a/B\xF6r.txt"),
            pfad("/a/B\u{fffd}r.txt".as_bytes()),
            // Das Ersatzzeichen selbst als (gültiger) Name, und halbe Zeichen
            pfad("/a/B\u{10fee4}r.txt".as_bytes()),
            pfad(b"/a/\xF4\x8F\xBB"),
            pfad(b"/a/\xC3"),
            pfad("/a/\u{10ffff}\u{100000}".as_bytes()),
        ];
        let kennungen: Vec<String> = namen.iter().map(|p| kennung(p)).collect();
        let verschieden: std::collections::HashSet<&String> = kennungen.iter().collect();
        assert_eq!(verschieden.len(), namen.len());
        for (n, k) in namen.iter().zip(&kennungen) {
            assert_eq!(&aus_kennung(k), n);
        }
    }

    #[test]
    fn liest_dateien_ordner_und_verknuepfungen() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("Übersicht – Ä.txt"), "hallo").unwrap();
        fs::create_dir(d.join("Unterordner")).unwrap();
        symlink(d.join("Unterordner"), d.join("zum Ordner")).unwrap();
        symlink(d.join("gibt es nicht"), d.join("kaputt")).unwrap();
        fs::write(d.join(".versteckt"), "").unwrap();

        let mut liste = ordner_lesen(d).unwrap();
        liste.sort_by(|a, b| a.name.cmp(&b.name));
        let namen: Vec<_> = liste.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(namen, [".versteckt", "Unterordner", "kaputt", "zum Ordner", "Übersicht – Ä.txt"]);

        let datei = &liste[4];
        assert_eq!((datei.art, datei.groesse, datei.verknuepfung), (Art::Datei, 5, false));
        assert_eq!(datei.endung(), "txt");
        assert!(datei.geaendert.is_some());

        let verkn = &liste[3];
        assert!(verkn.ist_ordner() && verkn.verknuepfung && !verkn.ziel_fehlt);

        let kaputt = &liste[2];
        assert_eq!((kaputt.art, kaputt.ziel_fehlt), (Art::Sonstiges, true));

        assert!(liste[0].versteckt());
        assert_eq!(liste[0].endung(), "");
        assert_eq!(liste[1].endung(), "");
    }

    #[test]
    fn rechte_besitzer_und_ziel() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("a.txt");
        fs::write(&datei, b"x").unwrap();
        fs::set_permissions(&datei, fs::Permissions::from_mode(0o640)).unwrap();
        symlink("a.txt", t.path().join("zu-a")).unwrap();
        symlink("fehlt", t.path().join("kaputt")).unwrap();

        let e = Eintrag::lesen(&datei).unwrap();
        assert_eq!(e.modus & 0o7777, 0o640);
        // SAFETY: getuid hat keine Vorbedingungen
        assert_eq!(e.uid, unsafe { libc::getuid() });
        assert!(e.zugriff.is_some());
        assert_eq!(e.ziel, None);

        let v = Eintrag::lesen(&t.path().join("zu-a")).unwrap();
        assert_eq!(v.ziel.as_deref(), Some(Path::new("a.txt")));
        assert_eq!((v.art, v.groesse, v.modus & 0o7777), (Art::Datei, 1, 0o640), "Angaben des Ziels");

        let k = Eintrag::lesen(&t.path().join("kaputt")).unwrap();
        assert!(k.ziel_fehlt);
        assert_eq!((k.art, k.ziel.as_deref()), (Art::Sonstiges, Some(Path::new("fehlt"))));
    }

    #[test]
    fn fehlender_ordner_ist_ein_fehler() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(ordner_lesen(&tmp.path().join("fehlt")).is_err());
    }

    #[test]
    fn einzelner_eintrag() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("Bericht 2026.TXT");
        fs::write(&p, "12345678").unwrap();
        let e = Eintrag::lesen(&p).unwrap();
        assert_eq!((e.name.as_str(), e.groesse, e.endung().as_str()), ("Bericht 2026.TXT", 8, "txt"));
    }
}
