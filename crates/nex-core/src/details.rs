//! Der Reiter „Details“ der Eigenschaften: was in einer Datei über sie steht. Bei Fotos die EXIF-Angaben (Kamera,
//! Belichtung, Ort), bei Musik und Videos, was `ffprobe` liest (Titel, Künstler, Dauer, Formate).
//!
//! Nur für lokale Dateien und nur im Hintergrund: ffprobe kann bei großen oder kaputten Dateien dauern.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use exif::{In, Reader, Tag, Value};

use crate::{sprache, t, tf};

/// Eine Zeile: Bezeichnung und Wert, etwa („Kamera“, „Apple iPhone 15“)
pub type Zeile = (String, String);

/// Was sich über die Datei sagen lässt, je nach Art (`mime`); leer, wenn nichts
pub fn lesen(pfad: &Path, mime: &str) -> Vec<Zeile> {
    if mime.starts_with("image/") {
        foto(pfad)
    } else if mime.starts_with("audio/") || mime.starts_with("video/") {
        medien(pfad)
    } else {
        Vec::new()
    }
}

// ---- Fotos ----

/// EXIF-Angaben eines Fotos (JPEG, HEIF, PNG, WebP, TIFF)
pub fn foto(pfad: &Path) -> Vec<Zeile> {
    let Ok(datei) = File::open(pfad) else { return Vec::new() };
    let Ok(exif) = Reader::new().read_from_container(&mut BufReader::new(datei)) else { return Vec::new() };
    let text = |tag: Tag| -> Option<String> {
        let f = exif.get_field(tag, In::PRIMARY)?;
        match &f.value {
            Value::Ascii(teile) => {
                let t = teile.iter().map(|t| String::from_utf8_lossy(t).trim().to_string()).collect::<Vec<_>>().join(" ");
                (!t.is_empty()).then_some(t)
            }
            _ => Some(f.display_value().to_string()),
        }
    };
    let zahl = |tag: Tag| -> Option<f64> {
        match &exif.get_field(tag, In::PRIMARY)?.value {
            Value::Rational(r) => r.first().filter(|r| r.denom != 0).map(|r| r.to_f64()),
            Value::SRational(r) => r.first().filter(|r| r.denom != 0).map(|r| r.to_f64()),
            v => v.get_uint(0).map(f64::from),
        }
    };
    let mut zeilen = Vec::new();
    let mut dazu = |name: &str, wert: Option<String>| {
        if let Some(w) = wert.filter(|w| !w.is_empty()) {
            zeilen.push((name.to_string(), w));
        }
    };

    // Hersteller steht oft auch im Modell („Canon“ / „Canon EOS R6“)
    let kamera = match (text(Tag::Make), text(Tag::Model)) {
        (Some(h), Some(m)) if m.to_lowercase().starts_with(&h.to_lowercase()) => Some(m),
        (Some(h), Some(m)) => Some(format!("{h} {m}")),
        (h, m) => h.or(m),
    };
    dazu(t!("Kamera"), kamera);
    dazu(t!("Objektiv"), text(Tag::LensModel));
    dazu(t!("Aufgenommen"), text(Tag::DateTimeOriginal).or_else(|| text(Tag::DateTime)).map(|d| datum(&d)));
    dazu(
        t!("Belichtung"),
        zahl(Tag::ExposureTime).map(|t| if t > 0.0 && t < 1.0 { format!("1/{} s", (1.0 / t).round()) } else { format!("{} s", komma(t, 1)) }),
    );
    dazu(t!("Blende"), zahl(Tag::FNumber).map(|f| format!("f/{}", komma(f, 1))));
    dazu(t!("ISO"), zahl(Tag::PhotographicSensitivity).map(|i| format!("{i}")));
    let kb = zahl(Tag::FocalLengthIn35mmFilm).filter(|k| *k > 0.0);
    let brennweite = zahl(Tag::FocalLength).map(|b| komma(b, 1)).map(|b| match kb {
        Some(kb) => tf!("{} mm ({kb} mm KB)", b, kb),
        None => format!("{b} mm"),
    });
    dazu(t!("Brennweite"), brennweite);
    let blitz = exif.get_field(Tag::Flash, In::PRIMARY).and_then(|f| f.value.get_uint(0));
    dazu(t!("Blitz"), blitz.map(|b| if b & 1 != 0 { t!("ausgelöst").into() } else { t!("nicht ausgelöst").into() }));
    dazu(t!("Ort"), ort(&exif));
    zeilen
}

/// „2024:06:01 14:03:22“ → „01.06.2024 14:03“, auf Englisch „2024-06-01 14:03“
fn datum(exif: &str) -> String {
    let t: Vec<&str> = exif.split([':', ' ']).collect();
    match t.as_slice() {
        [jahr, monat, tag, h, min, ..] => tf!("{tag}.{monat}.{jahr}", tag, monat, jahr) + &format!(" {h}:{min}"),
        _ => exif.to_string(),
    }
}

/// Zahl mit höchstens `stellen` Nachkommastellen und dem Komma der Sprache: 2.80 → „2,8“, 26.0 → „26“
fn komma(z: f64, stellen: usize) -> String {
    let t = format!("{z:.stellen$}");
    let noetig = t.split_once('.').map_or(0, |(_, nach)| nach.trim_end_matches('0').len());
    sprache::dezimal(z, noetig)
}

/// GPS als „48,1371° N, 11,5754° O“
fn ort(exif: &exif::Exif) -> Option<String> {
    let grad = |tag: Tag, ref_tag: Tag| -> Option<(f64, String)> {
        let Value::Rational(r) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
        if r.len() < 3 || r.iter().any(|x| x.denom == 0) {
            return None;
        }
        let wert = r[0].to_f64() + r[1].to_f64() / 60.0 + r[2].to_f64() / 3600.0;
        let richtung = exif.get_field(ref_tag, In::PRIMARY).map(|f| f.display_value().to_string()).unwrap_or_default();
        Some((wert, richtung.trim_matches('"').to_string()))
    };
    let (breite, nb) = grad(Tag::GPSLatitude, Tag::GPSLatitudeRef)?;
    let (laenge, ol) = grad(Tag::GPSLongitude, Tag::GPSLongitudeRef)?;
    let ol = if ol == "E" && sprache::kuerzel() == "de" { "O".to_string() } else { ol };
    Some(format!("{}° {nb}, {}° {ol}", komma(breite, 5), komma(laenge, 5)))
}

// ---- Musik und Videos ----

/// Was ffprobe über eine Datei weiß; leer, wenn es ffprobe nicht gibt oder es nach 5 s nichts hat
pub fn medien(pfad: &Path) -> Vec<Zeile> {
    let Ok(mut kind) = Command::new("ffprobe")
        .args(["-v", "error", "-show_format", "-show_streams", "-of", "default=noprint_wrappers=0"])
        .arg(pfad)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let mut ausgabe = String::new();
    let mut lesen = kind.stdout.take().expect("piped");
    let leser = std::thread::spawn(move || {
        let mut t = String::new();
        // Mehr als ein paar MB sind keine Angaben mehr; der Rest bleibt liegen, und die Frist unten beendet ffprobe
        let _ = lesen.by_ref().take(4 * 1024 * 1024).read_to_string(&mut t);
        t
    });
    let ende = Instant::now() + Duration::from_secs(5);
    loop {
        match kind.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < ende => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = kind.kill();
                let _ = kind.wait();
                return Vec::new();
            }
        }
    }
    if let Ok(t) = leser.join() {
        ausgabe = t;
    }
    aus_ffprobe(&ausgabe)
}

/// Wertet die Ausgabe von `ffprobe -show_format -show_streams -of default` aus
pub fn aus_ffprobe(text: &str) -> Vec<Zeile> {
    use std::collections::HashMap;
    let mut format: HashMap<String, String> = HashMap::new();
    let mut streams: Vec<HashMap<String, String>> = Vec::new();
    let mut aktuell: Option<HashMap<String, String>> = None;
    let mut im_format = false;
    for zeile in text.lines() {
        match zeile.trim() {
            "[FORMAT]" => im_format = true,
            "[/FORMAT]" => im_format = false,
            "[STREAM]" => aktuell = Some(HashMap::new()),
            "[/STREAM]" => streams.extend(aktuell.take()),
            z => {
                let Some((s, w)) = z.split_once('=') else { continue };
                // Schlüssel der Tags ohne Groß/klein (TAG:title, TAG:TITLE)
                let s = if let Some(t) = s.strip_prefix("TAG:") { format!("TAG:{}", t.to_lowercase()) } else { s.to_string() };
                if im_format {
                    format.insert(s, w.to_string());
                } else if let Some(a) = aktuell.as_mut() {
                    a.insert(s, w.to_string());
                }
            }
        }
    }
    let wert = |m: &HashMap<String, String>, s: &str| m.get(s).map(|w| w.trim().to_string()).filter(|w| !w.is_empty() && w != "N/A");
    // Tags stehen mal am Format, mal am Stream (Ogg)
    let tag = |name: &str| wert(&format, &format!("TAG:{name}")).or_else(|| streams.iter().find_map(|s| wert(s, &format!("TAG:{name}"))));
    let video = streams.iter().find(|s| wert(s, "codec_type").as_deref() == Some("video") && wert(s, "disposition:attached_pic").as_deref() != Some("1"));
    let audio = streams.iter().find(|s| wert(s, "codec_type").as_deref() == Some("audio"));

    let mut zeilen = Vec::new();
    let mut dazu = |name: &str, w: Option<String>| {
        if let Some(w) = w {
            zeilen.push((name.to_string(), w));
        }
    };
    dazu(t!("Titel"), tag("title"));
    dazu(t!("Künstler"), tag("artist"));
    dazu(t!("Album"), tag("album"));
    dazu(t!("Albumkünstler"), tag("album_artist"));
    dazu(t!("Titelnummer"), tag("track"));
    dazu(t!("Jahr"), tag("date").or_else(|| tag("year")).map(|d| d.chars().take(4).collect()));
    dazu(t!("Genre"), tag("genre"));
    dazu(t!("Dauer"), wert(&format, "duration").and_then(|d| d.parse::<f64>().ok()).map(dauer));
    if let Some(v) = video {
        let groesse = wert(v, "width").zip(wert(v, "height")).map(|(b, h)| format!("{b} × {h}"));
        dazu(t!("Auflösung"), groesse);
        let rate = wert(v, "avg_frame_rate").or_else(|| wert(v, "r_frame_rate")).and_then(|r| {
            let (z, n) = r.split_once('/')?;
            let (z, n) = (z.parse::<f64>().ok()?, n.parse::<f64>().ok()?);
            (n > 0.0 && z > 0.0).then(|| tf!("{} Bilder/s", komma(z / n, 2)))
        });
        dazu(t!("Bildrate"), rate);
        dazu(t!("Videoformat"), wert(v, "codec_name").map(|c| c.to_uppercase()));
    }
    if let Some(a) = audio {
        let mut teile = Vec::new();
        teile.extend(wert(a, "codec_name").map(|c| c.to_uppercase()));
        teile.extend(wert(a, "sample_rate").and_then(|r| r.parse::<f64>().ok()).map(|r| format!("{} kHz", komma(r / 1000.0, 1))));
        teile.extend(wert(a, "channels").map(|k| match k.as_str() {
            "1" => t!("Mono").to_string(),
            "2" => t!("Stereo").to_string(),
            k => tf!("{k} Kanäle", k),
        }));
        let name = if video.is_some() { t!("Tonformat") } else { t!("Format") };
        dazu(name, (!teile.is_empty()).then(|| teile.join(", ")));
    }
    let bitrate = wert(&format, "bit_rate").and_then(|b| b.parse::<f64>().ok());
    dazu(t!("Bitrate"), bitrate.map(|b| format!("{} kbit/s", (b / 1000.0).round())));
    zeilen
}

/// 215.3 → „3:35“, 4000 → „1:06:40“
fn dauer(s: f64) -> String {
    let s = s.round() as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::experimental::Writer;
    use exif::{Field, Rational};

    #[test]
    fn foto_mit_exif() {
        let t = tempfile::tempdir().unwrap();
        let ascii = |tag, s: &str| Field { tag, ifd_num: In::PRIMARY, value: Value::Ascii(vec![s.as_bytes().to_vec()]) };
        let rat = |tag, n: &[(u32, u32)]| Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Rational(n.iter().map(|&(num, denom)| Rational { num, denom }).collect()),
        };
        let felder = [
            ascii(Tag::Make, "Canon"),
            ascii(Tag::Model, "Canon EOS R6"),
            ascii(Tag::DateTimeOriginal, "2024:06:01 14:03:22"),
            rat(Tag::ExposureTime, &[(1, 125)]),
            rat(Tag::FNumber, &[(28, 10)]),
            rat(Tag::FocalLength, &[(50, 1)]),
            Field { tag: Tag::PhotographicSensitivity, ifd_num: In::PRIMARY, value: Value::Short(vec![400]) },
            ascii(Tag::GPSLatitudeRef, "N"),
            rat(Tag::GPSLatitude, &[(48, 1), (8, 1), (1356, 100)]),
            ascii(Tag::GPSLongitudeRef, "E"),
            rat(Tag::GPSLongitude, &[(11, 1), (34, 1), (3144, 100)]),
        ];
        let mut w = Writer::new();
        for f in &felder {
            w.push_field(f);
        }
        let mut tiff = std::io::Cursor::new(Vec::new());
        w.write(&mut tiff, false).unwrap();
        // Ein JPEG, das nur aus SOI, dem EXIF-Abschnitt und EOI besteht, reicht dem Leser
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(tiff.into_inner());
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend(((app1.len() + 2) as u16).to_be_bytes());
        jpeg.extend(app1);
        jpeg.extend([0xFF, 0xD9]);
        let pfad = t.path().join("foto.jpg");
        std::fs::write(&pfad, jpeg).unwrap();

        let z = lesen(&pfad, "image/jpeg");
        let wert = |n: &str| z.iter().find(|(k, _)| k == n).map(|(_, w)| w.as_str());
        assert_eq!(wert("Kamera"), Some("Canon EOS R6"));
        assert_eq!(wert("Aufgenommen"), Some("01.06.2024 14:03"));
        assert_eq!(wert("Belichtung"), Some("1/125 s"));
        assert_eq!(wert("Blende"), Some("f/2,8"));
        assert_eq!(wert("ISO"), Some("400"));
        assert_eq!(wert("Brennweite"), Some("50 mm"));
        assert_eq!(wert("Ort"), Some("48,1371° N, 11,5754° O"));
        // Ohne EXIF: nichts, aber kein Fehler
        std::fs::write(t.path().join("leer.jpg"), [0xFF, 0xD8, 0xFF, 0xD9]).unwrap();
        assert!(lesen(&t.path().join("leer.jpg"), "image/jpeg").is_empty());
    }

    #[test]
    fn ffprobe_ausgabe() {
        let text = "[STREAM]\ncodec_name=h264\ncodec_type=video\nwidth=1920\nheight=1080\navg_frame_rate=30000/1001\n\
                    disposition:attached_pic=0\n[/STREAM]\n[STREAM]\ncodec_name=aac\ncodec_type=audio\nsample_rate=48000\n\
                    channels=2\n[/STREAM]\n[FORMAT]\nduration=4000.2\nbit_rate=5000000\nTAG:TITLE=Urlaub\n[/FORMAT]\n";
        let z = aus_ffprobe(text);
        let namen: Vec<String> = z.iter().map(|(k, w)| format!("{k}={w}")).collect();
        assert_eq!(
            namen,
            ["Titel=Urlaub", "Dauer=1:06:40", "Auflösung=1920 × 1080", "Bildrate=29,97 Bilder/s", "Videoformat=H264",
             "Tonformat=AAC, 48 kHz, Stereo", "Bitrate=5000 kbit/s"]
        );
    }

    #[test]
    fn musik_mit_ffmpeg() {
        // Nur, wo ffmpeg da ist (in nexplorers Abhängigkeiten ist es das)
        let t = tempfile::tempdir().unwrap();
        let pfad = t.path().join("ton.ogg");
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-metadata", "title=Probe",
                   "-metadata", "artist=Niemand"])
            .arg(&pfad)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("ffmpeg fehlt, übersprungen");
            return;
        }
        let z = lesen(&pfad, "audio/ogg");
        let wert = |n: &str| z.iter().find(|(k, _)| k == n).map(|(_, w)| w.as_str());
        assert_eq!(wert("Titel"), Some("Probe"));
        assert_eq!(wert("Künstler"), Some("Niemand"));
        assert_eq!(wert("Dauer"), Some("0:03"));
        assert!(wert("Format").is_some_and(|f| f.contains("Mono")), "{z:?}");
    }
}
