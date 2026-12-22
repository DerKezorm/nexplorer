//! iPhone und iPad am USB-Kabel: erkennen, koppeln, einhängen. nexplorer liest dort nur (`geschuetzt`).
//!
//! Erkannt wird das Gerät in `/sys/bus/usb/devices`, wo der Kernel es sofort zeigt, ohne ein Programm zu starten und auch
//! dann, wenn usbmuxd (noch) nichts davon weiß. Der Zugang geht über usbmuxd (Verbindung), idevicepair (Koppeln) und
//! kio-fuse mit der KIO-Erweiterung „afc“ (Dateien). Die Kennung des Geräts (UDID) gibt nexplorer nirgends aus: Wo
//! kio-fuse sie in den Pfad schreibt, zeigt stattdessen ein Verweis mit dem Namen des Geräts dorthin.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::merk;

/// Wo der Kernel die USB-Geräte zeigt
pub const USB: &str = "/sys/bus/usb/devices";
const APPLE: &str = "05ac";
/// So lange darf ein Hilfsprogramm brauchen
const FRIST: Duration = Duration::from_secs(10);
/// So oft wird nachgesehen, bis es heißt, das Gerät müsse neu eingesteckt werden: usbmuxd startet erst beim Einstecken
const ANLAUF: u32 = 6;
/// So oft scheitert das Einhängen, bis es heißt, das Gerät sei gesperrt, und bis nexplorer aufgibt
const VERSUCHE: u32 = 20;
/// Nach so vielen Runden ohne Ergebnis ist Schluss (bei einer je Sekunde: zehn Minuten)
const RUNDEN: u32 = 600;

#[derive(Clone, PartialEq, Eq)]
pub struct Apfel {
    /// „iPhone“, „iPad“ oder „iPod“
    pub art: &'static str,
    /// Der Anschluss, etwa „1-4“
    pub stelle: String,
    /// Die Kennung ohne Striche. Nie anzeigen, nie ins Protokoll.
    nummer: String,
}

impl std::fmt::Debug for Apfel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} an {}", self.art, self.stelle)
    }
}

impl Apfel {
    /// Bleibt beim Wiedereinstecken dieselbe und verrät die Kennung nicht
    pub fn schluessel(&self) -> String {
        let summe = self.nummer.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        format!("apfel-{summe:016x}")
    }
}

/// Die angesteckten iPhones und iPads. `basis`: `USB`, zum Ausprobieren ein nachgemachter Ordner.
pub fn erkennen(basis: &Path) -> Vec<Apfel> {
    let Ok(ordner) = fs::read_dir(basis) else { return Vec::new() };
    let mut aus: Vec<Apfel> = ordner
        .flatten()
        .filter_map(|e| {
            let lesen = |was: &str| fs::read_to_string(e.path().join(was)).unwrap_or_default().trim().to_string();
            if lesen("idVendor") != APPLE {
                return None;
            }
            // Tastaturen und Mäuse von Apple heißen anders; ein iPhone im Wiederherstellungsmodus auch
            let produkt = lesen("product");
            let art = ["iPhone", "iPad", "iPod"].into_iter().find(|a| produkt.starts_with(a))?;
            Some(Apfel { art, stelle: e.file_name().to_string_lossy().into_owned(), nummer: nur_nummer(&lesen("serial"))? })
        })
        .collect();
    aus.sort_by(|a, b| a.stelle.cmp(&b.stelle));
    aus
}

/// Eine Kennung ohne Striche, klein geschrieben; `None`, wenn es keine ist
fn nur_nummer(text: &str) -> Option<String> {
    let n: String = text.trim().chars().filter(|&c| c != '-').collect::<String>().to_ascii_lowercase();
    ((20..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(n)
}

// ---- Verbinden ----

/// Was nexplorer dafür von außen braucht
pub trait Werkzeuge {
    /// Das erste Paket, das fehlt
    fn fehlt(&self) -> Option<&'static str>;
    /// Hängt das Gerät noch am Kabel?
    fn angesteckt(&self, geraet: &Apfel) -> bool;
    /// Startet ein Programm und gibt zurück, was es sagt (beide Ausgaben)
    fn rufen(&self, programm: &str, args: &[&str]) -> String;
    /// Hängt eine KIO-Adresse ein; `None`, wenn das nicht geht oder dort nichts zu lesen ist
    fn einhaengen(&self, adresse: &str) -> Option<PathBuf>;
}

/// Worauf es gerade wartet; geht von selbst weiter, sobald es erledigt ist
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warten {
    Paket(&'static str),
    /// Abziehen und wieder einstecken: am USB zu sehen, aber usbmuxd kennt es nicht
    Einstecken,
    /// Abgezogen
    Weg,
    Entsperren,
    Vertrauen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ende {
    Verbunden { name: String, ort: PathBuf },
    /// Auf dem Gerät „Nicht vertrauen“ gewählt
    Abgelehnt,
    KeinZugriff,
}

/// Geht alle Schritte, bis die Dateien da sind. `melden` kommt, wenn der Nutzer etwas tun muss. Startet das Koppeln (auf
/// dem Gerät erscheint die Frage „Diesem Computer vertrauen?“), also nur auf einen Klick hin aufrufen. `None`: abgebrochen.
pub fn verbinden(geraet: &Apfel, w: &dyn Werkzeuge, takt: Duration, abbruch: &AtomicBool, melden: &mut dyn FnMut(Warten)) -> Option<Ende> {
    let (mut unbekannt, mut gescheitert) = (0, 0);
    for runde in 0..RUNDEN {
        if runde > 0 {
            thread::sleep(takt);
        }
        if abbruch.load(Ordering::Relaxed) {
            return None;
        }
        if !w.angesteckt(geraet) {
            // Danach hat usbmuxd wieder seine Zeit
            unbekannt = 0;
            melden(Warten::Weg);
            continue;
        }
        if let Some(paket) = w.fehlt() {
            melden(Warten::Paket(paket));
            continue;
        }
        let liste = w.rufen("idevice_id", &["-l"]);
        let alle: Vec<&str> = liste.lines().map(str::trim).filter(|z| nur_nummer(z).is_some()).collect();
        let Some(udid) = alle.iter().find(|z| nur_nummer(z).as_ref() == Some(&geraet.nummer)) else {
            unbekannt += 1;
            if unbekannt >= ANLAUF {
                melden(Warten::Einstecken);
            }
            continue;
        };
        // Prüft die Kopplung und fragt danach, wenn es noch keine gibt; eine alte, die das Gerät vergessen hat, neu
        let mut antwort = deuten(&w.rufen("idevicepair", &["-u", udid, "validate"]));
        if antwort == Antwort::Fremd {
            antwort = deuten(&w.rufen("idevicepair", &["-u", udid, "pair"]));
        }
        match antwort {
            Antwort::Gekoppelt => {}
            Antwort::Gesperrt => {
                melden(Warten::Entsperren);
                continue;
            }
            Antwort::Offen => {
                melden(Warten::Vertrauen);
                continue;
            }
            Antwort::Abgelehnt => return Some(Ende::Abgelehnt),
            Antwort::Fremd | Antwort::Unklar => {
                gescheitert += 1;
                if gescheitert >= VERSUCHE {
                    return Some(Ende::KeinZugriff);
                }
                continue;
            }
        }
        let ort = w.einhaengen(&format!("afc://{udid}/")).or_else(|| {
            // Findet kio-fuse das Gerät so nicht, dann über die Übersicht; eindeutig nur, wenn es das einzige ist
            let uebersicht = (alle.len() == 1).then(|| w.einhaengen("afc:/")).flatten()?;
            fs::read_dir(uebersicht).ok()?.flatten().map(|e| e.path()).find(|p| p.join("DCIM").is_dir())
        });
        if let Some(ort) = ort {
            let name = w.rufen("idevicename", &["-u", udid]);
            return Some(Ende::Verbunden { name: anzeigename(&name, geraet), ort });
        }
        // Gekoppelt, aber die Dateien gibt es erst nach dem Entsperren
        gescheitert += 1;
        if gescheitert >= VERSUCHE {
            return Some(Ende::KeinZugriff);
        }
        if gescheitert >= 2 {
            melden(Warten::Entsperren);
        }
    }
    Some(Ende::KeinZugriff)
}

/// Was idevicepair sagt
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Antwort {
    Gekoppelt,
    Gesperrt,
    /// Die Frage steht auf dem Gerät und wartet
    Offen,
    Abgelehnt,
    /// Das Gerät kennt diesen Rechner nicht (mehr)
    Fremd,
    Unklar,
}

fn deuten(text: &str) -> Antwort {
    // Die Sätze stehen fest im Programm (libimobiledevice), es übersetzt sie nicht
    if text.lines().any(|z| z.starts_with("SUCCESS")) {
        Antwort::Gekoppelt
    } else if text.contains("passcode is set") {
        Antwort::Gesperrt
    } else if text.contains("accept the trust dialog") {
        Antwort::Offen
    } else if text.contains("denied the trust dialog") {
        Antwort::Abgelehnt
    } else if text.contains("not paired with this host") {
        Antwort::Fremd
    } else {
        Antwort::Unklar
    }
}

/// Der Name des Geräts zum Zeigen und als Dateiname; er kommt vom Gerät und kann alles enthalten
pub fn anzeigename(text: &str, geraet: &Apfel) -> String {
    let zeile = text.lines().next().unwrap_or("").trim();
    // Eine Fehlermeldung, vielleicht mit der Kennung darin, ist kein Name
    let kein_name = zeile.starts_with("ERROR") || zeile.starts_with("No device") || zeile.replace('-', "").to_ascii_lowercase().contains(&geraet.nummer);
    let sauber: String = zeile
        .chars()
        .map(|c| if c == '/' { '-' } else { c })
        // Steuerzeichen und was die Schreibrichtung umdreht
        .filter(|&c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(60)
        .collect();
    let sauber = sauber.trim().trim_start_matches('.').trim();
    if kein_name || sauber.is_empty() { geraet.art.to_string() } else { sauber.to_string() }
}

/// Fragt nach dem Namen, ohne zu koppeln (`-s`: ohne die gesicherte Verbindung, die es dafür bräuchte)
pub fn name_erfragen(geraet: &Apfel, w: &dyn Werkzeuge) -> Option<String> {
    let liste = w.rufen("idevice_id", &["-l"]);
    let udid = liste.lines().map(str::trim).find(|z| nur_nummer(z).as_ref() == Some(&geraet.nummer))?;
    let text = w.rufen("ideviceinfo", &["-u", udid, "-s", "-k", "DeviceName"]);
    (!text.trim().is_empty()).then(|| anzeigename(&text, geraet))
}

/// Startet ein Programm mit Zeitgrenze und gibt zurück, was es auf beiden Ausgaben sagt (höchstens 64 KiB)
pub fn ausgabe(programm: &str, args: &[&str]) -> String {
    let kind = Command::new(programm)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut kind) = kind else { return String::new() };
    fn leser(strom: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (hin, her) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(s) = strom {
                let _ = s.take(64 * 1024).read_to_end(&mut b);
            }
            let _ = hin.send(b);
        });
        her
    }
    let stroeme = [leser(kind.stdout.take()), leser(kind.stderr.take())];
    let ende = Instant::now() + FRIST;
    while Instant::now() < ende && matches!(kind.try_wait(), Ok(None)) {
        thread::sleep(Duration::from_millis(30));
    }
    let _ = kind.kill();
    let _ = kind.wait();
    // Hat das Programm selbst etwas gestartet, hält das die Ausgabe womöglich offen: nicht ewig warten
    stroeme
        .iter()
        .filter_map(|s| s.recv_timeout(Duration::from_secs(1)).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned() + "\n")
        .collect()
}

// ---- Wo es liegt ----

/// Der Ordner mit den Verweisen auf angeschlossene Geräte
pub fn ablage() -> Option<PathBuf> {
    dirs::runtime_dir().map(|d| d.join("nexplorer").join("geraete"))
}

/// Legt für das Gerät einen Verweis mit seinem Namen an und gibt ihn zurück
pub fn verweis(ablage: &Path, name: &str, ort: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(ablage)?;
    // Der alte Verweis desselben Geräts; ein anderes gleichen Namens behält seinen
    for e in fs::read_dir(ablage)?.flatten() {
        if fs::read_link(e.path()).is_ok_and(|z| z == ort) {
            fs::remove_file(e.path())?;
        }
    }
    for n in 1..100 {
        let p = ablage.join(if n == 1 { name.to_string() } else { format!("{name} ({n})") });
        match std::os::unix::fs::symlink(ort, &p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Nimmt einen Verweis weg (nur den Verweis, nie, worauf er zeigt)
pub fn verweis_weg(p: &Path) {
    if fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(p);
    }
}

/// Ist das einer der Verweise? Wohin er zeigt, bleibt ungenannt: Darin steht die Kennung des Geräts.
pub fn ist_verweis(pfad: &Path) -> bool {
    ist_verweis_in(pfad, ablage().as_deref())
}

fn ist_verweis_in(pfad: &Path, ablage: Option<&Path>) -> bool {
    ablage.is_some() && pfad.parent() == ablage
}

/// Der Satz, wenn jemand dort etwas ändern will
pub const NUR_LESEN: &str =
    merk!("Auf dem iPhone oder iPad ändert und löscht nexplorer nichts. Kopieren und Importieren geht.");

/// Liegt `pfad` auf einem iPhone oder iPad? Dort ändert nexplorer nie etwas. Sieht nur auf den Text des Pfads.
pub fn geschuetzt(pfad: &Path) -> bool {
    geschuetzt_in(pfad, ablage().as_deref())
}

fn geschuetzt_in(pfad: &Path, ablage: Option<&Path>) -> bool {
    let teile: Vec<_> = pfad.components().collect();
    ablage.is_some_and(|a| pfad.starts_with(a))
        || teile.windows(2).any(|t| {
            t[0].as_os_str().to_str().is_some_and(|k| k.starts_with("kio-fuse-")) && t[1].as_os_str() == "afc"
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const UDID: &str = "00008030-001A2D3C1E08802E";

    fn stecken(basis: &Path, stelle: &str, hersteller: &str, produkt: &str, nummer: &str) {
        let o = basis.join(stelle);
        fs::create_dir_all(&o).unwrap();
        for (n, w) in [("idVendor", hersteller), ("product", produkt), ("serial", nummer)] {
            fs::write(o.join(n), format!("{w}\n")).unwrap();
        }
    }

    fn iphone() -> Apfel {
        Apfel { art: "iPhone", stelle: "1-4".into(), nummer: nur_nummer(UDID).unwrap() }
    }

    #[test]
    fn erkannt_wird_nur_iphone_und_ipad() {
        let t = tempfile::tempdir().unwrap();
        assert!(erkennen(&t.path().join("fehlt")).is_empty());
        stecken(t.path(), "1-4", APPLE, "iPhone", "00008030001A2D3C1E08802E");
        stecken(t.path(), "1-2", APPLE, "iPad", &"a1".repeat(20));
        stecken(t.path(), "1-3", APPLE, "Magic Keyboard", "F0T1234567890ABCDEFGH");
        stecken(t.path(), "1-5", APPLE, "Apple Mobile Device (Recovery Mode)", &"b".repeat(40));
        stecken(t.path(), "1-6", "04e8", "iPhone", &"c".repeat(40));
        stecken(t.path(), "1-7", APPLE, "iPhone", "../../etc; rm -rf /");
        fs::create_dir(t.path().join("1-4:1.0")).unwrap();
        let g = erkennen(t.path());
        assert_eq!(g.iter().map(|g| (g.art, g.stelle.as_str())).collect::<Vec<_>>(), [("iPad", "1-2"), ("iPhone", "1-4")]);
        // Die Kennung steht weder in der Ausgabe fürs Protokoll noch im Schlüssel für die Oberfläche
        for text in [format!("{g:?}"), g[1].schluessel()] {
            assert!(!text.to_lowercase().contains("1a2d3c"), "{text}");
        }
        assert_eq!(g[1].schluessel(), iphone().schluessel());
        assert_ne!(g[0].schluessel(), g[1].schluessel());
    }

    /// Spielt vor, was die Hilfsprogramme nacheinander sagen; die letzte Antwort bleibt
    struct Buehne {
        paare: RefCell<Vec<&'static str>>,
        gerufen: RefCell<Vec<String>>,
        /// Ab welcher Runde: angesteckt, installiert, usbmuxd kennt es, Dateien lesbar
        ab: [u32; 4],
        runde: Cell<u32>,
        ort: Option<PathBuf>,
        uebersicht: Option<PathBuf>,
    }

    impl Werkzeuge for Buehne {
        fn fehlt(&self) -> Option<&'static str> {
            (self.runde.get() < self.ab[1]).then_some("usbmuxd")
        }
        fn angesteckt(&self, _: &Apfel) -> bool {
            self.runde.set(self.runde.get() + 1);
            self.runde.get() >= self.ab[0]
        }
        fn rufen(&self, programm: &str, args: &[&str]) -> String {
            self.gerufen.borrow_mut().push(format!("{programm} {}", args.last().unwrap()));
            match programm {
                "idevice_id" if self.runde.get() >= self.ab[2] => format!("{UDID}\n"),
                "idevicepair" => {
                    let mut p = self.paare.borrow_mut();
                    let s = if p.len() > 1 { p.remove(0) } else { p[0] };
                    s.replace("%s", UDID)
                }
                "idevicename" => "Annas <b>iPhone</b>/2\n".into(),
                _ => String::new(),
            }
        }
        fn einhaengen(&self, adresse: &str) -> Option<PathBuf> {
            if self.runde.get() < self.ab[3] {
                return None;
            }
            if adresse == "afc:/" { self.uebersicht.clone() } else { self.ort.clone() }
        }
    }

    fn buehne(paare: &[&'static str], ab: [u32; 4]) -> Buehne {
        Buehne { paare: RefCell::new(paare.to_vec()), gerufen: RefCell::default(), ab, runde: Cell::new(0), ort: Some("/kio/afc/x".into()), uebersicht: None }
    }

    fn spielen(b: &Buehne) -> (Option<Ende>, Vec<Warten>) {
        let mut gesehen = Vec::new();
        let ende = verbinden(&iphone(), b, Duration::ZERO, &AtomicBool::new(false), &mut |w| {
            if gesehen.last() != Some(&w) {
                gesehen.push(w);
            }
        });
        (ende, gesehen)
    }

    const JA: &str = "SUCCESS: Validated pairing with device %s\n";
    const GESPERRT: &str = "ERROR: Could not validate with device %s because a passcode is set. Please enter the passcode on the device and retry.\n";
    const FRAGE: &str = "ERROR: Please accept the trust dialog on the screen of device %s, then attempt to pair again.\n";
    const NEIN: &str = "ERROR: Device %s said that the user denied the trust dialog.\n";
    const FREMD: &str = "ERROR: Device %s is not paired with this host\n";

    #[test]
    fn schritt_fuer_schritt() {
        let da = || Some(Ende::Verbunden { name: "Annas <b>iPhone<-b>-2".into(), ort: "/kio/afc/x".into() });
        // Längst gekoppelt: ohne ein Wort
        assert_eq!(spielen(&buehne(&[JA], [0; 4])), (da(), vec![]));
        // Alles fehlt der Reihe nach, jedes Mal genau ein Hinweis
        let b = buehne(&[GESPERRT, GESPERRT, FRAGE, FRAGE, FRAGE, JA], [3, 5, 20, 0]);
        let soll = vec![Warten::Weg, Warten::Paket("usbmuxd"), Warten::Einstecken, Warten::Entsperren, Warten::Vertrauen];
        assert_eq!(spielen(&b), (da(), soll));
        // usbmuxd braucht nach dem Einstecken einen Augenblick: kein falscher Alarm
        assert_eq!(spielen(&buehne(&[JA], [0, 0, 4, 0])), (da(), vec![]));
        // Gekoppelt, aber die Dateien sind noch zu
        assert_eq!(spielen(&buehne(&[JA], [0, 0, 0, 5])), (da(), vec![Warten::Entsperren]));
        assert_eq!(spielen(&buehne(&[JA], [0, 0, 0, 999])).0, Some(Ende::KeinZugriff));
        assert_eq!(spielen(&buehne(&["Unsinn"], [0; 4])).0, Some(Ende::KeinZugriff));
        assert_eq!(spielen(&buehne(&[FRAGE], [0; 4])), (Some(Ende::KeinZugriff), vec![Warten::Vertrauen]));
    }

    #[test]
    fn ablehnen_neu_koppeln_abbrechen() {
        assert_eq!(spielen(&buehne(&[FRAGE, NEIN], [0; 4])), (Some(Ende::Abgelehnt), vec![Warten::Vertrauen]));
        // Neu koppeln erst, wenn die alte Kopplung nicht mehr gilt
        let b = buehne(&[FREMD, FRAGE, JA], [0; 4]);
        assert!(matches!(spielen(&b).0, Some(Ende::Verbunden { .. })));
        assert_eq!(b.gerufen.borrow()[..4], ["idevice_id -l", "idevicepair validate", "idevicepair pair", "idevice_id -l"]);
        let b = buehne(&[JA], [0; 4]);
        spielen(&b);
        assert!(!b.gerufen.borrow().iter().any(|r| r.ends_with(" pair")));

        let b = buehne(&[FRAGE], [0; 4]);
        let abbruch = AtomicBool::new(false);
        let ende = verbinden(&iphone(), &b, Duration::ZERO, &abbruch, &mut |_| abbruch.store(true, Ordering::Relaxed));
        assert_eq!((ende, b.runde.get()), (None, 1));
    }

    #[test]
    fn ueber_die_uebersicht() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("Annas iPhone/DCIM")).unwrap();
        fs::create_dir_all(t.path().join("anderes")).unwrap();
        let mut b = buehne(&[JA], [0; 4]);
        b.ort = None;
        b.uebersicht = Some(t.path().into());
        assert!(matches!(spielen(&b).0, Some(Ende::Verbunden { ort, .. }) if ort == t.path().join("Annas iPhone")));
    }

    #[test]
    fn namen_vom_geraet() {
        let n = |t: &str| anzeigename(t, &iphone());
        assert_eq!(n("Annas iPhone\nzweite"), "Annas iPhone");
        assert_eq!(n("../../etc"), "-..-etc");
        assert_eq!(n("a\u{202e}gpj.\u{7}x"), "agpj.x");
        for keiner in ["", "  ", "..", "ERROR: x", "No device found.", &format!("mit {UDID}"), "00008030001a2d3c1e08802e"] {
            assert!(!n(keiner).to_lowercase().contains("1a2d3c") || n(keiner) == "iPhone", "{keiner}");
        }
        assert_eq!((n(""), n(".."), n("ERROR: x")), ("iPhone".into(), "iPhone".into(), "iPhone".into()));
        assert_eq!(n(&"ä".repeat(200)).chars().count(), 60);
    }

    #[test]
    fn verweise_und_schutz() {
        let t = tempfile::tempdir().unwrap();
        let (a, eins, zwei) = (t.path().join("geraete"), t.path().join("eins"), t.path().join("zwei"));
        for o in [&eins, &zwei] {
            fs::create_dir(o).unwrap();
            fs::write(o.join("foto"), "x").unwrap();
        }
        assert_eq!(verweis(&a, "iPhone", &eins).unwrap(), a.join("iPhone"));
        assert_eq!(verweis(&a, "iPhone", &zwei).unwrap(), a.join("iPhone (2)"));
        assert_eq!(verweis(&a, "Neuer Name", &eins).unwrap(), a.join("Neuer Name"));
        assert!(!a.join("iPhone").exists() && a.join("Neuer Name/foto").exists());
        verweis_weg(&a.join("Neuer Name"));
        verweis_weg(&eins);
        verweis_weg(&eins.join("foto"));
        assert!(eins.join("foto").exists() && !a.join("Neuer Name").exists());

        assert!(ist_verweis_in(&a.join("iPhone"), Some(&a)) && !ist_verweis_in(&a.join("iPhone/x"), Some(&a)));
        assert!(!ist_verweis_in(Path::new("/"), None));

        let g = |p: &str| geschuetzt_in(Path::new(p), Some(Path::new("/run/user/1/nexplorer/geraete")));
        assert!(g("/run/user/1/nexplorer/geraete/iPhone/DCIM/a.jpg") && g("/run/user/1/nexplorer/geraete/iPhone"));
        assert!(g("/run/user/1/kio-fuse-abc/afc/x/DCIM/a.jpg"));
        assert!(!g("/run/user/1/kio-fuse-abc/smb/afc/a.jpg") && !g("/home/a/afc/b") && !g("/run/user/1/nexplorer/geraetex"));
    }

    #[test]
    fn hilfsprogramme_mit_grenzen() {
        assert_eq!(ausgabe("sh", &["-c", "echo eins; echo zwei >&2"]).split_whitespace().collect::<Vec<_>>(), ["eins", "zwei"]);
        assert_eq!(ausgabe("gibt-es-nicht", &[]), "");
        assert!(ausgabe("sh", &["-c", "head -c 1000000 /dev/zero | tr '\\0' x"]).len() < 70_000);
    }
}
