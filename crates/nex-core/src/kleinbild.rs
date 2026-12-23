//! Vorschaubilder von Netzlaufwerken, sparsam: Kameras und Telefone legen in den Kopf eines Fotos ein kleines Bild. Das
//! steht fast immer am Anfang der Datei; der Rest bleibt auf dem Server. Gelesen wird nur, was dafür nötig ist, und
//! höchstens `BUDGET`. Bilder, die selbst nicht größer sind als das, kommen ganz.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::drehen::{Speicher, Stellen, EXIF};

/// So viel eines Fotos liest nexplorer höchstens
pub const BUDGET: usize = 1024 * 1024;
/// Bis hierher liest es am Stück vom Anfang, in Schritten von `SCHRITT`
const ANFANG: usize = 256 * 1024;
const SCHRITT: usize = 64 * 1024;
/// Größer ist kein kleines Bild
const GROESSTES: u32 = 512 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Inhalt {
    /// Das kleine Bild aus dem Kopf, ein JPEG
    Klein {
        jpeg: Vec<u8>,
        /// Wie herum das Foto gehört (1 bis 8, wie in den Aufnahmedaten)
        ausrichtung: u16,
        /// Maße des Fotos, ungedreht; 0, wenn sie nicht zu finden waren
        breite: u32,
        hoehe: u32,
        /// Rohdaten: Die ändert kein Bildbearbeiter, das kleine Bild passt also immer
        roh: bool,
    },
    /// Eine ganze Bilddatei: diese selbst, oder bei HEIC und AVIF eine kleine, in der nur das kleine Bild steckt
    Ganz(Vec<u8>),
    /// Kein kleines Bild darin, und ganz ist es zu groß
    Nichts,
}

#[derive(Debug)]
pub struct Gelesen {
    pub inhalt: Inhalt,
    pub groesse: u64,
    /// Änderungszeit in Sekunden
    pub zeit: i64,
    /// So viele Bytes kamen vom Laufwerk
    pub gelesen: usize,
}

/// `None`, wenn sich die Datei nicht lesen lässt
pub fn lesen(pfad: &Path) -> Option<Gelesen> {
    // Eine Leitung (FIFO) hielte das Öffnen sonst an
    let datei = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(pfad).ok()?;
    let angaben = datei.metadata().ok().filter(|m| m.is_file())?;
    // Der Kern soll nicht vorauslesen: Was er auf Verdacht holt, geht auch über die Leitung
    // SAFETY: gilt nur für die offene Datei
    unsafe { libc::posix_fadvise(datei.as_raw_fd(), 0, 0, libc::POSIX_FADV_RANDOM) };
    let mut d = Sparsam { datei, puffer: Vec::new(), gelesen: 0, fehler: false };
    let endung = pfad.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut inhalt = suchen(&mut d, &endung).unwrap_or(Inhalt::Nichts);
    if inhalt == Inhalt::Nichts && angaben.len() <= BUDGET as u64 {
        inhalt = d.ganz(angaben.len() as usize).map_or(Inhalt::Nichts, Inhalt::Ganz);
    }
    // Abgerissen ist etwas anderes als „hat keines“
    if d.fehler && inhalt == Inhalt::Nichts {
        return None;
    }
    Some(Gelesen { inhalt, groesse: angaben.len(), zeit: angaben.mtime(), gelesen: d.gelesen })
}

/// Eine Datei, von der nur ein begrenzter Teil gelesen wird; ihr Anfang bleibt im Speicher
struct Sparsam {
    datei: File,
    puffer: Vec<u8>,
    gelesen: usize,
    fehler: bool,
}

impl Sparsam {
    fn holen(&mut self, ab: u64, laenge: usize) -> Option<Vec<u8>> {
        if self.gelesen + laenge > BUDGET {
            return None;
        }
        let mut b = Vec::with_capacity(laenge);
        let r = self.datei.seek(SeekFrom::Start(ab)).and_then(|_| (&self.datei).take(laenge as u64).read_to_end(&mut b));
        self.gelesen += b.len();
        self.fehler |= r.is_err();
        r.ok().map(|_| b)
    }

    /// Liest den Anfang weiter, bis `bis` Bytes da sind (oder die Datei zu Ende ist)
    fn vorne(&mut self, bis: usize) -> Option<()> {
        while self.puffer.len() < bis {
            let da = self.puffer.len();
            let mehr = self.holen(da as u64, SCHRITT.min(BUDGET - self.gelesen))?;
            if mehr.is_empty() {
                return None;
            }
            self.puffer.extend(mehr);
        }
        Some(())
    }

    fn ganz(&mut self, laenge: usize) -> Option<Vec<u8>> {
        // Was schon gelesen wurde, zählt hier nicht noch einmal
        self.gelesen = self.puffer.len();
        self.vorne(laenge)?;
        self.puffer.truncate(laenge);
        Some(std::mem::take(&mut self.puffer))
    }
}

impl Stellen for Sparsam {
    fn an(&mut self, ab: u64, laenge: usize) -> Option<Vec<u8>> {
        let bis = ab.checked_add(laenge as u64)?;
        if bis <= ANFANG as u64 {
            self.vorne(bis as usize)?;
            return Speicher(&self.puffer).an(ab, laenge);
        }
        self.holen(ab, laenge).filter(|b| b.len() == laenge)
    }
}

fn suchen(d: &mut Sparsam, endung: &str) -> Option<Inhalt> {
    match endung {
        "jpg" | "jpeg" | "jpe" => aus_jpeg(d, 0, false),
        // Fujifilm: ein ganzes JPEG darin, seine Stelle steht im Kopf
        "raf" => {
            let kopf = d.an(0, 92).filter(|k| k.starts_with(b"FUJIFILMCCD-RAW"))?;
            aus_jpeg(d, u64::from(u32::from_be_bytes([kopf[84], kopf[85], kopf[86], kopf[87]])), true)
        }
        // Canon: Kästen wie im Film, das kleine Bild im Kasten THMB, die Ausrichtung in CMT1
        "cr3" => {
            let _ = d.vorne(ANFANG);
            let b = &d.puffer;
            let kasten = |art: &[u8; 4]| b.windows(4).position(|w| w == art);
            let i = kasten(b"THMB")?;
            let laenge = u32::from_be_bytes(b.get(i.checked_sub(4)?..i)?.try_into().ok()?) as usize;
            let innen = b.get(i + 4..(i - 4).checked_add(laenge)?)?;
            let ab = innen.iter().take(32).zip(innen.iter().skip(1)).position(|(a, b)| (*a, *b) == (0xff, 0xd8))?;
            let jpeg = innen[ab..].to_vec();
            masse(&mut Speicher(&jpeg), 0)?;
            let kopf = kasten(b"CMT1").and_then(|i| tiff(&mut Speicher(&b[i + 4..])));
            let (ausrichtung, breite, hoehe) = kopf.map_or((1, 0, 0), |k| (k.ausrichtung, k.breite, k.hoehe));
            Some(Inhalt::Klein { jpeg, ausrichtung, breite, hoehe, roh: true })
        }
        "heic" | "heif" | "hif" | "avif" => heif(d).map(Inhalt::Ganz),
        // Fast alle anderen Rohdaten sind TIFF, manche mit eigener Kennung
        "tif" | "tiff" | "dng" | "nef" | "nrw" | "arw" | "srf" | "sr2" | "cr2" | "orf" | "rw2" | "raw" | "rwl" | "pef" | "srw"
        | "3fr" | "fff" | "iiq" | "erf" | "kdc" | "dcr" | "mos" => {
            let kopf = tiff(d)?;
            let jpeg = kopf.bilder.iter().find_map(|&(ab, l)| bild(d, ab, l))?;
            Some(Inhalt::Klein {
                jpeg,
                ausrichtung: kopf.ausrichtung,
                breite: kopf.breite,
                hoehe: kopf.hoehe,
                roh: !endung.starts_with("tif"),
            })
        }
        _ => None,
    }
}

/// Das kleine Bild aus den Aufnahmedaten eines JPEG, das bei `ab` beginnt
fn aus_jpeg(d: &mut dyn Stellen, ab: u64, roh: bool) -> Option<Inhalt> {
    let (mut exif, mut groesse) = (None, None);
    abschnitte(d, ab, |d, art, stelle, laenge| {
        if art == 0xe1 && exif.is_none() && laenge > 6 && d.an(stelle, 6).is_some_and(|k| k[..] == *EXIF) {
            exif = d.an(stelle + 6, laenge - 6);
            // Ohne Aufnahmedaten geht es nicht weiter
            return exif.is_some();
        }
        if rahmen(art) {
            groesse = d.an(stelle, 5);
            return false;
        }
        true
    });
    let exif = exif?;
    let kopf = tiff(&mut Speicher(&exif))?;
    let jpeg = kopf.bilder.iter().find_map(|&(ab, l)| bild(&mut Speicher(&exif), ab, l))?;
    let (breite, hoehe) = groesse.map_or((0, 0), |g| seiten(&g));
    Some(Inhalt::Klein { jpeg, ausrichtung: kopf.ausrichtung, breite, hoehe, roh })
}

/// Der Abschnitt mit den Maßen (SOF0 bis SOF2; die anderen, etwa verlustfreies JPEG in Rohdaten, zeigt niemand)
fn rahmen(art: u8) -> bool {
    matches!(art, 0xc0..=0xc2)
}

fn seiten(g: &[u8]) -> (u32, u32) {
    (u32::from(u16::from_be_bytes([g[3], g[4]])), u32::from(u16::from_be_bytes([g[1], g[2]])))
}

/// Geht durch die Abschnitte eines JPEG, bis die Bilddaten beginnen oder `je` (Art, Stelle und Länge des Inhalts)
/// genug hat
fn abschnitte(d: &mut dyn Stellen, ab: u64, mut je: impl FnMut(&mut dyn Stellen, u8, u64, usize) -> bool) -> Option<()> {
    d.an(ab, 2).filter(|k| k[..] == [0xff, 0xd8])?;
    let mut stelle = ab + 2;
    for _ in 0..200 {
        let k = d.an(stelle, 4)?;
        if k[0] != 0xff || k[1] == 0xda || k[1] == 0xd9 {
            return None;
        }
        if k[1] == 0xff {
            stelle += 1;
            continue;
        }
        let l = usize::from(u16::from_be_bytes([k[2], k[3]]));
        if l < 2 || !je(d, k[1], stelle + 4, l - 2) {
            return None;
        }
        stelle += l as u64 + 2;
    }
    None
}

/// Breite und Höhe eines JPEG, das bei `ab` beginnt
fn masse(d: &mut dyn Stellen, ab: u64) -> Option<(u32, u32)> {
    let mut aus = None;
    abschnitte(d, ab, |d, art, stelle, _| {
        if rahmen(art) {
            aus = d.an(stelle, 5).map(|g| seiten(&g)).filter(|m| m.0 > 0 && m.1 > 0);
        }
        // DHT, DAC und JPG liegen im selben Bereich, sind aber keine Maße
        !matches!(art, 0xc0..=0xcf) || matches!(art, 0xc4 | 0xc8 | 0xcc)
    });
    aus
}

/// Ein JPEG an dieser Stelle, wenn es eines ist, das sich zeigen lässt
fn bild(d: &mut dyn Stellen, ab: u32, laenge: u32) -> Option<Vec<u8>> {
    d.an(ab.into(), 2).filter(|k| k[..] == [0xff, 0xd8])?;
    let b = d.an(ab.into(), laenge as usize)?;
    masse(&mut Speicher(&b), 0)?;
    Some(b)
}

fn z16(b: &[u8], ab: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(ab..ab + 2)?.try_into().ok()?).into())
}

fn z32(b: &[u8], ab: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(ab..ab + 4)?.try_into().ok()?) as usize)
}

/// Die Kästen in `b` ab `ab`: Art, der ganze Kasten und wo darin sein Inhalt beginnt (alle hier haben kurze Köpfe)
fn kaesten(b: &[u8], mut ab: usize) -> Vec<([u8; 4], &[u8])> {
    let mut aus = Vec::new();
    while let Some(l) = z32(b, ab).filter(|l| *l >= 8) {
        let Some(k) = ab.checked_add(l).and_then(|bis| b.get(ab..bis)) else { break };
        aus.push(([k[4], k[5], k[6], k[7]], k));
        ab += l;
    }
    aus
}

fn kasten(art: &[u8; 4], teile: &[&[u8]]) -> Vec<u8> {
    let l = 8 + teile.iter().map(|t| t.len()).sum::<usize>();
    [&(l as u32).to_be_bytes()[..], art, &teile.concat()].concat()
}

/// HEIC und AVIF halten das kleine Bild als eigenes Bild in derselben Datei. Nur dieses kommt in eine neue, kleine Datei
/// mit denselben Angaben (Farben, Drehung), die Qt dann wie jede andere liest.
fn heif(d: &mut dyn Stellen) -> Option<Vec<u8>> {
    // Der Kasten „meta“ mit dem Verzeichnis, meist gleich hinter dem ersten
    let (mut ab, mut marke) = (0u64, None);
    let meta = loop {
        let k = d.an(ab, 8)?;
        let l = z32(&k, 0).filter(|l| (8..=ANFANG).contains(l))?;
        match &k[4..] {
            b"ftyp" => marke = d.an(ab, l),
            b"meta" => break d.an(ab, l)?,
            _ => {}
        }
        ab += l as u64;
    };
    let teile = kaesten(&meta, 12);
    let teil = |art: &[u8; 4]| teile.iter().find(|t| &t.0 == art).map(|t| t.1);
    // Nummern haben je nach Fassung zwei oder vier Bytes
    let nummer = |b: &[u8], ab: usize, breit: bool| if breit { z32(b, ab) } else { z16(b, ab) };

    let pitm = teil(b"pitm")?;
    let haupt = nummer(pitm, 12, pitm[8] > 0)?;
    let iref = teil(b"iref")?;
    let breit = *iref.get(8)? > 0;
    let w = if breit { 4 } else { 2 };
    let klein = kaesten(iref, 12).into_iter().filter(|k| &k.0 == b"thmb").find_map(|(_, k)| {
        let zahl = z16(k, 8 + w)?;
        (0..zahl).any(|i| nummer(k, 10 + w + i * w, breit) == Some(haupt)).then(|| nummer(k, 8, breit)).flatten()
    })?;
    let kurz = u16::try_from(klein).ok()?.to_be_bytes();

    let iinf = teil(b"iinf")?;
    let infe = kaesten(iinf, if *iinf.get(8)? == 0 { 14 } else { 16 })
        .into_iter()
        .find(|(art, k)| art == b"infe" && k.get(8) == Some(&2) && z16(k, 12) == Some(klein))?
        .1;
    let daten = heif_daten(d, teil(b"iloc")?, klein)?;

    // Welche Angaben zu welchem Bild gehören: (wichtig und Nummer) je Bild
    let iprp = kaesten(teil(b"iprp")?, 8);
    let ipco = iprp.iter().find(|k| &k.0 == b"ipco")?.1;
    let mut zu = [Vec::new(), Vec::new()];
    for (_, k) in iprp.iter().filter(|k| &k.0 == b"ipma") {
        let (breit, lang) = (*k.get(8)? > 0, *k.get(11)? & 1 == 1);
        let mut ab = 16;
        for _ in 0..z32(k, 12)? {
            let wer = nummer(k, ab, breit)?;
            ab += if breit { 4 } else { 2 };
            let zahl = usize::from(*k.get(ab)?);
            ab += 1;
            for _ in 0..zahl {
                let a = if lang { z16(k, ab)? } else { usize::from(*k.get(ab)?) };
                ab += 1 + usize::from(lang);
                // Immer in der langen Schreibweise
                let a = if lang { a } else { (a & 0x80) << 8 | (a & 0x7f) };
                for (liste, _) in zu.iter_mut().zip([haupt, klein]).filter(|(_, n)| *n == wer) {
                    liste.push(a);
                }
            }
        }
    }
    let angaben = kaesten(ipco, 8);
    let dreht = |a: &usize| angaben.get((a & 0x7fff).wrapping_sub(1)).is_some_and(|k| matches!(&k.0, b"irot" | b"imir"));
    let [vom_foto, mut eigene] = zu;
    // Manche schreiben die Drehung nur zum Foto
    if !eigene.iter().any(dreht) {
        eigene.extend(vom_foto.into_iter().filter(dreht));
    }
    let liste: Vec<u8> = eigene.iter().flat_map(|a| (*a as u16).to_be_bytes()).collect();
    let ipma = kasten(b"ipma", &[&[0, 0, 0, 1, 0, 0, 0, 1], &kurz, &[u8::try_from(eigene.len()).ok()?], &liste]);

    let marke = marke?;
    let bauen = |stelle: u32| {
        let iloc = kasten(b"iloc", &[&[0, 0, 0, 0, 0x44, 0, 0, 1], &kurz, &[0, 0, 0, 1], &stelle.to_be_bytes(),
                                     &(daten.len() as u32).to_be_bytes()]);
        kasten(b"meta", &[&[0; 4], teil(b"hdlr").unwrap_or_default(), &kasten(b"pitm", &[&[0; 4], &kurz]), &iloc,
                          &kasten(b"iinf", &[&[0, 0, 0, 0, 0, 1], infe]), &kasten(b"iprp", &[ipco, &ipma])])
    };
    let kopf = bauen((marke.len() + bauen(0).len() + 8) as u32);
    Some([marke, kopf, kasten(b"mdat", &[&daten])].concat())
}

/// Die Bytes des Bildes `welches`, nach dem Verzeichnis der Stellen (Kasten „iloc“)
fn heif_daten(d: &mut dyn Stellen, iloc: &[u8], welches: usize) -> Option<Vec<u8>> {
    let fassung = *iloc.get(8)?;
    let (l, b) = (*iloc.get(12)?, *iloc.get(13)?);
    let mut ab = 14;
    let mut zahl = |breite: usize| -> Option<u64> {
        let teil = iloc.get(ab..ab + breite).filter(|_| breite <= 8)?;
        ab += breite;
        Some(teil.iter().fold(0, |z, b| z << 8 | u64::from(*b)))
    };
    let nummer = if fassung < 2 { 2 } else { 4 };
    for _ in 0..zahl(nummer)? {
        let wer = zahl(nummer)?;
        // 0: in der Datei; alles andere kommt bei Bildern nicht vor
        let wie = if fassung > 0 { zahl(2)? & 15 } else { 0 };
        zahl(2)?;
        let anfang = zahl((b >> 4).into())?;
        let mut aus = Vec::new();
        for _ in 0..zahl(2)? {
            if fassung > 0 {
                zahl((b & 15).into())?;
            }
            let (stelle, laenge) = (zahl((l >> 4).into())?, zahl((l & 15).into())?);
            if wer == welches as u64 {
                if wie != 0 || aus.len() as u64 + laenge > GROESSTES.into() {
                    return None;
                }
                aus.extend(d.an(anfang.checked_add(stelle)?, laenge as usize)?);
            }
        }
        if wer == welches as u64 {
            return (!aus.is_empty()).then_some(aus);
        }
    }
    None
}

struct Kopf {
    ausrichtung: u16,
    breite: u32,
    hoehe: u32,
    /// Stelle und Länge der JPEGs darin, das größte zuerst
    bilder: Vec<(u32, u32)>,
}

/// Was ein TIFF-Gerüst (Aufnahmedaten, Rohdaten) an kleinen Bildern nennt
fn tiff(d: &mut dyn Stellen) -> Option<Kopf> {
    let kopf = d.an(0, 8)?;
    let klein = match &kopf[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let z16 = |b: &[u8]| if klein { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let z32 = |b: &[u8]| if klein { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
    let mut aus = Kopf { ausrichtung: 1, breite: 0, hoehe: 0, bilder: Vec::new() };
    let mut offen = vec![z32(&kopf[4..])];
    let mut nummer = 0;
    // Das erste Verzeichnis, die daran hängenden und die darunter; eine Kette im Kreis endet an der Zahl
    while nummer < 12 && nummer < offen.len() {
        let ab = offen[nummer];
        nummer += 1;
        let Some(n) = d.an(ab.into(), 2).map(|b| usize::from(z16(&b))).filter(|n| (1..=1000).contains(n)) else { continue };
        let Some(alles) = d.an(u64::from(ab) + 2, n * 12) else { continue };
        // Tag, Anzahl und der Wert (oder die Stelle, an der die Werte stehen)
        let eintraege: Vec<(u16, u32, u32)> = alles
            .chunks_exact(12)
            .map(|e| (z16(e), z32(&e[4..]), if z16(&e[2..]) == 3 { z16(&e[8..]).into() } else { z32(&e[8..]) }))
            .collect();
        let wert = |tag: u16| eintraege.iter().find(|e| e.0 == tag).map(|e| e.2);
        if nummer == 1 {
            aus.ausrichtung = wert(0x0112).filter(|a| (1..=8).contains(a)).unwrap_or(1) as u16;
        }
        if let (Some(b), Some(h)) = (wert(0x0100), wert(0x0101)) {
            if u64::from(b) * u64::from(h) > u64::from(aus.breite) * u64::from(aus.hoehe) {
                (aus.breite, aus.hoehe) = (b, h);
            }
        }
        if let (Some(ab), Some(l)) = (wert(0x0201), wert(0x0202)) {
            aus.bilder.push((ab, l));
        }
        // Als Streifen in einem Stück, mit JPEG gepackt
        let einzeln = |tag: u16| eintraege.iter().find(|e| e.0 == tag && e.1 == 1).map(|e| e.2);
        if let (Some(6 | 7), Some(ab), Some(l)) = (wert(0x0103), einzeln(0x0111), einzeln(0x0117)) {
            aus.bilder.push((ab, l));
        }
        if let Some(&(_, zahl, stelle)) = eintraege.iter().find(|e| e.0 == 0x014a) {
            if zahl == 1 {
                offen.push(stelle);
            } else if let Some(b) = d.an(stelle.into(), zahl.min(8) as usize * 4) {
                offen.extend(b.chunks_exact(4).map(z32));
            }
        }
        if let Some(weiter) = d.an(u64::from(ab) + 2 + n as u64 * 12, 4).map(|b| z32(&b)).filter(|w| *w > 0) {
            offen.push(weiter);
        }
    }
    aus.bilder.retain(|b| (100..=GROESSTES).contains(&b.1));
    aus.bilder.sort_by_key(|b| std::cmp::Reverse(b.1));
    aus.bilder.dedup();
    Some(aus)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Ein JPEG nach dem Gerüst: Maße und `fuellung` Bytes Bilddaten
    fn nackt(breite: u16, hoehe: u16, fuellung: usize) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xc0, 0, 11, 8];
        b.extend(hoehe.to_be_bytes());
        b.extend(breite.to_be_bytes());
        b.extend([1, 1, 0x11, 0, 0xff, 0xda, 0, 2]);
        b.extend(std::iter::repeat_n(7, fuellung));
        b.extend([0xff, 0xd9]);
        b
    }

    /// Ein TIFF-Gerüst: Ausrichtung und Maße im ersten Verzeichnis, `bild` im zweiten (`unten`: in einem darunter)
    fn geruest(bild: &[u8], ausrichtung: u16, klein: bool, unten: bool) -> Vec<u8> {
        let b16 = |z: u16| if klein { z.to_le_bytes() } else { z.to_be_bytes() };
        let b32 = |z: u32| if klein { z.to_le_bytes() } else { z.to_be_bytes() };
        let eintrag = |b: &mut Vec<u8>, tag: u16, art: u16, wert: u32| {
            b.extend(b16(tag));
            b.extend(b16(art));
            b.extend(b32(1));
            if art == 3 {
                b.extend(b16(wert as u16));
                b.extend([0, 0]);
            } else {
                b.extend(b32(wert));
            }
        };
        let mut b = if klein { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        b.extend(b32(8));
        // 4 Einträge ab 8, das zweite Verzeichnis dahinter bei 62
        b.extend(b16(4));
        eintrag(&mut b, 0x0100, 3, 6000);
        eintrag(&mut b, 0x0101, 3, 4000);
        eintrag(&mut b, 0x0112, 3, ausrichtung.into());
        eintrag(&mut b, if unten { 0x014a } else { 0x9999 }, 4, 62);
        b.extend(b32(if unten { 0 } else { 62 }));
        assert_eq!(b.len(), 62);
        b.extend(b16(2));
        eintrag(&mut b, 0x0201, 4, 92);
        eintrag(&mut b, 0x0202, 4, bild.len() as u32);
        b.extend(b32(0));
        assert_eq!(b.len(), 92);
        b.extend(bild);
        b
    }

    fn foto(tiff: &[u8], breite: u16, hoehe: u16, fuellung: usize) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xe1];
        b.extend((tiff.len() as u16 + 8).to_be_bytes());
        b.extend(EXIF);
        b.extend(tiff);
        b.extend(&nackt(breite, hoehe, fuellung)[2..]);
        b
    }

    fn lies(name: &str, inhalt: &[u8]) -> Gelesen {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join(name);
        fs::write(&p, inhalt).unwrap();
        lesen(&p).unwrap()
    }

    #[test]
    fn foto_mit_kleinem_bild_liest_nur_den_anfang() {
        let klein = nackt(160, 120, 5000);
        let gross = foto(&geruest(&klein, 6, false, false), 6000, 4000, 9_000_000);
        let g = lies("a.JPG", &gross);
        assert_eq!(g.inhalt, Inhalt::Klein { jpeg: klein, ausrichtung: 6, breite: 6000, hoehe: 4000, roh: false });
        assert_eq!(g.groesse, gross.len() as u64);
        assert!(g.gelesen <= SCHRITT, "{} Bytes gelesen", g.gelesen);
    }

    #[test]
    fn rohdaten() {
        let klein = nackt(160, 120, 3000);
        let soll = |a| Inhalt::Klein { jpeg: klein.clone(), ausrichtung: a, breite: 6000, hoehe: 4000, roh: true };
        for (name, le, unten) in [("a.cr2", true, false), ("a.NEF", false, true), ("a.dng", true, true)] {
            let mut b = geruest(&klein, 8, le, unten);
            b.extend(vec![1; 3_000_000]);
            let g = lies(name, &b);
            assert_eq!(g.inhalt, soll(8), "{name}");
            assert!(g.gelesen <= SCHRITT, "{name}: {}", g.gelesen);
        }
        let mut raf = b"FUJIFILMCCD-RAW 0201".to_vec();
        raf.resize(84, 0);
        raf.extend(148u32.to_be_bytes());
        raf.resize(148, 0);
        raf.extend(foto(&geruest(&klein, 1, true, false), 6000, 4000, 2_000_000));
        assert_eq!(lies("a.raf", &raf).inhalt, soll(1));
        let mut cr3 = kasten(b"ftyp", &[b"crx "]);
        cr3.extend(kasten(b"CMT1", &[&geruest(b"", 3, true, false)]));
        cr3.extend(kasten(b"THMB", &[&[0; 16], &klein]));
        cr3.extend(vec![1; 3_000_000]);
        assert_eq!(lies("a.cr3", &cr3).inhalt, soll(3));
    }

    /// Ein HEIC nach dem Gerüst: Bild 1 ist das Foto, Bild 2 das kleine; nur das Foto trägt die Drehung (Angabe 3)
    fn heic(klein: &[u8], weit: usize) -> Vec<u8> {
        let voll = |art, teile: &[&[u8]]| kasten(art, &[&[&[0u8; 4][..]], teile].concat());
        let infe = |n: u8| kasten(b"infe", &[&[2, 0, 0, 0, 0, n, 0, 0], b"hvc1", &[0]]);
        let ftyp = kasten(b"ftyp", &[b"heic", &[0; 4], b"mif1heic"]);
        let ipco = kasten(b"ipco", &[&kasten(b"ispe", &[&[1; 12]]), &kasten(b"hvcC", &[&[9; 30]]), &kasten(b"irot", &[&[3]])]);
        let ipma = voll(b"ipma", &[&[0, 0, 0, 2], &[0, 1, 2, 1, 0x83], &[0, 2, 2, 1, 0x82]]);
        let bauen = |ab: u32| {
            let iloc = voll(b"iloc", &[&[0x44, 0x40, 0, 2], &[0, 1, 0, 0], &ab.to_be_bytes(), &[0, 1], &[0; 4], &(weit as u32).to_be_bytes(),
                                       &[0, 2, 0, 0], &ab.to_be_bytes(), &[0, 1], &(weit as u32).to_be_bytes(), &(klein.len() as u32).to_be_bytes()]);
            voll(b"meta", &[&voll(b"hdlr", &[&[0; 4], b"pict", &[0; 13]]), &voll(b"pitm", &[&[0, 1]]), &iloc,
                            &voll(b"iinf", &[&[0, 2], &infe(1), &infe(2)]), &voll(b"iref", &[&kasten(b"thmb", &[&[0, 2, 0, 1, 0, 1]])]),
                            &kasten(b"iprp", &[&ipco, &ipma])])
        };
        let meta = bauen((ftyp.len() + bauen(0).len() + 8) as u32);
        [ftyp, meta, kasten(b"mdat", &[&vec![5; weit], klein])].concat()
    }

    #[test]
    fn heic_vom_iphone() {
        let klein = vec![0x42; 12_000];
        let foto = heic(&klein, 2_000_000);
        let g = lies("a.HEIC", &foto);
        assert!(g.gelesen < SCHRITT + klein.len() + 1, "{} Bytes gelesen", g.gelesen);
        let Inhalt::Ganz(neu) = g.inhalt else { panic!("nichts gefunden") };
        assert!(neu.len() < klein.len() + 1000);
        // Die neue Datei nennt das kleine Bild als ihr einziges, an der richtigen Stelle und mit der Drehung des Fotos
        let oben = kaesten(&neu, 0);
        assert_eq!(oben.iter().map(|k| &k.0).collect::<Vec<_>>(), [b"ftyp", b"meta", b"mdat"]);
        let meta = kaesten(oben[1].1, 12);
        let teil = |art: &[u8; 4]| meta.iter().find(|k| &k.0 == art).unwrap().1;
        assert_eq!(teil(b"pitm")[12..], [0, 2]);
        assert_eq!(heif_daten(&mut Speicher(&neu), teil(b"iloc"), 2).unwrap(), klein);
        let iprp = kaesten(teil(b"iprp"), 8);
        assert_eq!(iprp[1].1[12..], [0, 0, 0, 1, 0, 2, 3, 0, 1, 0x80, 2, 0x80, 3]);

        // Ohne kleines Bild und zu groß: nichts. Abgeschnitten: kein Absturz
        let i = foto.windows(4).position(|w| w == b"thmb").unwrap();
        let mut ohne = foto.clone();
        ohne[i..i + 4].copy_from_slice(b"dimg");
        assert_eq!(lies("a.heic", &ohne).inhalt, Inhalt::Nichts);
        let winzig = heic(&[1; 50], 20);
        for n in 0..winzig.len() {
            heif(&mut Speicher(&winzig[..n]));
            for wert in [0, 0x7f, 0xff] {
                let mut kaputt = winzig.clone();
                kaputt[n] = wert;
                heif(&mut Speicher(&kaputt));
            }
        }
    }

    #[test]
    fn ohne_kleines_bild() {
        // Klein genug: ganz
        let b = nackt(800, 600, 300_000);
        let g = lies("a.jpg", &b);
        assert_eq!((g.gelesen, g.inhalt), (b.len(), Inhalt::Ganz(b)));
        assert_eq!(lies("a.png", b"png").inhalt, Inhalt::Ganz(b"png".to_vec()));
        // Zu groß: nichts, und nicht zu Ende gelesen
        for name in ["a.jpg", "a.png", "a.heic", "a.nef"] {
            let g = lies(name, &nackt(6000, 4000, 5_000_000));
            assert_eq!(g.inhalt, Inhalt::Nichts, "{name}");
            assert!(g.gelesen <= ANFANG, "{name}: {}", g.gelesen);
        }
        // Verlustfreies JPEG (Rohdaten) ist kein kleines Bild
        let mut verlustfrei = nackt(160, 120, 3000);
        verlustfrei[3] = 0xc3;
        let mut b = geruest(&verlustfrei, 1, true, false);
        b.extend(vec![1; 3_000_000]);
        assert_eq!(lies("a.cr2", &b).inhalt, Inhalt::Nichts);
        assert!(lesen(Path::new("/gibt/es/nicht.jpg")).is_none());
        assert!(lesen(&std::env::temp_dir()).is_none());
    }

    #[test]
    fn muell_und_abgeschnittenes() {
        let ganz = foto(&geruest(&nackt(160, 120, 200), 1, true, true), 600, 400, 10);
        let t = tempfile::tempdir().unwrap();
        for n in 0..ganz.len() {
            for name in ["a.jpg", "a.raf", "a.cr3", "a.nef"] {
                let p = t.path().join(name);
                fs::write(&p, &ganz[..n]).unwrap();
                lesen(&p);
                fs::write(&p, &ganz[n..]).unwrap();
                lesen(&p);
            }
        }
        // Ein Verzeichnis, das auf sich selbst zeigt, und eine Länge weit über das Ende hinaus
        let mut kreis = geruest(&nackt(160, 120, 200), 1, true, false);
        kreis[88..92].copy_from_slice(&62u32.to_le_bytes());
        assert!(matches!(lies("a.nef", &kreis).inhalt, Inhalt::Klein { .. }));
        kreis[84..88].copy_from_slice(&400_000u32.to_le_bytes());
        assert!(matches!(lies("a.nef", &kreis).inhalt, Inhalt::Ganz(_)));
    }
}
