//! 7z- und RAR-Archive mit Passwort über das Programm `7z` (Paket „7zip“): libarchive kann beide lesen, aber nicht
//! entschlüsseln. Alles ohne Passwort und ZIP mit Passwort macht weiter bsdtar (`archiv.rs`).
//!
//! Das Passwort bekommt 7z über die Standardeingabe; `-p…` als Argument wäre für andere Prozesse lesbar. Was 7z meldet,
//! wird in die Zeilen von bsdtar übersetzt („x name“, „x name: Fehler“), damit für beide derselbe Umgang mit
//! Beschädigtem gilt.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::archiv;
use crate::archivordner::{Archiveintrag, Inhalt};
use crate::archivpasswort::{Geheim, PASSWORT};
use crate::begrenzt;
use crate::dateiop::{self, Stand, Steuerung};
use crate::{sprache, t};

/// Als was 7z das Archiv öffnen soll, nach den ersten Bytes der Datei; `None`: nicht seine Sache
pub(crate) fn art(archiv: &Path) -> Option<&'static str> {
    let mut kopf = [0u8; 8];
    let mut f = fs::File::options().read(true).custom_flags(libc::O_NONBLOCK).open(archiv).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    f.read_exact(&mut kopf).ok()?;
    match kopf {
        [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => Some("-t7z"),
        [b'R', b'a', b'r', b'!', 0x1A, 0x07, 0x01, 0x00] => Some("-trar5"),
        [b'R', b'a', b'r', b'!', 0x1A, 0x07, 0x00, _] => Some("-trar"),
        _ => None,
    }
}

/// Wie das Programm hier heißt (Arch und Fedora `7z`, das Original `7zz`)
pub(crate) fn programm() -> Result<&'static str, String> {
    ["7z", "7zz"].into_iter().find(|p| crate::programme::ausfuehrbar(p)).ok_or_else(|| {
        t!("Für 7z- und RAR-Archive mit Passwort fehlt das Programm 7z (Paket „7zip“).").to_string()
    })
}

fn befehl(tun: &str) -> Result<Command, String> {
    let mut c = Command::new(programm()?);
    // Namen als UTF-8, Zeiten ohne Zeitzone; `-spd`: `*` und `?` in Namen sind keine Platzhalter
    c.env("LC_ALL", "C.UTF-8").env("TZ", "UTC").args([tun, "-y", "-spd", "-bd", "-bsp0"]);
    Ok(c)
}

/// Ein Eintrag der Liste von 7z
#[derive(Clone, Debug)]
pub(crate) struct Fund {
    /// Der Name, wie 7z ihn schreibt
    roh: String,
    /// Harte Verknüpfung (RAR): auf welchen Eintrag
    hart: Option<String>,
    pub eintrag: Archiveintrag,
}

/// Was `7z l -slt` über einen Eintrag sagt
fn eintrag(felder: &[(&str, &str)]) -> Option<Fund> {
    let feld = |k: &str| felder.iter().find(|(f, _)| *f == k).map_or("", |(_, w)| *w);
    let roh = feld("Path");
    if roh.is_empty() {
        return None;
    }
    // Führt der Name hinaus („../x“), hat er keinen Ort im Archiv; `will_hinaus` sieht ihn trotzdem
    let pfad = crate::archivordner::ort_von(roh).unwrap_or_default();
    // „D drwxr-xr-x“, „A lrwxrwxrwx“, unter Windows gepackt nur „DA“
    let teile = || feld("Attributes").split_whitespace();
    let unix = teile().find(|t| t.len() >= 10 && t.starts_with(['-', 'd', 'l', 'b', 'c', 'p', 's']));
    let ordner = feld("Folder") == "+"
        || unix.is_some_and(|t| t.starts_with('d'))
        || teile().any(|t| Some(t) != unix && t.contains('D'));
    let modus = unix.map_or(if ordner { 0o755 } else { 0o644 }, |t| {
        t.bytes().skip(1).take(9).fold(0, |m, b| m << 1 | u32::from(b != b'-' && b != b'S' && b != b'T'))
    });
    // Bei 7z steht das Ziel einer Verknüpfung in den (verschlüsselten) Daten, nicht in der Liste
    let ziel = feld("Symbolic Link");
    let verknuepfung = (!ziel.is_empty() || unix.is_some_and(|t| t.starts_with('l'))).then(|| ziel.to_string());
    let hart = Some(feld("Hard Link")).filter(|z| !z.is_empty()).map(str::to_string);
    let e = Archiveintrag {
        pfad,
        ordner,
        verknuepfung,
        // 7z holt sie von selbst richtig heraus
        hart: None,
        absolut: false,
        groesse: if ordner { 0 } else { feld("Size").parse().unwrap_or(0) },
        geaendert: zeit(feld("Modified")),
        modus,
        verschluesselt: feld("Encrypted") == "+",
    };
    Some(Fund { roh: roh.to_string(), hart, eintrag: e })
}

/// „2026-12-22 20:28:01.9460219“ (UTC)
fn zeit(text: &str) -> Option<SystemTime> {
    let z: Vec<i64> = text.get(..19)?.split(['-', ' ', ':']).map(|t| t.parse().ok()).collect::<Option<_>>()?;
    let [jahr, monat, tag, stunde, minute, sekunde] = z[..] else { return None };
    // SAFETY: tm ist ein einfacher Speicherbereich, timegm liest nur ihn
    let s = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = i32::try_from(jahr - 1900).ok()?;
        tm.tm_mon = monat as i32 - 1;
        tm.tm_mday = tag as i32;
        tm.tm_hour = stunde as i32;
        tm.tm_min = minute as i32;
        tm.tm_sec = sekunde as i32;
        libc::timegm(&mut tm)
    };
    let bruch = text.get(20..).unwrap_or("").chars().take(9).collect::<String>();
    let nano = format!("{bruch:0<9}").parse().unwrap_or(0);
    let abstand = Duration::from_secs(s.unsigned_abs());
    let zeit = if s >= 0 { UNIX_EPOCH.checked_add(abstand) } else { UNIX_EPOCH.checked_sub(abstand) };
    zeit?.checked_add(Duration::from_nanos(nano))
}

fn lesen(text: &str) -> Result<Vec<Fund>, String> {
    let mut liste = Vec::new();
    let mut felder: Vec<(&str, &str)> = Vec::new();
    for zeile in text.lines().chain([""]) {
        // Ein Eintrag beginnt mit „Path = “ und endet mit einer leeren Zeile; davor steht nur die Frage nach dem Passwort
        match zeile.split_once(" = ").or_else(|| zeile.strip_suffix(" =").map(|k| (k, ""))) {
            Some((k, w)) if k == "Path" || !felder.is_empty() => felder.push((k, w)),
            _ if zeile.is_empty() => {
                liste.extend(eintrag(&felder));
                felder.clear();
                if liste.len() > crate::archivordner::EINTRAEGE_HOECHSTENS {
                    return Err(t!("Es nennt mehr Einträge, als nexplorer verarbeiten kann.").into());
                }
            }
            _ => {}
        }
    }
    Ok(liste)
}

/// Die Einträge mit ihren Namen, wie 7z sie schreibt. `Ok(None)`: Das Passwort passt nicht (nur zu merken, wenn auch
/// die Namen verschlüsselt sind).
pub(crate) fn liste(archiv: &Path, passwort: &Geheim) -> Result<Option<Vec<Fund>>, String> {
    let art = art(archiv).ok_or(t!("Das ist kein Archiv, das nexplorer kennt, oder es ist beschädigt."))?;
    let mut c = befehl("l")?;
    c.args(["-slt", "-ba", art, "--"]).arg(archiv);
    const GRENZE: u64 = 512 * 1024 * 1024;
    let zeile = passwort.zeile();
    let aus = begrenzt::ausgabe_mit(&c, Some(zeile.bytes()), 600, GRENZE).ok_or(t!("7z ließ sich nicht starten."))?;
    if aus.daten.len() as u64 == GRENZE {
        return Err(t!("Es nennt mehr Einträge, als nexplorer verarbeiten kann.").into());
    }
    if aus.zu_lang {
        return Err(t!("Das Archiv zu lesen dauert zu lange.").into());
    }
    let liste = lesen(&String::from_utf8_lossy(&aus.daten))?;
    Ok((aus.gelungen || !liste.is_empty()).then_some(liste))
}

/// Passt das Passwort? Probiert an der kleinsten verschlüsselten Datei. Falsche scheitern gleich am Anfang; dauert es
/// länger (die Datei steckt hinten in einem großen Block), passt es.
pub(crate) fn passt(archiv: &Path, inhalt: &Inhalt, passwort: &Geheim) -> Result<bool, String> {
    if inhalt.namen_geheim {
        return Ok(liste(archiv, passwort)?.is_some());
    }
    let art = art(archiv).ok_or(sprache::t(PASSWORT))?;
    let kleinste = inhalt.eintraege.iter().filter(|e| e.verschluesselt && !e.ordner && e.groesse > 0).min_by_key(|e| e.groesse);
    let Some(e) = kleinste else { return Ok(true) };
    let mut c = befehl("t")?;
    c.args([art, &format!("-i!{}", e.pfad), "--"]).arg(archiv);
    let zeile = passwort.zeile();
    let aus = begrenzt::ausgabe_mit(&c, Some(zeile.bytes()), 15, 1 << 20).ok_or(t!("7z ließ sich nicht starten."))?;
    Ok(aus.gelungen || aus.zu_lang)
}

/// Der Name in der Schreibweise von bsdtar, die `archiv::entziffern` zurückübersetzt
fn verziffern(name: &str) -> String {
    name.replace('\\', r"\\")
}

/// Wie 7z Einträge nennt, als Liste für `archiv::entpacken` (Ordner mit „/“ hinten)
pub(crate) fn namen(liste: &[Fund]) -> Vec<String> {
    liste.iter().map(|f| verziffern(&f.roh) + if f.eintrag.ordner { "/" } else { "" }).collect()
}

/// Eine Zeile von 7z als Zeile von bsdtar: „- a.txt“ → „x a.txt“, „ERROR: CRC Failed : a.txt“ → „x a.txt: CRC Failed“
fn uebersetzen(zeile: &str) -> String {
    if let Some(name) = zeile.strip_prefix("+ ") {
        return format!("a {name}");
    }
    if let Some(name) = zeile.strip_prefix("- ").or_else(|| zeile.strip_prefix("T ")) {
        return format!("x {}", verziffern(name));
    }
    match zeile.strip_prefix("ERROR: ").and_then(|r| r.split_once(" : ")) {
        Some((fehler, name)) => format!("x {}: {fehler}", verziffern(name)),
        None => zeile.to_string(),
    }
}

/// Führt ein Eintrag hinaus oder liegt hinter einer Verknüpfung aus dem Archiv? 7z prüft das auch selbst; hier fällt
/// wie bei bsdtar das ganze Archiv durch, bevor etwas auf der Platte ist.
fn will_hinaus(liste: &[Fund]) -> bool {
    let hoch = |z: &str| z.split(['/', '\\']).any(|t| t == "..");
    let links: HashSet<&str> =
        liste.iter().filter(|f| f.eintrag.verknuepfung.is_some()).map(|f| f.eintrag.pfad.as_str()).collect();
    let hinter_link = |pfad: &str| {
        let mut oben = pfad;
        while let Some((o, _)) = oben.rsplit_once('/') {
            if links.contains(o) {
                return true;
            }
            oben = o;
        }
        false
    };
    liste.iter().any(|f| {
        hoch(&f.roh)
            || (!links.is_empty() && hinter_link(&f.eintrag.pfad))
            || f.hart.as_deref().is_some_and(|z| hoch(z) || z.starts_with('/') || links.contains(z) || hinter_link(z))
    })
}

static NAECHSTE: AtomicU64 = AtomicU64::new(0);

/// Entpackt nach `ziel`, alles oder nur `nur` (Orte im Archiv; Ordner samt Inhalt). Fehler als Zeilen wie von bsdtar.
#[allow(clippy::too_many_arguments)]
pub(crate) fn entpacken(
    archiv: &Path,
    passwort: &Geheim,
    liste: &[Fund],
    nur: Option<&[&String]>,
    ziel: &Path,
    stand: &mut Stand,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<(), Vec<String>> {
    if will_hinaus(liste) {
        return Err(vec!["Path contains '..'".into()]);
    }
    let art = art(archiv).ok_or_else(|| vec![sprache::t(PASSWORT).to_string()])?;
    let mut c = befehl("x").map_err(|e| vec![e])?;
    let mut o = std::ffi::OsString::from("-o");
    o.push(ziel);
    c.args(["-bb1", "-bso2", "-bse2", "-scsUTF-8", art]).arg(o);
    // Beliebig viele Namen: in einer Datei, eine Zeile je Name
    let mut wahl: Option<PathBuf> = None;
    if let Some(nur) = nur {
        let datei = ziel.join(format!(".nexplorer-wahl-{}-{}", std::process::id(), NAECHSTE.fetch_add(1, Ordering::Relaxed)));
        let geschrieben = fs::File::create(&datei).and_then(|mut f| nur.iter().try_for_each(|n| writeln!(f, "{n}")));
        if let Err(e) = geschrieben {
            let _ = fs::remove_file(&datei);
            return Err(vec![dateiop::fehlertext(&e)]);
        }
        let mut i = std::ffi::OsString::from("-i@");
        i.push(&datei);
        c.arg(i);
        wahl = Some(datei);
    }
    c.arg("--").arg(archiv);
    let ergebnis = archiv::laufen_mit(&mut c, Some(passwort), &mut uebersetzen, ziel, stand, steuerung, melden);
    if let Some(w) = wahl {
        let _ = fs::remove_file(w);
    }
    links_richten(ziel, liste);
    ergebnis
}

/// Eine Verknüpfung auf „/etc“ macht 7z zu einer auf „<Ziel>/etc“; nach dem Umbenennen des Ziels zeigte sie ins Leere.
/// Sie bekommt wieder, was im Archiv steht (wie bei bsdtar).
fn links_richten(ziel: &Path, liste: &[Fund]) {
    for f in liste.iter().filter(|f| f.eintrag.verknuepfung.is_some()) {
        let link = ziel.join(&f.eintrag.pfad);
        let Ok(wohin) = fs::read_link(&link) else { continue };
        if let Ok(rest) = wohin.strip_prefix(ziel) {
            let neu = Path::new("/").join(rest);
            let _ = fs::remove_file(&link).and_then(|_| std::os::unix::fs::symlink(neu, &link));
        }
    }
}

/// Packt ein 7z mit Passwort (AES-256). `quellen` wie bei `archiv::packen`: Ordner und Name darin.
pub(crate) fn packen(
    quellen: &[(PathBuf, PathBuf)],
    teil: &Path,
    passwort: &Geheim,
    namen_geheim: bool,
    stand: &mut Stand,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<(), Vec<String>> {
    let mut c = befehl("a").map_err(|e| vec![e])?;
    // `-p` ohne etwas dahinter: 7z fragt, und die Antwort kommt über die Standardeingabe. `-snl`: Verknüpfungen bleiben
    // welche, statt dass ihr Ziel hineinkommt.
    c.args(["-t7z", "-p", "-snl", "-bb1", "-bso2", "-bse2", if namen_geheim { "-mhe=on" } else { "-mhe=off" }]);
    let mut wurzel = PathBuf::new();
    // Aus einem Ordner: nur die Namen
    let namen: Vec<PathBuf> = match quellen {
        [(eltern, _), rest @ ..] if rest.iter().all(|(o, _)| o == eltern) => {
            c.current_dir(eltern);
            wurzel.clone_from(eltern);
            quellen.iter().map(|(_, n)| n.clone()).collect()
        }
        // Aus verschiedenen Ordnern: von ganzen Pfaden nimmt 7z nur den letzten Teil
        _ => quellen.iter().map(|(o, n)| o.join(n)).collect(),
    };
    // 7z schneidet in der Liste Leerraum am Rand ab; solche Namen bleiben in der Befehlszeile
    let zeilentreu = |p: &PathBuf| {
        p.to_str().is_some_and(|t| t.trim() == t && !t.contains(['\n', '\r', '"']))
    };
    let (in_liste, einzeln): (Vec<_>, Vec<_>) =
        namen.into_iter().partition(|n| archiv::Namensliste::noetig(quellen.len()) && zeilentreu(n));
    let mut _liste = None;
    if !in_liste.is_empty() {
        let l = archiv::Namensliste::neu(in_liste.into_iter().map(|n| n.into_os_string().into_encoded_bytes()))
            .map_err(|e| vec![dateiop::fehlertext(&e)])?;
        let mut i = std::ffi::OsString::from("-i@");
        i.push(&l.0);
        c.args(["-scsUTF-8".into(), i]);
        _liste = Some(l);
    }
    c.arg("--").arg(teil).args(einzeln);
    archiv::laufen_mit(&mut c, Some(passwort), &mut uebersetzen, &wurzel, stand, steuerung, melden)
}

/// Legt einen Ordner an, den nur der Benutzer selbst lesen kann
pub(crate) fn privater_ordner(pfad: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().recursive(true).mode(0o700).create(pfad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ausgabe_von_7z() {
        let text = "\nEnter password:\nPath = Fotos\nSize = 0\nModified = 2026-12-22 20:28:01.5\nAttributes = D drwxr-xr-x\nEncrypted = -\n\n\
            Path = Fotos/a = b.txt\nSize = 6\nPacked Size = \nModified = 1969-12-31 23:59:58\nAttributes = A -rw-r-----\nCRC = C3BA96E0\nEncrypted = +\n\n\
            Path = l\nSize = 4\nAttributes = A lrwxrwxrwx\nEncrypted = +\n\n\
            Path = win\nSize = 0\nAttributes = DA\nEncrypted = -\n\n\
            Path = rar\nFolder = -\nSize = 1\nAttributes = -rwxr-xr-x\nEncrypted = +\nSymbolic Link = ../x\n\n";
        let l = lesen(text).unwrap();
        assert_eq!(namen(&l), ["Fotos/", "Fotos/a = b.txt", "l", "win/", "rar"]);
        let e: Vec<&Archiveintrag> = l.iter().map(|f| &f.eintrag).collect();
        assert!(e[0].ordner && !e[0].verschluesselt && e[0].modus == 0o755);
        assert_eq!(e[0].geaendert, Some(UNIX_EPOCH + Duration::from_millis(1_797_971_281_500)));
        assert_eq!((e[1].groesse, e[1].modus, e[1].verschluesselt), (6, 0o640, true));
        assert_eq!(e[1].geaendert, Some(UNIX_EPOCH - Duration::from_secs(2)));
        assert_eq!((e[2].verknuepfung.as_deref(), e[4].verknuepfung.as_deref()), (Some(""), Some("../x")));
        assert!(e[3].ordner && !e[4].ordner);
    }

    #[test]
    fn zeilen_wie_von_bsdtar() {
        assert_eq!(uebersetzen("- a: b"), "x a: b");
        assert_eq!(uebersetzen(r"T a\b"), r"x a\\b");
        assert_eq!(uebersetzen("+ a"), "a a");
        assert_eq!(uebersetzen("ERROR: CRC Failed : a : b"), "x a : b: CRC Failed");
        assert_eq!(uebersetzen("Everything is Ok"), "Everything is Ok");
    }

    #[test]
    fn hinaus_faellt_auf() {
        let e = |p: &str, link: bool, hart: &str| Fund {
            roh: p.into(),
            hart: Some(hart.to_string()).filter(|h| !h.is_empty()),
            eintrag: Archiveintrag {
                hart: None,
                absolut: false,
                pfad: p.into(),
                ordner: false,
                verknuepfung: link.then(String::new),
                groesse: 1,
                geaendert: None,
                modus: 0o644,
                verschluesselt: true,
            },
        };
        let v = e("v", true, "");
        assert!(!will_hinaus(&[e("a", false, ""), v.clone(), e("vv/f", false, ""), e("h", false, "a")]));
        for (name, hart) in [("../f", ""), ("a/../../f", ""), ("v/f", ""), ("v/o/f", ""), ("h", "/etc/passwd"), ("h", "../x"), ("h", "v"), ("h", "v/x")] {
            assert!(will_hinaus(&[v.clone(), e(name, false, hart)]), "{name} {hart}");
        }
    }
}
