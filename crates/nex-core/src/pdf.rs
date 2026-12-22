//! PDF-Seiten umstellen, löschen, drehen, zusammenfügen und herausziehen. Die Arbeit macht `qpdf`: Es ordnet nur die
//! Seiten neu, ihr Inhalt bleibt Bit für Bit, und was wegfällt, ist auch wirklich aus der Datei verschwunden.
//!
//! Gespeichert wird in eine Zwischendatei, die erst nach einer Prüfung (Seitenzahl) an ihren Platz kommt; ein ersetztes
//! Original geht in den Papierkorb.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::dateiop::{self, Bericht, Steuerung};
use crate::papierkorb::{self, Weggelegt};
use crate::{merk, sprache, t, tf};

/// Änderungszeit (Sekunden, Nanosekunden) und Größe: Hat sich die Datei seit dem Öffnen verändert?
pub type Stempel = (i64, i64, u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quelle {
    pub pfad: PathBuf,
    /// Leer: ohne
    pub passwort: String,
    pub stempel: Option<Stempel>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seite {
    /// Stelle in `Plan::quellen`
    pub quelle: usize,
    /// Ab 1
    pub nummer: u32,
    /// Zusätzlich zu dem, was die Seite schon hat: 0, 90, 180 oder 270 Grad im Uhrzeigersinn
    pub drehung: u32,
}

/// Was in die neue PDF kommt
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub quellen: Vec<Quelle>,
    pub seiten: Vec<Seite>,
    /// Die erste Quelle gibt Titel, Lesezeichen und Passwortschutz weiter (dieselbe PDF, nur umgestellt). Sonst entsteht
    /// eine neue ohne das alles.
    pub erbt: bool,
}

pub fn stempel(pfad: &Path) -> Option<Stempel> {
    let m = fs::metadata(pfad).ok()?;
    Some((m.mtime(), m.mtime_nsec(), m.len()))
}

/// Ist qpdf installiert?
pub fn da() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|o| o.join("qpdf").is_file()))
}

/// Ruft qpdf auf. Die Angaben gehen über die Standardeingabe: In der Prozessliste stünden Passwörter für alle lesbar.
fn qpdf(angaben: &[OsString], steuerung: &Steuerung) -> Result<String, String> {
    let mut text = Vec::new();
    for a in angaben {
        if a.as_bytes().contains(&b'\n') {
            return Err(t!("Im Namen oder Passwort steckt ein Zeilenumbruch, damit geht es nicht.").into());
        }
        text.extend_from_slice(a.as_bytes());
        text.push(b'\n');
    }
    let mut kind = Command::new("qpdf")
        .arg("@-")
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => t!("qpdf ist nicht installiert.").into(),
            _ => dateiop::fehlertext(&e),
        })?;
    if let Some(mut ein) = kind.stdin.take() {
        let _ = ein.write_all(&text);
    }
    // Beide Ausgaben laufend leeren, sonst bliebe qpdf bei vielen Warnungen stehen
    let lesen = |quelle: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut t = Vec::new();
            if let Some(mut q) = quelle {
                let _ = q.read_to_end(&mut t);
            }
            String::from_utf8_lossy(&t).into_owned()
        })
    };
    let aus = lesen(kind.stdout.take().map(|s| Box::new(s) as _));
    let fehler = lesen(kind.stderr.take().map(|s| Box::new(s) as _));
    let ende = loop {
        match kind.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if steuerung.abgebrochen() => {
                let _ = kind.kill();
                let _ = kind.wait();
                return Err(t!("Abgebrochen.").into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(dateiop::fehlertext(&e)),
        }
    };
    let (aus, fehler) = (aus.join().unwrap_or_default(), fehler.join().unwrap_or_default());
    match ende.code() {
        // 3: ging, mit Warnungen (kleine Mängel im Aufbau, wie sie viele Programme schreiben)
        Some(0 | 3) => Ok(aus),
        _ => Err(satz(&fehler)),
    }
}

/// Die Meldung, wenn ein Passwort fehlt oder falsch ist
pub const PASSWORT: &str = merk!("Das Passwort stimmt nicht.");

fn satz(fehler: &str) -> String {
    let f = fehler.lines().rfind(|z| z.starts_with("qpdf: ")).unwrap_or(fehler).trim();
    if f.contains("invalid password") {
        sprache::t(PASSWORT).into()
    } else if f.contains("No space left") {
        t!("Der Speicherplatz reicht nicht.").into()
    } else if f.contains("unable to find trailer") || f.contains("can't find PDF header") || f.contains("unable to find /Root") {
        t!("Die Datei ist beschädigt oder keine PDF.").into()
    } else {
        tf!("qpdf meldet: {}", f.trim_start_matches("qpdf: "))
    }
}

fn verbunden(vorn: &str, hinten: &std::ffi::OsStr) -> OsString {
    let mut a = OsString::from(vorn);
    a.push(hinten);
    a
}

/// Wie viele Seiten die PDF hat. Fehlt ein Passwort oder ist es falsch, steht „Passwort“ im Fehler.
pub fn seitenzahl(pfad: &Path, passwort: &str) -> Result<u32, String> {
    let angaben = [verbunden("--password=", passwort.as_ref()), "--no-warn".into(), "--show-npages".into(), pfad.into()];
    let zahl = qpdf(&angaben, &Steuerung::default())?;
    zahl.trim().parse().map_err(|_| t!("Die Seiten lassen sich nicht zählen.").to_string())
}

/// Trägt die PDF eine digitale Unterschrift? Jede Änderung macht sie ungültig.
pub fn signiert(pfad: &Path) -> bool {
    const MARKE: &[u8] = b"/ByteRange";
    let Ok(mut datei) = fs::File::open(pfad) else { return false };
    let mut block = vec![0; 1 << 20];
    let mut rest = 0;
    while let Ok(n) = datei.read(&mut block[rest..]) {
        if n == 0 {
            break;
        }
        let voll = rest + n;
        if block[..voll].windows(MARKE.len()).any(|w| w == MARKE) {
            return true;
        }
        // Die Marke kann über zwei Blöcke gehen
        rest = voll.min(MARKE.len() - 1);
        block.copy_within(voll - rest..voll, 0);
    }
    false
}

/// „1-3,7“ für aufeinanderfolgende Zahlen
fn bereiche(zahlen: &[u32]) -> String {
    let mut teile: Vec<(u32, u32)> = Vec::new();
    for &z in zahlen {
        match teile.last_mut() {
            Some((_, bis)) if *bis + 1 == z => *bis = z,
            _ => teile.push((z, z)),
        }
    }
    teile.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(",")
}

fn angaben(plan: &Plan, ziel: &Path) -> Vec<OsString> {
    let passwort = |q: &Quelle| (!q.passwort.is_empty()).then(|| verbunden("--password=", q.passwort.as_ref()));
    let mut a: Vec<OsString> = vec!["--no-warn".into()];
    match plan.quellen.first().filter(|_| plan.erbt) {
        Some(q) => {
            a.extend(passwort(q));
            a.push(q.pfad.clone().into());
        }
        None => a.push("--empty".into()),
    }
    a.push("--pages".into());
    let mut i = 0;
    while i < plan.seiten.len() {
        let quelle = plan.seiten[i].quelle;
        let ende = plan.seiten[i..].iter().position(|s| s.quelle != quelle).map_or(plan.seiten.len(), |n| i + n);
        if plan.erbt && quelle == 0 {
            a.push(".".into());
        } else {
            let q = &plan.quellen[quelle];
            a.push(q.pfad.clone().into());
            a.extend(passwort(q));
        }
        a.push(bereiche(&plan.seiten[i..ende].iter().map(|s| s.nummer).collect::<Vec<_>>()).into());
        i = ende;
    }
    a.push("--".into());
    // Gezählt wird hier nach der neuen Reihenfolge
    for grad in [90, 180, 270] {
        let welche: Vec<u32> = plan.seiten.iter().zip(1..).filter(|(s, _)| s.drehung % 360 == grad).map(|(_, n)| n).collect();
        if !welche.is_empty() {
            a.push(format!("--rotate=+{grad}:{}", bereiche(&welche)).into());
        }
    }
    a.push(ziel.into());
    a
}

/// Schreibt die PDF nach `ziel` (eine schon vorhandene Datei wird überschrieben: nur für Zwischendateien) und prüft, ob
/// alle Seiten angekommen sind.
pub fn schreiben(plan: &Plan, ziel: &Path, steuerung: &Steuerung) -> Result<(), String> {
    if plan.seiten.is_empty() {
        return Err(t!("Eine PDF braucht mindestens eine Seite.").into());
    }
    if plan.seiten.iter().any(|s| s.quelle >= plan.quellen.len() || s.nummer == 0) {
        return Err(t!("Diese Seite gibt es nicht.").into());
    }
    for q in &plan.quellen {
        if q.stempel.is_some() && stempel(&q.pfad) != q.stempel {
            let name = q.pfad.file_name().unwrap_or_default().to_string_lossy();
            return Err(tf!("„{}“ hat sich inzwischen geändert oder ist weg. Bitte neu öffnen.", name));
        }
    }
    qpdf(&angaben(plan, ziel), steuerung)?;
    let passwort = plan.quellen.first().filter(|_| plan.erbt).map_or("", |q| q.passwort.as_str());
    vollzaehlig(seitenzahl(ziel, passwort)?, plan.seiten.len())
}

/// Bei beschädigten Dateien macht qpdf weiter, auch wenn ihm Seiten fehlen
fn vollzaehlig(da: u32, soll: usize) -> Result<(), String> {
    if da as usize == soll {
        return Ok(());
    }
    Err(tf!("Es kamen {da} von {soll} Seiten an, die PDF ist wohl beschädigt.", da, soll))
}

/// Speichert als Auftrag. `ersetzen`: Was an `ziel` liegt, geht in den Papierkorb; sonst bekommt das Neue einen freien
/// Namen. `heim` ersetzt den Heim-Papierkorb (für Tests).
pub fn speichern(plan: &Plan, ziel: &Path, ersetzen: bool, heim: Option<&Path>, steuerung: &Steuerung) -> (Bericht, Vec<Weggelegt>) {
    let mut bericht = Bericht::default();
    let mut weg = Vec::new();
    match speichern_roh(plan, ziel, ersetzen, heim, steuerung, &mut weg) {
        Ok(neu) => {
            bericht.erledigt = 1;
            bericht.quellen.push(neu.clone());
            bericht.ziele.push(neu);
        }
        Err(_) if steuerung.abgebrochen() => bericht.abgebrochen = true,
        Err(text) => bericht.fehler.push(text),
    }
    (bericht, weg)
}

fn speichern_roh(plan: &Plan, ziel: &Path, ersetzen: bool, heim: Option<&Path>, steuerung: &Steuerung, weg: &mut Vec<Weggelegt>) -> Result<PathBuf, String> {
    let io = |e: io::Error| format!("{}.", dateiop::fehlertext(&e));
    // Über eine Verknüpfung geöffnet: die Datei ändern, nicht die Verknüpfung
    let ziel = if ersetzen { fs::canonicalize(ziel).map_err(io)? } else { ziel.to_path_buf() };
    let (ordner, name) = (ziel.parent().ok_or(t!("Kein Ordner."))?, ziel.file_name().ok_or(t!("Kein Name."))?);
    let mut zwischen = OsString::from(".");
    zwischen.push(name);
    zwischen.push(format!(".nexplorer-{}.pdf", std::process::id()));
    let zwischen = ordner.join(zwischen);
    // Bis die Rechte des Originals darauf sind, liest es sonst niemand
    fs::File::options().write(true).create_new(true).mode(if plan.erbt { 0o600 } else { 0o666 }).open(&zwischen).map_err(io)?;
    let ergebnis = (|| {
        schreiben(plan, &zwischen, steuerung)?;
        let datei = fs::File::options().read(true).write(true).open(&zwischen).map_err(io)?;
        if let Some(q) = plan.quellen.first().filter(|_| plan.erbt) {
            let _ = fs::File::open(&q.pfad).and_then(|alt| crate::schlagworte::alles_uebertragen(&alt, &datei, alt.metadata()?.permissions().mode()));
        }
        datei.sync_all().map_err(io)?;
        if ersetzen {
            weg.push(papierkorb::weglegen(&ziel, heim, steuerung, &mut |_| {}).map_err(io)?);
        }
        let ziel = dateiop::freier_name(ordner, name);
        dateiop::umbenennen_sicher(&zwischen, &ziel).map_err(io)?;
        Ok(ziel)
    })();
    // Liegt das Original schon im Papierkorb, bleibt die fertige Zwischendatei liegen: Sonst wäre sie das einzige, was fehlt
    match &ergebnis {
        Err(text) if !weg.is_empty() => {
            Err(tf!("{text} Die neue Fassung liegt als „{}“ da.", zwischen.display(), text))
        }
        Err(_) => {
            let _ = fs::remove_file(&zwischen);
            ergebnis
        }
        Ok(_) => ergebnis,
    }
}

/// „Vertrag (Seite 3).pdf“, „Vertrag (Seiten 2–4).pdf“, „Vertrag (Auswahl).pdf“
pub fn auszugsname(original: &Path, nummern: &[u32]) -> OsString {
    let was = match (nummern, bereiche(nummern)) {
        ([n], _) => tf!("Seite {n}", n),
        (_, b) if b.len() <= 12 => tf!("Seiten {}", b.replace('-', "–").replace(',', ", ")),
        _ => t!("Auswahl").into(),
    };
    let mut name = original.file_stem().unwrap_or_default().as_bytes().to_vec();
    name.extend_from_slice(format!(" ({was}).pdf").as_bytes());
    OsString::from_vec(name)
}

// ---- Foto als PDF ----

/// Größer wird keine Seite (A4, in Punkt)
const A4: (f64, f64) = (595.28, 841.89);

/// So groß wie das Bild, höchstens A4, hoch oder quer
pub fn seitenmass(breite: u32, hoehe: u32) -> (f64, f64) {
    let (b, h) = (f64::from(breite.max(1)), f64::from(hoehe.max(1)));
    let (gb, gh) = if b > h { (A4.1, A4.0) } else { A4 };
    let mass = (gb / b).min(gh / h);
    (b * mass, h * mass)
}

struct Jpeg {
    breite: u32,
    hoehe: u32,
    farben: u8,
    icc: Vec<u8>,
}

/// Liest den Kopf eines JPEG; `None`, wenn es sich nicht unverändert in eine PDF legen lässt (CMYK, 12 Bit …)
fn jpeg_kopf(d: &mut (impl Read + Seek)) -> Option<Jpeg> {
    let mut zwei = [0; 2];
    d.read_exact(&mut zwei).ok()?;
    if zwei != [0xff, 0xd8] {
        return None;
    }
    let mut icc: Vec<(u8, Vec<u8>)> = Vec::new();
    loop {
        d.read_exact(&mut zwei).ok()?;
        while zwei[0] == 0xff && zwei[1] == 0xff {
            d.read_exact(&mut zwei[1..]).ok()?;
        }
        if zwei[0] != 0xff {
            return None;
        }
        let art = zwei[1];
        d.read_exact(&mut zwei).ok()?;
        let laenge = u16::from_be_bytes(zwei).checked_sub(2)? as usize;
        match art {
            0xc0..=0xc2 => {
                let mut k = [0; 6];
                d.read_exact(&mut k).ok()?;
                let zahl = |i| u32::from(u16::from_be_bytes([k[i], k[i + 1]]));
                let (hoehe, breite, farben) = (zahl(1), zahl(3), k[5]);
                if k[0] != 8 || !matches!(farben, 1 | 3) || breite == 0 || hoehe == 0 {
                    return None;
                }
                icc.sort_by_key(|(n, _)| *n);
                let icc: Vec<u8> = icc.into_iter().flat_map(|(_, t)| t).collect();
                let passt = icc.get(16..20) == Some(if farben == 3 { b"RGB " } else { b"GRAY" });
                return Some(Jpeg { breite, hoehe, farben, icc: if passt { icc } else { Vec::new() } });
            }
            0xe2 => {
                let mut t = vec![0; laenge];
                d.read_exact(&mut t).ok()?;
                if t.len() > 14 && t.starts_with(b"ICC_PROFILE\0") {
                    icc.push((t[12], t[14..].to_vec()));
                }
            }
            // Andere Verfahren (arithmetisch, verlustfrei) kennt PDF nicht; SOS ohne SOF gibt es nicht
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf | 0xda | 0xd9 => return None,
            _ => {
                d.seek(SeekFrom::Current(laenge as i64)).ok()?;
            }
        }
    }
}

/// Legt ein JPEG unverändert in eine PDF mit einer Seite. `Ok(false)`: Dieses Bild geht so nicht, dafür braucht es Qt.
pub fn jpeg_als_pdf(bild: &Path, ziel: &Path) -> io::Result<bool> {
    let mut datei = BufReader::new(fs::File::open(bild)?);
    let Some(kopf) = jpeg_kopf(&mut datei) else { return Ok(false) };
    datei.rewind()?;
    let lage = exif::Reader::new()
        .read_from_container(&mut datei)
        .ok()
        .and_then(|e| e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0))
        .unwrap_or(1);
    let drehung = match lage {
        1 => 0,
        3 => 180,
        6 => 90,
        8 => 270,
        // Gespiegelt
        2 | 4 | 5 | 7 => return Ok(false),
        _ => 0,
    };
    let bytes = fs::read(bild)?;
    let (b, h) = seitenmass(kopf.breite, kopf.hoehe);
    let grund = if kopf.farben == 3 { "/DeviceRGB" } else { "/DeviceGray" };
    let farbraum = if kopf.icc.is_empty() { grund.to_string() } else { "[/ICCBased 6 0 R]".into() };
    let inhalt = format!("q {b:.2} 0 0 {h:.2} 0 0 cm /Bild Do Q");
    let mut teile: Vec<(String, Option<&[u8]>)> = vec![
        ("<</Type/Catalog/Pages 2 0 R>>".into(), None),
        ("<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), None),
        (format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {b:.2} {h:.2}]/Rotate {drehung}/Contents 4 0 R/Resources<</XObject<</Bild 5 0 R>>>>>>"), None),
        (format!("<</Length {}>>", inhalt.len()), Some(inhalt.as_bytes())),
        (format!("<</Type/XObject/Subtype/Image/Width {}/Height {}/ColorSpace {farbraum}/BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
                 kopf.breite, kopf.hoehe, bytes.len()), Some(&bytes)),
    ];
    if !kopf.icc.is_empty() {
        teile.push((format!("<</N {}/Alternate {grund}/Length {}>>", kopf.farben, kopf.icc.len()), Some(&kopf.icc)));
    }
    let mut aus: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut stellen = Vec::new();
    for (n, (kopf, strom)) in teile.iter().enumerate() {
        stellen.push(aus.len());
        aus.extend_from_slice(format!("{} 0 obj\n{kopf}", n + 1).as_bytes());
        if let Some(s) = strom {
            aus.extend_from_slice(b"\nstream\n");
            aus.extend_from_slice(s);
            aus.extend_from_slice(b"\nendstream");
        }
        aus.extend_from_slice(b"\nendobj\n");
    }
    let anfang = aus.len();
    aus.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", stellen.len() + 1).as_bytes());
    for s in &stellen {
        aus.extend_from_slice(format!("{s:010} 00000 n \n").as_bytes());
    }
    aus.extend_from_slice(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{anfang}\n%%EOF\n", stellen.len() + 1).as_bytes());
    fs::write(ziel, aus)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eine PDF mit `n` Seiten; jede verrät sich durch ihre Breite (100 + Nummer) und einen Text „<name>-<nr>“
    fn pdf(pfad: &Path, name: &str, n: u32) -> Quelle {
        let kinder: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + 2 * i)).collect();
        let mut teile = vec!["<</Type/Catalog/Pages 2 0 R>>".to_string(), format!("<</Type/Pages/Kids[{}]/Count {n}>>", kinder.join(" "))];
        for i in 1..=n {
            let text = format!("BT ({name}-{i}) Tj ET");
            teile.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {} 500]/Contents {} 0 R>>", 100 + i, 2 + 2 * i));
            teile.push(format!("<</Length {}>>stream\n{text}\nendstream", text.len()));
        }
        let mut aus = String::from("%PDF-1.4\n");
        let mut stellen = String::new();
        for (i, t) in teile.iter().enumerate() {
            stellen += &format!("{:010} 00000 n \n", aus.len());
            aus += &format!("{} 0 obj{t} endobj\n", i + 1);
        }
        let anfang = aus.len();
        let titel = format!("/Info<</Title({name})>>");
        aus += &format!("xref\n0 {0}\n0000000000 65535 f \n{stellen}trailer<</Size {0}/Root 1 0 R{titel}>>\nstartxref\n{anfang}\n%%EOF", teile.len() + 1);
        fs::write(pfad, aus).unwrap();
        Quelle { pfad: pfad.to_path_buf(), passwort: String::new(), stempel: stempel(pfad) }
    }

    fn s(quelle: usize, nummer: u32, drehung: u32) -> Seite {
        Seite { quelle, nummer, drehung }
    }

    /// Texte der Seiten mit ihrer Drehung, aus der entpackten Fassung gelesen
    fn inhalt(pfad: &Path, passwort: &str) -> String {
        let klar = pfad.with_extension("klar");
        qpdf(&[verbunden("--password=", passwort.as_ref()), "--qdf".into(), "--decrypt".into(), "--object-streams=disable".into(), pfad.into(), klar.clone().into()],
             &Steuerung::default()).unwrap();
        let text = String::from_utf8_lossy(&fs::read(klar).unwrap()).into_owned();
        // In der entpackten Fassung stehen die Seiten in ihrer Reihenfolge, davor je „%% Page n“
        text.split("%% Page ").skip(1).filter(|t| t.contains("/Type /Page\n")).map(|t| {
            let grad = t.split_once("/Rotate ").map_or("0", |(_, r)| r.split_whitespace().next().unwrap());
            let breite = t.split_once("/MediaBox [").map(|(_, m)| m.split_whitespace().nth(2).unwrap().to_string()).unwrap();
            format!("{breite}@{grad}")
        }).collect::<Vec<_>>().join(" ")
    }

    fn ohne_qpdf() -> bool {
        if !da() {
            eprintln!("qpdf fehlt, übersprungen");
        }
        !da()
    }

    #[test]
    fn bereiche_und_namen() {
        assert_eq!(bereiche(&[1, 2, 3, 7, 6, 5, 5]), "1-3,7,6,5,5");
        let n = |z: &[u32]| auszugsname(Path::new("/x/Vertrag.pdf"), z).into_string().unwrap();
        assert_eq!(n(&[3]), "Vertrag (Seite 3).pdf");
        assert_eq!(n(&[2, 3, 4]), "Vertrag (Seiten 2–4).pdf");
        assert_eq!(n(&[1, 3]), "Vertrag (Seiten 1, 3).pdf");
        assert_eq!(n(&[1, 3, 5, 7, 9, 11, 13]), "Vertrag (Auswahl).pdf");
    }

    #[test]
    fn angaben_verstecken_nichts_und_drehen_nach_der_neuen_reihenfolge() {
        let q = |p: &str, w: &str| Quelle { pfad: p.into(), passwort: w.into(), stempel: None };
        let mut plan = Plan { quellen: vec![q("/a.pdf", "x"), q("/b.pdf", "y")], seiten: vec![s(0, 2, 90), s(0, 3, 0), s(1, 1, 90), s(0, 1, 270)], erbt: true };
        let text = |p: &Plan| angaben(p, Path::new("/z.pdf")).iter().map(|a| a.to_str().unwrap().to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(text(&plan), "--no-warn --password=x /a.pdf --pages . 2-3 /b.pdf --password=y 1 . 1 -- --rotate=+90:1,3 --rotate=+270:4 /z.pdf");
        plan.erbt = false;
        plan.seiten.truncate(1);
        assert_eq!(text(&plan), "--no-warn --empty --pages /a.pdf --password=x 2 -- --rotate=+90:1 /z.pdf");
    }

    #[test]
    fn umstellen_ersetzt_und_legt_das_alte_weg() {
        if ohne_qpdf() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a ä.pdf"), t.path().join("b.pdf"));
        let quellen = vec![pdf(&a, "A", 4), pdf(&b, "B", 2)];
        fs::set_permissions(&a, fs::Permissions::from_mode(0o640)).unwrap();
        let alt = fs::read(&a).unwrap();
        assert_eq!(seitenzahl(&a, ""), Ok(4));
        // Seite 2 fällt weg, Seite 1 steht doppelt da
        let plan = Plan { quellen, seiten: vec![s(0, 4, 0), s(1, 2, 90), s(0, 1, 180), s(0, 3, 0), s(0, 1, 0)], erbt: true };
        // Über eine Verknüpfung geöffnet: Sie bleibt eine
        let verweis = t.path().join("verweis.pdf");
        std::os::unix::fs::symlink(&a, &verweis).unwrap();
        let (bericht, weg) = speichern(&plan, &verweis, true, Some(&t.path().join("heim")), &Steuerung::default());
        assert!(bericht.fehler.is_empty(), "{:?}", bericht.fehler);
        assert_eq!(bericht.ziele, [a.clone()]);
        assert!(verweis.is_symlink());
        assert_eq!(fs::read(&weg[0].im_papierkorb).unwrap(), alt, "das Original liegt im Papierkorb");
        assert_eq!(fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(inhalt(&a, ""), "104@0 102@90 101@180 103@0 101@0");
        // Die gelöschte Seite ist wirklich weg
        let klar = fs::read_to_string(a.with_extension("klar")).unwrap_or_else(|_| String::from_utf8_lossy(&fs::read(a.with_extension("klar")).unwrap()).into_owned());
        assert!(klar.contains("(A-1)") && !klar.contains("(A-2)") && klar.contains("(B-2)") && !klar.contains("(B-1)"));
        assert!(klar.contains("/Title (A)"));
        assert!(!fs::read_dir(t.path()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("nexplorer-")), "keine Zwischendatei");
    }

    #[test]
    fn neue_pdf_erbt_nichts_und_ueberschreibt_nichts() {
        if ohne_qpdf() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let quellen = vec![pdf(&t.path().join("a.pdf"), "A", 2), pdf(&t.path().join("b.pdf"), "B", 2)];
        let plan = Plan { quellen, seiten: vec![s(0, 1, 0), s(1, 1, 0)], erbt: false };
        let ziel = t.path().join("Neu.pdf");
        fs::write(&ziel, "schon da").unwrap();
        let (bericht, weg) = speichern(&plan, &ziel, false, None, &Steuerung::default());
        assert!(bericht.fehler.is_empty() && weg.is_empty(), "{:?}", bericht.fehler);
        assert_eq!(fs::read_to_string(&ziel).unwrap(), "schon da");
        assert_eq!(bericht.ziele, [t.path().join("Neu (2).pdf")]);
        assert_eq!(inhalt(&bericht.ziele[0], ""), "101@0 101@0");
        assert!(!String::from_utf8_lossy(&fs::read(t.path().join("Neu (2).klar")).unwrap()).contains("/Title"));
    }

    #[test]
    fn passwort_bleibt() {
        if ohne_qpdf() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let (offen, zu) = (t.path().join("offen.pdf"), t.path().join("zu.pdf"));
        pdf(&offen, "A", 3);
        qpdf(&["--encrypt".into(), "geheim ß".into(), "boss".into(), "256".into(), "--".into(), offen.into(), zu.clone().into()], &Steuerung::default()).unwrap();
        assert_eq!(seitenzahl(&zu, ""), Err("Das Passwort stimmt nicht.".into()));
        assert_eq!(seitenzahl(&zu, "geheim ß"), Ok(3));
        let plan = Plan { quellen: vec![Quelle { pfad: zu.clone(), passwort: "geheim ß".into(), stempel: stempel(&zu) }], seiten: vec![s(0, 3, 0)], erbt: true };
        let (bericht, _) = speichern(&plan, &zu, true, Some(&t.path().join("heim")), &Steuerung::default());
        assert!(bericht.fehler.is_empty(), "{:?}", bericht.fehler);
        assert!(seitenzahl(&zu, "").is_err(), "weiter geschützt");
        assert_eq!(inhalt(&zu, "geheim ß"), "103@0");
    }

    #[test]
    fn was_nicht_geht_laesst_alles_wie_es_war() {
        if ohne_qpdf() {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a.pdf");
        let q = pdf(&a, "A", 2);
        let alt = fs::read(&a).unwrap();
        let heim = t.path().join("heim");
        let versuch = |plan: Plan, steuerung: &Steuerung| {
            let (b, weg) = speichern(&plan, &a, true, Some(&heim), steuerung);
            assert!(weg.is_empty() && b.ziele.is_empty());
            assert_eq!(fs::read(&a).unwrap(), alt);
            assert_eq!(fs::read_dir(t.path()).unwrap().count(), 1, "nichts liegen geblieben");
            b
        };
        let plan = |seiten, stempel| Plan { quellen: vec![Quelle { stempel, ..q.clone() }], seiten, erbt: true };
        let ruhig = Steuerung::default();
        assert_eq!(versuch(plan(vec![], q.stempel), &ruhig).fehler.len(), 1, "leer");
        assert_eq!(versuch(plan(vec![s(0, 9, 0)], q.stempel), &ruhig).fehler.len(), 1, "Seite gibt es nicht");
        assert_eq!(versuch(plan(vec![s(3, 1, 0)], q.stempel), &ruhig).fehler.len(), 1, "Quelle gibt es nicht");
        let b = versuch(plan(vec![s(0, 1, 0)], Some((1, 2, 3))), &ruhig);
        assert!(b.fehler[0].contains("geändert"), "{:?}", b.fehler);
        let abbruch = Steuerung::default();
        abbruch.abbruch.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(versuch(plan(vec![s(0, 1, 0)], q.stempel), &abbruch).abgebrochen);
        let quatsch = t.path().join("quatsch");
        fs::write(&quatsch, "kein pdf").unwrap();
        assert_eq!(seitenzahl(&quatsch, ""), Err("Die Datei ist beschädigt oder keine PDF.".into()));
    }

    #[test]
    fn fehlende_seiten_fallen_auf() {
        assert!(vollzaehlig(3, 3).is_ok());
        assert!(vollzaehlig(2, 3).unwrap_err().contains("2 von 3"));
        assert!(vollzaehlig(0, 3).is_err() && vollzaehlig(4, 3).is_err());
    }

    #[test]
    fn unterschrift_auch_ueber_die_blockgrenze() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("x");
        for vorn in [0, (1 << 20) - 5, (1 << 20) - 10, (1 << 20) + 3] {
            let mut d = vec![b' '; vorn];
            fs::write(&p, &d).unwrap();
            assert!(!signiert(&p));
            d.extend_from_slice(b"/ByteRange [0 1 2 3]");
            fs::write(&p, &d).unwrap();
            assert!(signiert(&p), "{vorn}");
        }
    }

    #[test]
    fn jpeg_kommt_unveraendert_hinein() {
        let t = tempfile::tempdir().unwrap();
        let (bild, ziel) = (t.path().join("a.jpg"), t.path().join("a.pdf"));
        // Kopf eines JPEG: SOI, ICC-Profil in zwei Teilen (verkehrt herum), SOF0 mit 40 × 20
        let kopf = |farben: u8, art: u8| {
            let mut profil = vec![0; 16];
            profil.extend_from_slice(b"RGB ");
            let mut d = vec![0xff, 0xd8];
            for (n, teil) in [(2u8, &profil[10..]), (1, &profil[..10])] {
                d.extend_from_slice(&[0xff, 0xe2, 0, (16 + teil.len()) as u8]);
                d.extend_from_slice(b"ICC_PROFILE\0");
                d.extend_from_slice(&[n, 2]);
                d.extend_from_slice(teil);
            }
            d.extend_from_slice(&[0xff, art, 0, 11, 8, 0, 20, 0, 40, farben, 1, 0x11, 0]);
            d
        };
        fs::write(&bild, kopf(3, 0xc0)).unwrap();
        assert!(jpeg_als_pdf(&bild, &ziel).unwrap());
        let aus = fs::read(&ziel).unwrap();
        let text = String::from_utf8_lossy(&aus);
        assert!(text.contains("/Width 40/Height 20/ColorSpace [/ICCBased 6 0 R]"), "{text}");
        assert!(text.contains("/MediaBox[0 0 841.89 420.9"), "quer, so breit wie A4: {text}");
        let roh = kopf(3, 0xc0);
        assert!(aus.windows(roh.len()).any(|w| w == roh), "Bytes unverändert");
        // CMYK und verlustfreies JPEG macht Qt
        for d in [kopf(4, 0xc0), kopf(3, 0xc3), b"\x89PNG".to_vec(), vec![0xff, 0xd8]] {
            fs::write(&bild, d).unwrap();
            assert!(!jpeg_als_pdf(&bild, &ziel).unwrap());
        }
        assert_eq!(seitenmass(100, 100).0, A4.0);
    }
}
