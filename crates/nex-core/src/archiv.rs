//! Packen und Entpacken über `bsdtar` (libarchive, auf jedem Arch-System dabei): ZIP, tar.gz, tar.xz, tar.zst und 7z
//! zum Packen; zum Entpacken alles, was libarchive liest (dazu RAR, tar.bz2, cpio …).
//!
//! Nichts Halbfertiges bleibt liegen: Gepackt wird in eine versteckte Datei daneben, entpackt in einen versteckten
//! Ordner; erst am Ende bekommt das Ergebnis seinen Namen, einen freien („Fotos (2).zip“), überschrieben wird nie.
//! Ein Archiv mit genau einem Eintrag oben (meist ein Ordner) wird direkt ausgepackt, sonst in einen Ordner mit dem
//! Namen des Archivs, wie bei Ark und im Finder. bsdtar weist Pfade mit `..`, absolute Pfade und Verknüpfungen, die
//! hinausführen, von sich aus ab; ein Archiv, das so etwas versucht, wird ganz verworfen. Ist nur ein Teil beschädigt,
//! bleibt das Heile („Fotos (unvollständig)“), und der Fehler nennt, was fehlt.
//!
//! Mit Passwort: ZIP öffnet und packt (AES-256) bsdtar, 7z und RAR das Programm 7z (`siebenzip.rs`). Das Passwort bekommen
//! beide über die Standardeingabe, nie als Argument.
//!
//! Den Fortschritt liefert `-v` (eine Zeile je Eintrag); Anhalten hält bsdtar mit SIGSTOP an, Abbrechen beendet es.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::archivordner::{self, freigeben};
use crate::archivpasswort::{self, Geheim, PASSWORT};
use crate::siebenzip;
use crate::begrenzt;
use crate::dateiop::{self, Bericht, Stand, Steuerung};
use crate::{sprache, t, tf};

/// Formate zum Packen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    TarGz,
    TarXz,
    TarZst,
    SiebenZip,
}

impl Format {
    pub const ALLE: [Format; 5] = [Format::Zip, Format::TarGz, Format::TarXz, Format::TarZst, Format::SiebenZip];

    /// Aus der Kennung der Oberfläche („zip“, „tar.gz“ …)
    pub fn von(kennung: &str) -> Option<Format> {
        Format::ALLE.into_iter().find(|f| f.kennung() == kennung)
    }

    /// Lässt es sich mit Passwort packen?
    pub fn mit_passwort(self) -> bool {
        matches!(self, Format::Zip | Format::SiebenZip)
    }

    pub fn kennung(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::SiebenZip => "7z",
        }
    }

    fn schalter(self) -> &'static [&'static str] {
        match self {
            Format::Zip => &["--format", "zip"],
            Format::TarGz => &["-z"],
            Format::TarXz => &["-J"],
            Format::TarZst => &["--zstd"],
            Format::SiebenZip => &["--format", "7zip"],
        }
    }
}

/// Endungen, die nexplorer als Archiv erkennt (längere zuerst, damit „.tar.gz“ vor „.gz“ greift)
const ENDUNGEN: [&str; 17] = [
    ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz4", ".tar.lzma", ".tgz", ".txz", ".tbz2", ".tbz", ".tzst",
    ".zip", ".tar", ".7z", ".rar", ".cpio", ".xar",
];

pub fn endung_von(name: &str) -> Option<&'static str> {
    let klein = name.to_lowercase();
    ENDUNGEN.into_iter().find(|e| klein.len() > e.len() && klein.ends_with(e))
}

/// Ist das (dem Namen nach) ein Archiv, das sich entpacken lässt?
pub fn ist_archiv(pfad: &Path) -> bool {
    pfad.file_name().is_some_and(|n| endung_von(&n.to_string_lossy()).is_some()) && !pfad.is_dir()
}

/// Der Name ohne Archivendung: „Fotos.tar.gz“ → „Fotos“
pub fn stamm(pfad: &Path) -> String {
    let name = pfad.file_name().unwrap_or(pfad.as_os_str()).to_string_lossy().into_owned();
    match endung_von(&name) {
        Some(e) => name[..name.len() - e.len()].to_string(),
        None => name,
    }
}

/// Vorschlag für den Namen eines neuen Archivs: bei einem Eintrag sein Name (bei Dateien ohne Endung), sonst „Archiv“
pub fn vorschlag(quellen: &[PathBuf], format: Format) -> String {
    let grund = match quellen {
        [eins] => {
            let name = eins.file_name().unwrap_or(eins.as_os_str());
            if eins.is_dir() {
                name.to_string_lossy().into_owned()
            } else {
                Path::new(name).file_stem().unwrap_or(name).to_string_lossy().into_owned()
            }
        }
        _ => t!("Archiv").to_string(),
    };
    format!("{grund}.{}", format.kennung())
}

/// Gibt es bsdtar? (Ohne geht weder Packen noch Entpacken.)
pub fn verfuegbar() -> bool {
    crate::programme::ausfuehrbar("bsdtar")
}

/// Zählt Einträge (samt Ordnern) und Bytes unter den Quellen, ohne Verknüpfungen zu folgen
fn zaehlen(quellen: &[PathBuf]) -> (u64, u64) {
    fn rein(p: &Path, n: &mut u64, b: &mut u64) {
        let Ok(d) = fs::symlink_metadata(p) else { return };
        *n += 1;
        if d.is_dir() {
            if let Ok(liste) = fs::read_dir(p) {
                for e in liste.flatten() {
                    rein(&e.path(), n, b);
                }
            }
        } else if d.is_file() {
            *b += d.len();
        }
    }
    let (mut n, mut b) = (0, 0);
    for q in quellen {
        rein(q, &mut n, &mut b);
    }
    (n, b)
}

/// Lässt bsdtar laufen; jede Zeile von `-v` („a name“, „x name“) zählt einen Eintrag weiter. Pause hält bsdtar an,
/// Abbrechen beendet es. Bei einem Fehler alle Zeilen, wie bsdtar sie schrieb: ein Eintrag, der nicht geht, steht in
/// derselben Zeile wie sein Name („x name: ZIP bad CRC …“).
///
/// Ein Passwort geht über die Standardeingabe hinein; ein Terminal, an dem das Programm stattdessen fragte, hat es dann
/// nicht. `uebersetzen` bekommt jede Zeile, bevor sie gelesen wird.
pub(crate) fn laufen_mit(
    befehl: &mut Command,
    passwort: Option<&Geheim>,
    uebersetzen: &mut dyn FnMut(&str) -> String,
    wurzel: &Path,
    stand: &mut Stand,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<(), Vec<String>> {
    if passwort.is_some() {
        // SAFETY: setsid ist zwischen fork und exec erlaubt und fasst nur den neuen Prozess an
        unsafe {
            befehl.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    let programm = befehl.get_program().to_string_lossy().into_owned();
    let mut kind = befehl
        .stdin(if passwort.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| vec![tf!("{programm} ließ sich nicht starten: {}", dateiop::fehlertext(&e), programm)])?;
    if let (Some(mut ein), Some(p)) = (kind.stdin.take(), passwort) {
        let _ = ein.write_all(p.zeile().bytes());
    }
    let pid = kind.id() as libc::pid_t;
    let fertig = AtomicBool::new(false);
    let mut zeilen: Vec<String> = Vec::new();
    let stderr = kind.stderr.take().expect("stderr umgeleitet");

    std::thread::scope(|s| {
        // Wächter: setzt Pause und Abbruch in Signale um
        s.spawn(|| {
            let mut steht = false;
            while !fertig.load(Ordering::Relaxed) {
                if steuerung.abgebrochen() {
                    // SAFETY: Signal an unser eigenes Kind; ist es schon fort, schadet es nicht
                    unsafe {
                        libc::kill(pid, libc::SIGCONT);
                        libc::kill(pid, libc::SIGKILL);
                    }
                    break;
                }
                let pause = steuerung.pause.load(Ordering::Relaxed);
                if pause != steht {
                    // SAFETY: wie oben
                    unsafe { libc::kill(pid, if pause { libc::SIGSTOP } else { libc::SIGCONT }) };
                    steht = pause;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });

        let mut zuletzt: Option<Instant> = None;
        for zeile in BufReader::new(stderr).lines().map_while(Result::ok).map(|z| uebersetzen(&z)) {
            if let Some(name) = zeile.strip_prefix("a ").or_else(|| zeile.strip_prefix("x ")) {
                stand.dateien += 1;
                stand.aktuell = wurzel.join(name);
                // Bytes nur so weit, wie es sie insgesamt gibt (beim Entpacken zählt die Größe des Archivs)
                let groesse = fs::symlink_metadata(&stand.aktuell).ok().filter(|d| d.is_file()).map_or(0, |d| d.len());
                stand.bytes = (stand.bytes + groesse).min(stand.gesamt);
                if zuletzt.is_none_or(|z| z.elapsed() >= Duration::from_millis(100)) {
                    melden(stand);
                    zuletzt = Some(Instant::now());
                }
            }
            zeilen.push(zeile);
        }
        let status = kind.wait();
        fertig.store(true, Ordering::Relaxed);
        melden(stand);
        if steuerung.abgebrochen() {
            return Err(vec!["abgebrochen".to_string()]);
        }
        match status {
            Ok(s) if s.success() => Ok(()),
            _ => Err(zeilen),
        }
    })
}

/// Eine Zeile „x name“ oder „x name: Fehler“ in Name und Fehler. Was der Name ist, weiß nur `bekannt` (ein „: “ darf
/// auch im Namen stehen); `None`, wenn keiner passt.
pub(crate) fn zeile_lesen<'a>(zeile: &'a str, bekannt: &dyn Fn(&str) -> bool) -> Option<(&'a str, Option<&'a str>)> {
    let rest = zeile.strip_prefix("x ")?;
    if bekannt(rest) {
        return Some((rest, None));
    }
    rest.rmatch_indices(": ").find(|(i, _)| bekannt(&rest[..*i])).map(|(i, _)| (&rest[..i], Some(&rest[i + 2..])))
}

/// Ein Name, wie bsdtar ihn schreibt, als echter: `\\303\\244`, `\\n` und `\\\\` stehen für das Zeichen selbst
pub(crate) fn entziffern(name: &str) -> OsString {
    let b = name.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 == b.len() {
            aus.push(b[i]);
            i += 1;
            continue;
        }
        let oktal = b.get(i + 1..i + 4).filter(|z| z.iter().all(|c| (b'0'..=b'7').contains(c)) && z[0] < b'4');
        if let Some(z) = oktal {
            aus.push(z.iter().fold(0, |w, c| w * 8 + (c - b'0')));
            i += 4;
            continue;
        }
        match b"abfnrtv\\".iter().position(|c| *c == b[i + 1]) {
            Some(n) => aus.push(b"\x07\x08\x0c\n\r\t\x0b\\"[n]),
            None => aus.extend([b'\\', b[i + 1]]),
        }
        i += 2;
    }
    OsString::from_vec(aus)
}

/// Ein lesbarer Satz aus dem, was bsdtar auf stderr schrieb
pub(crate) fn fehler_aus(zeilen: &[String]) -> String {
    let alles = zeilen.join(" ").to_lowercase();
    let passwort = sprache::t(PASSWORT).to_lowercase();
    if ["passphrase", "encrypt", "wrong password", passwort.as_str()].iter().any(|t| alles.contains(t)) {
        return sprache::t(PASSWORT).into();
    }
    if alles.contains("unrecognized archive format") {
        return t!("Das ist kein Archiv, das nexplorer kennt, oder es ist beschädigt.").into();
    }
    if kein_platz(&alles) {
        return t!("Auf dem Laufwerk ist nicht genug Platz.").into();
    }
    if zeilen.iter().any(|z| ausbruch(z)) {
        return t!("Es will Dateien außerhalb des Zielordners schreiben; nexplorer packt es deshalb nicht aus.").into();
    }
    // „Error exit delayed from previous errors“ sagt nur, dass weiter oben etwas steht
    let mut brauchbar = zeilen.iter().rev().filter(|z| !z.trim().is_empty() && !z.contains("Error exit delayed"));
    // Nach dem Fehler kann noch Gelungenes kommen („x name“ ohne Grund dahinter)
    let letzte = brauchbar.clone().find(|z| z.contains(": ")).or_else(|| brauchbar.next()).cloned().unwrap_or_default();
    let letzte = letzte.trim_start_matches("bsdtar: ").trim().trim_end_matches(": Unknown error -1");
    if letzte.is_empty() { t!("bsdtar ist mit einem Fehler beendet.").into() } else { letzte.to_string() }
}

fn kein_platz(klein: &str) -> bool {
    klein.contains("no space left") || klein.contains("quota exceeded")
}

/// Hat bsdtar einen Eintrag abgewiesen, der aus dem Zielordner hinausführt?
fn ausbruch(zeile: &str) -> bool {
    ["Path contains '..'", "Path is absolute", "Cannot extract through symlink"].iter().any(|t| zeile.contains(t))
}

/// Ein Passwort, das nie passt: Ohne fragt bsdtar bei verschlüsselten Einträgen am Terminal nach (aus nexplorer
/// heraus gestartet hinge es dort, ohne Terminal versucht es dutzende Male). So bricht es gleich mit
/// „Incorrect passphrase“ ab, und `fehler_aus` sagt es verständlich.
const OHNE_PASSWORT: [&str; 2] = ["--passphrase", "\u{1}nexplorer"];

/// Mit Passwort fragt bsdtar, und `laufen_mit` antwortet; ohne bekommt es das, was nie passt
pub(crate) fn passwortschalter(passwort: Option<&Geheim>) -> &'static [&'static str] {
    if passwort.is_some() { &[] } else { &OHNE_PASSWORT }
}

/// Nimmt bsdtars Frage nach dem Passwort aus seinen Zeilen: Sie steht einmal hinter dem Namen, bei dem es sie brauchte
/// („x a.txtEnter passphrase:“).
pub(crate) fn ohne_nachfrage() -> impl FnMut(&str) -> String {
    let mut gefragt = false;
    move |zeile| {
        const FRAGE: &str = "Enter passphrase:";
        if gefragt || !zeile.contains(FRAGE) {
            return zeile.to_string();
        }
        gefragt = true;
        zeile.replacen(FRAGE, "", 1)
    }
}

fn versteckt(ordner: &Path, name: &str, art: &str) -> PathBuf {
    ordner.join(crate::teile::versteckt(name.as_ref(), &format!(".nexplorer-{art}-{}", std::process::id())))
}

/// Ab so vielen Quellen stehen ihre Namen in einer Datei statt in der Befehlszeile, die nur begrenzt viele fasst
const VIELE: usize = 1000;

/// Eine Datei mit Namen für bsdtar oder 7z, einer je Zeile; verschwindet mit dem Wert
pub(crate) struct Namensliste(pub PathBuf);

impl Namensliste {
    pub(crate) fn neu(zeilen: impl Iterator<Item = Vec<u8>>) -> io::Result<Namensliste> {
        static NAECHSTE: AtomicU64 = AtomicU64::new(0);
        let name = format!("nexplorer-namen-{}-{}", std::process::id(), NAECHSTE.fetch_add(1, Ordering::Relaxed));
        let pfad = std::env::temp_dir().join(name);
        let datei = fs::File::options().write(true).create_new(true).mode(0o600).open(&pfad)?;
        let liste = Namensliste(pfad);
        let mut f = io::BufWriter::new(datei);
        for z in zeilen {
            f.write_all(&z)?;
            f.write_all(b"\n")?;
        }
        f.flush()?;
        Ok(liste)
    }

    /// Lohnt sich die Datei?
    pub(crate) fn noetig(anzahl: usize) -> bool {
        anzahl > VIELE
    }
}

impl Drop for Namensliste {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Von welchem Ordner aus und unter welchem Namen die Quellen ins Archiv kommen: jede oben, auch wenn sie aus
/// verschiedenen Ordnern stammen (Suchergebnisse). Heißen zwei gleich, überschriebe beim Entpacken eine die andere; dann
/// behalten alle ihren Weg ab dem gemeinsamen Ordner („2025/Rechnung.pdf“, „2026/Rechnung.pdf“).
fn einordnen(quellen: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let mut gesehen = HashSet::new();
    let quellen: Vec<&PathBuf> = quellen.iter().filter(|q| q.file_name().is_some() && gesehen.insert(*q)).collect();
    let namen: HashSet<_> = quellen.iter().filter_map(|q| q.file_name()).collect();
    if namen.len() == quellen.len() {
        return quellen.iter().filter_map(|q| Some((q.parent()?.to_path_buf(), q.file_name()?.into()))).collect();
    }
    // Was in einer anderen Quelle liegt, kommt mit ihr mit
    let oberste: Vec<&PathBuf> =
        quellen.iter().filter(|q| !quellen.iter().any(|a| a != *q && q.starts_with(a))).copied().collect();
    let mut gemeinsam = oberste[0].parent().unwrap_or(Path::new("/"));
    while !oberste.iter().all(|q| q.parent().is_some_and(|o| o.starts_with(gemeinsam))) {
        gemeinsam = gemeinsam.parent().unwrap_or(Path::new("/"));
    }
    oberste.iter().filter_map(|q| Some((gemeinsam.to_path_buf(), q.strip_prefix(gemeinsam).ok()?.into()))).collect()
}

/// Womit ein neues Archiv geschützt wird
#[derive(Debug)]
pub struct Schutz {
    pub passwort: Geheim,
    /// Auch die Namen der Dateien verschlüsseln (nur 7z)
    pub namen: bool,
}

/// Packt `quellen` in ein Archiv `name` (mit Endung) im Ordner `ordner`, auf Wunsch mit Passwort (ZIP und 7z)
#[allow(clippy::too_many_arguments)]
pub fn packen(
    quellen: &[PathBuf],
    ordner: &Path,
    name: &str,
    format: Format,
    schutz: Option<&Schutz>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Bericht {
    let mut bericht = Bericht::default();
    let name = match dateiop::name_pruefen(name) {
        Ok(n) => n,
        Err(e) => {
            bericht.fehler.push(e);
            return bericht;
        }
    };
    if schutz.is_some() && !format.mit_passwort() {
        bericht.fehler.push(tf!("„{}“ ließ sich nicht packen: {} kennt kein Passwort.", name, format.kennung()));
        return bericht;
    }
    let geordnet = einordnen(quellen);
    let (anzahl, bytes) = zaehlen(&geordnet.iter().map(|(o, n)| o.join(n)).collect::<Vec<_>>());
    let mut stand = Stand { gesamt: bytes, dateien_gesamt: anzahl, ..Stand::default() };
    melden(&stand);

    let teil = versteckt(ordner, &name, "packen");
    let ergebnis = match schutz {
        Some(s) if format == Format::SiebenZip => {
            siebenzip::packen(&geordnet, &teil, &s.passwort, s.namen, &mut stand, steuerung, melden)
        }
        _ => mit_bsdtar_packen(&geordnet, ordner, &teil, format, schutz, &mut stand, steuerung, melden),
    };
    // Lieber gar kein Archiv als eins, das jeder öffnen kann
    let ergebnis = ergebnis.and_then(|_| match schutz {
        Some(_) if !archivordner::ist_geheim(&teil) => {
            Err(vec![t!("Der Schutz mit dem Passwort kam nicht zustande.").into()])
        }
        _ => Ok(()),
    });
    if let Err(e) = ergebnis {
        let _ = fs::remove_file(&teil);
        bericht.abgebrochen = steuerung.abgebrochen();
        if !bericht.abgebrochen {
            bericht.fehler.push(tf!("„{}“ ließ sich nicht packen: {}", name, fehler_aus(&e)));
        }
        return bericht;
    }
    match ablegen(&teil, ordner, OsString::from(&name)) {
        Ok(ziel) => {
            bericht.ziele.push(ziel);
            bericht.erledigt = quellen.len();
        }
        Err(e) => {
            let _ = fs::remove_file(&teil);
            bericht.fehler.push(tf!("„{}“ ließ sich nicht ablegen: {}", name, dateiop::fehlertext(&e)));
        }
    }
    bericht
}

#[allow(clippy::too_many_arguments)]
fn mit_bsdtar_packen(
    geordnet: &[(PathBuf, PathBuf)],
    ordner: &Path,
    teil: &Path,
    format: Format,
    schutz: Option<&Schutz>,
    stand: &mut Stand,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Result<(), Vec<String>> {
    let mut befehl = Command::new("bsdtar");
    befehl.arg("-c").arg("-v").arg("-f").arg(teil).args(format.schalter());
    if schutz.is_some() {
        befehl.args(["--options", "zip:encryption=aes256"]);
    }
    // Kein „--“: danach nähme bsdtar das nächste „-C“ als Dateinamen. Namen mit „-“ (Schalter) oder „@“ (ein
    // Archiv, dessen Inhalt gemeint ist) vorn schützt „./“.
    let geschuetzt = |n: &PathBuf| {
        let heikel = matches!(n.as_os_str().as_bytes().first(), Some(b'-' | b'@'));
        if heikel { Path::new(".").join(n) } else { n.clone() }
    };
    let wurzel = geordnet.last().map_or(ordner, |(eltern, _)| eltern).to_path_buf();
    // In der Liste trennt der Zeilenumbruch: Was selbst einen im Namen hat, kommt in die Befehlszeile
    let zeilentreu = |p: &Path| !p.as_os_str().as_bytes().contains(&b'\n');
    let (in_liste, einzeln): (Vec<_>, Vec<_>) =
        geordnet.iter().partition(|(o, n)| Namensliste::noetig(geordnet.len()) && zeilentreu(o) && zeilentreu(n));
    let mut _liste = None;
    if !in_liste.is_empty() {
        let mut zuletzt = None;
        let mut zeilen = Vec::with_capacity(in_liste.len());
        for (eltern, n) in in_liste {
            if zuletzt != Some(eltern) {
                zeilen.extend([b"-C".to_vec(), eltern.as_os_str().as_bytes().to_vec()]);
                zuletzt = Some(eltern);
            }
            zeilen.push(geschuetzt(n).into_os_string().into_vec());
        }
        let l = Namensliste::neu(zeilen.into_iter()).map_err(|e| vec![dateiop::fehlertext(&e)])?;
        befehl.arg("-T").arg(&l.0);
        _liste = Some(l);
    }
    for (eltern, n) in einzeln {
        befehl.arg("-C").arg(eltern).arg(geschuetzt(n));
    }
    let passwort = schutz.map(|s| &s.passwort);
    laufen_mit(&mut befehl, passwort, &mut ohne_nachfrage(), &wurzel, stand, steuerung, melden)
}

/// Gibt `von` einen freien Namen in `ordner` (nie überschreiben; ist der Name inzwischen vergeben, der nächste)
fn ablegen(von: &Path, ordner: &Path, name: OsString) -> io::Result<PathBuf> {
    loop {
        let ziel = dateiop::freier_name(ordner, &name);
        match dateiop::umbenennen_sicher(von, &ziel) {
            Ok(()) => return Ok(ziel),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Löscht einen Ordner, den wir selbst angelegt haben, auch wenn darin Schreibgeschütztes liegt
fn wegraeumen(teil: &Path) {
    if fs::remove_dir_all(teil).is_err() {
        freigeben(teil);
        let _ = fs::remove_dir_all(teil);
    }
}

/// Die Einträge eines Archivs, wie sie darin stehen, und ob das alle sind (ein abgeschnittenes nennt nur den Anfang)
fn inhalt(archiv: &Path, alte_namen: bool) -> Result<(Vec<String>, bool), String> {
    let mut c = Command::new("bsdtar");
    // Dieselbe Schreibweise der Namen wie beim Entpacken
    c.env("LC_ALL", "C.UTF-8").arg("-t").args(archivordner::namensschalter(alte_namen)).args(OHNE_PASSWORT).arg("-f").arg(archiv);
    const GRENZE: u64 = 512 * 1024 * 1024;
    let aus = begrenzt::ausgabe(&c, 3600, GRENZE).ok_or(t!("bsdtar ließ sich nicht starten."))?;
    if aus.daten.len() as u64 == GRENZE {
        return Err(t!("Es nennt mehr Einträge, als nexplorer verarbeiten kann.").into());
    }
    let liste: Vec<String> =
        String::from_utf8_lossy(&aus.daten).lines().filter(|z| !z.is_empty()).map(str::to_string).collect();
    if liste.is_empty() && !aus.gelungen {
        // Den Grund nennt libarchive selbst
        return Err(archivordner::inhalt(archiv).err().unwrap_or_else(|| fehler_aus(&[])));
    }
    Ok((liste, aus.gelungen))
}

/// Was oben im Archiv steht (erste Pfadteile, ohne „./“)
fn oben(eintraege: &[String]) -> BTreeSet<String> {
    eintraege
        .iter()
        .filter_map(|e| {
            let e = e.trim_start_matches("./");
            e.split('/').find(|t| !t.is_empty() && *t != ".").map(str::to_string)
        })
        .collect()
}

/// Was zum Entpacken bekannt sein muss
struct Vorbereitet {
    eintraege: Vec<String>,
    vollstaendig: bool,
    passwort: Option<Arc<Geheim>>,
    /// Nur, wenn 7z entpackt
    funde: Option<Vec<siebenzip::Fund>>,
    /// [`archivordner::Inhalt::alte_namen`]
    alte_namen: bool,
}

/// Liest, was im Archiv steht, und fragt nach dem Passwort, wenn es eins braucht
fn vorbereiten(archiv: &Path, steuerung: &Steuerung) -> Result<Vorbereitet, String> {
    let gelesen = archivordner::inhalt_mit(archiv, steuerung);
    let alte_namen = gelesen.as_ref().is_ok_and(|i| i.alte_namen);
    let passwort = match gelesen {
        Ok(i) if i.verschluesselt() => Some(archivpasswort::holen(archiv, &i, steuerung)?),
        Err(f) if siebenzip::art(archiv).is_some() => return Err(f),
        // Woran es sonst liegt, zeigt sich beim Lesen mit bsdtar
        _ => None,
    };
    if let Some(p) = passwort.as_deref().filter(|_| siebenzip::art(archiv).is_some()) {
        let funde = siebenzip::liste(archiv, p)?.ok_or(sprache::t(PASSWORT))?;
        return Ok(Vorbereitet { eintraege: siebenzip::namen(&funde), vollstaendig: true, passwort, funde: Some(funde), alte_namen });
    }
    let (eintraege, vollstaendig) = inhalt(archiv, alte_namen)?;
    Ok(Vorbereitet { eintraege, vollstaendig, passwort, funde: None, alte_namen })
}

/// Entpackt `archiv` nach `ordner`: ein einzelner Eintrag oben kommt direkt dorthin, mehrere in einen Ordner mit dem
/// Namen des Archivs.
pub fn entpacken(archiv: &Path, ordner: &Path, steuerung: &Steuerung, melden: &mut dyn FnMut(&Stand)) -> Bericht {
    let mut bericht = Bericht::default();
    let titel = archiv.file_name().unwrap_or(archiv.as_os_str()).to_string_lossy().into_owned();
    let Vorbereitet { eintraege, vollstaendig, passwort, funde, alte_namen } = match vorbereiten(archiv, steuerung) {
        Ok(v) => v,
        Err(_) if steuerung.abgebrochen() => {
            bericht.abgebrochen = true;
            return bericht;
        }
        Err(e) => {
            bericht.fehler.push(tf!("„{}“ ließ sich nicht entpacken: {e}", titel, e));
            return bericht;
        }
    };
    let gesamt = fs::metadata(archiv).map(|d| d.len()).unwrap_or(0);
    let mut stand = Stand { gesamt, dateien_gesamt: eintraege.len() as u64, ..Stand::default() };
    melden(&stand);

    let stamm = stamm(archiv);
    let teil = versteckt(ordner, &stamm, "entpacken");
    if let Err(e) = fs::create_dir(&teil) {
        bericht.fehler.push(tf!("„{}“ ließ sich nicht entpacken: {}", titel, dateiop::fehlertext(&e)));
        return bericht;
    }
    // Halb Entschlüsseltes geht niemanden sonst etwas an; am Ende bekommt der Ordner seine üblichen Rechte
    let rechte = fs::metadata(&teil).ok().filter(|_| passwort.is_some()).map(|m| m.permissions());
    if rechte.is_some() {
        let _ = fs::set_permissions(&teil, fs::Permissions::from_mode(0o700));
    }
    let ergebnis = match (&funde, passwort.as_deref()) {
        (Some(f), Some(p)) => siebenzip::entpacken(archiv, p, f, None, &teil, &mut stand, steuerung, melden),
        (_, p) => {
            let mut befehl = Command::new("bsdtar");
            befehl.env("LC_ALL", "C.UTF-8");
            befehl.arg("-x").arg("-v").args(archivordner::namensschalter(alte_namen)).args(passwortschalter(p)).arg("-f").arg(archiv).arg("-C").arg(&teil);
            laufen_mit(&mut befehl, p, &mut ohne_nachfrage(), &teil, &mut stand, steuerung, melden)
        }
    };
    let mut fehlt = None;
    if let Err(zeilen) = ergebnis {
        bericht.abgebrochen = steuerung.abgebrochen();
        if !bericht.abgebrochen {
            fehlt = heiles_behalten(&teil, &eintraege, &zeilen);
        }
        if fehlt.is_none() {
            wegraeumen(&teil);
            if !bericht.abgebrochen {
                let fehler = fehler_aus(&zeilen);
                if fehler == sprache::t(PASSWORT) {
                    archivpasswort::vergessen(archiv);
                }
                bericht.fehler.push(tf!("„{}“ ließ sich nicht entpacken: {fehler}", titel, fehler));
            }
            return bericht;
        }
    }
    // Hat das Archiv ihm eigene gegeben („./“), bleiben die
    if let Some(r) = rechte.filter(|_| fs::metadata(&teil).is_ok_and(|m| m.permissions().mode() & 0o7777 == 0o700)) {
        let _ = fs::set_permissions(&teil, r);
    }
    let zusatz = |name: String| if fehlt.is_some() { tf!("{name} (unvollständig)", name) } else { name };

    // Einer oben: direkt hin; sonst der ganze Ordner unter dem Namen des Archivs
    let oben = oben(&eintraege);
    let einer = oben.iter().next().filter(|_| oben.len() == 1).map(|e| (e, entziffern(e)));
    let ergebnis = match einer.and_then(|(e, echt)| Some((e, fs::symlink_metadata(teil.join(&echt)).ok()?, echt))) {
        Some((eins, m, echt)) => {
            let name = if m.is_dir() && fehlt.is_some() { OsString::from(zusatz(eins.clone())) } else { echt.clone() };
            let r = ablegen(&teil.join(echt), ordner, name);
            wegraeumen(&teil);
            r
        }
        _ => {
            let stamm = if stamm.is_empty() { t!("Entpackt").into() } else { stamm };
            let r = ablegen(&teil, ordner, OsString::from(zusatz(stamm)));
            if r.is_err() {
                wegraeumen(&teil);
            }
            r
        }
    };
    match ergebnis {
        Ok(ziel) => {
            if let Some(f) = fehlt {
                let wo = ziel.file_name().unwrap_or_default().to_string_lossy();
                let mut saetze = vec![tf!("„{}“ ist beschädigt.", titel)];
                if !f.is_empty() {
                    saetze.push(tf!("Es fehlt: {}.", aufzaehlen(&f)));
                }
                if !vollstaendig {
                    saetze.push(t!("Das Archiv bricht vorzeitig ab, womöglich fehlt noch mehr.").into());
                }
                saetze.push(tf!("Alles Heile liegt in „{}“.", wo));
                bericht.fehler.push(saetze.join(" "));
            }
            bericht.ziele.push(ziel);
            bericht.erledigt = 1;
        }
        Err(e) => bericht.fehler.push(tf!("„{}“ ließ sich nicht ablegen: {}", titel, dateiop::fehlertext(&e))),
    }
    bericht
}

/// Nach einem Fehler: nimmt die beschädigten Dateien aus `teil` heraus und nennt alles, was fehlt. `None`, wenn nichts
/// zu behalten ist: nichts kam heil heraus, der Platz ging aus, ein Passwort fehlt, das Archiv wollte hinaus oder eine
/// Zeile von bsdtar lässt sich keinem Eintrag zuordnen.
fn heiles_behalten(teil: &Path, eintraege: &[String], zeilen: &[String]) -> Option<Vec<String>> {
    let schlecht = |z: &String| {
        let klein = z.to_lowercase();
        ausbruch(z) || kein_platz(&klein) || klein.contains("passphrase") || klein.ends_with(": wrong password")
    };
    if zeilen.iter().any(schlecht) {
        return None;
    }
    // Einen Schrägstrich vorn nimmt bsdtar beim Entpacken weg
    let liste: HashSet<&str> = eintraege.iter().map(|e| e.trim_start_matches('/')).collect();
    // Je Eintrag gilt die letzte Zeile: steht er zweimal im Archiv, ersetzt der zweite den ersten
    let mut heil: HashMap<&str, bool> = HashMap::new();
    for z in zeilen.iter().filter(|z| z.starts_with("x ")) {
        let (name, fehler) = zeile_lesen(z, &|n| liste.contains(n))?;
        heil.insert(name, fehler.is_none());
    }
    if !heil.iter().any(|(n, h)| *h && !n.ends_with('/')) {
        return None;
    }
    let mut fehlt = Vec::new();
    for e in eintraege {
        let name = e.trim_start_matches('/');
        match heil.get(name) {
            Some(true) => continue,
            Some(false) if !beschaedigtes_loeschen(teil, Path::new(&entziffern(name))) => return None,
            _ => {}
        }
        if !fehlt.contains(e) {
            fehlt.push(e.clone());
        }
    }
    Some(fehlt)
}

/// Entfernt eine beschädigte Datei aus `teil`. Nur auf geradem Weg: Führt `..` oder eine Verknüpfung aus dem Archiv
/// hinaus, träfe das Löschen fremde Dateien; dann `false`.
pub(crate) fn beschaedigtes_loeschen(teil: &Path, innen: &Path) -> bool {
    let mut pfad = teil.to_path_buf();
    let mut eltern = teil.to_path_buf();
    for c in innen.components() {
        match c {
            Component::CurDir => continue,
            Component::Normal(n) => {
                if pfad != teil && !fs::symlink_metadata(&pfad).is_ok_and(|m| m.is_dir()) {
                    // Den Ordner gibt es nicht: dann auch die Datei nicht
                    return fs::symlink_metadata(&pfad).is_err();
                }
                eltern.clone_from(&pfad);
                pfad.push(n);
            }
            _ => return false,
        }
    }
    let Ok(m) = fs::symlink_metadata(&pfad) else { return true };
    if m.is_dir() || fs::remove_file(&pfad).is_ok() {
        return true;
    }
    // In einem schreibgeschützten Ordner: das Recht kurz geben
    let Ok(rechte) = fs::metadata(&eltern).map(|m| m.permissions()) else { return false };
    let _ = fs::set_permissions(&eltern, fs::Permissions::from_mode(rechte.mode() | 0o700));
    let weg = fs::remove_file(&pfad).is_ok();
    let _ = fs::set_permissions(&eltern, rechte);
    weg
}

/// „a.txt“, „b.txt“, „c.txt“ und 4 weitere
fn aufzaehlen(namen: &[String]) -> String {
    let namen_da = namen.iter().take(3).map(|n| tf!("„{}“", entziffern(n).to_string_lossy()));
    let text = namen_da.collect::<Vec<_>>().join(", ");
    match namen.len() {
        0..=3 => text,
        n => tf!("{} und {} weitere", text, n - 3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ohne(_: &Stand) {}

    fn baum(wurzel: &Path) {
        fs::create_dir_all(wurzel.join("Fotos/Urlaub")).unwrap();
        fs::write(wurzel.join("Fotos/a.txt"), "a").unwrap();
        fs::write(wurzel.join("Fotos/Urlaub/b.txt"), "bb").unwrap();
        fs::write(wurzel.join("brief.txt"), "brief").unwrap();
    }

    fn sichtbar(ordner: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(ordner).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn der_fehler_zaehlt_nicht_das_letzte_gelungene() {
        let z = |t: &[&str]| fehler_aus(&t.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        let ende = "bsdtar: Error exit delayed from previous errors";
        assert_eq!(z(&["x v: Can't replace existing directory", "x v/f", ende]), "x v: Can't replace existing directory");
        assert_eq!(z(&["x v/f", ende]), "x v/f");
        assert_eq!(z(&[ende]), "bsdtar ist mit einem Fehler beendet.");
    }

    #[test]
    fn endungen_und_namen() {
        assert!(ist_archiv(Path::new("/x/Fotos.TAR.GZ")));
        assert!(ist_archiv(Path::new("/x/a.zip")));
        assert!(!ist_archiv(Path::new("/x/a.txt")));
        assert!(!ist_archiv(Path::new("/x/.zip")));
        assert_eq!(stamm(Path::new("/x/Fotos.tar.gz")), "Fotos");
        assert_eq!(stamm(Path::new("/x/Fotos.v2.zip")), "Fotos.v2");
        assert_eq!(vorschlag(&[PathBuf::from("/gibt/es/nicht/brief.txt")], Format::Zip), "brief.zip");
        assert_eq!(vorschlag(&[PathBuf::from("/a"), PathBuf::from("/b")], Format::SiebenZip), "Archiv.7z");
        assert_eq!(Format::von("tar.zst"), Some(Format::TarZst));
    }

    #[test]
    fn packen_und_wieder_entpacken_in_allen_formaten() {
        let t = tempfile::tempdir().unwrap();
        let q = t.path().join("q");
        baum(&q);
        fs::write(q.join("-v"), "minus").unwrap();
        fs::write(q.join("@home.txt"), "at").unwrap();
        let quellen = [q.join("Fotos"), q.join("brief.txt"), q.join("-v"), q.join("@home.txt")];
        for format in Format::ALLE {
            let ziel = t.path().join(format.kennung());
            fs::create_dir(&ziel).unwrap();
            let mut meldungen = 0;
            let b = packen(&quellen, &ziel, &vorschlag(&quellen, format), format, None, &Steuerung::default(), &mut |_| meldungen += 1);
            assert!(b.fehler.is_empty(), "{format:?}: {:?}", b.fehler);
            assert!(meldungen > 0);
            let archiv = b.ziele[0].clone();
            assert_eq!(sichtbar(&ziel), vec![format!("Archiv.{}", format.kennung())], "nichts Verstecktes bleibt");
            let (mut inhalt, vollstaendig) = inhalt(&archiv, false).unwrap();
            assert!(vollstaendig);
            inhalt.sort();
            assert!(inhalt.iter().any(|e| e == "Fotos/Urlaub/b.txt"), "{format:?}: {inhalt:?}");

            // Zwei Einträge oben: in einen Ordner mit dem Namen des Archivs
            let b = entpacken(&archiv, &ziel, &Steuerung::default(), &mut ohne);
            assert!(b.fehler.is_empty(), "{format:?}: {:?}", b.fehler);
            assert_eq!(b.ziele, vec![ziel.join("Archiv")]);
            assert_eq!(fs::read_to_string(ziel.join("Archiv/Fotos/Urlaub/b.txt")).unwrap(), "bb");
            assert_eq!(fs::read_to_string(ziel.join("Archiv/brief.txt")).unwrap(), "brief");
            assert_eq!(fs::read_to_string(ziel.join("Archiv/-v")).unwrap(), "minus");
            assert_eq!(fs::read_to_string(ziel.join("Archiv/@home.txt")).unwrap(), "at");
        }
    }

    #[test]
    fn sehr_viele_dateien_auf_einmal() {
        let t = tempfile::tempdir().unwrap();
        let q = t.path().join(format!("{:0>200}", "q"));
        fs::create_dir_all(&q).unwrap();
        // Zusammen mehr, als in eine Befehlszeile passt
        let mut quellen: Vec<PathBuf> = (0..12_000).map(|n| q.join(format!("{n:0>120}"))).collect();
        quellen.extend(["-v", "@x", " rand ", "zwei\nZeilen", "a*b"].map(|n| q.join(n)));
        quellen.iter().for_each(|p| fs::write(p, "x").unwrap());
        for (format, geheim) in [(Format::TarGz, false), (Format::SiebenZip, true)] {
            let schutz = geheim.then(|| Schutz { passwort: Geheim::neu("x".into()).unwrap(), namen: false });
            let b = packen(&quellen, t.path(), &format!("viele.{}", format.kennung()), format, schutz.as_ref(), &Steuerung::default(), &mut ohne);
            assert!(b.fehler.is_empty(), "{format:?}: {:?}", b.fehler);
            let i = archivordner::inhalt(&b.ziele[0]).unwrap();
            assert_eq!(i.eintraege.len(), quellen.len(), "{format:?}");
            for n in ["-v", "@x", " rand ", "zwei\nZeilen", "a*b"] {
                assert!(i.finden(n).is_some(), "{format:?}: {n:?}");
            }
        }
    }

    #[test]
    fn sehr_lange_namen_gehen_auch() {
        let t = tempfile::tempdir().unwrap();
        // 251 Bytes mit der Endung
        let name = format!("{}a.txt", "ä".repeat(123));
        fs::write(t.path().join(&name), "lang").unwrap();
        let stamm = "ö".repeat(125);
        let b = packen(&[t.path().join(&name)], t.path(), &format!("{stamm}.zip"), Format::Zip, None, &Steuerung::default(), &mut ohne);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        fs::remove_file(t.path().join(&name)).unwrap();
        let b = entpacken(&b.ziele[0], t.path(), &Steuerung::default(), &mut ohne);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(t.path().join(&name)).unwrap(), "lang");
        assert_ne!(versteckt(t.path(), &format!("{stamm}1"), "x"), versteckt(t.path(), &format!("{stamm}2"), "x"));
    }

    #[test]
    fn ein_ordner_oben_kommt_direkt_und_ueberschreibt_nie() {
        let t = tempfile::tempdir().unwrap();
        baum(t.path());
        let b = packen(&[t.path().join("Fotos")], t.path(), "Fotos.zip", Format::Zip, None, &Steuerung::default(), &mut ohne);
        let archiv = b.ziele[0].clone();
        // Den Ordner gibt es noch: das Ausgepackte heißt „Fotos (2)“
        let b = entpacken(&archiv, t.path(), &Steuerung::default(), &mut ohne);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(b.ziele, vec![t.path().join("Fotos (2)")]);
        assert_eq!(fs::read_to_string(t.path().join("Fotos (2)/a.txt")).unwrap(), "a");
        // Noch einmal packen: der Name ist vergeben, also „Fotos (2).zip“
        let b = packen(&[t.path().join("Fotos")], t.path(), "Fotos.zip", Format::Zip, None, &Steuerung::default(), &mut ohne);
        assert_eq!(b.ziele, vec![t.path().join("Fotos (2).zip")]);
        assert_eq!(sichtbar(t.path()), vec!["Fotos", "Fotos (2)", "Fotos (2).zip", "Fotos.zip", "brief.txt"]);
    }

    #[test]
    fn kaputtes_archiv_sagt_es_und_hinterlaesst_nichts() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("kaputt.zip"), "kein zip").unwrap();
        let b = entpacken(&t.path().join("kaputt.zip"), t.path(), &Steuerung::default(), &mut ohne);
        assert!(b.ziele.is_empty());
        assert!(b.fehler[0].contains("kein Archiv"), "{:?}", b.fehler);
        assert_eq!(sichtbar(t.path()), vec!["kaputt.zip"]);
    }

    #[test]
    fn abbrechen_raeumt_auf() {
        let t = tempfile::tempdir().unwrap();
        baum(t.path());
        let s = Steuerung::default();
        s.abbruch.store(true, Ordering::Relaxed);
        let b = packen(&[t.path().join("Fotos")], t.path(), "Fotos.zip", Format::Zip, None, &s, &mut ohne);
        assert!(b.abgebrochen && b.ziele.is_empty() && b.fehler.is_empty());
        assert_eq!(sichtbar(t.path()), vec!["Fotos", "brief.txt"]);
    }

    /// Ein Ordner `n` mit fertigem Testarchiv; `name` und wie es entsteht (Shell, darin `$1` = Ordner)
    fn archiv(t: &Path, name: &str, sh: &str) -> PathBuf {
        let s = Command::new("sh").args(["-ec", &format!("cd \"$1\"; {sh}"), "sh"]).arg(t).status().unwrap();
        assert!(s.success(), "{sh}");
        t.join(name)
    }

    fn auspacken(a: &Path, ziel: &Path) -> Bericht {
        fs::create_dir_all(ziel).unwrap();
        entpacken(a, ziel, &Steuerung::default(), &mut ohne)
    }

    #[test]
    fn gleichnamige_aus_verschiedenen_ordnern_ueberleben() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        for (o, i) in [("2025/a", "alt"), ("2026", "neu"), ("@2027", "at")] {
            fs::create_dir_all(w.join(o)).unwrap();
            fs::write(w.join(o).join("Rechnung.pdf"), i).unwrap();
        }
        fs::write(w.join("2026/brief.txt"), "brief").unwrap();
        let r = |o: &str| w.join(o).join("Rechnung.pdf");
        // Der Ordner 2026 ist dabei: was darin liegt, kommt nicht noch einmal
        let quellen = [r("2025/a"), r("2026"), r("@2027"), w.join("2026/brief.txt"), r("2026"), w.join("2026")];
        let b = packen(&quellen, w, "Archiv.zip", Format::Zip, None, &Steuerung::default(), &mut ohne);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        let (liste, _) = inhalt(&b.ziele[0], false).unwrap();
        assert_eq!(liste.iter().filter(|e| e.ends_with("Rechnung.pdf")).count(), 3, "{liste:?}");
        let b = auspacken(&b.ziele[0], &w.join("aus"));
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        for (o, i) in [("2025/a", "alt"), ("2026", "neu"), ("@2027", "at")] {
            assert_eq!(fs::read_to_string(w.join("aus/Archiv").join(o).join("Rechnung.pdf")).unwrap(), i);
        }
        // Ohne Gleichnamige bleibt alles oben
        assert_eq!(einordnen(&[r("2025/a"), w.join("2026/brief.txt")])[1], (w.join("2026"), PathBuf::from("brief.txt")));
        assert_eq!(einordnen(&[r("2026"), r("2026")]), [(w.join("2026"), PathBuf::from("Rechnung.pdf"))]);
    }

    /// Stört die Daten eines Eintrags: ersetzt die erste Fundstelle von `was` durch gleich viele `#`
    fn stoeren(a: &Path, was: &[u8]) {
        let mut d = fs::read(a).unwrap();
        let i = d.windows(was.len()).position(|f| f == was).expect("steht ungepackt darin");
        d[i..i + was.len()].fill(b'#');
        fs::write(a, d).unwrap();
    }

    #[test]
    fn beschaedigtes_verwirft_nicht_den_rest() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        let zip = "--format zip --options zip:compression=store";
        let a = archiv(w, "a.zip", &format!(
            "mkdir -p 'v/zu'; echo eins >v/1; echo zwei-ist-kaputt >'v/zu/ü: 2\\n'; echo drei >v/3; chmod 555 v/zu; bsdtar {zip} -cf a.zip v"
        ));
        stoeren(&a, b"zwei-ist-kaputt");
        let b = auspacken(&a, &w.join("aus"));
        assert_eq!(b.ziele, [w.join("aus/v (unvollständig)")], "{:?}", b.fehler);
        assert_eq!(sichtbar(&w.join("aus")), ["v (unvollständig)"], "nichts Verstecktes bleibt");
        assert_eq!(sichtbar(&b.ziele[0]), ["1", "3", "zu"]);
        assert!(sichtbar(&b.ziele[0].join("zu")).is_empty(), "das Beschädigte ist weg");
        assert!(b.fehler[0].contains("„v/zu/ü: 2\\n“") && !b.fehler[0].contains("v/1"), "{:?}", b.fehler);

        // Abgeschnitten: der Anfang bleibt, auch wenn schon das Auflisten scheitert
        let g = archiv(w, "g.tar", "mkdir g; echo eins >g/1; head -c 100000 /dev/urandom >g/2; bsdtar -cf voll.tar g/1 g/2; head -c 60000 voll.tar >g.tar");
        let b = auspacken(&g, &w.join("aus2"));
        assert_eq!(b.ziele, [w.join("aus2/g (unvollständig)")], "{:?}", b.fehler);
        assert_eq!(sichtbar(&b.ziele[0]), ["1"]);
        assert!(b.fehler[0].contains("g/2") && b.fehler[0].contains("bricht vorzeitig ab"), "{:?}", b.fehler);

        // Nichts Heiles: nichts bleibt
        let k = archiv(w, "k.zip", &format!("echo nur-das-hier >nur; bsdtar {zip} -cf k.zip nur"));
        stoeren(&k, b"nur-das-hier");
        let b = auspacken(&k, &w.join("aus3"));
        assert!(b.ziele.is_empty() && b.fehler.len() == 1 && !b.fehler[0].contains("Error exit"), "{:?}", b.fehler);
        assert!(sichtbar(&w.join("aus3")).is_empty());
        freigeben(w);
    }

    #[test]
    fn schreibgeschuetzte_ordner_kommen_an() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        // Oben ein schreibgeschützter Ordner; einmal ist auch „./“ geschützt
        archiv(w, "a.tar", "mkdir -p q/ro/tief; echo x >q/ro/tief/f; chmod 555 q/ro/tief q/ro; bsdtar -cf a.tar -C q ro; chmod 555 q; bsdtar -cf b.tar -C q .");
        for n in ["a", "b"] {
            let aus = w.join(format!("aus-{n}"));
            let b = auspacken(&w.join(format!("{n}.tar")), &aus);
            assert!(b.fehler.is_empty(), "{n}: {:?}", b.fehler);
            assert_eq!(b.ziele, [aus.join("ro")]);
            assert_eq!(sichtbar(&aus), ["ro"], "{n}: keine Reste");
            assert_eq!(fs::metadata(aus.join("ro")).unwrap().permissions().mode() & 0o777, 0o555);
            assert_eq!(fs::read_to_string(aus.join("ro/tief/f")).unwrap(), "x\n");
        }
        // Scheitert es, bleibt trotz Schreibschutz nichts liegen
        archiv(w, "c.tar", "mkdir c; ln -s ../../raus c/v; bsdtar -cf c1.tar -C q ro; bsdtar -cf c2.tar c/v; rm c/v; mkdir c/v; echo x >c/v/f; bsdtar -cf c.tar @c1.tar @c2.tar c/v/f");
        let aus = w.join("aus-c");
        let b = auspacken(&w.join("c.tar"), &aus);
        assert!(b.ziele.is_empty() && b.fehler[0].contains("außerhalb"), "{:?}", b.fehler);
        assert!(sichtbar(&aus).is_empty());
        freigeben(w);
    }

    #[test]
    fn nichts_fuehrt_aus_dem_ziel_hinaus() {
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        let fremd = w.join("fremd");
        fs::create_dir(&fremd).unwrap();
        fs::write(fremd.join("f"), "meins").unwrap();
        let abs = fremd.display();
        // „..“, durch eine Verknüpfung (relativ und absolut) und absolut
        archiv(w, "punkte.tar", "echo boese >f; echo gut >gut; bsdtar -cf punkte.tar -s ',^f$,../../fremd/f,' f gut");
        archiv(w, "rel.tar", "ln -s ../../fremd v; bsdtar -cf l1.tar v; bsdtar -cf l2.tar -s ',^f$,v/f,' f; bsdtar -cf rel.tar gut @l1.tar @l2.tar");
        archiv(w, "fest.tar", &format!("rm v; ln -s '{abs}' v; bsdtar -cf l1.tar v; bsdtar -cf fest.tar gut @l1.tar @l2.tar"));
        archiv(w, "absolut.tar", &format!("bsdtar -Pcf absolut.tar -s ',^f$,{abs}/f,' f gut"));
        for n in ["punkte", "rel", "fest"] {
            let aus = w.join("ziel").join(n);
            let b = auspacken(&w.join(format!("{n}.tar")), &aus);
            assert!(b.ziele.is_empty() && b.fehler[0].contains("außerhalb"), "{n}: {:?}", b.fehler);
            assert!(sichtbar(&aus).is_empty(), "{n}");
            assert_eq!(fs::read_to_string(fremd.join("f")).unwrap(), "meins", "{n}");
        }
        // Absolute Pfade landen im Zielordner
        let b = auspacken(&w.join("absolut.tar"), &w.join("ziel/absolut"));
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(b.ziele[0].join(fremd.strip_prefix("/").unwrap()).join("f")).unwrap(), "boese\n");
        assert_eq!(fs::read_to_string(fremd.join("f")).unwrap(), "meins");
        assert_eq!(sichtbar(&fremd), ["f"]);
    }

    #[test]
    fn beschaedigtes_loeschen_bleibt_im_ordner() {
        let t = tempfile::tempdir().unwrap();
        let (teil, fremd) = (t.path().join("teil"), t.path().join("fremd"));
        fs::create_dir_all(teil.join("o")).unwrap();
        fs::create_dir(&fremd).unwrap();
        fs::write(fremd.join("f"), "meins").unwrap();
        std::os::unix::fs::symlink(&fremd, teil.join("v")).unwrap();
        for innen in ["v/f", "../fremd/f", "o/../../fremd/f"] {
            assert!(!beschaedigtes_loeschen(&teil, Path::new(innen)), "{innen}");
        }
        assert!(!beschaedigtes_loeschen(&teil, &fremd.join("f")));
        assert!(fremd.join("f").exists());
        fs::write(teil.join("o/f"), "x").unwrap();
        assert!(beschaedigtes_loeschen(&teil, Path::new("./o/f")) && !teil.join("o/f").exists());
    }

    #[test]
    fn zeilen_und_namen() {
        let namen = ["a", "a: b", "x/ü: 1"];
        let lesen = |z| zeile_lesen(z, &|n| namen.contains(&n));
        assert_eq!(lesen("x a: b"), Some(("a: b", None)));
        assert_eq!(lesen("x a: b: ZIP bad CRC: 1"), Some(("a: b", Some("ZIP bad CRC: 1"))));
        assert_eq!(lesen("x a: ZIP bad CRC: 1"), Some(("a", Some("ZIP bad CRC: 1"))));
        assert_eq!(lesen("x c"), None);
        assert_eq!(entziffern(r"\303\244\\n\n").into_vec(), "ä\\n\n".as_bytes());
    }
}
