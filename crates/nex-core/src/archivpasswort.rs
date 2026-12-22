//! Passwörter für Archive. Braucht ein Archiv eins, fragt `holen` danach, prüft es und merkt es sich, solange
//! nexplorer läuft: nur im Arbeitsspeicher, nie in einer Datei, und an genau diese Fassung der Archivdatei gebunden.
//!
//! Gefragt wird nur dort, wo jemand etwas mit dem Archiv tut und darauf warten kann: Der Aufrufer sagt mit `fragend`,
//! wie er fragt, und das gilt für alles, was in diesem Thread darin läuft. Überall sonst (Vorschau in der Spalte,
//! Zählen, die Oberfläche selbst) heißt es ohne bekanntes Passwort einfach `PASSWORT`.
//!
//! An die Programme geht ein Passwort nur über deren Standardeingabe. Als Argument stünde es für jeden Prozess des
//! Benutzers lesbar in `/proc/<pid>/cmdline`.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use crate::archivordner::{self, Kennung};
use crate::dateiop::Steuerung;
use crate::siebenzip;
use crate::{merk, sprache};

/// Die Meldung, wenn das Passwort fehlt
pub const PASSWORT: &str = merk!("Das Archiv ist mit einem Passwort geschützt; ohne geht es nicht.");

/// Ein Passwort. Es erscheint in keiner Ausgabe, und beim Wegwerfen wird sein Speicher überschrieben.
pub struct Geheim(String);

impl Geheim {
    /// `None` für leere und für solche, die sich nicht in einer Zeile übergeben lassen
    pub fn neu(text: String) -> Option<Geheim> {
        let g = Geheim(text);
        // Mehr als 1000 Bytes nimmt bsdtar nicht an
        let gut = !g.0.is_empty() && g.0.len() <= 1000 && !g.0.contains(['\n', '\r', '\0']);
        gut.then_some(g)
    }

    /// Reicht das Passwort weiter, etwa an den Schlüsselbund
    pub fn lesen<T>(&self, tun: impl FnOnce(&str) -> T) -> T {
        tun(&self.0)
    }

    pub(crate) fn text(&self) -> &str {
        &self.0
    }

    /// Als Zeile für die Standardeingabe eines Programms
    pub(crate) fn zeile(&self) -> Zeile {
        Zeile(format!("{}\n", self.0))
    }
}

impl std::fmt::Debug for Geheim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Geheim(…)")
    }
}

impl Drop for Geheim {
    fn drop(&mut self) {
        ueberschreiben(&mut self.0);
    }
}

pub(crate) struct Zeile(String);

impl Zeile {
    pub fn bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl Drop for Zeile {
    fn drop(&mut self) {
        ueberschreiben(&mut self.0);
    }
}

fn ueberschreiben(text: &mut String) {
    // SAFETY: Nullen sind gültiges UTF-8; `write_volatile` lässt der Compiler nicht weg
    for b in unsafe { text.as_bytes_mut() } {
        unsafe { std::ptr::write_volatile(b, 0) };
    }
}

/// Zuletzt gebrauchte Passwörter: Archiv (Pfad, Zeit, Größe, Inode) → Passwort
static GEMERKT: Mutex<Vec<(Kennung, Arc<Geheim>)>> = Mutex::new(Vec::new());
const BEHALTEN: usize = 200;

fn gemerkte() -> MutexGuard<'static, Vec<(Kennung, Arc<Geheim>)>> {
    GEMERKT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Das Passwort dieses Archivs, wenn es schon eingegeben wurde
pub fn gemerkt(archiv: &Path) -> Option<Arc<Geheim>> {
    let k = archivordner::kennung(archiv).ok()?;
    gemerkte().iter().find(|(g, _)| *g == k).map(|(_, p)| p.clone())
}

fn merken(archiv: &Path, passwort: Arc<Geheim>) {
    let Ok(k) = archivordner::kennung(archiv) else { return };
    let mut g = gemerkte();
    g.retain(|(alt, _)| alt.0 != k.0);
    g.insert(0, (k, passwort));
    g.truncate(BEHALTEN);
}

/// Es passte doch nicht (oder nicht überall): beim nächsten Mal wieder fragen
pub(crate) fn vergessen(archiv: &Path) {
    gemerkte().retain(|(k, _)| k.0 != archiv);
}

/// Was der Fragende wissen muss
pub struct Frage<'a> {
    pub archiv: &'a Path,
    /// Das eben eingegebene war falsch
    pub falsch: bool,
    steuerung: &'a Steuerung,
}

impl Frage<'_> {
    /// Der Auftrag, der fragt, wurde abgebrochen: nicht länger auf eine Antwort warten
    pub fn abgebrochen(&self) -> bool {
        self.steuerung.abbruch.load(Ordering::Relaxed)
    }
}

type Fragend = dyn Fn(&Frage) -> Option<Geheim>;

thread_local! {
    static FRAGEND: RefCell<Option<Rc<Fragend>>> = const { RefCell::new(None) };
}

/// Führt `tun` aus; braucht ein Archiv darin ein Passwort, fragt `fragen` danach (`None`: abgebrochen). Nicht im
/// Thread der Oberfläche benutzen: `fragen` wartet auf die Antwort.
pub fn fragend<T>(fragen: impl Fn(&Frage) -> Option<Geheim> + 'static, tun: impl FnOnce() -> T) -> T {
    struct Zurueck(Option<Rc<Fragend>>);
    impl Drop for Zurueck {
        fn drop(&mut self) {
            let vorher = self.0.take();
            FRAGEND.with(|f| *f.borrow_mut() = vorher);
        }
    }
    let _zurueck = Zurueck(FRAGEND.with(|f| f.borrow_mut().replace(Rc::new(fragen))));
    tun()
}

/// Immer nur eine Frage zur Zeit: Wollen zwei dasselbe Archiv, bekommt der zweite die Antwort des ersten
static DRAN: Mutex<()> = Mutex::new(());

fn drankommen(steuerung: &Steuerung) -> Option<MutexGuard<'static, ()>> {
    loop {
        match DRAN.try_lock() {
            Ok(d) => return Some(d),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) if steuerung.abgebrochen() => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Das geprüfte Passwort des Archivs: schon bekannt oder erfragt. `pruefen` sagt, ob es passt.
pub(crate) fn holen_mit(
    archiv: &Path,
    steuerung: &Steuerung,
    pruefen: &dyn Fn(&Geheim) -> Result<bool, String>,
) -> Result<Arc<Geheim>, String> {
    if let Some(p) = gemerkt(archiv) {
        return Ok(p);
    }
    let Some(fragen) = FRAGEND.with(|f| f.borrow().clone()) else { return Err(sprache::t(PASSWORT).into()) };
    let _dran = drankommen(steuerung).ok_or(sprache::t(PASSWORT))?;
    if let Some(p) = gemerkt(archiv) {
        return Ok(p);
    }
    let mut falsch = false;
    loop {
        let p = fragen(&Frage { archiv, falsch, steuerung }).ok_or(sprache::t(PASSWORT))?;
        if pruefen(&p)? {
            let p = Arc::new(p);
            merken(archiv, p.clone());
            return Ok(p);
        }
        falsch = true;
    }
}

/// Wie `holen_mit`; geprüft wird an den kleinsten verschlüsselten Dateien des Archivs
pub(crate) fn holen(archiv: &Path, inhalt: &archivordner::Inhalt, steuerung: &Steuerung) -> Result<Arc<Geheim>, String> {
    let siebenzip = siebenzip::art(archiv);
    if siebenzip.is_some() {
        siebenzip::programm()?;
    }
    holen_mit(archiv, steuerung, &|p| match siebenzip {
        Some(_) => siebenzip::passt(archiv, inhalt, p),
        None => Ok(archivordner::passt(archiv, inhalt, p)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn geheimes_bleibt_geheim() {
        let g = Geheim::neu("abc".into()).unwrap();
        assert!(!format!("{g:?}").contains("abc"));
        assert_eq!(g.zeile().bytes(), b"abc\n");
        for schlecht in ["", "a\nb", "a\rb", "a\0b", &"x".repeat(1001)] {
            assert!(Geheim::neu(schlecht.into()).is_none());
        }
    }

    #[test]
    fn fragt_bis_es_passt_und_merkt_es_sich() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a.zip");
        std::fs::write(&a, "x").unwrap();
        let s = Steuerung::default();
        let passt = |p: &Geheim| Ok(p.text() == "richtig");
        // Ohne jemanden, der fragt, gibt es keins
        assert_eq!(holen_mit(&a, &s, &passt).unwrap_err(), PASSWORT);

        let gefragt = Rc::new(Cell::new(0));
        let g = gefragt.clone();
        let r = fragend(
            move |f| {
                assert_eq!(f.falsch, g.get() > 0, "nach dem ersten Versuch steht da, dass es falsch war");
                g.set(g.get() + 1);
                Geheim::neu(["falsch", "auch falsch", "richtig"][g.get() - 1].into())
            },
            || holen_mit(&a, &s, &passt),
        );
        assert_eq!((r.unwrap().text(), gefragt.get()), ("richtig", 3));
        // Danach ohne Frage, auch dort, wo niemand fragt
        assert_eq!(holen_mit(&a, &s, &passt).unwrap().text(), "richtig");
        // Ist es eine andere Datei geworden, gilt es nicht mehr
        std::fs::write(&a, "anders").unwrap();
        assert!(gemerkt(&a).is_none());
        // Abgebrochen
        assert_eq!(fragend(|_| None, || holen_mit(&a, &s, &passt)).unwrap_err(), PASSWORT);
    }

    // ---- Mit echten Archiven ----

    use crate::archiv::{self, Format, Schutz};
    use crate::archivordner::{bereitstellen_in, ordner_lesen, Zweck};
    use crate::dateiop::{Bericht, Stand};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::process::Command;

    fn ohne(_: &Stand) {}

    fn geheim(p: &str) -> Geheim {
        Geheim::neu(p.into()).unwrap()
    }

    /// Fragt der Reihe nach mit diesen Passwörtern; danach wäre jede weitere Frage ein Fehler
    fn mit<T>(antworten: &'static [&'static str], tun: impl FnOnce() -> T) -> T {
        let n = Rc::new(Cell::new(0));
        let m = n.clone();
        let r = fragend(
            move |f| {
                assert_eq!(f.falsch, m.get() > 0);
                m.set(m.get() + 1);
                antworten.get(m.get() - 1).map(|a| geheim(a))
            },
            tun,
        );
        assert_eq!(n.get(), antworten.len(), "so oft gefragt wie erwartet");
        r
    }

    fn entpacken(a: &Path, ziel: &Path) -> Bericht {
        fs::create_dir_all(ziel).unwrap();
        archiv::entpacken(a, ziel, &Steuerung::default(), &mut ohne)
    }

    fn quelle(t: &Path) -> PathBuf {
        let q = t.join("q");
        fs::create_dir_all(q.join("Fotos/leer")).unwrap();
        fs::write(q.join("Fotos/ä [1]*.txt"), "umlaut").unwrap();
        fs::write(q.join("Fotos/zweites.txt"), "2").unwrap();
        fs::write(q.join(r"-ba\ck.txt"), "strich").unwrap();
        fs::write(q.join("skript.sh"), "#!/bin/sh").unwrap();
        fs::set_permissions(q.join("skript.sh"), fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink("zweites.txt", q.join("Fotos/link")).unwrap();
        std::os::unix::fs::symlink("/usr/share", q.join("fest")).unwrap();
        q
    }

    fn packen(q: &Path, ziel: &Path, format: Format, namen: bool) -> PathBuf {
        let quellen = ["Fotos", r"-ba\ck.txt", "skript.sh", "fest"].map(|n| q.join(n));
        let schutz = Schutz { passwort: geheim("ge heim ü"), namen };
        let name = format!("Geheim.{}", format.kennung());
        let b = archiv::packen(&quellen, ziel, &name, format, Some(&schutz), &Steuerung::default(), &mut ohne);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        b.ziele[0].clone()
    }

    #[test]
    fn packen_oeffnen_und_entpacken_mit_passwort() {
        for (format, namen) in [(Format::Zip, false), (Format::SiebenZip, false), (Format::SiebenZip, true)] {
            let was = format!("{format:?} {namen}");
            let t = tempfile::tempdir().unwrap();
            let q = quelle(t.path());
            let a = packen(&q, t.path(), format, namen);
            assert_eq!(fs::read_dir(t.path()).unwrap().count(), 2, "{was}: nichts Verstecktes bleibt");
            let roh = fs::read(&a).unwrap();
            assert!(!roh.windows(6).any(|w| w == b"strich"), "{was}: der Inhalt steht nicht offen darin");

            // Ansehen: ohne Frage nur, wenn die Namen offen dastehen
            if namen {
                assert_eq!(ordner_lesen(&a).unwrap_err(), PASSWORT, "{was}");
            } else {
                assert_eq!(ordner_lesen(&a).unwrap().len(), 4, "{was}");
            }
            assert_eq!(entpacken(&a, &t.path().join("nichts")).fehler.len(), 1);
            assert_eq!(fs::read_dir(t.path().join("nichts")).unwrap().count(), 0, "{was}: ohne Passwort bleibt nichts liegen");

            // Eine Datei herausholen: fragt, bis es passt, danach nie wieder
            let ablage = t.path().join("ablage");
            let wollen = [a.join("Fotos/ä [1]*.txt"), a.join(r"-ba\ck.txt"), a.join("Fotos")];
            let holen = |n: usize| bereitstellen_in(&wollen[..n], &ablage, Zweck::Ansehen, &Steuerung::default(), &mut ohne).unwrap();
            let echt = mit(&["falsch", "Ge heim ü", "ge heim ü"], || holen(1));
            assert_eq!(fs::read_to_string(&echt[0]).unwrap(), "umlaut", "{was}");
            let echt = holen(3);
            assert_eq!(fs::read_to_string(&echt[1]).unwrap(), "strich", "{was}");
            assert_eq!(fs::read_to_string(echt[2].join("link")).unwrap(), "2", "{was}");
            assert_eq!(ordner_lesen(&a).unwrap().len(), 4, "{was}");
            // Entschlüsseltes liegt nur für den Benutzer lesbar da
            let eigene = ablage.join(format!("geheim-{}", std::process::id()));
            assert!(echt[0].starts_with(&eigene), "{was}: {echt:?}");
            assert_eq!(fs::metadata(&eigene).unwrap().permissions().mode() & 0o777, 0o700);

            // Entpacken, mit allem, was dazugehört
            let ziel = t.path().join("ziel");
            let b = entpacken(&a, &ziel);
            assert!(b.fehler.is_empty(), "{was}: {:?}", b.fehler);
            let o = ziel.join("Geheim");
            assert_eq!(b.ziele, [o.clone()]);
            assert_eq!(fs::read_to_string(o.join(r"-ba\ck.txt")).unwrap(), "strich");
            assert!(o.join("Fotos/leer").is_dir());
            assert_eq!(fs::read_link(o.join("Fotos/link")).unwrap(), Path::new("zweites.txt"), "{was}");
            assert_eq!(fs::read_link(o.join("fest")).unwrap(), Path::new("/usr/share"), "{was}");
            assert_eq!(fs::metadata(o.join("skript.sh")).unwrap().permissions().mode() & 0o777, 0o750, "{was}");
            let ueblich = fs::metadata(&ziel).unwrap().permissions().mode();
            assert_eq!(fs::metadata(&o).unwrap().permissions().mode(), ueblich, "{was}: der Ordner hat die üblichen Rechte");
        }
        // Formate ohne Passwort packen nicht still offen
        let t = tempfile::tempdir().unwrap();
        let schutz = Schutz { passwort: geheim("x"), namen: false };
        let b = archiv::packen(&[quelle(t.path())], t.path(), "a.tar.gz", Format::TarGz, Some(&schutz), &Steuerung::default(), &mut ohne);
        assert!(b.ziele.is_empty() && b.fehler[0].contains("kennt kein Passwort"), "{:?}", b.fehler);
    }

    #[test]
    fn altes_zip_verfahren_und_gleichnamige() {
        let t = tempfile::tempdir().unwrap();
        let q = quelle(t.path());
        let a = t.path().join("alt.zip");
        let s = Command::new("bsdtar")
            .args(["-c", "--format", "zip", "--options", "zip:encryption=zipcrypt", "--passphrase", "abc", "-f"])
            .args([&a, Path::new("-C"), &q, Path::new("Fotos")])
            .status();
        assert!(s.unwrap().success());
        let b = mit(&["x", "abc"], || entpacken(&a, &t.path().join("ziel")));
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(t.path().join("ziel/Fotos/zweites.txt")).unwrap(), "2");

        // Gleich heißende aus verschiedenen Ordnern behalten in 7z ihren Weg; verschiedene stehen oben
        for o in ["1", "2"] {
            fs::create_dir(t.path().join(o)).unwrap();
            fs::write(t.path().join(o).join("gleich"), o).unwrap();
            fs::write(t.path().join(o).join(o), o).unwrap();
        }
        let schutz = Schutz { passwort: geheim("abc"), namen: true };
        for (quellen, soll) in [(["1/gleich", "2/gleich"], ["1/gleich", "2/gleich"]), (["1/1", "2/2"], ["1", "2"])] {
            let quellen = quellen.map(|n| t.path().join(n));
            let b = archiv::packen(&quellen, t.path(), "g.7z", Format::SiebenZip, Some(&schutz), &Steuerung::default(), &mut ohne);
            let ziel = t.path().join(format!("aus-{}", soll[0].len()));
            let b = mit(&["abc"], || entpacken(&b.ziele[0], &ziel));
            assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            for (n, inhalt) in soll.iter().zip(["1", "2"]) {
                assert_eq!(fs::read_to_string(b.ziele[0].join(n)).unwrap(), inhalt);
            }
        }
    }

    /// Zwei kleine RAR5, von Hand gebaut (Passwort „ge heim“): einmal mit offenen, einmal mit verschlüsselten Namen
    const RAR_OFFEN: &str = "526172211a070100c51a333203010000e02f733e58020331200612a4830200f15365752596ed0001134f72646e65722f627269656620c3\
        a42e747874300100010a000102030405060708090a0b0c0d0e0f646464646464646464646464646464648eff5ce1452488c03f776ba0a5\
        596b1b574366b6a77502dd90fc3725ce57a3e7cc3c283e6bffbfc15775ac6f582ff7ca4a020331100605a4830200f153656da75e990001\
        05622e747874300100010a000102030405060708090a0b0c0d0e0f656565656565656565656565656565658eff5ce1452488c03f776ba0\
        880724c2581d09fd76f0c484de4a411619b23a3503050000";
    const RAR_ZU: &str = "526172211a070100b6795aa021040000010a000102030405060708090a0b0c0d0e0f8eff5ce1452488c03f776ba0010101010101010101\
        010101010101012b10192d8ac75f615ee57ed17fb1c94502020202020202020202020202020202a1ca3f0f8491167dab514844cc7fe21e\
        8c73bc0db5e78befac07229778b95c084488f9bf91952c1546cbde8c359aec9439b6a235353b3c569719a03c6bf7375f26519b53454404\
        f5cca521b9df760f23a733b7dd8856042b49850b954ed67733a5596b1b574366b6a77502dd90fc3725ce57a3e7cc3c283e6bffbfc15775\
        ac6f03030303030303030303030303030303097099676e9bc1bdc4f8c3a97b3ce05c28f7434437a07f79748eaf9556fb416d964397c390\
        70eea882155750e050226a33763e7152fddee42e67fa360ede1c561fa0b8ee48b1096e0b597c7f77cc6408880724c2581d09fd76f0c484\
        de4a4116040404040404040404040404040404042666a6bdb616c338b67aadb921f804ed";

    #[test]
    fn rar_mit_passwort() {
        let t = tempfile::tempdir().unwrap();
        for (name, hex) in [("offen.rar", RAR_OFFEN), ("zu.rar", RAR_ZU)] {
            let a = t.path().join(name);
            let roh: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
            fs::write(&a, roh).unwrap();
            let e = mit(&["falsch", "ge heim"], || bereitstellen_in(&[a.join("Ordner/brief ä.txt")], &t.path().join("ablage"), Zweck::Kopie, &Steuerung::default(), &mut ohne));
            assert_eq!(fs::read_to_string(&e.unwrap()[0]).unwrap(), "Hallo aus dem RAR\n", "{name}");
            let b = entpacken(&a, &t.path().join("ziel"));
            assert!(b.fehler.is_empty(), "{name}: {:?}", b.fehler);
            assert_eq!(fs::read_to_string(b.ziele[0].join("b.txt")).unwrap(), "zwei\n", "{name}");
        }
    }

    /// Weder in den Argumenten noch in der Umgebung eines Prozesses steht das Passwort, solange gepackt und entpackt wird
    #[test]
    fn das_passwort_sieht_kein_anderer_prozess() {
        use std::sync::atomic::{AtomicBool, AtomicU32};
        // Erst hier zusammengesetzt, damit es nicht in der Befehlszeile dessen steht, der diese Datei bearbeitet
        let wort = format!("Zaunkoenig-{}-verborgen", std::process::id());
        let t = tempfile::tempdir().unwrap();
        // Lässt sich nicht zusammendrücken: Es dauert, und dabei schaut jemand zu
        let mut z = 1u64;
        let wirr: Vec<u8> = (0..24 << 20).map(|_| { z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (z >> 56) as u8 }).collect();
        fs::write(t.path().join("wirr"), wirr).unwrap();
        let (ende, gesehen) = (AtomicBool::new(false), AtomicU32::new(0));
        std::thread::scope(|s| {
            let zuschauer = s.spawn(|| {
                let mut verraten = Vec::new();
                while !ende.load(Ordering::Relaxed) {
                    for p in fs::read_dir("/proc").unwrap().flatten() {
                        let zeile = fs::read(p.path().join("cmdline")).unwrap_or_default();
                        let text = String::from_utf8_lossy(&zeile).into_owned();
                        if text.contains(&*t.path().to_string_lossy()) && (text.starts_with("7z") || text.starts_with("bsdtar")) {
                            gesehen.fetch_add(1, Ordering::Relaxed);
                        }
                        let umgebung = fs::read(p.path().join("environ")).unwrap_or_default();
                        if text.contains(&wort) || umgebung.windows(wort.len()).any(|w| w == wort.as_bytes()) {
                            verraten.push(text);
                        }
                    }
                }
                verraten
            });
            for (format, namen) in [(Format::Zip, false), (Format::SiebenZip, true)] {
                let schutz = Schutz { passwort: geheim(&wort), namen };
                let name = format!("w.{}", format.kennung());
                let b = archiv::packen(&[t.path().join("wirr")], t.path(), &name, format, Some(&schutz), &Steuerung::default(), &mut ohne);
                assert!(b.fehler.is_empty(), "{:?}", b.fehler);
                let a = b.ziele[0].clone();
                let w = wort.clone();
                let b = fragend(move |_| Some(geheim(&w)), || entpacken(&a, &t.path().join("ziel")));
                assert!(b.fehler.is_empty(), "{:?}", b.fehler);
            }
            ende.store(true, Ordering::Relaxed);
            let verraten = zuschauer.join().unwrap();
            assert!(verraten.is_empty(), "{verraten:?}");
        });
        assert!(gesehen.load(Ordering::Relaxed) > 3, "der Zuschauer hat die Programme gesehen");
    }

    #[test]
    fn boesartige_7z_mit_passwort_kommen_nicht_hinaus() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        let fremd = w.join("fremd");
        fs::create_dir(&fremd).unwrap();
        fs::write(fremd.join("f"), "meins").unwrap();
        // Erst eine Verknüpfung „v“ auf den fremden Ordner, dann „v/f“; und ein Name mit „..“
        let sh = "cd \"$1\"; mkdir a b; ln -s \"$1/fremd\" a/v; mkdir b/v; printf boese >b/v/f; printf boese >b/xx_f; \
            (cd a; 7z a -t7z -pabc -mhe=on -snl ../link.7z v); (cd b; 7z a -t7z -pabc -mhe=on ../link.7z v/f); \
            (cd b; 7z a -t7z -pabc -mhe=on ../punkte.7z xx_f; 7z rn -pabc ../punkte.7z xx_f ../fremd/f)";
        let s = Command::new("sh").args(["-ec", sh, "sh"]).arg(w).stdout(std::process::Stdio::null()).status().unwrap();
        assert!(s.success());
        for n in ["link.7z", "punkte.7z"] {
            let a = w.join(n);
            let ziel = w.join("ziel");
            let b = mit(&["abc"], || entpacken(&a, &ziel));
            assert!(b.ziele.is_empty() && b.fehler[0].contains("außerhalb"), "{n}: {:?}", b.fehler);
            assert_eq!(fs::read_dir(&ziel).unwrap().count(), 0, "{n}");
            let _ = bereitstellen_in(&[a.join("v")], &w.join("ablage"), Zweck::Ansehen, &Steuerung::default(), &mut ohne);
            let _ = bereitstellen_in(&[a.join("v/f")], &w.join("ablage"), Zweck::Ansehen, &Steuerung::default(), &mut ohne);
            assert_eq!(fs::read_to_string(fremd.join("f")).unwrap(), "meins", "{n}");
            assert!(!fs::metadata(fremd.join("f")).unwrap().permissions().readonly(), "{n}");
        }
    }

    #[test]
    fn beschaedigtes_mit_passwort_behaelt_den_rest() {
        let t = tempfile::tempdir().unwrap();
        let q = t.path().join("q");
        fs::create_dir(&q).unwrap();
        fs::write(q.join("gross"), "Hier steht viel. ".repeat(3000)).unwrap();
        fs::write(q.join("klein"), "heil").unwrap();
        // Ohne Packen und jede Datei für sich, damit eine Stelle nur eine Datei stört
        let sh = "cd \"$1/q\"; 7z a -t7z -pabc -mhe=off -m0=Copy -ms=off ../k.7z gross klein >/dev/null; \
            bsdtar -c --format zip --options zip:encryption=aes256,zip:compression=store --passphrase abc -f ../k.zip gross klein";
        assert!(Command::new("sh").args(["-ec", sh, "sh"]).arg(t.path()).status().unwrap().success());
        for n in ["k.7z", "k.zip"] {
            let a = t.path().join(n);
            let mut d = fs::read(&a).unwrap();
            d[20_000] ^= 0xFF;
            fs::write(&a, d).unwrap();
            let b = mit(&["abc"], || entpacken(&a, &t.path().join(format!("aus-{n}"))));
            assert_eq!(b.ziele.len(), 1, "{n}: {:?}", b.fehler);
            assert!(b.ziele[0].ends_with("k (unvollständig)") && b.fehler[0].contains("„gross“"), "{n}: {:?}", b.fehler);
            assert_eq!(fs::read_to_string(b.ziele[0].join("klein")).unwrap(), "heil", "{n}");
            assert!(!b.ziele[0].join("gross").exists(), "{n}");
        }
    }
}
