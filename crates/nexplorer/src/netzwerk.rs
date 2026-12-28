//! Netzlaufwerke für QML: die eingerichteten Verbindungen (gespeichert in `~/.config/nexplorer/netzlaufwerke.json`,
//! Passwörter im Schlüsselbund über `secret-tool`), Verbinden über kio-fuse, Suchen im Netz über Avahi. Ein Objekt für
//! alle Fenster, damit überall derselbe Zustand gilt. Alles, was ins Netz geht, läuft in eigenen Threads.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::konfigdatei;
use nex_core::netz::{self, Art, Verbindung};
use nex_core::{merk, sprache, t, tf, wecken};
use serde_json::{json, Value};

use crate::einstellungen;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        /// Zählt hoch, wenn sich Verbindungen oder ihr Zustand ändern; QML hängt seine Listen daran
        #[qproperty(i32, stand)]
        /// Die Suche im Netz läuft
        #[qproperty(bool, sucht)]
        type Netzwerk = super::NetzwerkRust;
    }

    impl cxx_qt::Threading for Netzwerk {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Eingerichtete Verbindungen und vom System eingehängte Laufwerke als JSON-Liste: id, name, adresse, art,
        /// symbol, zustand (getrennt, verbindet, verbunden, fehler), pfad (lokal, wenn bekannt), fehler, system
        #[qinvokable]
        fn liste(self: &Netzwerk) -> QString;

        /// Wo die Laufwerke lokal liegen, als JSON-Liste mit pfad und name, längste Pfade zuerst (für die Pfadleiste)
        #[qinvokable]
        fn wurzeln(self: &Netzwerk) -> QString;

        /// Der Ordner mit den Verweisen auf iPhone und iPad, mit / am Ende; leer, wenn es keinen geben kann
        #[qinvokable]
        fn geraeteordner(self: &Netzwerk) -> QString;

        /// Angaben einer Verbindung als JSON (art, server, port, ordner, benutzer, name)
        #[qinvokable]
        fn angaben(self: &Netzwerk, id: &QString) -> QString;

        /// Prüft Angaben: JSON mit adresse (ohne Passwort) und fehler
        #[qinvokable]
        fn vorschau(self: &Netzwerk, angaben: &QString) -> QString;

        /// Angaben aus einer eingefügten Adresse wie smb://nas/Fotos, sonst leer
        #[qinvokable]
        fn aus_adresse(self: &Netzwerk, text: &QString) -> QString;

        /// Legt eine Verbindung an oder ändert sie (mit id). JSON mit id oder fehler.
        #[qinvokable]
        fn speichern(self: Pin<&mut Netzwerk>, angaben: &QString) -> QString;

        /// Entfernt eine Verbindung samt gemerktem Passwort
        #[qinvokable]
        fn entfernen(self: Pin<&mut Netzwerk>, id: &QString);
        /// Liest die Liste neu, falls der Öffnen- und Speichern-Dialog oder ein anderes nexplorer sie geändert hat
        #[qinvokable]
        fn neu_lesen(self: Pin<&mut Netzwerk>);

        /// Hängt eine Verbindung ein. Ohne Passwort zuerst mit dem aus dem Schlüsselbund. Antwort über verbunden,
        /// anmelden oder fehlgeschlagen.
        #[qinvokable]
        fn verbinden(self: Pin<&mut Netzwerk>, id: &QString, passwort: &QString, merken: bool);

        /// Weckt den Server einer Verbindung auf (Wake on LAN), wartet, bis er antwortet, und verbindet dann.
        /// Antwort wie bei verbinden.
        #[qinvokable]
        fn aufwecken(self: Pin<&mut Netzwerk>, id: &QString);

        /// Sucht Geräte im Netz, die SMB, SFTP oder WebDAV anbieten; Antwort über gefunden
        #[qinvokable]
        fn suchen(self: Pin<&mut Netzwerk>);

        /// Liegt dieser Pfad im Netz? Fasst ihn nicht an.
        #[qinvokable]
        fn ist_netz(self: &Netzwerk, pfad: &QString) -> bool;

        /// Was „Netzwerk“ außer gefundenen Servern zeigt, soweit das System es kann: JSON-Liste mit id, name, text,
        /// symbol und adresse (eine KIO-Adresse für kio-fuse wie `smb:/`)
        #[qinvokable]
        fn quellen(self: &Netzwerk) -> QString;

        /// Sucht erreichbare Geräte von KDE Connect; Antwort über geraete
        #[qinvokable]
        fn geraete_suchen(self: Pin<&mut Netzwerk>);

        /// Hängt eine KIO-Adresse über kio-fuse ein; Antwort über verbunden oder fehlgeschlagen, mit der Adresse als id
        #[qinvokable]
        fn adresse_oeffnen(self: Pin<&mut Netzwerk>, adresse: &QString);

        /// Hängt ein Gerät von KDE Connect ein (dessen eigenes sshfs); Antwort über verbunden oder fehlgeschlagen mit
        /// der id `kdeconnect:<gerät>`
        #[qinvokable]
        fn geraet_oeffnen(self: Pin<&mut Netzwerk>, id: &QString);

        #[qsignal]
        fn verbunden(self: Pin<&mut Netzwerk>, id: QString, pfad: QString);
        /// Ein Passwort fehlt oder passt nicht; `hinweis` sagt, was war
        #[qsignal]
        fn anmelden(self: Pin<&mut Netzwerk>, id: QString, hinweis: QString);
        #[qsignal]
        fn fehlgeschlagen(self: Pin<&mut Netzwerk>, id: QString, text: QString);
        /// Funde der Suche als JSON-Liste mit name, art, server, port, ordner
        #[qsignal]
        fn gefunden(self: Pin<&mut Netzwerk>, funde: QString);
        /// Erreichbare Geräte von KDE Connect als JSON-Liste mit id und name
        #[qsignal]
        fn geraete(self: Pin<&mut Netzwerk>, liste: QString);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zustand {
    Getrennt,
    Verbindet,
    Verbunden,
    Fehler,
}

pub struct NetzwerkRust {
    stand: i32,
    sucht: bool,
    verbindungen: Vec<Verbindung>,
    zustand: HashMap<String, (Zustand, String)>,
    lokal: HashMap<String, PathBuf>,
}

impl Default for NetzwerkRust {
    fn default() -> Self {
        Self { stand: 0, sucht: false, verbindungen: laden(), zustand: HashMap::new(), lokal: HashMap::new() }
    }
}

// ---- Speichern ----

fn zu_json(v: &Verbindung) -> Value {
    json!({ "id": v.id, "name": v.name, "art": v.art.schema(), "server": v.server, "port": v.port,
            "ordner": v.ordner, "benutzer": v.benutzer, "mac": v.mac })
}

fn aus_json(w: &Value) -> Option<Verbindung> {
    let text = |k: &str| w.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let port = match w.get("port") {
        Some(Value::Number(n)) => n.as_u64().and_then(|p| u16::try_from(p).ok()),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|&p| p > 0);
    Some(Verbindung {
        id: text("id"),
        name: text("name"),
        art: Art::aus_schema(&text("art"))?,
        server: text("server"),
        port,
        ordner: text("ordner"),
        benutzer: text("benutzer"),
        mac: text("mac"),
    })
}

fn laden() -> Vec<Verbindung> {
    let Some(datei) = netz::speicherort() else { return Vec::new() };
    einstellungen::liste(&datei).unwrap_or_default().iter().filter_map(aus_json).collect()
}

fn sichern(verbindungen: &[Verbindung]) -> Result<(), String> {
    let datei = netz::speicherort().ok_or(t!("Kein Ordner für Einstellungen gefunden."))?;
    konfigdatei::sichern(&datei, &verbindungen.iter().map(zu_json).collect()).map_err(|e| tf!("Konnte die Netzlaufwerke nicht speichern: {e}", nex_core::dateiop::fehlertext(&e)))
}

// ---- Schlüsselbund (Secret Service über secret-tool; das Passwort geht nur über stdin und stdout) ----

pub(crate) mod schluessel {
    use super::*;

    const ANWENDUNG: &str = "nexplorer";

    fn befehl(teile: &[&str]) -> Command {
        let mut c = Command::new("secret-tool");
        c.args(teile).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        c
    }

    pub fn holen(adresse: &str) -> Option<String> {
        let aus = befehl(&["lookup", "anwendung", ANWENDUNG, "adresse", adresse]).output().ok()?;
        let pw = String::from_utf8(aus.stdout).ok()?;
        (aus.status.success() && !pw.is_empty()).then_some(pw)
    }

    pub fn merken(adresse: &str, name: &str, passwort: &str) -> bool {
        let label = format!("nexplorer: {name}");
        let Ok(mut kind) = befehl(&["store", "--label", &label, "anwendung", ANWENDUNG, "adresse", adresse]).spawn()
        else {
            return false;
        };
        if let Some(mut ein) = kind.stdin.take() {
            let _ = ein.write_all(passwort.as_bytes());
        }
        kind.wait().map(|s| s.success()).unwrap_or(false)
    }

    pub fn vergessen(adresse: &str) {
        super::anmeldungen().passwort.remove(adresse);
        let _ = befehl(&["clear", "anwendung", ANWENDUNG, "adresse", adresse]).status();
    }
}

// ---- Einhängen ----

pub(crate) enum Fehlschlag {
    /// Server antwortet nicht: kein Passwort hilft
    Unerreichbar(String),
    /// Erreichbar, aber kio-fuse hat es nicht eingehängt: meist Anmeldung, manchmal ein falscher Ordner
    Abgelehnt(String),
    /// kio-fuse fehlt oder läuft nicht
    Fehlt(String),
}

/// Antwortet der Server überhaupt? kio-fuse meldet sonst bei allem nur „nicht gefunden“.
fn erreichbar(v: &Verbindung) -> Result<(), String> {
    let port = v.port.unwrap_or(v.art.standardport());
    let ziele: Vec<_> = (v.server.as_str(), port)
        .to_socket_addrs()
        .map_err(|_| tf!("Den Server „{}“ gibt es im Netz nicht (Name unbekannt).", v.server))?
        .collect();
    for ziel in &ziele {
        if TcpStream::connect_timeout(ziel, Duration::from_secs(4)).is_ok() {
            return Ok(());
        }
    }
    Err(tf!("„{}“ antwortet nicht (Port {port}). Ist der Server an und im selben Netz?", v.server, port))
}

/// So lange darf ein Server zum Aufwachen brauchen, und so oft geht der Weckruf hinaus
const AUFWACHEN: Duration = Duration::from_secs(120);
const RUF: Duration = Duration::from_secs(15);

/// Weckt den Server und wartet, bis er antwortet
fn aufwachen(v: &Verbindung) -> Result<(), String> {
    let anfang = Instant::now();
    let mut gerufen: Option<Instant> = None;
    loop {
        if gerufen.is_none_or(|g| g.elapsed() >= RUF) {
            wecken::rufen(&v.mac).map_err(|e| tf!("Der Weckruf ging nicht hinaus: {}", nex_core::dateiop::fehlertext(&e)))?;
            gerufen = Some(Instant::now());
        }
        if erreichbar(v).is_ok() {
            // Der Anschluss ist oft schon da, bevor die Freigaben bereit sind
            if anfang.elapsed() > Duration::from_secs(5) {
                thread::sleep(Duration::from_secs(4));
            }
            return Ok(());
        }
        if anfang.elapsed() >= AUFWACHEN {
            return Err(tf!("„{}“ ist nicht aufgewacht. Am Gerät muss „Wake on LAN“ eingeschaltet sein.", v.server));
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// Die Hardware-Adresse des Servers, wenn er im eigenen Netz steht
fn mac_von(v: &Verbindung) -> Option<String> {
    let tabelle = std::fs::read_to_string("/proc/net/arp").ok()?;
    (v.server.as_str(), v.port.unwrap_or(v.art.standardport())).to_socket_addrs().ok()?.find_map(|a| match a {
        SocketAddr::V4(a) => wecken::mac_aus_arp(&tabelle, *a.ip()),
        SocketAddr::V6(_) => None,
    })
}

fn einhaengen(v: &Verbindung, passwort: Option<&str>) -> Result<PathBuf, Fehlschlag> {
    erreichbar(v).map_err(Fehlschlag::Unerreichbar)?;
    let adresse = v.adresse_zum_einhaengen(passwort).ok_or(Fehlschlag::Abgelehnt(t!("Ungültige Adresse.").into()))?;
    kio_fuse(&adresse, passwort, FRIST)
}

/// So lange darf kio-fuse zum Einhängen brauchen; ein hängender Server hielte sonst alles auf
const FRIST: Duration = Duration::from_secs(40);

/// Ist kio-fuse installiert? Es startet erst, wenn jemand es über D-Bus ruft.
pub(crate) fn kio_fuse_da() -> bool {
    let orte = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let mut alle = orte.split(':').filter(|o| !o.is_empty()).chain(["/usr/local/share", "/usr/share"]);
    alle.any(|o| std::path::Path::new(o).join("dbus-1/services/org.kde.KIOFuse.service").exists())
}

/// Lässt kio-fuse eine KIO-Adresse einhängen und gibt zurück, wo sie lokal liegt
pub(crate) fn kio_fuse(adresse: &str, passwort: Option<&str>, frist: Duration) -> Result<PathBuf, Fehlschlag> {
    let antwort = zbus::block_on(async {
        let bus = zbus::connection::Builder::session().method_timeout(frist).build().await?;
        bus.call_method(
            Some("org.kde.KIOFuse"),
            "/org/kde/KIOFuse",
            Some("org.kde.KIOFuse.VFS"),
            "mountUrl",
            &(adresse,),
        )
        .await
    });
    match antwort {
        Ok(nachricht) => nachricht
            .body()
            .deserialize::<String>()
            .map(PathBuf::from)
            .map_err(|e| Fehlschlag::Abgelehnt(e.to_string())),
        Err(zbus::Error::MethodError(name, text, _)) if name.as_str().contains("ServiceUnknown") => {
            let _ = text;
            Err(Fehlschlag::Fehlt(
                t!("Zum Einhängen braucht nexplorer kio-fuse (Paket „kio-fuse“, dazu „kio-extras“).").into(),
            ))
        }
        Err(zbus::Error::MethodError(_, text, _)) => {
            // „KIOFuse failed to mount <adresse>: <grund>“; die Adresse kann das Passwort enthalten
            let text = text.unwrap_or_default();
            let grund = text.rsplit(": ").next().unwrap_or("").to_string();
            Err(Fehlschlag::Abgelehnt(match passwort {
                Some(pw) if !pw.is_empty() => grund.replace(pw, "…"),
                _ => grund,
            }))
        }
        Err(zbus::Error::InputOutput(e)) if e.kind() == std::io::ErrorKind::TimedOut => {
            let text =
                t!("Es kam keine Antwort. Versuch es noch einmal; hilft das nicht, melde dich ab und wieder an.");
            Err(Fehlschlag::Unerreichbar(text.into()))
        }
        Err(e) => Err(Fehlschlag::Fehlt(e.to_string())),
    }
}

// ---- Anmeldung erneuern ----
//
// kio-fuse merkt sich das Passwort in der Adresse, unter der eine Freigabe eingehängt ist, gibt sie anderen Programmen
// aber ohne Passwort heraus. Hängt eines sie damit noch einmal ein, gilt die Adresse ohne: Auflisten geht meist weiter
// (der alte Hilfsprozess ist noch angemeldet), aber jeder neue scheitert, und Lesen endet mit „Eingabe-/Ausgabefehler“.
// Noch einmal mit Passwort einhängen heilt das; stimmt die Adresse noch, antwortet kio-fuse sofort und ohne Netz.

#[derive(Default)]
struct Anmeldungen {
    /// Je Adresse, für diese Sitzung: auch, was nicht in den Schlüsselbund sollte. Nie in Protokolle oder Meldungen.
    passwort: HashMap<String, String>,
    /// Je Adresse: wann zuletzt nachgesehen, und ob die Anmeldung danach stand
    geprueft: HashMap<String, (Instant, bool)>,
}

static ANMELDUNGEN: LazyLock<Mutex<Anmeldungen>> = LazyLock::new(Default::default);

fn anmeldungen() -> std::sync::MutexGuard<'static, Anmeldungen> {
    ANMELDUNGEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// So lange gilt die letzte Antwort: Ein Ordner voller Bilder fragt sonst für jedes
const GEPRUEFT: Duration = Duration::from_secs(2);
/// Ging es nicht, stimmt das Passwort wohl nicht mehr. Manches NAS sperrt nach ein paar falschen Anmeldungen die Adresse.
const GESCHEITERT: Duration = Duration::from_secs(5 * 60);

/// Sorgt dafür, dass kio-fuse für `pfad` das Passwort noch hat. `true`, wenn es danach da ist. Nur im Hintergrund rufen:
/// Fehlt es, geht das Einhängen ins Netz.
pub(crate) fn anmeldung_sichern(pfad: &Path) -> bool {
    let Some(wurzel) = netz::kio_fuse_ueber(pfad) else { return false };
    let alle = laden();
    let Some(v) = netz::verbindung_zu(pfad, &wurzel, &alle) else { return false };
    let Some(adresse) = v.adresse().map(String::from) else { return false };
    // Wer gleichzeitig fragt, wartet auf dieselbe Antwort
    let mut a = anmeldungen();
    let gilt = |gut: bool| if gut { GEPRUEFT } else { GESCHEITERT };
    if let Some((_, gut)) = a.geprueft.get(&adresse).filter(|(wann, gut)| wann.elapsed() < gilt(*gut)) {
        return *gut;
    }
    let passwort = a.passwort.get(&adresse).cloned().or_else(|| schluessel::holen(&adresse));
    let gut = passwort.is_some_and(|pw| {
        let mit = v.adresse_zum_einhaengen(Some(&pw));
        let gut = mit.is_some_and(|m| kio_fuse(&m, Some(&pw), Duration::from_secs(10)).is_ok());
        if gut {
            a.passwort.insert(adresse.clone(), pw);
        }
        gut
    });
    a.geprueft.insert(adresse, (Instant::now(), gut));
    gut
}

/// Dasselbe nebenher, bevor ein anderes Programm diese Dateien liest
pub(crate) fn anmeldung_nebenbei(pfade: &[PathBuf]) {
    let Some(pfad) = pfade.iter().find(|p| netz::ist_netz(p)).cloned() else { return };
    thread::spawn(move || anmeldung_sichern(&pfad));
}

// ---- Netzwerk durchstöbern ----

/// Was KIO außer Servern im Netz anbietet, wie Dolphins „Netzwerk“ (remote:/): id, Name, Erklärung, Symbol, Adresse,
/// und welche KIO-Erweiterung es braucht (ohne sie fehlt die Kachel). Nicht dabei, weil kio-fuse es nicht einhängt: MTP
/// (abgelehnt, „does not support mounting of URLs with a scheme of mtp“) und die Übersicht von Bluetooth („Not a
/// directory“). iPhone und iPad gehen über src/apfel.rs.
const QUELLEN: [(&str, &str, &str, &str, &str, &str); 1] = [
    ("smb", merk!("Freigegebene Ordner"), merk!("Windows- und Samba-Freigaben im Netz"), "folder-tree", "smb:/", "smb"),
];

/// Ist eine KIO-Erweiterung installiert? Gesucht wird, wo Qt 6 auf den üblichen Systemen seine Erweiterungen hat.
pub(crate) fn kio_vorhanden(name: &str) -> bool {
    let mut orte: Vec<PathBuf> = std::env::var("QT_PLUGIN_PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect();
    for o in ["/usr/lib/qt6/plugins", "/usr/lib64/qt6/plugins", "/usr/lib/x86_64-linux-gnu/qt6/plugins",
              "/usr/lib/aarch64-linux-gnu/qt6/plugins"] {
        orte.push(PathBuf::from(o));
    }
    orte.iter().any(|o| o.join(format!("kf6/kio/{name}.so")).exists())
}

/// `kdeconnect-cli -a --id-name-only`: je Zeile „<id> <name>“
fn kdeconnect_geraete() -> Vec<Value> {
    let mut b = Command::new("kdeconnect-cli");
    b.args(["-a", "--id-name-only"]);
    ausgabe_mit_frist(b, Duration::from_secs(4))
        .lines()
        .filter_map(|z| z.split_once(' '))
        .filter(|(id, _)| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .map(|(id, name)| json!({ "id": id, "name": name.trim() }))
        .collect()
}

/// KDE Connect hängt das Telefon selbst ein (sshfs); `mountAndWait` wartet darauf, `mountPoint` sagt, wo
fn kdeconnect_einhaengen(id: &str) -> Result<PathBuf, String> {
    let pfad = format!("/modules/kdeconnect/devices/{id}/sftp");
    let rufen = |methode: &'static str| {
        let pfad = pfad.clone();
        zbus::block_on(async move {
            let bus = zbus::Connection::session().await?;
            bus.call_method(Some("org.kde.kdeconnect"), pfad.as_str(), Some("org.kde.kdeconnect.device.sftp"), methode, &())
                .await
        })
    };
    let fehler = |e: zbus::Error| match e {
        zbus::Error::MethodError(name, _, _) if name.as_str().contains("UnknownObject") || name.as_str().contains("UnknownMethod") => {
            t!("Auf dem Gerät ist „Dateisystem durchsuchen“ in KDE Connect aus, oder es ist nicht mehr erreichbar.")
                .to_string()
        }
        zbus::Error::MethodError(name, _, _) if name.as_str().contains("ServiceUnknown") => {
            t!("KDE Connect läuft nicht.").to_string()
        }
        e => e.to_string(),
    };
    let ok: bool = rufen("mountAndWait").map_err(fehler)?.body().deserialize().unwrap_or(false);
    if !ok {
        let grund: String = rufen("getMountError").ok().and_then(|n| n.body().deserialize().ok()).unwrap_or_default();
        return Err(if grund.is_empty() { t!("KDE Connect konnte das Gerät nicht einhängen.").into() } else { grund });
    }
    let wo: String = rufen("mountPoint").map_err(fehler)?.body().deserialize().map_err(|e| e.to_string())?;
    if wo.is_empty() {
        return Err(t!("KDE Connect sagt nicht, wo das Gerät liegt.").into());
    }
    Ok(PathBuf::from(wo))
}

// ---- Suchen ----

/// Ein Befehl mit Zeitlimit; was er bis dahin ausgegeben hat
fn ausgabe_mit_frist(mut befehl: Command, frist: Duration) -> String {
    let Ok(mut kind) = befehl.stdout(Stdio::piped()).stderr(Stdio::null()).stdin(Stdio::null()).spawn() else {
        return String::new();
    };
    let mut aus = kind.stdout.take();
    let leser = thread::spawn(move || {
        let mut text = String::new();
        if let Some(a) = aus.as_mut() {
            let _ = a.read_to_string(&mut text);
        }
        text
    });
    let beginn = Instant::now();
    while beginn.elapsed() < frist {
        if let Ok(Some(_)) = kind.try_wait() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = kind.kill();
    let _ = kind.wait();
    leser.join().unwrap_or_default()
}

fn suche() -> Vec<netz::Fund> {
    let faeden: Vec<_> = netz::DIENSTE
        .iter()
        .map(|dienst| {
            thread::spawn(move || {
                let mut b = Command::new("avahi-browse");
                b.args(["-p", "-t", "-r", dienst]);
                ausgabe_mit_frist(b, Duration::from_secs(5))
            })
        })
        .collect();
    let text: String = faeden.into_iter().filter_map(|f| f.join().ok()).collect::<Vec<_>>().join("\n");
    netz::funde_lesen(&text)
}

// ---- Für QML ----

fn qs(s: &str) -> QString {
    QString::from(s)
}

fn zustand_text(z: Zustand) -> &'static str {
    match z {
        Zustand::Getrennt => "getrennt",
        Zustand::Verbindet => "verbindet",
        Zustand::Verbunden => "verbunden",
        Zustand::Fehler => "fehler",
    }
}

fn symbol(art: Art) -> &'static str {
    match art {
        Art::Smb | Art::Sftp => "server",
        Art::Webdav | Art::Webdavs => "cloud",
    }
}

impl NetzwerkRust {
    fn finden(&self, id: &str) -> Option<&Verbindung> {
        self.verbindungen.iter().find(|v| v.id == id)
    }

    /// Wo die Verbindung lokal liegt: wie zuletzt eingehängt, sonst wie kio-fuse sie einhängen würde
    fn lokaler_pfad(&self, v: &Verbindung, kio: Option<&PathBuf>) -> Option<PathBuf> {
        self.lokal.get(&v.id).cloned().or_else(|| kio.map(|w| v.lokal(w)))
    }
}

impl qobject::Netzwerk {
    fn geaendert(mut self: Pin<&mut Self>) {
        let n = self.stand + 1;
        self.as_mut().set_stand(n);
    }

    pub fn neu_lesen(mut self: Pin<&mut Self>) {
        let Some(liste) = netz::speicherort().and_then(|d| einstellungen::liste(&d)) else { return };
        let neu: Vec<Verbindung> = liste.iter().filter_map(aus_json).collect();
        if neu != self.verbindungen {
            self.as_mut().rust_mut().verbindungen = neu;
            self.geaendert();
        }
    }

    fn zustand_setzen(mut self: Pin<&mut Self>, id: &str, z: Zustand, fehler: String) {
        self.as_mut().rust_mut().zustand.insert(id.to_string(), (z, fehler));
        self.geaendert();
    }

    pub fn liste(&self) -> QString {
        let mut liste: Vec<Value> = self
            .verbindungen
            .iter()
            .map(|v| {
                let (z, fehler) = self.zustand.get(&v.id).cloned().unwrap_or((Zustand::Getrennt, String::new()));
                // Auch nach einem Fehler: dann steht man womöglich noch drin
                let pfad = self.lokal.get(&v.id).cloned();
                json!({ "id": v.id, "name": v.name, "adresse": v.adresse().map(String::from).unwrap_or_default(),
                        "art": v.art.schema(), "symbol": symbol(v.art), "zustand": zustand_text(z),
                        "pfad": pfad.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                        "fehler": fehler, "system": false, "weckbar": !v.mac.is_empty() })
            })
            .collect();
        let system = netz::system_laufwerke();
        // Mit gemerkten Dateinamen bleibt ein ausgehängtes in der Liste: Suchen geht dort trotzdem
        let da: Vec<PathBuf> = system.iter().map(|e| e.ziel.clone()).collect();
        for (id, name) in crate::namen::fehlende(&da) {
            let text = t!("Nicht eingehängt. Suchen geht trotzdem.");
            liste.push(json!({ "id": id, "name": name, "adresse": text, "art": "",
                               "symbol": "network", "zustand": "getrennt", "pfad": "", "fehler": "", "system": true }));
        }
        for e in system {
            let name = e.ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| e.quelle.clone());
            let pfad = e.ziel.to_string_lossy().into_owned();
            liste.push(json!({ "id": format!("system:{pfad}"), "name": name, "adresse": e.quelle, "art": e.typ,
                               "symbol": "network", "zustand": "verbunden", "pfad": pfad, "fehler": "",
                               "system": true }));
        }
        qs(&Value::from(liste).to_string())
    }

    pub fn wurzeln(&self) -> QString {
        let kio = netz::kio_fuse_wurzel();
        let mut liste: Vec<(String, String)> = self
            .verbindungen
            .iter()
            .filter_map(|v| self.lokaler_pfad(v, kio.as_ref()).map(|p| (p.to_string_lossy().into_owned(), v.name.clone())))
            .collect();
        for e in netz::system_laufwerke() {
            let name = e.ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            liste.push((e.ziel.to_string_lossy().into_owned(), name));
        }
        // Getrennt, aber mit gemerkten Namen durchsuchbar: Auch dann steht dort der Name statt des langen Pfads
        for (pfad, name) in crate::namen::orte() {
            if !liste.iter().any(|(p, _)| *p == pfad) {
                liste.push((pfad, name));
            }
        }
        liste.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
        let werte: Vec<Value> = liste.into_iter().map(|(pfad, name)| json!({ "pfad": pfad, "name": name })).collect();
        qs(&Value::from(werte).to_string())
    }

    pub fn geraeteordner(&self) -> QString {
        nex_core::apfel::ablage().map(|a| qs(&format!("{}/", a.display()))).unwrap_or_default()
    }

    pub fn angaben(&self, id: &QString) -> QString {
        self.finden(&id.to_string()).map(|v| qs(&zu_json(v).to_string())).unwrap_or_default()
    }

    pub fn vorschau(&self, angaben: &QString) -> QString {
        let ergebnis = serde_json::from_str::<Value>(&angaben.to_string())
            .ok()
            .and_then(|w| aus_json(&w))
            .ok_or_else(|| t!("Unbekannte Art.").to_string())
            .and_then(Verbindung::bereinigt);
        let antwort = match ergebnis {
            Ok(v) => json!({ "adresse": v.adresse().map(String::from).unwrap_or_default(), "name": v.name, "fehler": "" }),
            Err(f) => json!({ "adresse": "", "name": "", "fehler": f }),
        };
        qs(&antwort.to_string())
    }

    pub fn aus_adresse(&self, text: &QString) -> QString {
        Verbindung::aus_adresse(&text.to_string()).map(|v| qs(&zu_json(&v).to_string())).unwrap_or_default()
    }

    pub fn speichern(mut self: Pin<&mut Self>, angaben: &QString) -> QString {
        let Some(neu) = serde_json::from_str::<Value>(&angaben.to_string()).ok().and_then(|w| aus_json(&w)) else {
            return qs(&json!({ "fehler": t!("Unbekannte Art.") }).to_string());
        };
        let mut neu = match neu.bereinigt() {
            Ok(v) => v,
            Err(f) => return qs(&json!({ "fehler": f }).to_string()),
        };
        self.as_mut().neu_lesen();
        let mut liste = self.verbindungen.clone();
        let mut woanders = false;
        if let Some(alt) = liste.iter_mut().find(|v| !neu.id.is_empty() && v.id == neu.id) {
            // Der Dialog kennt die Hardware-Adresse nicht
            neu.mac = if alt.server == neu.server { alt.mac.clone() } else { String::new() };
            // Neue Adresse: das gemerkte Passwort gehört zur alten
            if alt.adresse() != neu.adresse() {
                woanders = true;
                if let Some(a) = alt.adresse() {
                    let a = a.to_string();
                    thread::spawn(move || schluessel::vergessen(&a));
                }
                self.as_mut().rust_mut().lokal.remove(&neu.id);
                self.as_mut().rust_mut().zustand.remove(&neu.id);
            }
            *alt = neu.clone();
        } else {
            let jetzt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            neu.id = format!("{:x}", jetzt.as_millis());
            liste.push(neu.clone());
        }
        if let Err(f) = sichern(&liste) {
            return qs(&json!({ "fehler": f }).to_string());
        }
        self.as_mut().rust_mut().verbindungen = liste;
        crate::namen::geaendert(&neu.id, &neu.name, woanders);
        self.geaendert();
        qs(&json!({ "id": neu.id }).to_string())
    }

    pub fn entfernen(mut self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        self.as_mut().neu_lesen();
        let Some(v) = self.finden(&id).cloned() else { return };
        let liste: Vec<Verbindung> = self.verbindungen.iter().filter(|x| x.id != id).cloned().collect();
        if sichern(&liste).is_err() {
            return;
        }
        crate::namen::ausschalten(&id);
        if let Some(a) = v.adresse() {
            let a = a.to_string();
            thread::spawn(move || schluessel::vergessen(&a));
        }
        let mut r = self.as_mut().rust_mut();
        r.verbindungen = liste;
        r.zustand.remove(&id);
        r.lokal.remove(&id);
        self.geaendert();
    }

    pub fn verbinden(self: Pin<&mut Self>, id: &QString, passwort: &QString, merken: bool) {
        self.verbinden_mit(id, passwort, merken, false);
    }

    pub fn aufwecken(self: Pin<&mut Self>, id: &QString) {
        self.verbinden_mit(id, &QString::default(), false, true);
    }

    /// Merkt sich die Hardware-Adresse des Servers, falls sie neu ist
    fn mac_merken(mut self: Pin<&mut Self>, id: &str, mac: String) {
        if self.finden(id).is_none_or(|v| v.mac == mac) {
            return;
        }
        self.as_mut().neu_lesen();
        let mut liste = self.verbindungen.clone();
        let Some(v) = liste.iter_mut().find(|v| v.id == id) else { return };
        v.mac = mac;
        if sichern(&liste).is_ok() {
            self.as_mut().rust_mut().verbindungen = liste;
        }
    }

    fn verbinden_mit(mut self: Pin<&mut Self>, id: &QString, passwort: &QString, merken: bool, wecken: bool) {
        let id = id.to_string();
        let Some(v) = self.finden(&id).cloned() else { return };
        if self.zustand.get(&id).map(|(z, _)| *z) == Some(Zustand::Verbindet) {
            return;
        }
        self.as_mut().zustand_setzen(&id, Zustand::Verbindet, String::new());
        let eingegeben = passwort.to_string();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let adresse = v.adresse().map(String::from).unwrap_or_default();
            let gemerkt = if eingegeben.is_empty() { schluessel::holen(&adresse) } else { None };
            let passwort = if eingegeben.is_empty() { gemerkt.clone() } else { Some(eingegeben.clone()) };
            let wach = if wecken { aufwachen(&v) } else { Ok(()) };
            let ergebnis = wach.map_err(Fehlschlag::Unerreichbar).and_then(|()| einhaengen(&v, passwort.as_deref()));
            let mac = if ergebnis.is_ok() { mac_von(&v) } else { None };
            if let (Ok(_), Some(pw)) = (&ergebnis, passwort.as_ref().filter(|p| !p.is_empty())) {
                let mut a = anmeldungen();
                a.passwort.insert(adresse.clone(), pw.clone());
                a.geprueft.remove(&adresse);
            }
            if ergebnis.is_ok() && merken && !eingegeben.is_empty() {
                schluessel::merken(&adresse, &v.name, &eingegeben);
            }
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Netzwerk>| {
                let id_q = qs(&v.id);
                match ergebnis {
                    Ok(pfad) => {
                        crate::namen::verbunden(&v.id, &pfad);
                        n.as_mut().rust_mut().lokal.insert(v.id.clone(), pfad.clone());
                        if let Some(mac) = mac {
                            n.as_mut().mac_merken(&v.id, mac);
                        }
                        n.as_mut().zustand_setzen(&v.id, Zustand::Verbunden, String::new());
                        n.verbunden(id_q, qs(&pfad.to_string_lossy()));
                    }
                    Err(Fehlschlag::Abgelehnt(grund)) => {
                        n.as_mut().zustand_setzen(&v.id, Zustand::Getrennt, String::new());
                        let hinweis = if passwort.is_none() {
                            String::new()
                        } else if gemerkt.is_some() {
                            t!("Das gemerkte Passwort passt nicht mehr.").to_string()
                        } else {
                            tf!("Das hat nicht geklappt ({grund}). Stimmen Benutzer, Passwort und Ordner?", grund)
                        };
                        n.anmelden(id_q, qs(&hinweis));
                    }
                    Err(Fehlschlag::Unerreichbar(text) | Fehlschlag::Fehlt(text)) => {
                        n.as_mut().zustand_setzen(&v.id, Zustand::Fehler, text.clone());
                        n.fehlgeschlagen(id_q, qs(&text));
                    }
                }
            });
        });
    }

    pub fn suchen(mut self: Pin<&mut Self>) {
        if self.sucht {
            return;
        }
        self.as_mut().set_sucht(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let funde: Vec<Value> = suche()
                .into_iter()
                .map(|f| json!({ "name": f.name, "art": f.art.schema(), "server": f.server, "port": f.port, "ordner": f.ordner }))
                .collect();
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Netzwerk>| {
                n.as_mut().set_sucht(false);
                n.gefunden(qs(&Value::from(funde).to_string()));
            });
        });
    }

    pub fn ist_netz(&self, pfad: &QString) -> bool {
        netz::ist_netz(std::path::Path::new(&pfad.to_string()))
    }

    pub fn quellen(&self) -> QString {
        let liste: Vec<Value> = QUELLEN
            .iter()
            .filter(|q| kio_vorhanden(q.5))
            .map(|&(id, name, text, symbol, adresse, _)| {
                let (name, text) = (sprache::t(name), sprache::t(text));
                json!({ "id": id, "name": name, "text": text, "symbol": symbol, "adresse": adresse })
            })
            .collect();
        qs(&Value::from(liste).to_string())
    }

    pub fn geraete_suchen(self: Pin<&mut Self>) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            let liste = Value::from(kdeconnect_geraete()).to_string();
            let _ = faden.queue(move |n: Pin<&mut qobject::Netzwerk>| n.geraete(qs(&liste)));
        });
    }

    pub fn adresse_oeffnen(self: Pin<&mut Self>, adresse: &QString) {
        let adresse = adresse.to_string();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = kio_fuse(&adresse, None, FRIST);
            let _ = faden.queue(move |n: Pin<&mut qobject::Netzwerk>| match ergebnis {
                Ok(pfad) => n.verbunden(qs(&adresse), qs(&pfad.to_string_lossy())),
                Err(Fehlschlag::Fehlt(t) | Fehlschlag::Abgelehnt(t) | Fehlschlag::Unerreichbar(t)) => {
                    let t = if t.is_empty() { tf!("„{adresse}“ ließ sich nicht öffnen.", adresse) } else { t };
                    n.fehlgeschlagen(qs(&adresse), qs(&t))
                }
            });
        });
    }

    pub fn geraet_oeffnen(self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = kdeconnect_einhaengen(&id);
            let schluessel = format!("kdeconnect:{id}");
            let _ = faden.queue(move |n: Pin<&mut qobject::Netzwerk>| match ergebnis {
                Ok(pfad) => n.verbunden(qs(&schluessel), qs(&pfad.to_string_lossy())),
                Err(t) => n.fehlgeschlagen(qs(&schluessel), qs(&t)),
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Braucht einen SMB-Server und einen eigenen Sitzungsbus mit eigenem Einstellungsordner, damit weder das echte
    /// kio-fuse noch die echten Verbindungen im Spiel sind:
    /// `XDG_CONFIG_HOME=<leer> XDG_RUNTIME_DIR=<leer> NEXPLORER_SMBTEST="<server> <port> <freigabe> <benutzer> <passwort>
    /// <ordner mit mindestens vier Dateien>" dbus-run-session -- cargo test -p nexplorer -- --ignored gegen_smb`
    #[test]
    #[ignore]
    fn gegen_smb() {
        let angaben = std::env::var("NEXPLORER_SMBTEST").expect("NEXPLORER_SMBTEST fehlt");
        let t: Vec<&str> = angaben.split(' ').collect();
        let v = Verbindung {
            id: "probe".into(),
            name: "Probe".into(),
            art: Art::Smb,
            server: t[0].into(),
            port: t[1].parse().ok(),
            ordner: t[2].into(),
            benutzer: t[3].into(),
            mac: String::new(),
        };
        sichern(std::slice::from_ref(&v)).unwrap();
        let einhaengen = |pw| einhaengen(&v, pw).unwrap_or_else(|_| panic!("lässt sich nicht einhängen"));
        let ordner = einhaengen(Some(t[4])).join(t[5]);
        let dateien: Vec<PathBuf> = std::fs::read_dir(&ordner).unwrap().map(|e| e.unwrap().path()).collect();
        assert!(dateien.len() >= 4);
        // Alle zugleich, damit auch frische Hilfsprozesse lesen. Was einmal gelesen ist, käme aus dem Speicher des Kerns.
        let lesbar = || {
            let faeden: Vec<_> = dateien.iter().cloned().map(|d| thread::spawn(move || std::fs::read(d).is_ok())).collect();
            faeden.into_iter().filter_map(|f| f.join().ok()).filter(|gut| *gut).count()
        };

        // Ein anderes Programm hängt dieselbe Freigabe ohne Passwort ein
        einhaengen(None);
        assert!(lesbar() < dateien.len(), "ohne Passwort scheitert mindestens ein frischer Hilfsprozess");
        assert!(!anmeldung_sichern(Path::new("/home")), "nichts für lokale Pfade");

        // Ohne bekanntes Passwort geht nichts, und es wird nicht gleich wieder gefragt
        assert!(!anmeldung_sichern(&ordner));
        let adresse = v.adresse().unwrap().to_string();
        anmeldungen().passwort.insert(adresse.clone(), t[4].into());
        assert!(!anmeldung_sichern(&ordner));

        anmeldungen().geprueft.clear();
        assert!(anmeldung_sichern(&ordner));
        assert_eq!(lesbar(), dateien.len());
    }
}
