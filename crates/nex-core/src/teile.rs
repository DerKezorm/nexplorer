//! Angefangene Kopien. Kopiert wird unter einem versteckten Namen neben dem Ziel (`.film.mkv.nexplorer-teil-…`), erst die
//! fertige Kopie bekommt ihren richtigen: Nach einem Absturz oder dem Herunterfahren sieht nie eine halbe Datei aus wie
//! eine ganze.
//!
//! Damit solche Reste nicht liegen bleiben, führt nexplorer Buch: je laufendem Auftrag eine Datei mit den Ordnern, in
//! die er kopiert. Beim nächsten Start räumt [`aufraeumen`] weg, was zu einem Auftrag gehört, dessen Programm nicht mehr
//! läuft. Jeder Auftrag hat ein eigenes Kennwort im Namen seiner Teile; anderes fasst es nie an.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MARKE: &str = ".nexplorer-teil-";

/// Länger als das merkt sich nexplorer einen Rest nicht, dessen Laufwerk nie wieder auftaucht
const HOECHSTENS: Duration = Duration::from_secs(60 * 86_400);

static BUCH: OnceLock<PathBuf> = OnceLock::new();
static NAECHSTES: AtomicU32 = AtomicU32::new(0);

/// Ab jetzt Buch führen, im Ordner `buch`. Ohne das (Tests) merkt sich niemand etwas.
pub fn buch_fuehren(buch: PathBuf) {
    let _ = BUCH.set(buch);
}

/// Wo das Buch liegt
pub fn standardort() -> Option<PathBuf> {
    dirs::state_dir().or_else(dirs::data_dir).map(|d| d.join("nexplorer").join("angefangen"))
}

/// Die Teile eines Auftrags. Endet er, geht der Eintrag im Buch weg.
#[derive(Debug)]
pub(crate) struct Teile {
    kennwort: String,
    naechster: u32,
    buch: Option<PathBuf>,
    ordner: Vec<PathBuf>,
    /// Beim Abbrechen blieb ein Rest auf einem Laufwerk, das gerade weg ist: Der Eintrag im Buch bleibt
    pub(crate) rest_liegt: bool,
}

impl Teile {
    pub(crate) fn neu() -> Teile {
        Teile::im(BUCH.get().cloned())
    }

    fn im(buch: Option<PathBuf>) -> Teile {
        let zeit = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
        let kennwort = format!("{:x}-{zeit:x}-{:x}", std::process::id(), NAECHSTES.fetch_add(1, Ordering::Relaxed));
        Teile { kennwort, naechster: 0, buch, ordner: Vec::new(), rest_liegt: false }
    }

    /// Ein vorläufiger Name neben `ziel`. Er bleibt deutlich unter 143 Bytes, mehr nehmen verschlüsselte Ordner nicht.
    pub(crate) fn neben(&mut self, ziel: &Path) -> PathBuf {
        let ordner = ziel.parent().unwrap_or(Path::new("/"));
        self.eintragen(ordner);
        self.naechster += 1;
        let ende = format!("{MARKE}{}-{}", self.kennwort, self.naechster);
        let name = ziel.file_name().unwrap_or_default();
        let mut teil = OsString::from(".");
        teil.push(kuerzen(name, 60));
        teil.push(ende);
        ordner.join(teil)
    }

    fn eintragen(&mut self, ordner: &Path) {
        let Some(buch) = &self.buch else { return };
        if self.ordner.iter().any(|o| o == ordner) {
            return;
        }
        self.ordner.push(ordner.to_path_buf());
        let mut text = format!("{} {}\0", std::process::id(), startzeit(std::process::id()).unwrap_or(0)).into_bytes();
        let jetzt = crate::verbindung::einhaengungen_jetzt();
        for o in &self.ordner {
            text.extend(o.as_os_str().as_bytes());
            text.push(0);
            // Dahinter, was dort eingehängt sein muss: Fehlt es, ist der Ordner nur leer, nicht aufgeräumt
            let echt = fs::canonicalize(o).unwrap_or_else(|_| o.clone());
            if let Some((punkt, _, _)) = crate::laufwerk::einhaengung(&jetzt, &echt).filter(|(p, _, _)| p.parent().is_some()) {
                text.push(b'@');
                text.extend(punkt.as_os_str().as_bytes());
                text.push(0);
            }
        }
        // Ohne Buch geht das Kopieren trotzdem; ein Rest bliebe dann nur liegen
        let _ = fs::create_dir_all(buch);
        let _ = fs::File::create(buch.join(&self.kennwort)).and_then(|mut f| f.write_all(&text));
    }
}

impl Drop for Teile {
    fn drop(&mut self) {
        if let (Some(buch), false) = (&self.buch, self.ordner.is_empty() || self.rest_liegt) {
            let _ = fs::remove_file(buch.join(&self.kennwort));
        }
    }
}

/// Ein versteckter Zwischenname „.<Name><Ende>“, der auch bei sehr langen Namen erlaubt bleibt. Was gekürzt ist, bekommt
/// eine Kennzahl, damit zwei lange Namen mit gleichem Anfang nicht denselben ergeben.
pub(crate) fn versteckt(name: &OsStr, ende: &str) -> OsString {
    use std::hash::{Hash, Hasher};
    let mut aus = OsString::from(".");
    let kurz = kuerzen(name, 60);
    aus.push(kurz);
    if kurz != name {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        name.hash(&mut h);
        aus.push(format!("~{:016x}", h.finish()));
    }
    aus.push(ende);
    aus
}

/// Kürzt auf höchstens `laenge` Bytes, ohne ein UTF-8-Zeichen zu zerteilen
pub(crate) fn kuerzen(name: &OsStr, laenge: usize) -> &OsStr {
    let b = name.as_bytes();
    if b.len() <= laenge {
        return name;
    }
    let mut n = laenge;
    while n > 0 && b[n] & 0xc0 == 0x80 {
        n -= 1;
    }
    OsStr::from_bytes(&b[..n])
}

/// Wann der Prozess begann (Feld 22 in /proc/…/stat): So zählt eine neu vergebene Nummer nicht als derselbe
fn startzeit(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat[stat.rfind(')')? + 1..].split_whitespace().nth(19)?.parse().ok()
}

/// Räumt Reste von Aufträgen weg, deren Programm nicht mehr läuft; gibt zurück, was wegkam. Ist ein Ordner gerade nicht
/// da (Stick abgezogen), bleibt der Eintrag für das nächste Mal. Fasst Laufwerke an, gehört also in einen Hintergrund-Thread.
pub fn aufraeumen(buch: &Path) -> Vec<PathBuf> {
    let mut weg = Vec::new();
    for e in fs::read_dir(buch).into_iter().flatten().flatten() {
        let (Ok(text), Ok(kennwort)) = (fs::read(e.path()), e.file_name().into_string()) else { continue };
        let mut teile = text.split(|&b| b == 0).filter(|t| !t.is_empty());
        let kopf = String::from_utf8_lossy(teile.next().unwrap_or_default()).into_owned();
        let Some((pid, beginn)) = kopf.split_once(' ').and_then(|(p, b)| Some((p.parse().ok()?, b.parse::<u64>().ok()?))) else {
            continue;
        };
        if startzeit(pid) == Some(beginn) {
            continue;
        }
        let marke = format!("{MARKE}{kennwort}-");
        let mut fehlt = false;
        let mut teile = teile.peekable();
        while let Some(t) = teile.next() {
            let ordner = PathBuf::from(OsString::from_vec(t.to_vec()));
            let punkt = teile.next_if(|t| t.starts_with(b"@")).map(|t| PathBuf::from(OsString::from_vec(t[1..].to_vec())));
            let liste = fs::read_dir(&ordner);
            // Erst jetzt nachsehen: Manches hängt sich beim Lesen von selbst ein
            let da = punkt.is_none_or(|p| crate::eigenschaften::einhaengungen(&crate::verbindung::einhaengungen_jetzt()).contains_key(&p));
            let (Ok(liste), true) = (liste, da) else {
                fehlt = true;
                continue;
            };
            for rest in liste.flatten() {
                let name = rest.file_name();
                let unser = name.as_bytes().starts_with(b".") && name.to_string_lossy().contains(&marke);
                if unser && crate::dateiop::entfernen(&rest.path()).is_ok() {
                    weg.push(rest.path());
                }
            }
        }
        let alt = e.metadata().and_then(|m| m.modified()).ok().and_then(|z| z.elapsed().ok()).is_some_and(|d| d > HOECHSTENS);
        if !fehlt || alt {
            let _ = fs::remove_file(e.path());
        }
    }
    weg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namen_passen_immer_und_sind_eigene() {
        let mut t = Teile::im(None);
        let teil = t.neben(Path::new("/z/film.mkv"));
        let name = teil.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with(".film.mkv.nexplorer-teil-"), "{name}");
        assert_ne!(t.neben(Path::new("/z/film.mkv")), teil);
        let lang = "ä".repeat(127) + "x";
        let teil = t.neben(&Path::new("/z").join(&lang));
        let name = teil.file_name().unwrap();
        assert!(name.len() <= 143, "{}", name.len());
        assert!(name.to_str().is_some(), "kein zerteilter Umlaut");
    }

    #[test]
    fn raeumt_nur_reste_beendeter_programme_weg() {
        let tmp = tempfile::tempdir().unwrap();
        let (buch, z) = (tmp.path().join("buch"), tmp.path().join("z"));
        fs::create_dir(&z).unwrap();
        let mut t = Teile::im(Some(buch.clone()));
        let (film, ordner) = (t.neben(&z.join("film.mkv")), t.neben(&z.join("Ordner")));
        fs::write(&film, "halb").unwrap();
        fs::create_dir_all(ordner.join("tief")).unwrap();
        // Ähnlich, aber nicht aus diesem Auftrag
        let fremd = [z.join(".x.nexplorer-teil-abc-1"), z.join(".x.nexplorer-neu"), z.join("film.mkv")];
        for f in &fremd {
            fs::write(f, "fremd").unwrap();
        }
        assert!(aufraeumen(&buch).is_empty(), "der Auftrag läuft noch");
        assert!(film.exists());

        // Abgestürzt: Der Eintrag bleibt, das Programm dazu gibt es nicht mehr
        let eintrag = buch.join(&t.kennwort);
        let text = fs::read(&eintrag).unwrap();
        let rest: Vec<u8> = text.iter().copied().skip_while(|&b| b != 0).collect();
        fs::write(&eintrag, [format!("{} 1", std::process::id()).as_bytes(), &rest].concat()).unwrap();
        assert_eq!(aufraeumen(&buch).len(), 2);
        assert!(!film.exists() && !ordner.exists() && !eintrag.exists());
        assert!(fremd.iter().all(|f| f.exists()));

        // Laufwerk nicht da: für später merken
        fs::write(&eintrag, format!("{} 1\0{}\0", std::process::id(), tmp.path().join("fehlt").display())).unwrap();
        aufraeumen(&buch);
        assert!(eintrag.exists());

        // Der Ordner ist da, aber das Laufwerk darin nicht: auch
        fs::write(&film, "halb").unwrap();
        fs::write(&eintrag, format!("{} 1\0{}\0@{}\0", std::process::id(), z.display(), z.display())).unwrap();
        assert!(aufraeumen(&buch).is_empty() && eintrag.exists() && film.exists());
        fs::write(&eintrag, format!("{} 1\0{}\0@/\0", std::process::id(), z.display())).unwrap();
        assert_eq!(aufraeumen(&buch), [film]);

        // Abgebrochen, während das Laufwerk weg war: Der Eintrag bleibt für den nächsten Start
        let mut t3 = Teile::im(Some(buch.clone()));
        t3.neben(&z.join("a"));
        t3.rest_liegt = true;
        let k = t3.kennwort.clone();
        drop(t3);
        assert!(buch.join(k).exists());

        // Ein Auftrag, der gewöhnlich endet, hinterlässt nichts
        let mut t2 = Teile::im(Some(buch.clone()));
        t2.neben(&z.join("a"));
        assert!(buch.join(&t2.kennwort).exists());
        let k = t2.kennwort.clone();
        drop(t2);
        assert!(!buch.join(k).exists());
    }
}
