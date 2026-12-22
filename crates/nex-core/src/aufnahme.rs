//! Wann ein Foto oder Film aufgenommen wurde, aus der Datei selbst. Gelesen wird nur, wo es steht (Kopf, Verzeichnis),
//! nie die ganze Datei: Von einer Karte oder einem Telefon dauerte das bei Tausenden Fotos und langen Filmen zu lange.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::drehen::{Speicher, Stellen, EXIF};

/// Jahr, Monat, Tag
pub type Tag = (i32, u32, u32);

/// So weit reicht der Anfang einer Datei, in dem nach Angaben gesucht wird
const ANFANG: usize = 256 * 1024;
/// Zwischen 1904 (dort beginnt die Uhr in Filmen) und 1970
const SEIT_1904: u64 = 2_082_844_800;

/// Das Aufnahmedatum; `None`, wenn keines darin steht. `geaendert`: das Änderungsdatum der Datei
pub fn datum(pfad: &Path, geaendert: SystemTime) -> Option<Tag> {
    let endung = pfad.extension().and_then(OsStr::to_str).unwrap_or("").to_lowercase();
    let mut datei = File::open(pfad).ok()?;
    let tag = match endung.as_str() {
        "jpg" | "jpeg" | "jpe" => aus_jpeg(&mut datei, 0),
        "heic" | "heif" | "hif" | "avif" => {
            let exif = exif::Reader::new().read_from_container(&mut BufReader::new(datei)).ok()?;
            let text = |t| match &exif.get_field(t, exif::In::PRIMARY)?.value {
                exif::Value::Ascii(v) => tag_aus(v.first()?),
                _ => None,
            };
            text(exif::Tag::DateTimeOriginal).or_else(|| text(exif::Tag::DateTime))
        }
        "mov" | "mp4" | "m4v" | "3gp" | "insv" | "360" => {
            let utc = UNIX_EPOCH + Duration::from_secs(aus_film(&mut datei)?);
            // Laut Vorschrift Weltzeit, aber viele Kameras schreiben ihre Ortszeit hinein. Passt das Dateidatum dazu,
            // stimmt das auf die Stunde; sonst wurde die Datei später angefasst.
            let abstand = utc.duration_since(geaendert).unwrap_or_else(|e| e.duration());
            Some(crate::serienname::ortsdatum(if abstand < Duration::from_secs(26 * 3600) { geaendert } else { utc }))
        }
        // Fujifilm: ein ganzes JPEG darin, seine Stelle steht im Kopf
        "raf" => {
            let kopf = datei.an(0, 92).filter(|k| k.starts_with(b"FUJIFILMCCD-RAW"))?;
            aus_jpeg(&mut datei, u64::from(u32::from_be_bytes([kopf[84], kopf[85], kopf[86], kopf[87]])))
        }
        // Canon: Kästen wie im Film, die Aufnahmedaten im Kasten CMT2
        "cr3" => {
            let b = anfang(&mut datei, 0)?;
            let i = b.windows(4).position(|w| w == b"CMT2")?;
            aus_tiff(&mut Speicher(&b[i + 4..]))
        }
        // Fast alle anderen Rohdaten sind TIFF, manche mit eigener Kennung
        "tif" | "tiff" | "dng" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "cr2" | "orf" | "rw2" | "raw" | "rwl" | "pef" | "srw"
        | "3fr" | "fff" | "iiq" | "erf" | "kdc" | "dcr" | "mos" | "mrw" => aus_tiff(&mut datei),
        _ => None,
    }?;
    let heuer = crate::serienname::ortsdatum(SystemTime::now()).0;
    // Eine nie gestellte Uhr schreibt 0000 oder Unsinn
    (tag.0 >= 1980 && tag.0 <= heuer + 1 && (1..=12).contains(&tag.1) && (1..=31).contains(&tag.2)).then_some(tag)
}

fn anfang(datei: &mut File, ab: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    datei.seek(SeekFrom::Start(ab)).ok()?;
    let mut b = Vec::new();
    datei.take(ANFANG as u64).read_to_end(&mut b).ok()?;
    Some(b)
}

/// „2024:06:01 14:03:22“
fn tag_aus(text: &[u8]) -> Option<Tag> {
    let zahl = |a: usize, b: usize| std::str::from_utf8(text.get(a..b)?).ok()?.parse::<u32>().ok();
    Some((zahl(0, 4)? as i32, zahl(5, 7)?, zahl(8, 10)?))
}

/// Aus den Aufnahmedaten eines JPEG, das bei `ab` beginnt; Abschnitt für Abschnitt, ohne den Inhalt der anderen
fn aus_jpeg(datei: &mut File, ab: u64) -> Option<Tag> {
    datei.an(ab, 2).filter(|k| k[..] == [0xff, 0xd8])?;
    let mut stelle = ab + 2;
    for _ in 0..200 {
        let k = datei.an(stelle, 10)?;
        if k[0] != 0xff || k[1] == 0xda {
            return None;
        }
        if k[1] == 0xff {
            stelle += 1;
            continue;
        }
        let l = u64::from(u16::from_be_bytes([k[2], k[3]]));
        if k[1] == 0xe1 && k[4..10] == *EXIF && l > 8 {
            return aus_tiff(&mut Speicher(&datei.an(stelle + 10, l as usize - 8)?));
        }
        stelle += l + 2;
    }
    None
}

/// Aus einem TIFF-Gerüst: DateTimeOriginal (im ersten Verzeichnis oder dem der Aufnahme), sonst DateTime
fn aus_tiff(d: &mut dyn Stellen) -> Option<Tag> {
    let kopf = d.an(0, 8)?;
    let klein = match &kopf[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let z16 = |b: &[u8]| if klein { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let z32 = |b: &[u8]| if klein { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
    let mut verzeichnis = |ab: u32| -> Option<Vec<(u16, u32)>> {
        let n = z16(&d.an(ab.into(), 2)?) as usize;
        let b = d.an(u64::from(ab) + 2, n.min(4096) * 12)?;
        Some(b.chunks_exact(12).map(|e| (z16(e), z32(&e[8..]))).collect())
    };
    let erstes = verzeichnis(z32(&kopf[4..]))?;
    let wert = |v: &[(u16, u32)], welcher: u16| v.iter().find(|e| e.0 == welcher).map(|e| e.1);
    let aufnahme = wert(&erstes, 0x8769).and_then(&mut verzeichnis).unwrap_or_default();
    let stellen = [wert(&aufnahme, 0x9003), wert(&erstes, 0x9003), wert(&erstes, 0x0132)];
    stellen.into_iter().flatten().find_map(|s| tag_aus(&d.an(s.into(), 10)?).filter(|t| t.0 > 0))
}

/// Sekunden seit 1970 (Weltzeit) aus dem Kopf eines Films. Der Kopf steht vor oder hinter den Bilddaten; dazwischen wird
/// gesprungen.
fn aus_film(datei: &mut File) -> Option<u64> {
    let ende = datei.metadata().ok()?.len();
    // (Inhalt ab, Ende) des Kastens `art` zwischen `ab` und `bis`
    let mut kasten = |art: &[u8; 4], mut ab: u64, bis: u64| -> Option<(u64, u64)> {
        for _ in 0..1000 {
            if ab + 8 > bis {
                return None;
            }
            let k = datei.an(ab, 8)?;
            let (kopf, l) = match u32::from_be_bytes([k[0], k[1], k[2], k[3]]) {
                0 => (8, bis - ab),
                1 => (16, u64::from_be_bytes(datei.an(ab + 8, 8)?.try_into().ok()?)),
                l => (8, u64::from(l)),
            };
            if l < kopf || l > bis - ab {
                return None;
            }
            if &k[4..] == art {
                return Some((ab + kopf, ab + l));
            }
            ab += l;
        }
        None
    };
    let (ab, bis) = kasten(b"moov", 0, ende)?;
    let (ab, _) = kasten(b"mvhd", ab, bis)?;
    let k = datei.an(ab, 12)?;
    let zeit = if k[0] == 1 {
        u64::from_be_bytes(k[4..12].try_into().ok()?)
    } else {
        u64::from(u32::from_be_bytes(k[4..8].try_into().ok()?))
    };
    // 0: nie gestellt
    zeit.checked_sub(SEIT_1904).filter(|&s| s > 0 && s < 1 << 40)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    fn z32(n: u32, klein: bool) -> [u8; 4] {
        if klein { n.to_le_bytes() } else { n.to_be_bytes() }
    }

    fn eintrag(b: &mut Vec<u8>, welcher: u16, art: u16, zahl: u32, wert: u32, klein: bool) {
        let z16 = |n: u16| if klein { n.to_le_bytes() } else { n.to_be_bytes() };
        b.extend([z16(welcher), z16(art)].concat());
        b.extend([z32(zahl, klein), z32(wert, klein)].concat());
    }

    /// Ein TIFF-Gerüst mit Datum im Verzeichnis der Aufnahme; `kennung` wie bei Olympus und Panasonic
    pub(crate) fn tiff(datum: &str, klein: bool, kennung: &[u8; 2]) -> Vec<u8> {
        let mut b = if klein { b"II".to_vec() } else { b"MM".to_vec() };
        b.extend_from_slice(kennung);
        b.extend(z32(8, klein));
        let eins: [u8; 2] = if klein { [1, 0] } else { [0, 1] };
        b.extend(eins);
        eintrag(&mut b, 0x8769, 4, 1, 26, klein);
        b.extend([0; 4]);
        b.extend(eins);
        eintrag(&mut b, 0x9003, 2, 20, 44, klein);
        b.extend([0; 4]);
        b.extend(datum.as_bytes());
        b.push(0);
        b
    }

    pub(crate) fn jpeg(datum: &str, bild: &[u8]) -> Vec<u8> {
        let t = tiff(datum, false, b"\0*");
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xe1];
        b.extend((t.len() as u16 + 8).to_be_bytes());
        b.extend(EXIF);
        b.extend(t);
        b.extend([0xff, 0xda, 0, 2]);
        b.extend(bild);
        b
    }

    fn kasten(art: &[u8; 4], inhalt: &[u8]) -> Vec<u8> {
        [&(inhalt.len() as u32 + 8).to_be_bytes()[..], art, inhalt].concat()
    }

    pub(crate) fn film(sekunden: u64, breit: bool) -> Vec<u8> {
        let mut m = vec![u8::from(breit), 0, 0, 0];
        if breit {
            m.extend((sekunden + SEIT_1904).to_be_bytes());
        } else {
            m.extend(((sekunden + SEIT_1904) as u32).to_be_bytes());
        }
        m.extend([0; 24]);
        // Bilddaten mit großer Länge davor, wie vom iPhone
        let gross = [&1u32.to_be_bytes()[..], b"mdat", &1016u64.to_be_bytes(), &[7; 1000]].concat();
        [kasten(b"ftyp", b"qt  "), gross, kasten(b"moov", &[kasten(b"udta", b"x"), kasten(b"mvhd", &m)].concat())].concat()
    }

    #[test]
    fn aus_allen_arten() {
        let t = tempfile::tempdir().unwrap();
        let lies = |name: &str, inhalt: Vec<u8>, zeit: SystemTime| {
            let p = t.path().join(name);
            fs::write(&p, inhalt).unwrap();
            datum(&p, zeit)
        };
        let jetzt = SystemTime::now();
        let d = "2024:06:01 14:03:22";
        let soll = Some((2024, 6, 1));
        assert_eq!(lies("a.JPG", jpeg(d, b"bild"), jetzt), soll);
        for (name, klein, kennung) in [("a.NEF", true, b"*\0"), ("a.dng", false, b"\0*"), ("a.orf", true, b"RO"), ("a.rw2", true, b"U\0")] {
            assert_eq!(lies(name, tiff(d, klein, kennung), jetzt), soll, "{name}");
        }
        let mut raf = b"FUJIFILMCCD-RAW 0201".to_vec();
        raf.resize(84, 0);
        raf.extend(100u32.to_be_bytes());
        raf.resize(100, 0);
        raf.extend(jpeg(d, b"bild"));
        assert_eq!(lies("a.raf", raf, jetzt), soll);
        let cr3 = [kasten(b"ftyp", b"crx "), kasten(b"moov", &kasten(b"CMT2", &tiff(d, true, b"*\0")))].concat();
        // CMT2 enthält das Verzeichnis der Aufnahme selbst; hier steht es eins tiefer, beides wird gefunden
        assert_eq!(lies("a.cr3", cr3, jetzt), soll);

        // Kein oder ein unsinniges Datum, Müll und Abgeschnittenes
        for falsch in ["0000:00:00 00:00:00", "2024:13:01 00:00:00", "9999:01:01 00:00:00", "    :  :     :  :  "] {
            assert_eq!(lies("b.jpg", jpeg(falsch, b""), jetzt), None, "{falsch}");
        }
        let ganz = jpeg(d, b"");
        for n in 0..ganz.len() - 4 {
            lies("c.jpg", ganz[..n].to_vec(), jetzt);
            lies("c.cr2", tiff(d, true, b"*\0")[..n.min(63)].to_vec(), jetzt);
        }
        assert_eq!(lies("d.xyz", jpeg(d, b""), jetzt), None);
    }

    #[test]
    fn filme() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.mov");
        let mittag = 1_717_243_200; // 01.06.2024 12:00 Weltzeit
        let zeit = |s: u64| UNIX_EPOCH + Duration::from_secs(s);
        for breit in [false, true] {
            fs::write(&p, film(mittag, breit)).unwrap();
            // Datei Monate später angefasst: das Datum aus dem Film
            assert_eq!(datum(&p, zeit(mittag + 90 * 86400)), Some((2024, 6, 1)));
            // Datei und Film passen zusammen: der Tag der Datei (dort steht die richtige Ortszeit)
            assert_eq!(datum(&p, zeit(mittag + 20 * 3600)), Some(crate::serienname::ortsdatum(zeit(mittag + 20 * 3600))));
        }
        let mut ohne = film(mittag, false);
        let i = ohne.windows(4).position(|w| w == b"mvhd").unwrap();
        ohne[i + 8..i + 12].fill(0);
        fs::write(&p, ohne).unwrap();
        assert_eq!(datum(&p, zeit(mittag)), None);
        let ganz = film(mittag, true);
        for n in (0..ganz.len()).step_by(7) {
            fs::write(&p, &ganz[..n]).unwrap();
            assert_eq!(datum(&p, zeit(mittag)), None);
        }
    }
}
