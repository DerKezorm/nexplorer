//! Fotos drehen, ohne dass sie schlechter werden.
//!
//! JPEG und TIFF: Nur die Angabe „so herum halten“ (EXIF Orientation) ändert sich, die Bilddaten bleiben Byte für Byte,
//! wie sie sind. Das geht bei jeder Bildgröße (jpegtran kann nur ganze Blöcke drehen und schneidet sonst ab), lässt
//! Aufnahmedaten, HDR-Zusätze und angehängte Filme in Ruhe und braucht kein Hilfsprogramm. Programme, die diese Angabe
//! übersehen, zeigen das Foto weiter wie vorher.
//!
//! PNG, WebP und BMP kennen die Angabe nicht oder kaum jemand liest sie: Dort schreibt Qt die Pixel gedreht und ohne
//! Verlust neu, liest sie zurück und vergleicht; das Original geht in den Papierkorb.
//!
//! Geschrieben wird immer erst unter einem Zwischennamen, geprüft und dann umbenannt.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::dateiop::{self, Bericht, Stand, Steuerung};
use crate::papierkorb::{self, ImPapierkorb, Weggelegt};
use crate::{merk, sprache, t, tf};

/// Eine Drehung über die Angabe in der Datei, mit dem, woran sie sich beim Rückgängigmachen wiedererkennen lässt
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drehung {
    pub pfad: PathBuf,
    /// Vierteldrehungen im Uhrzeigersinn, 1 bis 3
    pub viertel: u8,
    groesse: u64,
    zeit: (i64, i64),
}

/// Was die Oberfläche beisteuert (Qt): Pixel gedreht neu schreiben und nachsehen, ob es stimmt
pub struct Werkzeug<'a> {
    /// (quelle, ziel, format, viertel)
    pub schreiben: &'a dyn Fn(&Path, &Path, &str, u8) -> Result<(), String>,
    /// Zeigt `ziel` genau die Pixel von `quelle`, um `viertel` gedreht?
    pub gleich: &'a dyn Fn(&Path, &Path, u8) -> bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Art {
    Jpeg,
    Tiff,
    /// Pixel neu schreiben, in diesem Format; `daten`: es stehen Aufnahmedaten darin
    Neu { format: &'static str, daten: bool },
}

pub(crate) const EXIF: &[u8] = b"Exif\0\0";
const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const AUSRICHTUNG: u16 = 0x0112;
/// Mehr Einträge hat kein echtes Verzeichnis
const EINTRAEGE: usize = 4096;

/// Zwei Drehungen derselben Datei kurz nacheinander (zweimal auf den Knopf) dürfen sich nicht überholen
static EINS_NACH_DEM_ANDEREN: Mutex<()> = Mutex::new(());

/// Die Angabe nach `viertel` weiteren Vierteldrehungen im Uhrzeigersinn (1 bis 8, wie EXIF sie zählt; 2, 4, 5 und 7
/// sind gespiegelt)
pub fn weitergedreht(angabe: u16, viertel: u8) -> u16 {
    const UNGESPIEGELT: [u16; 4] = [1, 6, 3, 8];
    const GESPIEGELT: [u16; 4] = [2, 7, 4, 5];
    let kreis = if GESPIEGELT.contains(&angabe) { GESPIEGELT } else { UNGESPIEGELT };
    let stelle = kreis.iter().position(|&a| a == angabe).unwrap_or(0);
    kreis[(stelle + viertel as usize) % 4]
}

/// Dreht `quellen` um `viertel` Vierteldrehungen im Uhrzeigersinn. Gibt den Bericht, die Drehungen über die Angabe und
/// was dafür in den Papierkorb ging (`(alt, neu)`) zurück; `heim` ersetzt den Heim-Papierkorb (für Tests).
pub fn drehen(
    quellen: &[PathBuf],
    viertel: u8,
    werkzeug: &Werkzeug,
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> (Bericht, Vec<Drehung>, Vec<(Weggelegt, PathBuf)>) {
    let mut bericht = Bericht::default();
    let (mut gedreht, mut ersetzt) = (Vec::new(), Vec::new());
    let mut stand = Stand { dateien_gesamt: quellen.len() as u64, ..Stand::default() };
    let _allein = EINS_NACH_DEM_ANDEREN.lock().unwrap_or_else(|e| e.into_inner());
    for quelle in quellen {
        if steuerung.weiter().is_err() {
            bericht.abgebrochen = true;
            break;
        }
        stand.aktuell = quelle.clone();
        melden(&stand);
        // Hinter einer Verknüpfung dreht sich das Bild, auf das sie zeigt
        let ergebnis = fs::canonicalize(quelle).map_err(|e| dateiop::fehlertext(&e)).and_then(|echt| {
            match art(&echt)? {
                Art::Neu { format, daten } => {
                    neu_schreiben(&echt, format, daten, viertel, werkzeug, heim, steuerung).map(|w| ersetzt.push((w, echt)))
                }
                _ => angabe_drehen(&echt, viertel).map(|d| gedreht.push(d)),
            }
        });
        match ergebnis {
            Ok(()) => {
                bericht.quellen.push(quelle.clone());
                bericht.ziele.push(quelle.clone());
                bericht.erledigt += 1;
            }
            Err(text) => bericht.fehler.push(tf!("„{}“: {}", name(quelle), text)),
        }
        stand.dateien += 1;
        melden(&stand);
    }
    (bericht, gedreht, ersetzt)
}

/// Dreht zurück, was über die Angabe gedreht wurde. Gibt den Bericht, die Gegendrehungen und was nicht ging zurück.
pub fn zurueck(drehungen: &[Drehung], steuerung: &Steuerung) -> (Bericht, Vec<Drehung>, Vec<Drehung>) {
    let mut bericht = Bericht::default();
    let (mut gegen, mut rest) = (Vec::new(), Vec::new());
    let _allein = EINS_NACH_DEM_ANDEREN.lock().unwrap_or_else(|e| e.into_inner());
    for d in drehungen {
        if bericht.abgebrochen || steuerung.weiter().is_err() {
            bericht.abgebrochen = true;
            rest.push(d.clone());
            continue;
        }
        let ergebnis = match fs::metadata(&d.pfad) {
            Err(e) => Err(dateiop::fehlertext(&e)),
            // Inzwischen etwas anderes unter diesem Namen: nicht anfassen
            Ok(m) if (m.len(), (m.mtime(), m.mtime_nsec())) != (d.groesse, d.zeit) => {
                Err(t!("wurde inzwischen geändert").into())
            }
            Ok(_) => angabe_drehen(&d.pfad, 4 - d.viertel % 4).inspect_err(|_| rest.push(d.clone())),
        };
        match ergebnis {
            Ok(g) => {
                bericht.quellen.push(d.pfad.clone());
                bericht.ziele.push(d.pfad.clone());
                bericht.erledigt += 1;
                gegen.push(g);
            }
            Err(text) => bericht.fehler.push(tf!("„{}“: {}", name(&d.pfad), text)),
        }
    }
    (bericht, gegen, rest)
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

fn io_text(e: io::Error) -> String {
    dateiop::fehlertext(&e)
}

/// Was sich wie drehen lässt, nach dem Anfang der Datei (die Endung kann lügen); sonst ein Satz, warum nicht
fn art(pfad: &Path) -> Result<Art, String> {
    let mut datei = File::open(pfad).map_err(io_text)?;
    let mut kopf = [0u8; 32];
    let n = lesen_bis(&mut datei, &mut kopf).map_err(io_text)?;
    let kopf = &kopf[..n];
    let endung = pfad.extension().and_then(OsStr::to_str).unwrap_or("").to_lowercase();
    if kopf.starts_with(&[0xff, 0xd8, 0xff]) {
        return Ok(Art::Jpeg);
    }
    if kopf.starts_with(b"II*\0") || kopf.starts_with(b"MM\0*") {
        // Dasselbe Gerüst nehmen die meisten Kameras für ihre Rohdaten; die bleiben, wie sie aus der Kamera kamen
        return if matches!(endung.as_str(), "tif" | "tiff") { Ok(Art::Tiff) } else { Err(sprache::t(ROHDATEN).into()) };
    }
    if kopf.starts_with(b"\x89PNG\r\n\x1a\n") {
        let (bewegt, daten) = png_abschnitte(&mut datei).map_err(io_text)?;
        return if bewegt { Err(sprache::t(BEWEGT).into()) } else { Ok(Art::Neu { format: "png", daten }) };
    }
    if kopf.starts_with(b"RIFF") && kopf.get(8..12) == Some(b"WEBP") {
        // Erweiterter Kopf: Bit 1 bewegt, Bit 2 XMP, Bit 3 EXIF
        let merkmale = if kopf.get(12..16) == Some(b"VP8X") { kopf.get(20).copied().unwrap_or(0) } else { 0 };
        if merkmale & 0x02 != 0 {
            return Err(sprache::t(BEWEGT).into());
        }
        return Ok(Art::Neu { format: "webp", daten: merkmale & 0x0c != 0 });
    }
    if kopf.starts_with(b"BM") && endung == "bmp" {
        return Ok(Art::Neu { format: "bmp", daten: false });
    }
    if kopf.get(4..8) == Some(b"ftyp") {
        return Err(match kopf.get(8..12) {
            Some(b"crx ") => sprache::t(ROHDATEN).into(),
            _ => t!("HEIC und AVIF kann nexplorer nicht ohne Verlust drehen. Wandle das Bild erst in JPEG um.").into(),
        });
    }
    if kopf.starts_with(b"GIF8") {
        return Err(t!("GIF kann nexplorer nicht drehen.").into());
    }
    if RAW.contains(&endung.as_str()) {
        return Err(sprache::t(ROHDATEN).into());
    }
    Err(t!("Dieses Bildformat kann nexplorer nicht drehen.").into())
}

const ROHDATEN: &str = merk!("RAW-Fotos dreht nexplorer nicht, sie bleiben, wie sie aus der Kamera kamen.");
const BEWEGT: &str = merk!("Bewegte Bilder kann nexplorer nicht drehen.");
const RAW: [&str; 14] = ["cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "dng", "x3f"];

/// Ob ein PNG bewegt ist (acTL) und ob Aufnahmedaten darin stehen (eXIf, XMP)
fn png_abschnitte(datei: &mut File) -> io::Result<(bool, bool)> {
    datei.seek(SeekFrom::Start(8))?;
    let (mut bewegt, mut daten) = (false, false);
    // Jeder Abschnitt: Länge, Art, Inhalt, Prüfsumme
    for _ in 0..100_000 {
        let mut kopf = [0u8; 8];
        if lesen_bis(datei, &mut kopf)? < 8 || &kopf[4..] == b"IEND" {
            break;
        }
        let laenge = u32::from_be_bytes([kopf[0], kopf[1], kopf[2], kopf[3]]) as i64;
        let mut gelesen = 0;
        match &kopf[4..] {
            b"acTL" => bewegt = true,
            b"eXIf" => daten = true,
            b"iTXt" => {
                let mut anfang = [0u8; 17];
                gelesen = lesen_bis(datei, &mut anfang[..(laenge.min(17)) as usize])? as i64;
                daten |= anfang.starts_with(b"XML:com.adobe.xmp");
            }
            _ => {}
        }
        datei.seek(SeekFrom::Current(laenge - gelesen + 4))?;
    }
    Ok((bewegt, daten))
}

fn lesen_bis(datei: &mut impl Read, puffer: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < puffer.len() {
        match datei.read(&mut puffer[n..]) {
            Ok(0) => break,
            Ok(m) => n += m,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

// ---- Die Angabe in der Datei ändern ----

/// Woraus die neue Datei besteht: Stücke der alten und Neues dazwischen
#[derive(Debug)]
enum Stueck {
    Alt { ab: u64, laenge: u64 },
    Neu(Vec<u8>),
}

fn angabe_drehen(pfad: &Path, viertel: u8) -> Result<Drehung, String> {
    let mut quelle = File::open(pfad).map_err(io_text)?;
    let vorher = quelle.metadata().map_err(io_text)?;
    let stuecke = match art(pfad)? {
        Art::Jpeg => jpeg_plan(&mut quelle, vorher.len(), viertel)?,
        Art::Tiff => tiff_plan(&mut quelle, vorher.len(), viertel)?,
        Art::Neu { .. } => return Err(t!("wurde inzwischen geändert").into()),
    };
    let zwischen = zwischenname(pfad, None);
    let ergebnis = (|| {
        let mut ziel = File::options().read(true).write(true).create_new(true).mode(0o600).open(&zwischen).map_err(io_text)?;
        zusammensetzen(&mut quelle, &mut ziel, &stuecke).map_err(io_text)?;
        ziel.sync_all().map_err(io_text)?;
        if !stimmt(&mut quelle, &mut ziel, &stuecke).map_err(io_text)? {
            return Err(t!("Beim Schreiben ging etwas schief, das Foto bleibt, wie es war.").to_string());
        }
        uebernehmen(&quelle, &ziel, &vorher).map_err(io_text)?;
        // Hat es inzwischen jemand anders geändert, gilt das
        let jetzt = fs::metadata(pfad).map_err(io_text)?;
        if (jetzt.ino(), jetzt.len(), jetzt.mtime(), jetzt.mtime_nsec())
            != (vorher.ino(), vorher.len(), vorher.mtime(), vorher.mtime_nsec())
        {
            return Err(t!("wurde inzwischen geändert").to_string());
        }
        fs::rename(&zwischen, pfad).map_err(io_text)?;
        let m = ziel.metadata().map_err(io_text)?;
        Ok(Drehung { pfad: pfad.to_path_buf(), viertel: viertel % 4, groesse: m.len(), zeit: (m.mtime(), m.mtime_nsec()) })
    })();
    if ergebnis.is_err() {
        let _ = fs::remove_file(&zwischen);
    }
    ergebnis
}

fn zwischenname(pfad: &Path, endung: Option<&str>) -> PathBuf {
    let ordner = pfad.parent().unwrap_or(Path::new("/"));
    let endung = endung.map(|e| format!(".{e}")).unwrap_or_default();
    ordner.join(crate::teile::versteckt(name(pfad).as_ref(), &format!(".nexplorer-{}{endung}", std::process::id())))
}

/// Datum, Schlagworte und Rechte wie beim Original
fn uebernehmen(quelle: &File, ziel: &File, daten: &fs::Metadata) -> io::Result<()> {
    crate::schlagworte::alles_uebertragen(quelle, ziel, daten.permissions().mode())?;
    ziel.set_modified(daten.modified()?)
}

fn zusammensetzen(quelle: &mut File, ziel: &mut File, stuecke: &[Stueck]) -> io::Result<()> {
    for s in stuecke {
        match s {
            Stueck::Neu(bytes) => ziel.write_all(bytes)?,
            Stueck::Alt { ab, laenge } => {
                quelle.seek(SeekFrom::Start(*ab))?;
                if io::copy(&mut Read::take(&mut *quelle, *laenge), ziel)? != *laenge {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
        }
    }
    Ok(())
}

/// Liest das Ergebnis zurück und vergleicht es Stück für Stück mit dem, was es sein soll
fn stimmt(quelle: &mut File, ziel: &mut File, stuecke: &[Stueck]) -> io::Result<bool> {
    ziel.seek(SeekFrom::Start(0))?;
    let (mut a, mut b) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    for s in stuecke {
        match s {
            Stueck::Neu(bytes) => {
                let mut da = vec![0u8; bytes.len()];
                if lesen_bis(ziel, &mut da)? != da.len() || da != *bytes {
                    return Ok(false);
                }
            }
            Stueck::Alt { ab, laenge } => {
                quelle.seek(SeekFrom::Start(*ab))?;
                let mut rest = *laenge;
                while rest > 0 {
                    let n = rest.min(a.len() as u64) as usize;
                    if lesen_bis(quelle, &mut a[..n])? != n || lesen_bis(ziel, &mut b[..n])? != n || a[..n] != b[..n] {
                        return Ok(false);
                    }
                    rest -= n as u64;
                }
            }
        }
    }
    Ok(ziel.read(&mut [0u8; 1])? == 0)
}

const KAPUTT: &str =
    merk!("Das Foto ist beschädigt oder ungewöhnlich aufgebaut, nexplorer lässt es, wie es ist.");

fn jpeg_plan(datei: &mut File, laenge: u64, viertel: u8) -> Result<Vec<Stueck>, String> {
    let kaputt = |_| sprache::t(KAPUTT).to_string();
    // Die Abschnitte bis zu den Bilddaten: (Kennung, Stelle des FF, Länge samt Kennung)
    let mut abschnitte: Vec<(u8, u64, u64)> = Vec::new();
    let mut stelle = 2u64;
    loop {
        datei.seek(SeekFrom::Start(stelle)).map_err(kaputt)?;
        let mut k = [0u8; 4];
        datei.read_exact(&mut k).map_err(kaputt)?;
        if k[0] != 0xff {
            return Err(sprache::t(KAPUTT).into());
        }
        // Füllbytes vor der Kennung sind erlaubt
        if k[1] == 0xff {
            stelle += 1;
            continue;
        }
        if k[1] == 0xda {
            break;
        }
        let l = u64::from(u16::from_be_bytes([k[2], k[3]])) + 2;
        if l < 4 || stelle + l > laenge || abschnitte.len() > 10_000 || matches!(k[1], 0x00 | 0x01 | 0xd0..=0xd9) {
            return Err(sprache::t(KAPUTT).into());
        }
        abschnitte.push((k[1], stelle, l));
        stelle += l;
    }
    let mut inhalt = |ab: u64, l: u64| -> Result<Vec<u8>, String> {
        let mut b = vec![0u8; l as usize];
        datei.seek(SeekFrom::Start(ab)).map_err(kaputt)?;
        datei.read_exact(&mut b).map_err(kaputt)?;
        Ok(b)
    };

    // (Stelle, wie viel davon ersetzt wird, wodurch)
    let mut eingriffe: Vec<(u64, u64, Vec<u8>)> = Vec::new();
    let (mut neu, mut xmp, mut mpf) = (None, Vec::new(), None);
    for &(kennung, ab, l) in &abschnitte {
        if kennung == 0xe2 && mpf.is_none() && l >= 8 && inhalt(ab + 4, 4)? == b"MPF\0" {
            mpf = Some(ab);
        }
        if kennung != 0xe1 {
            continue;
        }
        let b = inhalt(ab + 4, l - 4)?;
        if b.starts_with(EXIF) && neu.is_none() {
            let mut tiff = b[EXIF.len()..].to_vec();
            let (aenderungen, angabe) = verzeichnis_aendern(&mut Speicher(&tiff), tiff.len() as u64, viertel)?;
            for (o, bytes) in aenderungen {
                let o = o as usize;
                tiff.resize(tiff.len().max(o + bytes.len()), 0);
                tiff[o..o + bytes.len()].copy_from_slice(&bytes);
            }
            eingriffe.push((ab, l, app1(EXIF, &tiff)?));
            neu = Some(angabe);
        } else if b.starts_with(XMP) {
            xmp.push((ab + 4, b));
        }
    }
    let angabe = neu.unwrap_or_else(|| weitergedreht(1, viertel));
    if neu.is_none() {
        // Noch gar keine Aufnahmedaten: ein Abschnitt nur mit der Angabe, hinter dem JFIF-Kopf
        let hinter = abschnitte.iter().take_while(|a| a.0 == 0xe0).last().map_or(2, |a| a.1 + a.2);
        let mut tiff = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        tiff.extend_from_slice(&u32::from(angabe).to_le_bytes());
        tiff.extend_from_slice(&[0; 4]);
        eingriffe.push((hinter, 0, app1(EXIF, &tiff)?));
    }
    // Dieselbe Angabe kann noch einmal im XMP stehen; manche Programme lesen nur die
    for (ab, b) in xmp {
        for muster in [&b"tiff:Orientation=\""[..], b"tiff:Orientation='", b"<tiff:Orientation>"] {
            for i in 0..b.len().saturating_sub(muster.len() + 1) {
                let (ziffer, danach) = (b[i + muster.len()], b[i + muster.len() + 1]);
                if b[i..].starts_with(muster) && (b'1'..=b'8').contains(&ziffer) && !danach.is_ascii_digit() {
                    eingriffe.push((ab + (i + muster.len()) as u64, 1, vec![b'0' + angabe as u8]));
                }
            }
        }
    }
    // Der Bildkatalog (MPF) zählt ab seiner eigenen Stelle: Davor darf etwas wachsen, dahinter nicht
    if let Some(m) = mpf {
        if eingriffe.iter().any(|(ab, l, n)| *ab > m && *l != n.len() as u64) {
            return Err(sprache::t(KAPUTT).into());
        }
    }
    Ok(einsetzen(eingriffe, laenge))
}

/// Ein Abschnitt APP1 mit Kennung und Länge
fn app1(kopf: &[u8], inhalt: &[u8]) -> Result<Vec<u8>, String> {
    let l = u16::try_from(kopf.len() + inhalt.len() + 2)
        .map_err(|_| t!("In den Aufnahmedaten dieses Fotos ist kein Platz mehr für die Drehung.").to_string())?;
    let mut b = vec![0xff, 0xe1];
    b.extend_from_slice(&l.to_be_bytes());
    b.extend_from_slice(kopf);
    b.extend_from_slice(inhalt);
    Ok(b)
}

/// Die Stücke der neuen Datei aus der alten und den Eingriffen
fn einsetzen(mut eingriffe: Vec<(u64, u64, Vec<u8>)>, laenge: u64) -> Vec<Stueck> {
    eingriffe.sort_by_key(|e| e.0);
    let (mut stuecke, mut ab) = (Vec::new(), 0);
    for (stelle, weg, bytes) in eingriffe {
        if stelle > ab {
            stuecke.push(Stueck::Alt { ab, laenge: stelle - ab });
        }
        stuecke.push(Stueck::Neu(bytes));
        ab = stelle + weg;
    }
    if laenge > ab {
        stuecke.push(Stueck::Alt { ab, laenge: laenge - ab });
    }
    stuecke
}

fn tiff_plan(datei: &mut File, laenge: u64, viertel: u8) -> Result<Vec<Stueck>, String> {
    let (aenderungen, _) = verzeichnis_aendern(datei, laenge, viertel)?;
    let eingriffe = aenderungen
        .into_iter()
        .map(|(ab, bytes)| {
            let weg = (bytes.len() as u64).min(laenge.saturating_sub(ab));
            (ab, weg, bytes)
        })
        .collect();
    Ok(einsetzen(eingriffe, laenge))
}

/// Liest an einer Stelle, aus einer Datei oder aus dem Speicher
pub(crate) trait Stellen {
    fn an(&mut self, ab: u64, laenge: usize) -> Option<Vec<u8>>;
}

pub(crate) struct Speicher<'a>(pub &'a [u8]);

impl Stellen for Speicher<'_> {
    fn an(&mut self, ab: u64, laenge: usize) -> Option<Vec<u8>> {
        let ab = usize::try_from(ab).ok()?;
        self.0.get(ab..ab.checked_add(laenge)?).map(<[u8]>::to_vec)
    }
}

impl Stellen for File {
    fn an(&mut self, ab: u64, laenge: usize) -> Option<Vec<u8>> {
        let mut b = vec![0u8; laenge];
        self.seek(SeekFrom::Start(ab)).ok()?;
        self.read_exact(&mut b).ok()?;
        Some(b)
    }
}

/// Was sich in einem TIFF-Gerüst der Länge `laenge` ändern muss, damit das Bild um `viertel` weitergedreht ist: Stellen
/// und neue Bytes (auch hinter dem Ende, dann wächst es), dazu die neue Angabe. Nur diese Angabe ändert sich; alles
/// andere bleibt an seiner Stelle, weil Kameras in ihren eigenen Daten auf feste Stellen verweisen.
#[allow(clippy::type_complexity)]
fn verzeichnis_aendern(d: &mut dyn Stellen, laenge: u64, viertel: u8) -> Result<(Vec<(u64, Vec<u8>)>, u16), String> {
    let kaputt = || sprache::t(KAPUTT).to_string();
    let kopf = d.an(0, 8).ok_or_else(kaputt)?;
    let klein = match &kopf[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return Err(kaputt()),
    };
    let z16 = |b: &[u8]| if klein { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) };
    let z32 = |b: &[u8]| if klein { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) };
    let b16 = |z: u16| if klein { z.to_le_bytes() } else { z.to_be_bytes() };
    let b32 = |z: u32| if klein { z.to_le_bytes() } else { z.to_be_bytes() };
    // (Einträge je 12 Bytes, Stelle des nächsten Verzeichnisses)
    let mut verzeichnis = |ab: u64| -> Option<(Vec<u8>, u32)> {
        let n = z16(&d.an(ab, 2)?) as usize;
        if n == 0 || n > EINTRAEGE {
            return None;
        }
        let alles = d.an(ab + 2, n * 12 + 4)?;
        Some((alles[..n * 12].to_vec(), z32(&alles[n * 12..])))
    };
    // Die Einträge mit der Angabe: Stelle ihres Werts und was darin steht
    let angaben = |ab: u64, eintraege: &[u8]| -> Result<Vec<(u64, u16)>, String> {
        let mut gefunden = Vec::new();
        for (i, e) in eintraege.chunks_exact(12).enumerate() {
            if z16(e) == AUSRICHTUNG {
                if z16(&e[2..]) != 3 || z32(&e[4..]) != 1 {
                    return Err(sprache::t(KAPUTT).into());
                }
                gefunden.push((ab + 2 + i as u64 * 12 + 8, z16(&e[8..])));
            }
        }
        Ok(gefunden)
    };

    let erstes = u64::from(z32(&kopf[4..]));
    let (eintraege, naechstes) = verzeichnis(erstes).ok_or_else(kaputt)?;
    let mut aenderungen: Vec<(u64, Vec<u8>)> = Vec::new();
    let da = angaben(erstes, &eintraege)?;
    let neu = weitergedreht(da.first().map_or(1, |a| a.1), viertel);
    if da.is_empty() {
        // Das Verzeichnis zieht mit einem Eintrag mehr ans Ende um (auf gerader Stelle); die Einträge sind sortiert
        let ende = laenge + laenge % 2;
        let mut alle: Vec<&[u8]> = eintraege.chunks_exact(12).collect();
        let mut eintrag = [b16(AUSRICHTUNG), b16(3)].concat();
        eintrag.extend_from_slice(&b32(1));
        eintrag.extend_from_slice(&b16(neu));
        eintrag.extend_from_slice(&[0, 0]);
        alle.insert(alle.partition_point(|e| z16(e) < AUSRICHTUNG), &eintrag);
        let mut block = vec![0u8; (ende - laenge) as usize];
        block.extend_from_slice(&b16(alle.len() as u16));
        block.extend_from_slice(&alle.concat());
        block.extend_from_slice(&b32(naechstes));
        let ende = u32::try_from(ende).map_err(|_| t!("Das Bild ist zu groß.").to_string())?;
        aenderungen.push((4, b32(ende).to_vec()));
        aenderungen.push((laenge, block));
    } else {
        aenderungen.extend(da.iter().map(|&(stelle, _)| (stelle, b16(neu).to_vec())));
    }
    // Das kleine Vorschaubild darin kann seine eigene Angabe haben
    if naechstes != 0 {
        if let Some((e, _)) = verzeichnis(u64::from(naechstes)) {
            for (stelle, alt) in angaben(u64::from(naechstes), &e).unwrap_or_default() {
                aenderungen.push((stelle, b16(weitergedreht(alt, viertel)).to_vec()));
            }
        }
    }
    Ok((aenderungen, neu))
}

// ---- Pixel neu schreiben ----

fn neu_schreiben(
    pfad: &Path,
    format: &str,
    daten: bool,
    viertel: u8,
    werkzeug: &Werkzeug,
    heim: Option<&Path>,
    steuerung: &Steuerung,
) -> Result<Weggelegt, String> {
    if daten && !crate::bildwandel::exiv2_da() {
        return Err(t!("Damit die Aufnahmedaten erhalten bleiben, braucht nexplorer das Programm exiv2.").into());
    }
    let quelle = File::open(pfad).map_err(io_text)?;
    let vorher = quelle.metadata().map_err(io_text)?;
    let zwischen = zwischenname(pfad, Some(format));
    let ergebnis = (|| {
        // Bis die Rechte des Originals darauf sind, liest es sonst niemand
        File::options().write(true).create_new(true).mode(0o600).open(&zwischen).map_err(io_text)?;
        (werkzeug.schreiben)(pfad, &zwischen, format, viertel)?;
        if daten {
            crate::bildwandel::metadaten_mitnehmen(pfad, &zwischen);
        }
        if !(werkzeug.gleich)(pfad, &zwischen, viertel) {
            return Err(t!("Das Bild lässt sich nicht ohne Verlust drehen, es bleibt, wie es war.").to_string());
        }
        let ziel = File::options().write(true).open(&zwischen).map_err(io_text)?;
        ziel.sync_all().map_err(io_text)?;
        uebernehmen(&quelle, &ziel, &vorher).map_err(io_text)?;
        let weg = papierkorb::weglegen(pfad, heim, steuerung, &mut |_| {}).map_err(io_text)?;
        dateiop::umbenennen_sicher(&zwischen, pfad).map_err(|e| {
            // Das Original wieder an seinen Platz
            let eintrag = ImPapierkorb {
                name: pfad.file_name().unwrap_or_default().to_os_string(),
                herkunft: weg.herkunft.clone(),
                geloescht: None,
                datei: weg.im_papierkorb.clone(),
                info: weg.info.clone(),
            };
            match papierkorb::zuruecklegen(&eintrag) {
                Ok(_) => io_text(e),
                Err(_) => tf!("{} Das Original liegt im Papierkorb.", io_text(e)),
            }
        })?;
        Ok(weg)
    })();
    if ergebnis.is_err() {
        let _ = fs::remove_file(&zwischen);
    }
    ergebnis
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::experimental::Writer;
    use exif::{Field, In, Reader, Tag, Value};

    /// Ein JPEG ohne echtes Bild: Kopf, was dazwischen steht, Tabelle, Bilddaten, Anhang
    fn jpeg(dazwischen: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16];
        b.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        b.extend(dazwischen.concat());
        b.extend_from_slice(&[0xff, 0xdb, 0, 5, 1, 2, 3, 0xff, 0xda, 0, 4, 9, 9]);
        b.extend((0..300_000u32).map(|i| (i * 7 % 251) as u8));
        b.extend_from_slice(b"\xff\xd9 und ein angehaengter Film");
        b
    }

    fn feld(tag: Tag, ifd_num: In, value: Value) -> Field {
        Field { tag, ifd_num, value }
    }

    fn aufnahmedaten(ausrichtung: Option<u16>, klein: bool) -> Vec<u8> {
        let text = |t: &str| Value::Ascii(vec![t.as_bytes().to_vec()]);
        let mut felder = vec![
            feld(Tag::Make, In::PRIMARY, text("Canon")),
            feld(Tag::Software, In::PRIMARY, text("Eine laengere Angabe, die ausserhalb steht")),
            feld(Tag::DateTimeOriginal, In::PRIMARY, text("2024:06:01 14:03:22")),
            feld(Tag::MakerNote, In::PRIMARY, Value::Undefined((0..200).collect(), 0)),
        ];
        felder.extend(ausrichtung.map(|a| feld(Tag::Orientation, In::PRIMARY, Value::Short(vec![a]))));
        let mut w = Writer::new();
        felder.iter().for_each(|f| w.push_field(f));
        let mut aus = io::Cursor::new(Vec::new());
        w.write(&mut aus, klein).unwrap();
        aus.into_inner()
    }

    /// Alle Angaben als Text, ohne die Ausrichtung, und die Ausrichtung
    fn gelesen(pfad: &Path) -> (Vec<String>, u32) {
        let exif = Reader::new().read_from_container(&mut io::BufReader::new(File::open(pfad).unwrap())).unwrap();
        let mut alle: Vec<String> = exif
            .fields()
            .filter(|f| f.tag != Tag::Orientation)
            .map(|f| format!("{} {:?}", f.tag, f.value))
            .collect();
        alle.sort();
        let a = exif.get_field(Tag::Orientation, In::PRIMARY).and_then(|f| f.value.get_uint(0)).unwrap_or(0);
        (alle, a)
    }

    fn nie(_: &Path, _: &Path, _: &str, _: u8) -> Result<(), String> {
        panic!("hier darf nichts neu geschrieben werden")
    }

    fn nur_angabe(pfad: &Path, viertel: u8) -> (Bericht, Vec<Drehung>) {
        let wz = Werkzeug { schreiben: &nie, gleich: &|_, _, _| false };
        let (b, d, w) = drehen(&[pfad.to_path_buf()], viertel, &wz, None, &Steuerung::default(), &mut |_| {});
        assert!(w.is_empty());
        (b, d)
    }

    fn reste(ordner: &Path) -> usize {
        fs::read_dir(ordner).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("nexplorer-")).count()
    }

    /// Ein kleines Bild aus Zahlen: Zeilen
    type Bild = Vec<Vec<u8>>;

    fn rechtsherum(b: &Bild) -> Bild {
        (0..b[0].len()).map(|x| (0..b.len()).rev().map(|y| b[y][x]).collect()).collect()
    }

    /// Wie ein Bild mit dieser Angabe zu zeigen ist (EXIF 2.32, Abschnitt 4.6.4)
    fn gezeigt(b: &Bild, angabe: u16) -> Bild {
        let quer: Bild = b.iter().map(|z| z.iter().rev().copied().collect()).collect();
        let kopf: Bild = b.iter().rev().cloned().collect();
        let gestuerzt: Bild = (0..b[0].len()).map(|x| b.iter().map(|z| z[x]).collect()).collect();
        match angabe {
            1 => b.clone(),
            2 => quer,
            3 => quer.into_iter().rev().collect(),
            4 => kopf,
            5 => gestuerzt,
            6 => rechtsherum(b),
            7 => rechtsherum(&quer),
            8 => rechtsherum(&rechtsherum(&rechtsherum(b))),
            _ => unreachable!(),
        }
    }

    #[test]
    fn angaben_wie_gedreht() {
        let bild: Bild = vec![vec![1, 2, 3], vec![4, 5, 6]];
        for a in 1..=8 {
            let mut soll = gezeigt(&bild, a);
            for viertel in 1..=3 {
                soll = rechtsherum(&soll);
                assert_eq!(gezeigt(&bild, weitergedreht(a, viertel)), soll, "Angabe {a}, {viertel} Viertel");
            }
        }
        assert_eq!(weitergedreht(0, 1), 6, "unsinnige Angabe zählt wie keine");
        assert_eq!(weitergedreht(77, 3), 8);
    }

    #[test]
    fn nur_die_angabe_aendert_sich() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("Foto -x.jpg");
        for klein in [true, false] {
            let b = jpeg(&[app1(EXIF, &aufnahmedaten(Some(1), klein)).unwrap()]);
            fs::write(&p, &b).unwrap();
            let alt = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
            File::options().write(true).open(&p).unwrap().set_modified(alt).unwrap();
            let mit_schlagwort = crate::schlagworte::setzen(&p, &["Urlaub".into()]).is_ok();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o440)).unwrap();
            let vorher = gelesen(&p);

            let (bericht, gedreht) = nur_angabe(&p, 1);
            assert!(bericht.fehler.is_empty(), "{:?}", bericht.fehler);
            assert_eq!((bericht.erledigt, bericht.ziele), (1, vec![p.clone()]));
            assert_eq!(gelesen(&p), (vorher.0.clone(), 6));
            let neu = fs::read(&p).unwrap();
            assert_eq!(neu.len(), b.len());
            assert_eq!(neu.iter().zip(&b).filter(|(a, b)| a != b).count(), 1, "genau ein Byte");
            let m = fs::metadata(&p).unwrap();
            assert_eq!((m.modified().unwrap(), m.permissions().mode() & 0o777), (alt, 0o440));
            if mit_schlagwort {
                assert_eq!(crate::schlagworte::lesen(&p), ["Urlaub"]);
            }

            // Noch einmal, dann beide Drehungen von hinten zurück: Byte für Byte wie am Anfang
            let (_, zweite) = nur_angabe(&p, 1);
            assert_eq!(gelesen(&p).1, 3);
            for d in [zweite, gedreht] {
                let (b, gegen, rest) = zurueck(&d, &Steuerung::default());
                assert!(b.fehler.is_empty() && gegen.len() == 1 && rest.is_empty(), "{:?}", b.fehler);
            }
            assert_eq!(fs::read(&p).unwrap(), b);
            fs::remove_file(&p).unwrap();
        }
        assert_eq!(reste(t.path()), 0);
    }

    #[test]
    fn ohne_angabe_kommt_sie_dazu() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.jpg");
        // Gar keine Aufnahmedaten: ein Abschnitt hinter dem JFIF-Kopf, sonst bleibt alles
        let b = jpeg(&[]);
        fs::write(&p, &b).unwrap();
        assert!(nur_angabe(&p, 3).0.fehler.is_empty());
        assert_eq!(gelesen(&p), (vec![], 8));
        let neu = fs::read(&p).unwrap();
        assert_eq!(neu[..20], b[..20]);
        assert_eq!(neu[neu.len() - (b.len() - 20)..], b[20..]);

        // Aufnahmedaten ohne Angabe: alle anderen bleiben, auch die eigenen Daten der Kamera an ihrer Stelle
        for klein in [true, false] {
            let daten = aufnahmedaten(None, klein);
            let b = jpeg(&[app1(EXIF, &daten).unwrap()]);
            fs::write(&p, &b).unwrap();
            let vorher = gelesen(&p);
            assert_eq!(vorher.1, 0);
            assert!(nur_angabe(&p, 1).0.fehler.is_empty());
            assert_eq!(gelesen(&p), (vorher.0, 6), "klein: {klein}");
            let neu = fs::read(&p).unwrap();
            let ab = 20 + 4 + EXIF.len();
            assert_eq!(neu[ab + 8..ab + daten.len()], daten[8..], "nichts verschoben");
            assert_eq!(neu[neu.len() - 300_000..], b[b.len() - 300_000..]);
        }
    }

    #[test]
    fn auch_im_xmp() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.jpg");
        let xmp = |a: u8| {
            let mut x = XMP.to_vec();
            x.extend_from_slice(format!("<x tiff:Orientation=\"{a}\" y=\"tiff:Orientation\"><tiff:Orientation>{a}</tiff:Orientation>").as_bytes());
            let mut b = vec![0xff, 0xe1];
            b.extend_from_slice(&(x.len() as u16 + 2).to_be_bytes());
            b.extend(x);
            b
        };
        let exif = |a| app1(EXIF, &aufnahmedaten(Some(a), true)).unwrap();
        fs::write(&p, jpeg(&[exif(6), xmp(6)])).unwrap();
        assert!(nur_angabe(&p, 1).0.fehler.is_empty());
        assert!(fs::read(&p).unwrap() == jpeg(&[exif(3), xmp(3)]));
    }

    #[test]
    fn kein_platz_und_bildkatalog() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.jpg");
        let unveraendert = |b: Vec<u8>| {
            fs::write(&p, &b).unwrap();
            let (bericht, d) = nur_angabe(&p, 1);
            assert!(d.is_empty() && bericht.erledigt == 0 && bericht.fehler.len() == 1);
            assert!(fs::read(&p).unwrap() == b);
            assert_eq!(reste(t.path()), 0);
        };
        // Der Abschnitt ist voll: lieber lassen als etwas abschneiden
        let mut voll = aufnahmedaten(None, true);
        voll.resize(65_535 - 2 - EXIF.len(), 0);
        unveraendert(jpeg(&[app1(EXIF, &voll).unwrap()]));
        // Vor dem Bildkatalog darf nichts fehlen oder dazukommen, was hinter ihm steht
        let katalog = [&[0xff, 0xe2, 0, 10][..], b"MPF\0abcd"].concat();
        unveraendert(jpeg(&[katalog.clone(), app1(EXIF, &aufnahmedaten(None, true)).unwrap()]));
        fs::write(&p, jpeg(&[katalog])).unwrap();
        assert!(nur_angabe(&p, 1).0.fehler.is_empty(), "davor eingefügt stört ihn nichts");
        // Beschädigtes
        let heil = jpeg(&[app1(EXIF, &aufnahmedaten(Some(1), true)).unwrap()]);
        unveraendert(heil[..30].to_vec());
        unveraendert(heil[..2].iter().chain(&[0xff, 0xe1, 0xff, 0xff, 1]).copied().collect());
        let mut krumm = heil.clone();
        krumm[34] = 0xff; // Stelle des ersten Verzeichnisses ins Leere
        krumm[35] = 0xff;
        unveraendert(krumm);
    }

    #[test]
    fn tiff_und_andere() {
        let t = tempfile::tempdir().unwrap();
        for (klein, ausrichtung) in [(true, Some(8)), (false, Some(1)), (true, None), (false, None)] {
            let p = t.path().join("a.tif");
            fs::write(&p, aufnahmedaten(ausrichtung, klein)).unwrap();
            let vorher = gelesen(&p);
            assert!(nur_angabe(&p, 1).0.fehler.is_empty());
            assert_eq!(gelesen(&p), (vorher.0, u32::from(weitergedreht(ausrichtung.unwrap_or(1), 1))));
        }
        // Dasselbe Gerüst als RAW, HEIC, GIF, bewegte Bilder, Text: lassen
        let png = |abschnitt: &[u8; 4]| [b"\x89PNG\r\n\x1a\n\0\0\0\x01", &abschnitt[..], b"x____\0\0\0\0IEND____"].concat();
        for (name, inhalt, wort) in [
            ("a.nef", aufnahmedaten(Some(1), true), "RAW"),
            ("a.cr3", b"\0\0\0\x18ftypcrx ____".to_vec(), "RAW"),
            ("a.heic", b"\0\0\0\x18ftypheic____".to_vec(), "HEIC"),
            ("a.gif", b"GIF89a____".to_vec(), "GIF"),
            ("a.png", png(b"acTL"), "Bewegte"),
            ("a.webp", b"RIFF____WEBPVP8X\x0a\0\0\0\x02\0\0\0".to_vec(), "Bewegte"),
            ("a.jpg", b"nur Text".to_vec(), "Bildformat"),
        ] {
            let p = t.path().join(name);
            fs::write(&p, &inhalt).unwrap();
            let (bericht, _) = nur_angabe(&p, 1);
            assert!(bericht.fehler[0].contains(wort), "{name}: {:?}", bericht.fehler);
            assert_eq!(fs::read(&p).unwrap(), inhalt);
        }
        let p = t.path().join("b.png");
        fs::write(&p, png(b"eXIf")).unwrap();
        assert_eq!(art(&p), Ok(Art::Neu { format: "png", daten: true }));
        fs::write(&p, png(b"tEXt")).unwrap();
        assert_eq!(art(&p), Ok(Art::Neu { format: "png", daten: false }));
    }

    #[test]
    fn geaendertes_bleibt_beim_zurueckdrehen() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.jpg");
        fs::write(&p, jpeg(&[])).unwrap();
        let (_, d) = nur_angabe(&p, 1);
        let anderes = jpeg(&[app1(EXIF, &aufnahmedaten(Some(3), true)).unwrap()]);
        fs::write(&p, &anderes).unwrap();
        let (b, gegen, rest) = zurueck(&d, &Steuerung::default());
        assert!(b.fehler.len() == 1 && gegen.is_empty() && rest.is_empty());
        assert!(fs::read(&p).unwrap() == anderes);
    }

    #[test]
    fn pixel_neu_mit_original_im_papierkorb() {
        let t = tempfile::tempdir().unwrap();
        let (heim, ordner) = (t.path().join("heim"), t.path().join("bilder"));
        fs::create_dir(&ordner).unwrap();
        let (a, schlecht, link) = (ordner.join("a.png"), ordner.join("schlecht.png"), ordner.join("link.png"));
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\0IEND____";
        fs::write(&a, png).unwrap();
        fs::write(&schlecht, png).unwrap();
        std::os::unix::fs::symlink("a.png", &link).unwrap();
        fs::set_permissions(&a, fs::Permissions::from_mode(0o604)).unwrap();
        let schreiben = |_: &Path, z: &Path, f: &str, v: u8| fs::write(z, format!("{f} {v}")).map_err(|e| e.to_string());
        let gleich = |q: &Path, _: &Path, _: u8| !q.ends_with("schlecht.png");
        let wz = Werkzeug { schreiben: &schreiben, gleich: &gleich };
        let (b, d, weg) = drehen(&[link.clone(), schlecht.clone()], 3, &wz, Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(d.is_empty());
        assert_eq!((b.erledigt, b.fehler.len()), (1, 1), "{:?}", b.fehler);
        assert_eq!(fs::read(&a).unwrap(), b"png 3");
        assert_eq!(fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o604);
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink(), "die Verknüpfung bleibt eine");
        assert_eq!(fs::read(&weg[0].0.im_papierkorb).unwrap(), png);
        assert_eq!(weg[0].1, fs::canonicalize(&a).unwrap());
        assert_eq!(fs::read(&schlecht).unwrap(), png, "was nicht stimmt, wird nicht genommen");
        assert_eq!(reste(&ordner), 0);
    }
}
