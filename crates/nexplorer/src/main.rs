//! nexplorer: Dateimanager für KDE Plasma. Rust-Kern (nex-core), Oberfläche in Qt/QML.

mod apfel;
mod anordnung;
mod archivpasswort;
mod auftraege;
mod aufraeumen;
mod schnellansicht;
mod dienst;
mod darstellung;
mod dateiwahl;
mod dienstmenues;
mod eigenschaften;
mod einstellungen;
mod lucide;
mod ordnermodell;
mod portal;
mod nachtrag;
mod netzwerk;
mod namen;
mod ablage;
mod bild;
mod nexpaper;
mod nextrans;
mod orte;
mod ansichten;
mod fotoimport;
mod geraete;
mod programme;
mod schlagwortliste;
mod ordnerregeln;
mod suchliste;
mod metadaten;
mod pruefsummen;
mod sprache;
mod statistik;
mod fassungen;
mod fensterleiste;
mod pdf;
mod vergleich;
mod ueber;
mod wach;

use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl};
use nex_core::t;

fn main() {
    nex_core::sprache::einrichten();
    // Als Helfer über pkexec (root): nur Ordner auflisten, keine Oberfläche
    if std::env::args().nth(1).as_deref() == Some(nex_core::admin::SCHALTER) {
        let ok = nex_core::admin::helfer(std::io::stdin().lock(), std::io::stdout().lock()).is_ok();
        std::process::exit(if ok { 0 } else { 1 });
    }
    if let Some(code) = bild::svg_prozess() {
        std::process::exit(code);
    }
    // Schlagworte aus `--dialog` nachtragen, ohne Oberfläche
    if std::env::args().nth(1).as_deref() == Some(nachtrag::SCHALTER) {
        nachtrag::prozess();
        return;
    }
    // Als Dialog für andere Programme ein- oder ausschalten (wie der Schalter in den Einstellungen), ohne Oberfläche
    if let Some(an) = match std::env::args().nth(1).as_deref() {
        Some("--portal-an") => Some(true),
        Some("--portal-aus") => Some(false),
        _ => None,
    } {
        match nex_core::portalwahl::umschalten(an) {
            Ok(()) if an => {
                println!("{}", t!("nexplorer ist jetzt der Dialog zum Öffnen und Speichern in anderen Programmen."))
            }
            Ok(()) => println!("{}", t!("Andere Programme bekommen wieder den Dialog des Desktops.")),
            Err(e) => {
                eprintln!("nexplorer: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // Als Dateiverwaltung ein- oder ausschalten (wie der Schalter in den Einstellungen), ohne Oberfläche
    if let Some(an) = match std::env::args().nth(1).as_deref() {
        Some("--standard-an") => Some(true),
        Some("--standard-aus") => Some(false),
        _ => None,
    } {
        match nex_core::dateiverwaltung::umschalten(an) {
            Ok(()) if an => println!(
                "{}",
                t!("Ordner öffnen sich jetzt in nexplorer, auch „Im Ordner anzeigen“ aus anderen Programmen.")
            ),
            Ok(()) => println!("{}", t!("Ordner öffnen sich wieder in der Dateiverwaltung von vorher.")),
            Err(e) => {
                eprintln!("nexplorer: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // Läuft nexplorer schon, öffnet es das Fenster; so bleiben seine Kopieraufträge im Blick
    if dienst::an_laufendes_weitergeben() {
        return;
    }
    nex_core::speicher::einrichten();
    let mut app = sprache::anwendung();
    std::thread::spawn(|| nex_core::archivordner::geheimes_wegraeumen(false));
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("nexplorer"));
        app.as_mut().set_application_version(&QString::from(env!("CARGO_PKG_VERSION")));
    }
    ordnermodell::qobject::nex_einrichten();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        // Ohne Fenster nicht unsichtbar weiterlaufen
        engine
            .as_mut()
            .on_object_creation_failed(|_, _| {
                eprintln!("nexplorer: Oberfläche ließ sich nicht laden (Meldung von Qt steht darüber).");
                std::process::exit(1);
            })
            .release();
        ordnermodell::qobject::nex_netz_sperren(engine.as_mut());
        ordnermodell::qobject::nex_vorschau_anmelden(engine.as_mut());
        engine.load(&QUrl::from("qrc:/qt/qml/dev/nexapps/nexplorer/qml/Hauptfenster.qml"));
    }
    // Der Dialog (`--dialog`) sagt mit dem Rückgabewert, ob gewählt (0) oder abgebrochen (1) wurde
    let code = app.as_mut().map(|app| app.exec()).unwrap_or(1);
    // Ab hier öffnet ein neuer Start selbst ein Fenster, statt dieses Programm darum zu bitten
    dienst::abmelden();
    if dateiwahl::argumente().is_some() {
        std::process::exit(code);
    }
    // Was der Öffnen-Dialog herausgeholt hat, braucht das Programm, das ihn rief, noch; das geht beim nächsten Start
    if !std::env::args().any(|a| a == "--portal") {
        nex_core::archivordner::geheimes_wegraeumen(true);
    }
    // Hängt Qt an einem Bild, das sich nicht unterbrechen lässt, wartete das Aufräumen der Oberfläche sonst ewig darauf
    nex_core::programme::spaetestens_beenden(std::time::Duration::from_secs(5));
}
