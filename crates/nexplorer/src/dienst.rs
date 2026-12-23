//! D-Bus-Dienst `org.freedesktop.FileManager1`: Darüber rufen Firefox, Thunderbird, Kate und andere „Im Ordner
//! anzeigen“ auf. Läuft in einem eigenen Thread und reicht jeden Aufruf an das Fenster weiter.
//!
//! Den Namen bekommt nur, wer ihn als Erster beansprucht. Läuft Dolphin schon, bleibt er bei Dolphin.
//!
//! Dazu der eigene Name `dev.nexapps.nexplorer`: Ein zweiter Start gibt darüber nur weiter, welchen Ordner er zeigen
//! soll, und endet. So öffnet sich das Fenster im schon laufenden nexplorer, und laufende Kopieraufträge (die das
//! Programm auch ohne Fenster weiterlaufen lassen) bleiben sichtbar und abbrechbar.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::OnceLock;
use std::thread;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use nex_core::adresse;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("system.h");
        fn nex_aktivierung_vorbereiten(token: &QString);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(bool, aktiv)]
        type Dienst = super::DienstRust;
    }

    impl cxx_qt::Threading for Dienst {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Meldet den Dienst am Sitzungsbus an (einmal, beim Start)
        #[qinvokable]
        fn starten(self: Pin<&mut Dienst>);

        /// Welchen Ort die Befehlszeile nennt; leer heißt der eingestellte Startordner
        #[qinvokable]
        fn startort(self: &Dienst) -> QString;

        /// Ein anderes Programm möchte `ordner` zeigen und darin `markieren` auswählen
        #[qsignal]
        fn zeigen(self: Pin<&mut Dienst>, ordner: QString, markieren: QStringList);
    }
}

#[derive(Default)]
pub struct DienstRust {
    /// Name am Bus übernommen
    aktiv: bool,
    gestartet: bool,
}

const NAME: &str = "org.freedesktop.FileManager1";
const PFAD: &str = "/org/freedesktop/FileManager1";
const EIGEN: &str = "dev.nexapps.nexplorer";
const EIGEN_PFAD: &str = "/dev/nexapps/nexplorer";

static VERBINDUNG: OnceLock<zbus::Connection> = OnceLock::new();

/// Gibt die Namen am Bus zurück: Dieses Programm schließt gerade und kann kein Fenster mehr öffnen. Wartet höchstens
/// eine Sekunde auf den Bus.
pub fn abmelden() {
    let Some(verbindung) = VERBINDUNG.get().cloned() else { return };
    let (fertig, warten) = std::sync::mpsc::channel();
    thread::spawn(move || {
        zbus::block_on(async {
            for name in [EIGEN, NAME] {
                let _ = verbindung.release_name(name).await;
            }
        });
        let _ = fertig.send(());
    });
    let _ = warten.recv_timeout(std::time::Duration::from_secs(1));
}

/// Der Ort aus der Befehlszeile, leer, wenn keiner genannt ist. Die Schalter nehmen die Schnellaktionen am Symbol
/// (paket/dev.nexapps.nexplorer.desktop). Relative Pfade gelten hier; ein schon laufendes nexplorer hat ein anderes
/// Arbeitsverzeichnis.
fn ort_aus(args: &[String]) -> String {
    for a in args {
        match a.as_str() {
            "--home" => return "~".into(),
            "--trash" => return "trash:/".into(),
            // Heißt je nach Sprache anders; gibt es ihn nicht, der Persönliche Ordner
            "--downloads" => {
                let ordner = dirs::download_dir().filter(|o| o.is_dir());
                return ordner.map_or_else(|| "~".into(), |o| nex_core::eintrag::kennung(&o));
            }
            a if a.starts_with("--") => {}
            a if a.contains("://") || a.starts_with('~') || a.starts_with("trash:") => return a.into(),
            a => return std::path::absolute(a).map_or_else(|_| a.into(), |p| p.to_string_lossy().into_owned()),
        }
    }
    String::new()
}

/// Läuft nexplorer schon, bittet es, ein Fenster zu öffnen (mit dem Ordner aus der Befehlszeile). `true`, wenn es das
/// übernommen hat; dann endet dieser Start gleich wieder. `NEXPLORER_EIGENE_INSTANZ` erzwingt einen eigenen Start.
pub fn an_laufendes_weitergeben() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Der Dialog zum Ausprobieren (`--dialog`) und das Portal (`--portal`) laufen für sich
    if args.iter().any(|a| a == "--dienst" || a == "--dialog" || a == "--portal") || std::env::var_os("NEXPLORER_EIGENE_INSTANZ").is_some() {
        return false;
    }
    let ordner = ort_aus(&args);
    let token = std::env::var("XDG_ACTIVATION_TOKEN").or_else(|_| std::env::var("DESKTOP_STARTUP_ID")).unwrap_or_default();
    zbus::block_on(async {
        let verbindung = zbus::Connection::session().await.ok()?;
        verbindung
            .call_method(Some(EIGEN), EIGEN_PFAD, Some(EIGEN), "Oeffnen", &(ordner.as_str(), token.as_str()))
            .await
            .ok()
    })
    .is_some()
}

/// Welche Ordner das laufende nexplorer zeigt (für den Dialog, der ein eigener Prozess ist). Läuft keins, startet auch
/// keins; antwortet es nicht in `frist`, ist die Liste leer.
pub fn offene_ordner(frist: std::time::Duration) -> Vec<String> {
    let (melden, hoeren) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let liste = zbus::block_on(async {
            let verbindung = zbus::Connection::session().await?;
            let bus = zbus::fdo::DBusProxy::new(&verbindung).await?;
            if !bus.name_has_owner(EIGEN.try_into()?).await? {
                return Ok(Vec::new());
            }
            let antwort = verbindung.call_method(Some(EIGEN), EIGEN_PFAD, Some(EIGEN), "OffeneOrdner", &()).await?;
            antwort.body().deserialize::<Vec<String>>()
        });
        let _ = melden.send(liste.unwrap_or_default());
    });
    hoeren.recv_timeout(frist).unwrap_or_default()
}

/// Nimmt Starts entgegen, während nexplorer schon läuft
struct Einzeln {
    faden: CxxQtThread<qobject::Dienst>,
}

#[zbus::interface(name = "dev.nexapps.nexplorer")]
impl Einzeln {
    /// Ein neues Fenster öffnen; `ordner` leer heißt der eingestellte Startordner
    fn oeffnen(&self, ordner: String, startup_id: String) {
        let _ = self.faden.queue(move |dienst: Pin<&mut qobject::Dienst>| {
            qobject::nex_aktivierung_vorbereiten(&QString::from(startup_id.as_str()));
            dienst.zeigen(QString::from(ordner.as_str()), QStringList::default());
        });
    }

    /// Die Ordner in den offenen Fenstern und Tabs, das zuletzt benutzte Fenster zuerst
    fn offene_ordner(&self) -> Vec<String> {
        crate::dateiwahl::offene()
    }
}

struct DateiManager {
    faden: CxxQtThread<qobject::Dienst>,
}

impl DateiManager {
    /// Leitet einen Aufruf ans Fenster weiter: `ordner` öffnen, `markieren` auswählen.
    fn weiter(&self, ordner: PathBuf, markieren: Vec<PathBuf>, startup_id: String) {
        let _ = self.faden.queue(move |dienst: Pin<&mut qobject::Dienst>| {
            // Ohne das Kennzeichen des Aufrufers verbietet KWin dem Fenster, sich nach vorn zu holen
            qobject::nex_aktivierung_vorbereiten(&QString::from(startup_id.as_str()));
            let liste: QStringList = markieren.iter().map(|p| QString::from(p.to_string_lossy().as_ref())).collect();
            dienst.zeigen(QString::from(ordner.to_string_lossy().as_ref()), liste);
        });
    }
}

fn pfade(uris: &[String]) -> Vec<PathBuf> {
    uris.iter().filter_map(|u| adresse::aus_uri(u).or_else(|| adresse::aus_eingabe(u, None))).collect()
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl DateiManager {
    /// Ordner öffnen
    fn show_folders(&self, uris: Vec<String>, startup_id: String) {
        if let Some(ordner) = pfade(&uris).into_iter().next() {
            self.weiter(ordner, Vec::new(), startup_id);
        }
    }

    /// Den Ordner der Einträge öffnen und sie darin auswählen
    fn show_items(&self, uris: Vec<String>, startup_id: String) {
        let eintraege = pfade(&uris);
        let Some(ordner) = eintraege.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
        let markieren = eintraege.into_iter().filter(|p| p.parent() == Some(ordner.as_path())).collect();
        self.weiter(ordner, markieren, startup_id);
    }

    /// Eigenschaften gibt es noch nicht; bis dahin wie ShowItems
    fn show_item_properties(&self, uris: Vec<String>, startup_id: String) {
        self.show_items(uris, startup_id);
    }
}

impl qobject::Dienst {
    pub fn startort(&self) -> QString {
        QString::from(ort_aus(&std::env::args().skip(1).collect::<Vec<_>>()).as_str())
    }

    pub fn starten(mut self: Pin<&mut Self>) {
        if self.gestartet {
            return;
        }
        self.as_mut().rust_mut().gestartet = true;
        let faden = self.qt_thread();
        let eigen = self.qt_thread();
        let melden = self.qt_thread();
        thread::Builder::new()
            .name("dbus".into())
            .spawn(move || {
                let ergebnis = zbus::block_on(async move {
                    let verbindung = zbus::connection::Builder::session()
                        .serve_at(PFAD, DateiManager { faden })
                        .serve_at(EIGEN_PFAD, Einzeln { faden: eigen })
                        .name(EIGEN)
                        .build()
                        .await?;
                    let _ = VERBINDUNG.set(verbindung.clone());
                    // FileManager1 nur, wenn kein anderer Dateimanager ihn hat; der eigene Name bleibt davon unberührt
                    match verbindung.request_name(NAME).await {
                        Ok(_) => {
                            let _ = melden.queue(|d: Pin<&mut qobject::Dienst>| d.set_aktiv(true));
                        }
                        Err(e) => eprintln!("nexplorer: {NAME} nicht übernommen ({e}); läuft schon ein anderer Dateimanager?"),
                    }
                    // Die Verbindung beantwortet Aufrufe im Hintergrund, solange sie lebt
                    std::future::pending::<()>().await;
                    drop(verbindung);
                    Ok::<(), zbus::Error>(())
                });
                if let Err(e) = ergebnis {
                    eprintln!("nexplorer: am Sitzungsbus nicht angemeldet ({e})");
                }
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ort_aus_der_befehlszeile() {
        let o = |a: &[&str]| ort_aus(&a.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(o(&[]), "");
        assert_eq!(o(&["--unbekannt"]), "");
        assert_eq!(o(&["--home"]), "~");
        // Kein Ordner „trash:“ im Arbeitsverzeichnis
        assert_eq!((o(&["--trash"]), o(&["trash:/"])), ("trash:/".to_string(), "trash:/".to_string()));
        assert_eq!(o(&["~/Bilder"]), "~/Bilder");
        assert_eq!(o(&["nextrans://connected?x=1"]), "nextrans://connected?x=1");
        assert_eq!(o(&["/a/b", "/c"]), "/a/b");
        assert_eq!(o(&["Bilder"]), std::env::current_dir().unwrap().join("Bilder").to_string_lossy());
        assert!(o(&["--downloads"]) == "~" || Path::new(&o(&["--downloads"])).is_dir());
    }

    /// Jede Schnellaktion am Symbol braucht einen Schalter, den es hier gibt, und beide Sprachen
    #[test]
    fn schnellaktionen_passen_zur_befehlszeile() {
        let datei = include_str!("../../../paket/dev.nexapps.nexplorer.desktop");
        let genannt = datei.lines().find_map(|z| z.strip_prefix("Actions=")).unwrap();
        let aktionen: Vec<&str> = genannt.split_terminator(';').collect();
        assert_eq!(datei.matches("[Desktop Action ").count(), aktionen.len());
        for a in aktionen {
            let teil = datei.split(&format!("[Desktop Action {a}]\n")).nth(1).unwrap_or_else(|| panic!("{a} fehlt"));
            let teil = teil.split("\n[").next().unwrap();
            assert!(teil.contains("Name=") && (teil.contains("Name[de]=") || a == "downloads"), "{a}");
            let befehl = teil.lines().find_map(|z| z.strip_prefix("Exec=")).unwrap();
            let args: Vec<String> = befehl.split(' ').skip(1).map(str::to_string).collect();
            assert!(befehl.starts_with("nexplorer") && (args.is_empty() || !ort_aus(&args).is_empty()), "{a}: {befehl}");
        }
    }
}
