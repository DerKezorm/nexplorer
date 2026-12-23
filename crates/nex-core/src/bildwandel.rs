//! Bilder umwandeln: anderes Format, andere Größe (längste Seite, Breite × Höhe mit oder ohne Seitenverhältnis,
//! Prozent), als Kopie daneben oder anstelle des Originals (das in den Papierkorb geht). Das Lesen und Schreiben der
//! Pixel tut Qt im C++-Teil; hier stehen Maß, Namen, Ablauf und das Mitnehmen der Metadaten (über exiv2, wenn da).
//!
//! Geschrieben wird immer erst unter einem Zwischennamen und dann umbenannt, damit nie ein halbes Bild unter dem
//! richtigen Namen liegt. Das Änderungsdatum des Originals bleibt.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::dateiop::{self, Bericht, Stand, Steuerung};
use crate::papierkorb::{self, Weggelegt};
use crate::{t, tf};

/// Wie groß das neue Bild wird
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Groesse {
    Original,
    /// Die längere Seite bekommt so viele Pixel
    Laengste(u32),
    /// In diesen Rahmen; ohne `verhaeltnis` genau so groß (verzerrt)
    Rahmen { breite: u32, hoehe: u32, verhaeltnis: bool },
    Prozent(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wunsch {
    /// Zielformat („jpeg“, „png“, „webp“, „avif“, „jxl“, „tiff“); `None`: wie bisher
    pub format: Option<String>,
    pub groesse: Groesse,
    /// Auch größer machen als das Original
    pub vergroessern: bool,
    /// 1 bis 100 für Formate mit Verlust, sonst der Standard
    pub qualitaet: Option<u8>,
    /// Das Original ersetzen (es geht in den Papierkorb) statt eine Kopie daneben zu legen
    pub ersetzen: bool,
    /// EXIF, XMP, IPTC übernehmen (Aufnahmedatum, Ort, Kamera); braucht exiv2
    pub metadaten: bool,
}

impl Wunsch {
    /// Aus der Oberfläche: `{format: ""|"jpeg"…, groesse: "original"|"laengste"|"rahmen"|"prozent", laengste, breite,
    /// hoehe, verhaeltnis, prozent, vergroessern, qualitaet, ersetzen, metadaten}`
    pub fn aus_json(v: &Value) -> Wunsch {
        let zahl = |k: &str, d: u64| v[k].as_u64().unwrap_or(d).clamp(1, 100_000) as u32;
        let format = v["format"].as_str().filter(|f| !f.is_empty()).map(str::to_string);
        let groesse = match v["groesse"].as_str().unwrap_or("") {
            "laengste" => Groesse::Laengste(zahl("laengste", 1600)),
            "rahmen" => Groesse::Rahmen {
                breite: zahl("breite", 1600),
                hoehe: zahl("hoehe", 1200),
                verhaeltnis: v["verhaeltnis"].as_bool().unwrap_or(true),
            },
            "prozent" => Groesse::Prozent(zahl("prozent", 50).min(1000)),
            _ => Groesse::Original,
        };
        Wunsch {
            format,
            groesse,
            vergroessern: v["vergroessern"].as_bool().unwrap_or(false),
            qualitaet: v["qualitaet"].as_u64().map(|q| q.clamp(1, 100) as u8),
            ersetzen: v["ersetzen"].as_bool().unwrap_or(false),
            metadaten: v["metadaten"].as_bool().unwrap_or(true),
        }
    }
}

/// Das neue Maß für ein Bild von `breite` × `hoehe`
pub fn zielmass(breite: u32, hoehe: u32, groesse: Groesse, vergroessern: bool) -> (u32, u32) {
    let (b, h) = (breite.max(1) as f64, hoehe.max(1) as f64);
    let faktor = |f: f64| if vergroessern { f } else { f.min(1.0) };
    let mal = |f: f64| (((b * f).round() as u32).max(1), ((h * f).round() as u32).max(1));
    match groesse {
        Groesse::Original => (breite, hoehe),
        Groesse::Laengste(l) => mal(faktor(l as f64 / b.max(h))),
        Groesse::Prozent(p) => mal(faktor(p as f64 / 100.0)),
        Groesse::Rahmen { breite: rb, hoehe: rh, verhaeltnis: true } => mal(faktor((rb as f64 / b).min(rh as f64 / h))),
        Groesse::Rahmen { breite: rb, hoehe: rh, verhaeltnis: false } => {
            if vergroessern {
                (rb, rh)
            } else {
                (rb.min(breite), rh.min(hoehe))
            }
        }
    }
}

/// Das Format, in dem eine Datei jetzt vorliegt (nach der Endung); was Qt nicht schreiben kann, wird PNG
pub fn format_von(pfad: &Path, schreibbar: &[String]) -> String {
    let endung = pfad.extension().and_then(OsStr::to_str).unwrap_or("").to_lowercase();
    let f = match endung.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" => "jpeg",
        "tif" | "tiff" => "tiff",
        andere => andere,
    };
    if schreibbar.iter().any(|s| s == f) { f.to_string() } else { "png".to_string() }
}

/// Die Endung, die ein Format bekommt
pub fn endung(format: &str) -> &str {
    match format {
        "jpeg" => "jpg",
        "tiff" => "tif",
        f => f,
    }
}

/// Formate mit Verlust, bei denen die Qualität zählt
pub fn mit_verlust(format: &str) -> bool {
    matches!(format, "jpeg" | "webp" | "avif" | "jxl" | "heif")
}

/// Wie das neue Bild heißt: anstelle des Originals sein Name mit neuer Endung, als Kopie dazu die Größe („Foto (1600
/// px).jpg“); was es schon gibt, bekommt eine Nummer
pub fn zielname(quelle: &Path, format: &str, wunsch: &Wunsch) -> PathBuf {
    let ordner = quelle.parent().unwrap_or(Path::new("/"));
    let stamm = quelle.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let alt_endung = quelle.extension().and_then(OsStr::to_str).unwrap_or("").to_lowercase();
    let neue_endung = endung(format);
    let gleiches_format = alt_endung == neue_endung || (format == "jpeg" && alt_endung == "jpeg");
    let zusatz = match wunsch.groesse {
        _ if wunsch.ersetzen => String::new(),
        Groesse::Original if !gleiches_format => String::new(),
        Groesse::Original => t!(" (Kopie)").into(),
        Groesse::Laengste(l) => format!(" ({l} px)"),
        Groesse::Prozent(p) => format!(" ({p} %)"),
        Groesse::Rahmen { breite, hoehe, .. } => format!(" ({breite}×{hoehe})"),
    };
    let name = format!("{stamm}{zusatz}.{neue_endung}");
    if wunsch.ersetzen && ordner.join(&name) == quelle {
        return quelle.to_path_buf();
    }
    dateiop::freier_name(ordner, OsStr::new(&name))
}

/// Ob exiv2 da ist (für die Metadaten)
pub fn exiv2_da() -> bool {
    Command::new("exiv2").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Nimmt EXIF, XMP und IPTC von `quelle` nach `ziel` mit. Die Pixel sind schon richtig gedreht, also Ausrichtung 1;
/// Maße und Vorschaubild aus dem Original stimmen nicht mehr und gehen weg. Bestmöglich: was nicht geht, bleibt aus.
pub(crate) fn metadaten_mitnehmen(quelle: &Path, ziel: &Path) {
    let Ok(export) = Command::new("exiv2").args(["-q", "-ea-", "ex"]).arg(quelle).stderr(Stdio::null()).output() else {
        return;
    };
    if !export.status.success() || export.stdout.is_empty() {
        return;
    }
    let Ok(mut kind) = Command::new("exiv2")
        .args(["-q", "-ia-", "in"])
        .arg(ziel)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    if let Some(mut ein) = kind.stdin.take() {
        use std::io::Write;
        let _ = ein.write_all(&export.stdout);
    }
    let _ = kind.wait();
    let _ = Command::new("exiv2")
        .args(["-q", "-M", "set Exif.Image.Orientation 1", "-M", "del Exif.Photo.PixelXDimension", "-M",
               "del Exif.Photo.PixelYDimension", "mo"])
        .arg(ziel)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("exiv2").args(["-q", "-dt", "rm"]).arg(ziel).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Schreibt ein Bild: (quelle, ziel, format, breite, hoehe, qualität oder -1) → Fehlertext
pub type Wandeln = dyn Fn(&Path, &Path, &str, u32, u32, i32) -> Result<(), String>;

/// Was die Oberfläche beisteuert: Maß lesen und Pixel schreiben (Qt)
pub struct Werkzeug<'a> {
    /// Breite und Höhe, wie das Bild gezeigt wird
    pub abmessen: &'a dyn Fn(&Path) -> Option<(u32, u32)>,
    pub wandeln: &'a Wandeln,
    /// Die Formate, die sich schreiben lassen
    pub schreibbar: Vec<String>,
}

/// Wandelt `quellen` um. Gibt den Bericht (`ziele`: die neuen Bilder) und was in den Papierkorb ging (beim Ersetzen)
/// zurück; `heim` ersetzt den Heim-Papierkorb (für Tests).
pub fn umwandeln(
    quellen: &[PathBuf],
    wunsch: &Wunsch,
    werkzeug: &Werkzeug,
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> (Bericht, Vec<Weggelegt>) {
    let mut bericht = Bericht::default();
    let mut weg = Vec::new();
    let metadaten = wunsch.metadaten && exiv2_da();
    let mut stand = Stand { dateien_gesamt: quellen.len() as u64, ..Stand::default() };
    for quelle in quellen {
        if steuerung.weiter().is_err() {
            bericht.abgebrochen = true;
            break;
        }
        stand.aktuell = quelle.clone();
        melden(&stand);
        let name = quelle.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut fehler = |text: String| bericht.fehler.push(tf!("„{}“: {}", name, text));
        let Some((b, h)) = (werkzeug.abmessen)(quelle) else {
            fehler(t!("kein Bild, das sich lesen lässt").into());
            continue;
        };
        let format = wunsch.format.clone().unwrap_or_else(|| format_von(quelle, &werkzeug.schreibbar));
        let (nb, nh) = zielmass(b, h, wunsch.groesse, wunsch.vergroessern);
        let qualitaet = wunsch.qualitaet.filter(|_| mit_verlust(&format)).map_or(-1, i32::from);
        let ordner = quelle.parent().unwrap_or(Path::new("/"));
        let zwischen = ordner.join(crate::teile::versteckt(name.as_ref(), &format!(".nexplorer-{}.{}", std::process::id(), endung(&format))));
        let mass = if (nb, nh) == (b, h) { (0, 0) } else { (nb, nh) };
        // Bis die Rechte des Originals darauf sind, liest es sonst niemand
        let _ = fs::File::options().write(true).create_new(true).mode(0o600).open(&zwischen);
        if let Err(f) = (werkzeug.wandeln)(quelle, &zwischen, &format, mass.0, mass.1, qualitaet) {
            let _ = fs::remove_file(&zwischen);
            fehler(f);
            continue;
        }
        if metadaten {
            metadaten_mitnehmen(quelle, &zwischen);
        }
        // Wie beim Kopieren: Datum, Schlagworte und Rechte gehen mit (nach exiv2, das die Datei neu schreibt)
        let _ = fs::File::open(quelle).and_then(|q| {
            let daten = q.metadata()?;
            let z = fs::File::options().write(true).open(&zwischen)?;
            let _ = daten.modified().and_then(|zeit| z.set_modified(zeit));
            crate::schlagworte::alles_uebertragen(&q, &z, daten.permissions().mode())
        });
        if wunsch.ersetzen {
            match papierkorb::weglegen(quelle, heim, steuerung, &mut |_| {}) {
                Ok(w) => weg.push(w),
                Err(e) => {
                    let _ = fs::remove_file(&zwischen);
                    fehler(dateiop::fehlertext(&e));
                    continue;
                }
            }
        }
        let ziel = zielname(quelle, &format, wunsch);
        match dateiop::umbenennen_sicher(&zwischen, &ziel) {
            Ok(()) => {
                bericht.quellen.push(quelle.clone());
                bericht.ziele.push(ziel);
                bericht.erledigt += 1;
            }
            Err(e) => fehler(tf!("{} (liegt als „{}“ da)", dateiop::fehlertext(&e), zwischen.display())),
        }
        stand.dateien += 1;
        melden(&stand);
    }
    (bericht, weg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masse() {
        let g = |groesse, vergroessern| zielmass(4000, 3000, groesse, vergroessern);
        assert_eq!(g(Groesse::Original, false), (4000, 3000));
        assert_eq!(g(Groesse::Laengste(1600), false), (1600, 1200));
        assert_eq!(zielmass(3000, 4000, Groesse::Laengste(1600), false), (1200, 1600), "hochkant");
        assert_eq!(g(Groesse::Laengste(8000), false), (4000, 3000), "nie vergrößern");
        assert_eq!(g(Groesse::Laengste(8000), true), (8000, 6000));
        assert_eq!(g(Groesse::Prozent(25), false), (1000, 750));
        assert_eq!(g(Groesse::Rahmen { breite: 1000, hoehe: 1000, verhaeltnis: true }, false), (1000, 750));
        assert_eq!(g(Groesse::Rahmen { breite: 1000, hoehe: 500, verhaeltnis: true }, false), (667, 500));
        assert_eq!(g(Groesse::Rahmen { breite: 1000, hoehe: 1000, verhaeltnis: false }, false), (1000, 1000), "verzerrt");
        assert_eq!(g(Groesse::Rahmen { breite: 5000, hoehe: 1000, verhaeltnis: false }, false), (4000, 1000));
        assert_eq!(zielmass(3, 2000, Groesse::Laengste(10), false), (1, 10), "nie null Pixel");
    }

    #[test]
    fn namen() {
        let t = tempfile::tempdir().unwrap();
        let foto = t.path().join("Foto.JPG");
        fs::write(&foto, b"").unwrap();
        let w = |groesse, ersetzen| Wunsch { format: None, groesse, vergroessern: false, qualitaet: None, ersetzen, metadaten: false };
        let n = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(n(zielname(&foto, "webp", &w(Groesse::Original, false))), "Foto.webp");
        assert_eq!(n(zielname(&foto, "jpeg", &w(Groesse::Laengste(1600), false))), "Foto (1600 px).jpg");
        assert_eq!(n(zielname(&foto, "jpeg", &w(Groesse::Prozent(50), false))), "Foto (50 %).jpg");
        assert_eq!(zielname(&foto, "jpeg", &w(Groesse::Prozent(50), true)), t.path().join("Foto.jpg"), "Endung wird klein");
        fs::write(t.path().join("Foto.webp"), b"").unwrap();
        assert_eq!(n(zielname(&foto, "webp", &w(Groesse::Original, true))), "Foto (2).webp", "nichts überschreiben");
        assert_eq!(format_von(&foto, &["jpeg".into(), "png".into()]), "jpeg");
        assert_eq!(format_von(Path::new("a.heic"), &["jpeg".into(), "png".into()]), "png");
    }

    #[test]
    fn json() {
        let w = Wunsch::aus_json(&serde_json::json!({"format": "webp", "groesse": "rahmen", "breite": 800, "hoehe": 600,
                                                     "verhaeltnis": false, "qualitaet": 140, "ersetzen": true}));
        assert_eq!(w.format.as_deref(), Some("webp"));
        assert_eq!(w.groesse, Groesse::Rahmen { breite: 800, hoehe: 600, verhaeltnis: false });
        assert_eq!(w.qualitaet, Some(100));
        assert!(w.ersetzen && w.metadaten && !w.vergroessern);
        assert_eq!(Wunsch::aus_json(&serde_json::json!({})).format, None);
    }

    /// Ein Werkzeug ohne Qt: „Bilder“ sind Textdateien „BxH“, Wandeln schreibt das neue Maß und Format hinein
    #[allow(clippy::type_complexity)]
    fn werkzeug_ohne_qt() -> (impl Fn(&Path) -> Option<(u32, u32)>, impl Fn(&Path, &Path, &str, u32, u32, i32) -> Result<(), String>) {
        let abmessen = |p: &Path| {
            let t = fs::read_to_string(p).ok()?;
            let (b, h) = t.split_once('x')?;
            Some((b.trim().parse().ok()?, h.trim().parse().ok()?))
        };
        let wandeln = |q: &Path, z: &Path, f: &str, b: u32, h: u32, qual: i32| {
            if q.to_string_lossy().contains("kaputt") {
                return Err("geht nicht".to_string());
            }
            fs::write(z, format!("{b}x{h} {f} {qual}")).map_err(|e| e.to_string())
        };
        (abmessen, wandeln)
    }

    #[test]
    fn kopie_und_ersetzen() {
        let t = tempfile::tempdir().unwrap();
        let heim = t.path().join("heim");
        let ordner = t.path().join("bilder");
        fs::create_dir_all(&ordner).unwrap();
        let a = ordner.join("a.jpg");
        let b = ordner.join("b.png");
        let kaputt = ordner.join("kaputt.jpg");
        fs::write(&a, "4000x3000").unwrap();
        fs::write(&b, "100x50").unwrap();
        fs::write(&kaputt, "10x10").unwrap();
        let alt = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::File::options().write(true).open(&a).unwrap().set_modified(alt).unwrap();
        let (abmessen, wandeln) = werkzeug_ohne_qt();
        let wz = Werkzeug { abmessen: &abmessen, wandeln: &wandeln, schreibbar: vec!["jpeg".into(), "png".into(), "webp".into()] };

        // Als Kopie, längste Seite 1600, Format bleibt; Qualität nur für JPEG
        let wunsch = Wunsch::aus_json(&serde_json::json!({"groesse": "laengste", "laengste": 1600, "qualitaet": 80}));
        let (bericht, weg) = umwandeln(&[a.clone(), b.clone(), kaputt.clone()], &wunsch, &wz, Some(&heim),
                                       &Steuerung::default(), &mut |_| {});
        assert!(weg.is_empty());
        assert_eq!(bericht.fehler.len(), 1, "{:?}", bericht.fehler);
        assert_eq!(fs::read_to_string(ordner.join("a (1600 px).jpg")).unwrap(), "1600x1200 jpeg 80");
        assert_eq!(fs::read_to_string(ordner.join("b (1600 px).png")).unwrap(), "0x0 png -1", "kleiner bleibt, Maß unverändert");
        assert_eq!(fs::read_to_string(&a).unwrap(), "4000x3000", "Original unberührt");
        assert_eq!(fs::metadata(ordner.join("a (1600 px).jpg")).unwrap().modified().unwrap(), alt, "Datum bleibt");
        assert!(!fs::read_dir(&ordner).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("nexplorer")),
                "keine Zwischendateien");

        // Ersetzen mit anderem Format: Original in den Papierkorb, neues an seinen Platz
        let wunsch = Wunsch::aus_json(&serde_json::json!({"format": "webp", "ersetzen": true}));
        let (bericht, weg) = umwandeln(std::slice::from_ref(&a), &wunsch, &wz, Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(bericht.fehler.is_empty(), "{:?}", bericht.fehler);
        assert_eq!(bericht.ziele, [ordner.join("a.webp")]);
        assert!(!a.exists());
        assert_eq!(weg.len(), 1);
        assert_eq!(fs::read_to_string(&weg[0].im_papierkorb).unwrap(), "4000x3000");

        // Schlagworte und Rechte des Originals bleiben, auch wenn es schreibgeschützt ist
        let mit_schlagwort = crate::schlagworte::setzen(&b, &["Urlaub".into()]).is_ok();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o400)).unwrap();
        let (bericht, _) = umwandeln(std::slice::from_ref(&b), &wunsch, &wz, Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(bericht.fehler.is_empty(), "{:?}", bericht.fehler);
        let neu = ordner.join("b.webp");
        assert_eq!(fs::metadata(&neu).unwrap().permissions().mode() & 0o777, 0o400);
        if mit_schlagwort {
            assert_eq!(crate::schlagworte::lesen(&neu), ["Urlaub"]);
        }
    }

    #[test]
    fn metadaten_ueber_exiv2() {
        if !exiv2_da() || Command::new("vips").arg("--version").output().is_err() {
            eprintln!("exiv2 oder vips fehlt, übersprungen");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let (q, z) = (t.path().join("q.jpg"), t.path().join("z.png"));
        for (p, mass) in [(&q, "40"), (&z, "20")] {
            assert!(Command::new("vips").args(["black"]).arg(p).args([mass, "30"]).stderr(Stdio::null()).status().unwrap().success());
        }
        Command::new("exiv2").args(["-q", "-M", "set Exif.Photo.DateTimeOriginal 2024:06:01 14:03:22", "-M",
                                    "set Exif.Image.Orientation 6", "mo"]).arg(&q).status().unwrap();
        metadaten_mitnehmen(&q, &z);
        let aus = Command::new("exiv2").args(["-q", "-g", "DateTimeOriginal", "-g", "Orientation", "-Pv"]).arg(&z).output().unwrap();
        let text = String::from_utf8_lossy(&aus.stdout);
        assert!(text.contains("2024:06:01 14:03:22"), "{text}");
        assert_eq!(text.lines().find(|l| l.trim() == "1" || l.trim() == "6").map(str::trim), Some("1"), "{text}");
    }
}
