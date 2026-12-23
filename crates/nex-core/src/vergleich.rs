//! Vergleichen: zwei Textdateien Zeile für Zeile (Myers-Diff, nebeneinander ausgerichtet), andere Dateien Byte für
//! Byte, zwei Ordner Eintrag für Eintrag samt allem darin. Folgt keinen Verknüpfungen: bei ihnen zählt das Ziel, auf
//! das sie zeigen. Lange Läufe hören auf, sobald `abbruch` gesetzt ist.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::{t, tf};

/// Bis zu dieser Größe wird eine Textdatei Zeile für Zeile verglichen, darüber nur Byte für Byte
pub const TEXT_GRENZE: u64 = 4 * 1024 * 1024;
/// Mehr Bearbeitungsschritte verfolgt der Diff nicht; was dann noch anders ist, steht Zeile neben Zeile
const HOECHSTENS_SCHRITTE: usize = 4000;

/// Wie eine Zeile der nebeneinander gestellten Texte zu lesen ist
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zeilenart {
    Gleich,
    /// Links und rechts stehen verschiedene Zeilen an derselben Stelle
    Geaendert,
    NurLinks,
    NurRechts,
}

/// Eine Zeile nebeneinander: Nummer (ab 1) und Text je Seite, wo es eine gibt
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zeile {
    pub links: Option<(usize, String)>,
    pub rechts: Option<(usize, String)>,
    pub art: Zeilenart,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dateivergleich {
    /// `stellen`: wie viele zusammenhängende Unterschiede es gibt
    Text { zeilen: Vec<Zeile>, stellen: usize },
    /// `ab`: das erste Byte, in dem sie sich unterscheiden (bei gleicher Länge)
    Binaer { gleich: bool, ab: Option<u64>, links: u64, rechts: u64 },
}

/// Liest eine Datei als Text, wenn sie klein genug, UTF-8 und ohne Nullbytes ist
fn als_text(pfad: &Path) -> Result<Option<String>, String> {
    let m = fs::metadata(pfad).map_err(|e| fehlertext(pfad, &e))?;
    if !m.is_file() {
        return Err(tf!("„{}“ ist keine Datei.", name(pfad)));
    }
    if m.len() > TEXT_GRENZE {
        return Ok(None);
    }
    let mut daten = Vec::with_capacity(m.len() as usize);
    File::open(pfad).and_then(|mut f| f.read_to_end(&mut daten)).map_err(|e| fehlertext(pfad, &e))?;
    if daten.contains(&0) {
        return Ok(None);
    }
    Ok(String::from_utf8(daten).ok())
}

fn name(pfad: &Path) -> String {
    pfad.file_name().map_or_else(|| pfad.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

fn fehlertext(pfad: &Path, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => tf!("Keine Berechtigung, „{}“ zu lesen.", name(pfad)),
        std::io::ErrorKind::NotFound => tf!("„{}“ gibt es nicht mehr.", name(pfad)),
        _ => tf!("„{}“ ließ sich nicht lesen: {e}", name(pfad), crate::dateiop::fehlertext(e)),
    }
}

/// Zwei Dateien vergleichen
pub fn dateien(links: &Path, rechts: &Path, abbruch: &AtomicBool) -> Result<Dateivergleich, String> {
    match (als_text(links)?, als_text(rechts)?) {
        (Some(a), Some(b)) => Ok(texte(&a, &b)),
        _ => {
            let (gleich, ab) = bytes_gleich(links, rechts, abbruch)?;
            let groesse = |p: &Path| fs::metadata(p).map_or(0, |m| m.len());
            Ok(Dateivergleich::Binaer { gleich, ab, links: groesse(links), rechts: groesse(rechts) })
        }
    }
}

/// Byte für Byte; `ab` ist die erste Stelle, an der sie auseinandergehen (auch, wo die kürzere endet)
fn bytes_gleich(a: &Path, b: &Path, abbruch: &AtomicBool) -> Result<(bool, Option<u64>), String> {
    let mut fa = File::open(a).map_err(|e| fehlertext(a, &e))?;
    let mut fb = File::open(b).map_err(|e| fehlertext(b, &e))?;
    let (mut pa, mut pb) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    let mut stelle = 0u64;
    loop {
        if abbruch.load(Ordering::Relaxed) {
            return Err(t!("Abgebrochen.").into());
        }
        let na = voll_lesen(&mut fa, &mut pa).map_err(|e| fehlertext(a, &e))?;
        let nb = voll_lesen(&mut fb, &mut pb).map_err(|e| fehlertext(b, &e))?;
        let n = na.min(nb);
        if let Some(i) = (0..n).find(|&i| pa[i] != pb[i]) {
            return Ok((false, Some(stelle + i as u64)));
        }
        if na != nb {
            return Ok((false, Some(stelle + n as u64)));
        }
        if na == 0 {
            return Ok((true, None));
        }
        stelle += n as u64;
    }
}

/// Füllt den Puffer, so weit die Datei reicht
fn voll_lesen(f: &mut File, puffer: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < puffer.len() {
        match f.read(&mut puffer[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Jede verschiedene Zeile bekommt eine Nummer, dann vergleicht der Diff nur Zahlen
fn nummerieren<'a>(zeilen: &[&'a str], nummern: &mut HashMap<&'a str, u32>) -> Vec<u32> {
    zeilen
        .iter()
        .map(|z| {
            let n = nummern.len() as u32;
            *nummern.entry(z.trim_end_matches('\r')).or_insert(n)
        })
        .collect()
}

/// Zwei Texte nebeneinander. Zeilenenden zählen nicht (CRLF wie LF).
pub fn texte(a: &str, b: &str) -> Dateivergleich {
    let za: Vec<&str> = a.lines().collect();
    let zb: Vec<&str> = b.lines().collect();
    let mut nummern: HashMap<&str, u32> = HashMap::new();
    let ia = nummerieren(&za, &mut nummern);
    let ib = nummerieren(&zb, &mut nummern);
    let schritte = myers(&ia, &ib);
    let text = |z: &str| z.trim_end_matches('\r').to_string();
    let mut zeilen = Vec::with_capacity(za.len().max(zb.len()));
    let (mut weg, mut neu): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut stellen = 0;
    // Gesammelte Löschungen und Einfügungen paarweise nebeneinander, der Rest allein
    let mut abschliessen = |weg: &mut Vec<usize>, neu: &mut Vec<usize>, zeilen: &mut Vec<Zeile>| {
        if weg.is_empty() && neu.is_empty() {
            return;
        }
        stellen += 1;
        for k in 0..weg.len().max(neu.len()) {
            let l = weg.get(k).map(|&i| (i + 1, text(za[i])));
            let r = neu.get(k).map(|&j| (j + 1, text(zb[j])));
            let art = match (&l, &r) {
                (Some(_), Some(_)) => Zeilenart::Geaendert,
                (Some(_), None) => Zeilenart::NurLinks,
                _ => Zeilenart::NurRechts,
            };
            zeilen.push(Zeile { links: l, rechts: r, art });
        }
        weg.clear();
        neu.clear();
    };
    for s in schritte {
        match s {
            Schritt::Gleich(i, j) => {
                abschliessen(&mut weg, &mut neu, &mut zeilen);
                zeilen.push(Zeile {
                    links: Some((i + 1, text(za[i]))),
                    rechts: Some((j + 1, text(zb[j]))),
                    art: Zeilenart::Gleich,
                });
            }
            Schritt::Weg(i) => weg.push(i),
            Schritt::Neu(j) => neu.push(j),
        }
    }
    abschliessen(&mut weg, &mut neu, &mut zeilen);
    Dateivergleich::Text { zeilen, stellen }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Schritt {
    Gleich(usize, usize),
    Weg(usize),
    Neu(usize),
}

/// Kürzeste Folge von Schritten von `a` nach `b` (Myers, O((N+M)·D)). Gleicher Anfang und gleiches Ende werden vorher
/// abgetrennt; braucht die Mitte mehr als `HOECHSTENS_SCHRITTE`, gilt sie als ganz verschieden.
fn myers(a: &[u32], b: &[u32]) -> Vec<Schritt> {
    let vorne = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let hinten = a[vorne..].iter().rev().zip(b[vorne..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[vorne..a.len() - hinten], &b[vorne..b.len() - hinten]);
    let mut aus: Vec<Schritt> = (0..vorne).map(|i| Schritt::Gleich(i, i)).collect();
    match mitte(ma, mb) {
        Some(schritte) => aus.extend(schritte.into_iter().map(|s| match s {
            Schritt::Gleich(i, j) => Schritt::Gleich(i + vorne, j + vorne),
            Schritt::Weg(i) => Schritt::Weg(i + vorne),
            Schritt::Neu(j) => Schritt::Neu(j + vorne),
        })),
        None => {
            aus.extend((0..ma.len()).map(|i| Schritt::Weg(i + vorne)));
            aus.extend((0..mb.len()).map(|j| Schritt::Neu(j + vorne)));
        }
    }
    let (ea, eb) = (a.len() - hinten, b.len() - hinten);
    aus.extend((0..hinten).map(|k| Schritt::Gleich(ea + k, eb + k)));
    aus
}

fn mitte(a: &[u32], b: &[u32]) -> Option<Vec<Schritt>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m) as usize;
    if max == 0 {
        return Some(Vec::new());
    }
    let grenze = max.min(HOECHSTENS_SCHRITTE);
    let versatz = grenze as isize + 1;
    let mut v = vec![0isize; 2 * versatz as usize + 1];
    let mut spur: Vec<Vec<isize>> = Vec::new();
    let mut fertig = None;
    'aussen: for d in 0..=grenze as isize {
        spur.push(v.clone());
        let mut k = -d;
        while k <= d {
            let idx = (k + versatz) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) { v[idx + 1] } else { v[idx - 1] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                fertig = Some(d);
                break 'aussen;
            }
            k += 2;
        }
    }
    let d_ende = fertig?;
    // Rückwärts durch die Spur
    let mut schritte = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..=d_ende).rev() {
        let v = &spur[d as usize];
        let k = x - y;
        let idx = |k: isize| (k + versatz) as usize;
        let vorher_k = if k == -d || (k != d && v[idx(k - 1)] < v[idx(k + 1)]) { k + 1 } else { k - 1 };
        let vx = v[idx(vorher_k)];
        let vy = vx - vorher_k;
        while x > vx && y > vy {
            x -= 1;
            y -= 1;
            schritte.push(Schritt::Gleich(x as usize, y as usize));
        }
        if x == vx {
            y -= 1;
            schritte.push(Schritt::Neu(y as usize));
        } else {
            x -= 1;
            schritte.push(Schritt::Weg(x as usize));
        }
    }
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        schritte.push(Schritt::Gleich(x as usize, y as usize));
    }
    schritte.reverse();
    Some(schritte)
}

/// Wie ein Eintrag in beiden Ordnern dasteht
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    Gleich,
    Anders,
    NurLinks,
    NurRechts,
    /// Auf einer Seite nicht zu lesen (keine Berechtigung, defekt)
    Unlesbar,
}

/// Ein Eintrag des Ordnervergleichs, `pfad` relativ zu beiden Ordnern
#[derive(Clone, Debug, PartialEq)]
pub struct Eintrag {
    pub pfad: PathBuf,
    pub ordner: bool,
    pub stand: Stand,
    pub groesse: (Option<u64>, Option<u64>),
    pub geaendert: (Option<SystemTime>, Option<SystemTime>),
    /// Links, rechts: eine Verknüpfung
    pub verknuepft: (bool, bool),
}

/// Zwei Ordner samt allem darin. `melden` bekommt die Zahl der bisher verglichenen Einträge. Ein Ordner, den es auf
/// beiden Seiten gibt, ist gleich, wenn alles darin gleich ist; was nur auf einer Seite liegt, steht als ein Eintrag da
/// (sein Inhalt nicht einzeln). Was sich nicht lesen lässt, ist [`Stand::Unlesbar`] und hält den Rest nicht auf.
pub fn ordner(
    links: &Path,
    rechts: &Path,
    abbruch: &AtomicBool,
    melden: &mut dyn FnMut(usize),
) -> Result<Vec<Eintrag>, String> {
    for p in [links, rechts] {
        if !fs::metadata(p).map_err(|e| fehlertext(p, &e))?.is_dir() {
            return Err(tf!("„{}“ ist kein Ordner.", name(p)));
        }
    }
    let mut aus = Vec::new();
    let mut gezaehlt = 0;
    ordner_rein(links, rechts, Path::new(""), abbruch, &mut aus, &mut gezaehlt, melden)?;
    Ok(aus)
}

/// Vergleicht den Inhalt; gibt zurück, ob alles gleich ist
fn ordner_rein(
    links: &Path,
    rechts: &Path,
    rel: &Path,
    abbruch: &AtomicBool,
    aus: &mut Vec<Eintrag>,
    gezaehlt: &mut usize,
    melden: &mut dyn FnMut(usize),
) -> Result<bool, String> {
    let namen = |p: &Path| -> Result<BTreeSet<Vec<u8>>, String> {
        Ok(fs::read_dir(p)
            .map_err(|e| fehlertext(p, &e))?
            .flatten()
            .map(|e| e.file_name().as_bytes().to_vec())
            .collect())
    };
    let (nl, nr) = (namen(links)?, namen(rechts)?);
    let mut alles_gleich = true;
    for n in nl.union(&nr) {
        if abbruch.load(Ordering::Relaxed) {
            return Err(t!("Abgebrochen.").into());
        }
        let n = std::ffi::OsStr::from_bytes(n);
        let (pl, pr, r) = (links.join(n), rechts.join(n), rel.join(n));
        let (ml, mr) = (fs::symlink_metadata(&pl).ok().filter(|_| nl.contains(n.as_bytes())), fs::symlink_metadata(&pr).ok().filter(|_| nr.contains(n.as_bytes())));
        let zeit = |m: &Option<fs::Metadata>| m.as_ref().and_then(|m| m.modified().ok());
        let groesse = |m: &Option<fs::Metadata>| m.as_ref().filter(|m| m.is_file()).map(|m| m.len());
        let ist_ordner = |m: &Option<fs::Metadata>| m.as_ref().is_some_and(|m| m.is_dir());
        let verknuepft = |m: &Option<fs::Metadata>| m.as_ref().is_some_and(|m| m.file_type().is_symlink());
        *gezaehlt += 1;
        if (*gezaehlt).is_multiple_of(64) {
            melden(*gezaehlt);
        }
        let stelle = aus.len();
        let stand = match (&ml, &mr) {
            (Some(_), None) => Stand::NurLinks,
            (None, Some(_)) => Stand::NurRechts,
            (None, None) => continue,
            (Some(a), Some(b)) if a.is_dir() && b.is_dir() => {
                // Der Ordner kommt vor seinen Inhalt; sein Stand steht erst danach fest
                aus.push(Eintrag {
                    pfad: r.clone(),
                    ordner: true,
                    stand: Stand::Gleich,
                    groesse: (None, None),
                    geaendert: (zeit(&ml), zeit(&mr)),
                    verknuepft: (false, false),
                });
                match ordner_rein(&pl, &pr, &r, abbruch, aus, gezaehlt, melden) {
                    Ok(true) => {}
                    Ok(false) => {
                        aus[stelle].stand = Stand::Anders;
                        alles_gleich = false;
                    }
                    Err(e) if abbruch.load(Ordering::Relaxed) => return Err(e),
                    Err(_) => {
                        aus[stelle].stand = Stand::Unlesbar;
                        alles_gleich = false;
                    }
                }
                continue;
            }
            (Some(a), Some(b)) if a.is_file() && b.is_file() => {
                if a.len() != b.len() {
                    Stand::Anders
                } else {
                    match bytes_gleich(&pl, &pr, abbruch) {
                        Ok((true, _)) => Stand::Gleich,
                        Ok((false, _)) => Stand::Anders,
                        Err(e) if abbruch.load(Ordering::Relaxed) => return Err(e),
                        Err(_) => Stand::Unlesbar,
                    }
                }
            }
            (Some(a), Some(b)) if a.file_type().is_symlink() && b.file_type().is_symlink() => {
                if fs::read_link(&pl).ok() == fs::read_link(&pr).ok() {
                    Stand::Gleich
                } else {
                    Stand::Anders
                }
            }
            // Datei gegen Ordner, Verknüpfung gegen Datei …
            _ => Stand::Anders,
        };
        if stand != Stand::Gleich {
            alles_gleich = false;
        }
        aus.push(Eintrag {
            pfad: r,
            ordner: ist_ordner(&ml) || ist_ordner(&mr),
            stand,
            groesse: (groesse(&ml), groesse(&mr)),
            geaendert: (zeit(&ml), zeit(&mr)),
            verknuepft: (verknuepft(&ml), verknuepft(&mr)),
        });
    }
    Ok(alles_gleich)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arten(v: &Dateivergleich) -> Vec<(Option<usize>, Option<usize>, Zeilenart)> {
        let Dateivergleich::Text { zeilen, .. } = v else { panic!("kein Text") };
        zeilen.iter().map(|z| (z.links.as_ref().map(|l| l.0), z.rechts.as_ref().map(|r| r.0), z.art)).collect()
    }

    #[test]
    fn texte_nebeneinander() {
        use Zeilenart::*;
        let v = texte("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
        assert_eq!(
            arten(&v),
            [(Some(1), Some(1), Gleich), (Some(2), Some(2), Geaendert), (Some(3), Some(3), Gleich),
             (Some(4), Some(4), Gleich), (None, Some(5), NurRechts)]
        );
        let Dateivergleich::Text { stellen, .. } = v else { unreachable!() };
        assert_eq!(stellen, 2);
        // Eine Zeile weg mitten drin, CRLF wie LF
        assert_eq!(
            arten(&texte("x\r\ny\r\nz\r\n", "x\nz\n")),
            [(Some(1), Some(1), Gleich), (Some(2), None, NurLinks), (Some(3), Some(2), Gleich)]
        );
        // Gleiche Texte: keine Stelle
        assert!(matches!(texte("a\nb", "a\nb"), Dateivergleich::Text { stellen: 0, .. }));
        assert!(matches!(texte("", ""), Dateivergleich::Text { stellen: 0, .. }));
    }

    #[test]
    fn myers_ist_kuerzest_und_vollstaendig() {
        // Jede Zeile beider Seiten kommt genau einmal vor, in Reihenfolge
        let a: Vec<u32> = (0..300).map(|i| (i * 7 % 13) as u32).collect();
        let b: Vec<u32> = (0..280).map(|i| (i * 5 % 11) as u32).collect();
        let s = myers(&a, &b);
        let li: Vec<usize> = s.iter().filter_map(|s| match s { Schritt::Gleich(i, _) | Schritt::Weg(i) => Some(*i), _ => None }).collect();
        let re: Vec<usize> = s.iter().filter_map(|s| match s { Schritt::Gleich(_, j) | Schritt::Neu(j) => Some(*j), _ => None }).collect();
        assert_eq!(li, (0..300).collect::<Vec<_>>());
        assert_eq!(re, (0..280).collect::<Vec<_>>());
        assert!(s.iter().all(|s| !matches!(s, Schritt::Gleich(i, j) if a[*i] != b[*j])));
        // „abcabba“ → „cbabac“: Myers' Beispiel braucht fünf Schritte
        let z = |t: &str| t.bytes().map(u32::from).collect::<Vec<_>>();
        let s = myers(&z("abcabba"), &z("cbabac"));
        assert_eq!(s.iter().filter(|s| !matches!(s, Schritt::Gleich(..))).count(), 5);
    }

    #[test]
    fn dateien_text_oder_bytes() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        fs::write(w.join("a.txt"), "eins\nzwei\n").unwrap();
        fs::write(w.join("b.txt"), "eins\ndrei\n").unwrap();
        fs::write(w.join("a.bin"), [1u8, 0, 2, 3]).unwrap();
        fs::write(w.join("b.bin"), [1u8, 0, 2, 4]).unwrap();
        let nein = AtomicBool::new(false);
        assert!(matches!(dateien(&w.join("a.txt"), &w.join("b.txt"), &nein), Ok(Dateivergleich::Text { stellen: 1, .. })));
        assert_eq!(
            dateien(&w.join("a.bin"), &w.join("b.bin"), &nein),
            Ok(Dateivergleich::Binaer { gleich: false, ab: Some(3), links: 4, rechts: 4 })
        );
        assert_eq!(
            dateien(&w.join("a.bin"), &w.join("a.bin"), &nein),
            Ok(Dateivergleich::Binaer { gleich: true, ab: None, links: 4, rechts: 4 })
        );
        assert!(dateien(&w.join("a.txt"), &w.join("fehlt"), &nein).is_err());
    }

    #[test]
    fn ordner_vergleichen() {
        let t = tempfile::tempdir().unwrap();
        let (l, r) = (t.path().join("l"), t.path().join("r"));
        for d in [&l, &r] {
            fs::create_dir_all(d.join("sub/tief")).unwrap();
            fs::write(d.join("gleich.txt"), "x").unwrap();
            fs::write(d.join("sub/tief/auch.txt"), "y").unwrap();
        }
        fs::write(l.join("anders.txt"), "abc").unwrap();
        fs::write(r.join("anders.txt"), "abd").unwrap();
        fs::write(l.join("sub/links.txt"), "").unwrap();
        fs::create_dir(r.join("nurrechts")).unwrap();
        fs::write(r.join("nurrechts/drin.txt"), "").unwrap();
        let v = ordner(&l, &r, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let s: Vec<(String, Stand)> = v.iter().map(|e| (e.pfad.to_string_lossy().into_owned(), e.stand)).collect();
        use Stand::*;
        assert_eq!(
            s,
            [
                ("anders.txt".into(), Anders),
                ("gleich.txt".into(), Gleich),
                ("nurrechts".into(), NurRechts),
                ("sub".into(), Anders),
                ("sub/links.txt".into(), NurLinks),
                ("sub/tief".into(), Gleich),
                ("sub/tief/auch.txt".into(), Gleich),
            ]
        );
        assert_eq!(v[0].groesse, (Some(3), Some(3)));
        assert!(v[2].ordner);
        assert!(ordner(&l, &l.join("gleich.txt"), &AtomicBool::new(false), &mut |_| {}).is_err());
        assert!(ordner(&l, &r, &AtomicBool::new(true), &mut |_| {}).is_err());
    }

    #[test]
    fn unlesbares_haelt_den_rest_nicht_auf() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let t = tempfile::tempdir().unwrap();
        let (l, r) = (t.path().join("l"), t.path().join("r"));
        for s in [&l, &r] {
            fs::create_dir_all(s.join("zu")).unwrap();
            for n in ["a", "geheim", "z", "zu/x"] {
                fs::write(s.join(n), "gleich").unwrap();
            }
        }
        fs::write(l.join("verweis"), "Datei").unwrap();
        // Die Verknüpfung ist die neuere: Nach der Zeit allein ersetzte sie die Datei
        let alt = SystemTime::now() - std::time::Duration::from_secs(3600);
        File::options().write(true).open(l.join("verweis")).unwrap().set_modified(alt).unwrap();
        symlink("a", r.join("verweis")).unwrap();
        let sperren = |rechte: (u32, u32)| {
            fs::set_permissions(l.join("geheim"), fs::Permissions::from_mode(rechte.0)).unwrap();
            fs::set_permissions(r.join("zu"), fs::Permissions::from_mode(rechte.1)).unwrap();
        };
        sperren((0, 0));
        if File::open(l.join("geheim")).is_ok() {
            return; // als root ist alles lesbar
        }
        let v = ordner(&l, &r, &AtomicBool::new(false), &mut |_| {});
        sperren((0o644, 0o755));
        let v = v.unwrap();
        let kurz: Vec<_> = v.iter().map(|e| (e.pfad.to_str().unwrap(), e.stand, e.verknuepft)).collect();
        let nein = (false, false);
        assert_eq!(kurz, [("a", Stand::Gleich, nein), ("geheim", Stand::Unlesbar, nein), ("verweis", Stand::Anders, (false, true)),
            ("z", Stand::Gleich, nein), ("zu", Stand::Unlesbar, nein)]);
        use crate::angleichen::vorschlag;
        assert_eq!([1, 2, 4].map(|i| (vorschlag(&v[i], true), vorschlag(&v[i], false))),
            [(None, None), (Some(false), Some(false)), (None, None)], "eine Verknüpfung nie von selbst gegen eine Datei tauschen");
    }
}
