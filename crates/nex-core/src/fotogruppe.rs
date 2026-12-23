//! RAW und JPEG als ein Foto: Welche Dateien gehören zu derselben Aufnahme?
//!
//! Eine Kamera schreibt „IMG_1234.CR3“ und „IMG_1234.JPG“, ein Bildprogramm legt „IMG_1234.xmp“ (darktable:
//! „IMG_1234.CR3.xmp“) daneben, das iPhone „IMG_1234.AAE“. Zusammen sind sie ein Foto, wenn sie
//!
//! - im selben Ordner liegen und bis zur Endung genau gleich heißen (Groß/klein zählt nur bei der Endung nicht),
//! - mindestens eine RAW-Datei dabei ist
//! - und dazu mindestens ein Bild aus der Kamera (JPEG, HEIC) oder eine Beidatei (XMP, AAE).
//!
//! Alles andere bleibt für sich: „Brief.odt“ und „Brief.pdf“ sowieso, aber auch ein PNG oder TIFF neben dem RAW, denn
//! das hat jemand daraus gemacht. Ein JPEG mit XMP, aber ohne RAW, ist ebenfalls kein Fall dafür.
//!
//! Hier steht auch, was ein Foto beim Umbenennen und Kopieren zusammenhält: ein gemeinsamer Namensstamm, und entweder
//! alle Dateien oder keine.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::dateiop::{self, Bericht};
use crate::{sprache, tf, tn};

const RAW: &[&str] = &[
    "raw", "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "sr2", "srf", "orf", "rw2", "raf", "pef", "srw", "3fr", "fff",
    "iiq", "x3f", "rwl", "dcr", "kdc", "mrw", "erf", "mef", "mos", "gpr",
];
/// Was die Kamera neben dem RAW schreibt; das vorderste wird gezeigt
const BILDER: &[(&str, &str)] =
    &[("jpg", "JPG"), ("jpeg", "JPG"), ("jpe", "JPG"), ("heic", "HEIC"), ("heif", "HEIC"), ("hif", "HEIC")];
const BEIDATEIEN: &[(&str, &str)] = &[("xmp", "XMP"), ("aae", "AAE")];

/// In dieser Reihenfolge stehen die Dateien eines Fotos: zuerst, was gezeigt wird
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rolle {
    /// mit dem Platz in `BILDER`
    Bild(u8),
    Raw,
    Beidatei(u8),
}

fn rolle(endung: &[u8]) -> Option<Rolle> {
    let stelle = |liste: &[(&str, &str)]| liste.iter().position(|(e, _)| endung.eq_ignore_ascii_case(e.as_bytes()));
    if let Some(i) = stelle(BILDER) {
        return Some(Rolle::Bild(i as u8));
    }
    if let Some(i) = stelle(BEIDATEIEN) {
        return Some(Rolle::Beidatei(i as u8));
    }
    RAW.iter().any(|e| endung.eq_ignore_ascii_case(e.as_bytes())).then_some(Rolle::Raw)
}

/// Pfad ohne Endung und die Endung; `None` ohne Endung (auch „.jpg“ allein)
fn zerlegen(pfad: &[u8]) -> Option<(&[u8], &[u8])> {
    let anfang = pfad.iter().rposition(|&b| b == b'/').map_or(0, |i| i + 1);
    let punkt = pfad.iter().rposition(|&b| b == b'.').filter(|&i| i > anfang)?;
    Some((&pfad[..punkt], &pfad[punkt + 1..]))
}

/// Ein Foto aus mehreren Dateien
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foto {
    /// Die Nummern seiner Dateien, die gezeigte zuerst, dann weitere Bilder, RAW und Beidateien
    pub dateien: Vec<usize>,
    /// „RAW+JPG“, ohne Bild „RAW+XMP“
    pub zeichen: String,
}

/// Findet die Fotos unter `dateien` (Nummer und ganzer Pfad; Ordner gehören nicht hinein). Ohne RAW-Datei ist es
/// nach einem Durchgang fertig.
pub fn finden<'a>(dateien: impl Iterator<Item = (usize, &'a Path)>) -> Vec<Foto> {
    let mut fotos: HashMap<&[u8], Vec<(Rolle, &[u8], usize)>> = HashMap::new();
    let mut andere: Vec<(Rolle, &[u8], usize)> = Vec::new();
    for (i, pfad) in dateien {
        let ganz = pfad.as_os_str().as_bytes();
        let Some((stamm, endung)) = zerlegen(ganz) else { continue };
        match rolle(endung) {
            Some(Rolle::Raw) => fotos.entry(stamm).or_default().push((Rolle::Raw, ganz, i)),
            Some(r) => andere.push((r, ganz, i)),
            None => {}
        }
    }
    if fotos.is_empty() {
        return Vec::new();
    }
    // Erst alle Bilder: Eine Beidatei mit doppelter Endung nennt die Datei, zu der sie gehört, und die muss es geben
    andere.sort_unstable();
    for (r, ganz, i) in andere {
        let Some((stamm, _)) = zerlegen(ganz) else { continue };
        let doppelt = zerlegen(stamm).filter(|(vorn, _)| {
            matches!(r, Rolle::Beidatei(_))
                && fotos.get(vorn).is_some_and(|f| {
                    f.iter().any(|(b, g, _)| !matches!(b, Rolle::Beidatei(_)) && g.eq_ignore_ascii_case(stamm))
                })
        });
        if let Some(f) = fotos.get_mut(doppelt.map_or(stamm, |(vorn, _)| vorn)) {
            f.push((r, ganz, i));
        }
    }
    let mut aus: Vec<Foto> = fotos
        .into_values()
        .filter(|f| f.iter().any(|(r, _, _)| *r != Rolle::Raw))
        .map(|mut f| {
            f.sort_unstable();
            let zeichen = f.iter().find_map(|(r, _, _)| match r {
                Rolle::Bild(i) => Some(BILDER[*i as usize].1),
                Rolle::Beidatei(i) => Some(BEIDATEIEN[*i as usize].1),
                Rolle::Raw => None,
            });
            Foto { zeichen: format!("RAW+{}", zeichen.unwrap_or_default()), dateien: f.into_iter().map(|(_, _, i)| i).collect() }
        })
        .collect();
    aus.sort_unstable_by_key(|f| f.dateien[0]);
    aus
}

fn rolle_von(name: &str) -> Option<Rolle> {
    rolle(zerlegen(name.as_bytes())?.1)
}

/// Eine Datei mit Angaben zu einem Foto („IMG_1.xmp“), dem Namen nach
pub(crate) fn ist_beidatei(name: &str) -> bool {
    matches!(rolle_von(name), Some(Rolle::Beidatei(_)))
}

/// Ein Foto, dem Namen nach (RAW oder Bild, keine Beidatei)
pub(crate) fn ist_foto(name: &str) -> bool {
    matches!(rolle_von(name), Some(Rolle::Bild(_) | Rolle::Raw))
}

/// Teilt eine Auswahl in Fotos und einzelne Einträge, in der Reihenfolge, in der sie zuerst vorkommen. Schaut auf dem
/// Datenträger nach, ob nicht ein Ordner so heißt.
pub fn aufteilen(pfade: &[PathBuf]) -> Vec<Vec<PathBuf>> {
    let mut fotos = finden(pfade.iter().map(PathBuf::as_path).enumerate());
    fotos.retain(|f| !f.dateien.iter().any(|&i| fs::symlink_metadata(&pfade[i]).is_ok_and(|d| d.is_dir())));
    let mut zu: HashMap<usize, usize> = HashMap::new();
    for (f, foto) in fotos.iter().enumerate() {
        zu.extend(foto.dateien.iter().map(|&i| (i, f)));
    }
    let mut fertig = HashSet::new();
    let mut aus = Vec::new();
    for (i, p) in pfade.iter().enumerate() {
        match zu.get(&i) {
            None => aus.push(vec![p.clone()]),
            Some(&f) if fertig.insert(f) => aus.push(fotos[f].dateien.iter().map(|&k| pfade[k].clone()).collect()),
            Some(_) => {}
        }
    }
    aus
}

/// Der gemeinsame Namensstamm eines Fotos (`dateien` mit der gezeigten zuerst)
pub fn stamm(dateien: &[PathBuf]) -> Option<&OsStr> {
    dateien.first()?.file_stem()
}

/// Was hinter dem gemeinsamen Stamm steht („.CR3.xmp“)
fn rest<'a>(datei: &'a Path, stamm: &OsStr) -> Option<&'a OsStr> {
    datei.file_name()?.as_bytes().strip_prefix(stamm.as_bytes()).filter(|r| r.starts_with(b".")).map(OsStr::from_bytes)
}

fn zusammen(stamm: &OsStr, rest: &OsStr) -> OsString {
    let mut name = stamm.as_bytes().to_vec();
    name.extend_from_slice(rest.as_bytes());
    OsString::from_vec(name)
}

/// Alle Dateien eines Fotos mit neuem Stamm: (vorher, nachher). `None`, wenn eine nicht dazu passt.
pub fn mit_stamm(dateien: &[PathBuf], neu: &OsStr) -> Option<Vec<(PathBuf, PathBuf)>> {
    let alt = stamm(dateien)?;
    dateien.iter().map(|d| Some((d.clone(), d.with_file_name(zusammen(neu, rest(d, alt)?))))).collect()
}

/// Der neue Stamm aus dem, was jemand eingetippt hat: Eine Endung, die das Foto hat, gehört nicht dazu
pub fn stamm_aus_eingabe<'a>(dateien: &[PathBuf], eingabe: &'a str) -> &'a str {
    let eingabe = eingabe.trim();
    match eingabe.rfind('.') {
        Some(i) if i > 0 && dateien.iter().any(|d| d.extension().is_some_and(|e| e.eq_ignore_ascii_case(&eingabe[i + 1..]))) => {
            &eingabe[..i]
        }
        _ => eingabe,
    }
}

/// Ein Stamm „IMG_1234 (2)“, unter dem in `ordner` noch nichts liegt: Ein Foto bekommt eine gemeinsame Nummer, sonst
/// stünde sein RAW danach neben einem fremden JPEG.
pub fn freier_stamm(ordner: &Path, stamm: &OsStr) -> OsString {
    let da: Vec<OsString> = fs::read_dir(ordner).map(|l| l.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    (2u64..)
        .map(|n| zusammen(stamm, OsStr::new(&format!(" ({n})"))))
        .find(|s| {
            // Auf Laufwerken ohne Groß/klein (Speicherkarten) ist „img (2).jpg“ derselbe Name
            let l = s.len();
            !da.iter().any(|d| d.len() > l && d.as_bytes()[l] == b'.' && d.as_bytes()[..l].eq_ignore_ascii_case(s.as_bytes()))
        })
        .expect("irgendeine Nummer ist frei")
}

/// Benennt Fotos (und einzelne Einträge) um, je Eintrag in `gruppen` seine Dateien als (vorher, nachher). Jedes Foto
/// ganz oder gar nicht: Ist auch nur ein Name vergeben, bleibt es, wie es ist, und scheitert mittendrin eine Datei,
/// bekommen die anderen ihren alten Namen zurück.
pub fn umbenennen(gruppen: &[Vec<(PathBuf, PathBuf)>]) -> Bericht {
    let quellen: HashSet<&Path> = gruppen.iter().flatten().map(|(v, _)| v.as_path()).collect();
    let mut vorab = Bericht::default();
    let frei: Vec<&Vec<(PathBuf, PathBuf)>> = gruppen
        .iter()
        .filter(|g| {
            let belegt = g.iter().find(|(v, n)| {
                v != n && !quellen.contains(n.as_path()) && fs::symlink_metadata(n).is_ok() && !dateiop::nur_schreibweise(v, n)
            });
            if let Some((_, n)) = belegt {
                vorab.fehler.push(tf!("„{}“ gibt es hier schon.", name(n)) + " " + &geblieben(g));
            }
            belegt.is_none()
        })
        .collect();
    let paare: Vec<_> = frei.iter().flat_map(|g| g.iter().cloned()).collect();
    let mut bericht = crate::serienname::ausfuehren(&paare);
    let geklappt: HashSet<PathBuf> = bericht.quellen.iter().cloned().collect();
    for g in frei {
        let zu_tun: Vec<_> = g.iter().filter(|(v, n)| v != n).collect();
        let fertig: Vec<_> = zu_tun.iter().filter(|(v, _)| geklappt.contains(v)).collect();
        if fertig.is_empty() || fertig.len() == zu_tun.len() {
            continue;
        }
        for (vorher, nachher) in fertig {
            if dateiop::umbenennen_genau(nachher, vorher).is_err() {
                // Bleibt im Bericht (und damit in Rückgängig), was nicht zurückging
                bericht.fehler.push(tf!("„{}“ heißt jetzt „{}“.", name(vorher), name(nachher)));
                continue;
            }
            if let Some(i) = bericht.quellen.iter().position(|q| q == vorher) {
                bericht.quellen.remove(i);
                bericht.ziele.remove(i);
                bericht.erledigt -= 1;
            }
        }
        bericht.fehler.push(geblieben(g));
    }
    vorab.anhaengen(bericht);
    vorab
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

fn geblieben(g: &[(PathBuf, PathBuf)]) -> String {
    let erste = g.first().map(|(v, _)| name(v)).unwrap_or_default();
    match g.len() {
        1 => tf!("„{}“ bleibt, wie es ist.", erste),
        n => tf!("Das Foto „{erste}“ ({n} Dateien) bleibt, wie es ist.", erste, n),
    }
}

/// Wie viel eine Auswahl wirklich ist: „1 Foto, 3 Dateien“, „5 Elemente, davon 2 Fotos mit 6 Dateien“, ohne Fotos
/// „5 Elemente“. `elemente` zählt jedes Foto einmal.
pub fn umfang(elemente: usize, fotos: usize, dateien: usize) -> String {
    let dateien = sprache::zahl(dateien as u64);
    match fotos {
        0 => tn!(elemente, "1 Element|{n} Elemente"),
        n if n == elemente => tn!(n, "1 Foto, {dateien} Dateien|{n} Fotos, {dateien} Dateien", dateien),
        n => {
            let elemente = sprache::zahl(elemente as u64);
            tn!(
                n,
                "{elemente} Elemente, davon 1 Foto mit {dateien} Dateien|\
                 {elemente} Elemente, davon {n} Fotos mit {dateien} Dateien",
                elemente,
                dateien
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Die Fotos als Namen, die gezeigte Datei zuerst
    fn fotos(namen: &[&str]) -> Vec<(String, Vec<String>)> {
        let pfade: Vec<PathBuf> = namen.iter().map(|n| Path::new("/f").join(n)).collect();
        finden(pfade.iter().map(PathBuf::as_path).enumerate())
            .into_iter()
            .map(|f| (f.zeichen, f.dateien.iter().map(|&i| namen[i].to_string()).collect()))
            .collect()
    }

    fn eins(namen: &[&str]) -> (String, Vec<String>) {
        let mut f = fotos(namen);
        assert_eq!(f.len(), 1, "{namen:?}: {f:?}");
        f.remove(0)
    }

    #[test]
    fn raw_mit_bild_und_beidateien() {
        let (z, d) = eins(&["IMG_1.CR3", "IMG_1.xmp", "IMG_1.JPG", "IMG_1.CR3.xmp", "IMG_1.AAE"]);
        assert_eq!((z.as_str(), d.join(" ").as_str()), ("RAW+JPG", "IMG_1.JPG IMG_1.CR3 IMG_1.CR3.xmp IMG_1.xmp IMG_1.AAE"));
        // JPEG geht vor HEIC, und eine Beidatei darf auch das Bild nennen
        let (z, d) = eins(&["a.heic", "a.dng", "a.jpeg", "a.jpeg.xmp"]);
        assert_eq!((z.as_str(), d[0].as_str(), d.len()), ("RAW+JPG", "a.jpeg", 4));
        assert_eq!(eins(&["a.HIF", "a.ARW"]).0, "RAW+HEIC");
        // Ohne Bild wird das RAW gezeigt
        let (z, d) = eins(&["a.nef.xmp", "a.nef"]);
        assert_eq!((z.as_str(), d.join(" ").as_str()), ("RAW+XMP", "a.nef a.nef.xmp"));
    }

    #[test]
    fn ohne_raw_oder_allein_kein_foto() {
        for namen in [
            &["Brief.odt", "Brief.pdf"][..],
            &["a.jpg", "a.xmp"],
            &["a.jpg", "a.heic"],
            &["a.cr3"],
            &["a.cr3", "a.dng"],
            // Was jemand daraus gemacht hat, bleibt für sich
            &["a.cr3", "a.png", "a.tif", "a.psd", "a.pdf", "a.mov"],
            &[".cr3", ".jpg"],
            &["cr3", "jpg"],
        ] {
            assert_eq!(fotos(namen), [], "{namen:?}");
        }
    }

    #[test]
    fn stamm_genau_und_gleicher_ordner() {
        for namen in [
            &["IMG_1.CR3", "img_1.JPG"][..],
            &["IMG_1.CR3", "IMG_10.JPG", "IMG_1 (2).JPG", "IMG_1-2.JPG"],
            &["IMG_1.CR3", "sub/IMG_1.JPG"],
            &["IMG_1.CR3", "IMG_1.neu.JPG"],
            // Die Beidatei nennt eine Datei, die es hier nicht gibt
            &["IMG_1.CR3", "IMG_1.NEF.xmp"],
        ] {
            assert_eq!(fotos(namen), [], "{namen:?}");
        }
        assert_eq!(eins(&["a.b.CR3", "a.b.jpg", "a.jpg"]).1, ["a.b.jpg", "a.b.CR3"]);
        // Zwei Ordner, zwei Fotos (Baum und flache Ansicht)
        assert_eq!(fotos(&["x/a.cr2", "y/a.jpg", "y/a.cr2", "x/a.jpg"]).len(), 2);
    }

    #[test]
    fn auswahl_aufteilen() {
        let p = |n: &[&str]| n.iter().map(|n| Path::new("/f").join(n)).collect::<Vec<_>>();
        let teile = aufteilen(&p(&["Ordner", "b.CR3", "Brief.pdf", "b.JPG", "c.JPG"]));
        assert_eq!(teile, [p(&["Ordner"]), p(&["b.JPG", "b.CR3"]), p(&["Brief.pdf"]), p(&["c.JPG"])]);
        // Ein Ordner, der wie ein RAW heißt
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join("a.CR3")).unwrap();
        fs::write(t.path().join("a.JPG"), "x").unwrap();
        assert_eq!(aufteilen(&[t.path().join("a.CR3"), t.path().join("a.JPG")]).len(), 2);
    }

    #[test]
    fn neuer_stamm_fuer_alle() {
        let p: Vec<PathBuf> = ["/f/a.JPG", "/f/a.CR3", "/f/a.CR3.xmp"].iter().map(PathBuf::from).collect();
        let neu: Vec<_> = mit_stamm(&p, OsStr::new("See 1.5")).unwrap().into_iter().map(|(_, n)| name(&n)).collect();
        assert_eq!(neu, ["See 1.5.JPG", "See 1.5.CR3", "See 1.5.CR3.xmp"]);
        let fremd = [p[0].clone(), "/f/ab.CR3".into()];
        assert_eq!(mit_stamm(&fremd, OsStr::new("x")), None);
        // Eine mitgetippte Endung des Fotos zählt nicht zum Namen, eine andere schon
        assert_eq!(stamm_aus_eingabe(&p, " See.jpg "), "See");
        assert_eq!(stamm_aus_eingabe(&p, "See.cr3"), "See");
        assert_eq!(stamm_aus_eingabe(&p, "See 1.5"), "See 1.5");
        assert_eq!(stamm_aus_eingabe(&p, ".jpg"), ".jpg");
    }

    fn anlegen(ordner: &Path, namen: &[&str]) -> Vec<PathBuf> {
        namen
            .iter()
            .map(|n| {
                fs::write(ordner.join(n), n).unwrap();
                ordner.join(n)
            })
            .collect()
    }

    fn inhalt(ordner: &Path) -> Vec<String> {
        let mut l: Vec<_> = fs::read_dir(ordner).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        l.sort();
        l
    }

    #[test]
    fn umbenennen_ganz_oder_gar_nicht() {
        let t = tempfile::tempdir().unwrap();
        let a = anlegen(t.path(), &["a.JPG", "a.CR3", "a.CR3.xmp"]);
        anlegen(t.path(), &["b.CR3"]);
        // Einer der Namen ist vergeben: keine Datei ändert sich
        let b = umbenennen(&[mit_stamm(&a, OsStr::new("b")).unwrap()]);
        assert_eq!((b.erledigt, b.fehler.len()), (0, 1));
        assert!(b.fehler[0].contains("„b.CR3“ gibt es hier schon") && b.fehler[0].contains("3 Dateien"), "{:?}", b.fehler);
        assert_eq!(inhalt(t.path()), ["a.CR3", "a.CR3.xmp", "a.JPG", "b.CR3"]);
        let b = umbenennen(&[mit_stamm(&a, OsStr::new("c")).unwrap()]);
        assert_eq!((b.erledigt, b.ziele.len(), b.fehler.len()), (3, 3, 0));
        assert_eq!(inhalt(t.path()), ["b.CR3", "c.CR3", "c.CR3.xmp", "c.JPG"]);
        assert_eq!(fs::read(t.path().join("c.CR3")).unwrap(), b"a.CR3");
    }

    #[test]
    fn umbenennen_scheitert_mittendrin() {
        let t = tempfile::tempdir().unwrap();
        let mut a = anlegen(t.path(), &["a.JPG", "a.CR3"]);
        // Diese Datei ist inzwischen weg
        a.push(t.path().join("a.xmp"));
        let einzeln = anlegen(t.path(), &["d.txt"]);
        let gruppen = [mit_stamm(&a, OsStr::new("c")).unwrap(), vec![(einzeln[0].clone(), t.path().join("e.txt"))]];
        let b = umbenennen(&gruppen);
        assert_eq!(inhalt(t.path()), ["a.CR3", "a.JPG", "e.txt"], "das Foto wieder wie vorher, das andere umbenannt");
        assert_eq!((b.erledigt, b.quellen.clone(), b.ziele.len()), (1, einzeln, 1));
        assert!(b.fehler.iter().any(|f| f.contains("bleibt, wie es ist")), "{:?}", b.fehler);
    }

    #[test]
    fn freier_stamm_fuer_alle_dateien() {
        let t = tempfile::tempdir().unwrap();
        anlegen(t.path(), &["a.JPG", "a (2).dng", "A (3).CR3.xmp", "a (4)", "a (4)b.jpg"]);
        assert_eq!(freier_stamm(t.path(), OsStr::new("a")), "a (4)");
    }

    #[test]
    fn umfang_nennt_die_dateien() {
        assert_eq!(umfang(1, 0, 0), "1 Element");
        assert_eq!(umfang(4, 0, 0), "4 Elemente");
        assert_eq!(umfang(1, 1, 3), "1 Foto, 3 Dateien");
        assert_eq!(umfang(2, 2, 5), "2 Fotos, 5 Dateien");
        assert_eq!(umfang(4, 1, 3), "4 Elemente, davon 1 Foto mit 3 Dateien");
    }

    /// Tempo bei großen Ordnern, von Hand: `test --release -p nex-core fotogruppe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn tempo() {
        let mit: Vec<PathBuf> = (0..5000).map(|i| format!("/f/IMG_{:05}.{}", i / 2, ["CR3", "JPG"][i % 2]).into()).collect();
        let ohne: Vec<PathBuf> = (0..5000).map(|i| format!("/f/IMG_{i:05}.JPG").into()).collect();
        for (was, p) in [("2500 Fotos", &mit), ("ohne RAW", &ohne)] {
            let t = std::time::Instant::now();
            let mut n = 0;
            for _ in 0..100 {
                n = finden(p.iter().map(PathBuf::as_path).enumerate()).len();
            }
            println!("{was}: {n} Fotos aus {} Dateien in {:?}", p.len(), t.elapsed() / 100);
        }
    }
}
