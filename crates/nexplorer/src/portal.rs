//! Öffnen und Speichern für andere Programme über xdg-desktop-portal (`org.freedesktop.impl.portal.FileChooser`).
//!
//! `nexplorer --portal` läuft als eigener Hintergrundprozess, getrennt vom Dateimanager: Hängt ein Fenster dort, bleiben
//! die Dialoge anderer Programme davon unberührt. Das Portal ruft `OpenFile`, `SaveFile` oder `SaveFiles`; der Aufruf
//! wartet, bis im Dialog (Dateidialog.qml) gewählt oder abgebrochen wurde. Unter dem Pfad `handle` steht solange ein
//! `org.freedesktop.impl.portal.Request`; dessen `Close` schließt den Dialog.
//!
//! Antwort: 0 gewählt, 1 abgebrochen, 2 anders beendet (`Close`, Fehler).
//!
//! Ersatz: Ist der Dialog nach `WARTEN` nicht zu sehen (nexplorer hängt), reicht das Portal den Aufruf an das Backend
//! des Desktops weiter (KDE, sonst GTK, GNOME, LXQt); dessen Antwort geht unverändert zurück. Stürzt nexplorer ab,
//! bekommt das Programm 2 und beim nächsten Mal startet D-Bus nexplorer neu.
//!
//! Der Name am Bus ist `org.freedesktop.impl.portal.desktop.nexplorer`; zum Ausprobieren ohne das echte Portal setzt
//! `NEXPLORER_PORTAL_NAME` einen eigenen.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::dateiwahl::{Art, Auftrag, Ergebnis, Muster, Typfilter, Wahl};
use std::time::Duration;
use zbus::wire::{LE, serialized::Context, to_bytes};
use zbus::{Connection, DeserializeDict, ObjectServer, OwnedObjectPath, OwnedVariant, SerializeDict, Type};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("system.h");
        fn nex_fenster_unterordnen(name: &QString, eltern: &QString) -> bool;
        fn nex_zwischenablage_eigen() -> bool;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Portal = super::PortalRust;
    }

    impl cxx_qt::Threading for Portal {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Meldet das Portal am Sitzungsbus an (einmal, beim Start von `nexplorer --portal`)
        #[qinvokable]
        fn starten(self: Pin<&mut Portal>);

        /// Die Antwort des Dialogs `nummer`: ein Ergebnis als JSON (nex_core::dateiwahl::Ergebnis), leer heißt
        /// abgebrochen
        #[qinvokable]
        fn antworten(self: &Portal, nummer: i32, ergebnis: &QString);

        /// Das Fenster mit diesem objectName vor das Programm legen, das fragt (`x11:…` oder `wayland:…`)
        /// Der Dialog ist zu sehen; `false`: zu spät, der Ersatz hat übernommen, der Dialog soll wieder zu
        #[qinvokable]
        fn zeigen(self: &Portal, nummer: i32) -> bool;

        #[qinvokable]
        fn unterordnen(self: &Portal, fenster: &QString, eltern: &QString) -> bool;

        /// Nach so vielen Millisekunden ohne Dialog endet das Portal (`NEXPLORER_PORTAL_RUHE`: eigene Sekunden)
        #[qinvokable]
        fn ruhezeit(self: &Portal) -> i32;

        /// Ist ein Aufruf noch nicht beantwortet (auch einer, den gerade der Ersatz bearbeitet) oder wartet noch eine
        /// Datei auf ihre Schlagworte?
        #[qinvokable]
        fn wartet(self: &Portal) -> bool;

        #[qinvokable]
        fn ablage_gehoert_uns(self: &Portal) -> bool;

        /// Gibt den Namen am Bus ab: Neue Aufrufe starten ein neues Portal, was schon hier ist, geht zu Ende
        #[qinvokable]
        fn abmelden(self: Pin<&mut Portal>);

        #[qsignal]
        fn abgemeldet(self: Pin<&mut Portal>);

        /// Ein Programm fragt: Dialog `nummer` mit dem Auftrag (JSON) zeigen, vor dem Fenster `eltern`
        #[qsignal]
        fn anfrage(self: Pin<&mut Portal>, nummer: i32, auftrag: QString, eltern: QString);

        /// Das Programm braucht den Dialog `nummer` nicht mehr
        #[qsignal]
        fn schliessen(self: Pin<&mut Portal>, nummer: i32);
    }
}

const NAME: &str = "org.freedesktop.impl.portal.desktop.nexplorer";
const PFAD: &str = "/org/freedesktop/portal/desktop";
/// So lange darf der Dialog brauchen, bis er zu sehen ist; danach übernimmt der Ersatz
const WARTEN: Duration = Duration::from_secs(5);
/// Die Backends, an die ein hängender Dialog geht, der Reihe nach (`NEXPLORER_PORTAL_ERSATZ` setzt eigene, mit `:`)
const ERSATZ: [&str; 4] = [
    "org.freedesktop.impl.portal.desktop.kde",
    "org.freedesktop.impl.portal.desktop.gtk",
    "org.freedesktop.impl.portal.desktop.gnome",
    "org.freedesktop.impl.portal.desktop.lxqt",
];

/// Ohne Dialog belegt das Portal rund 70 MB für nichts; neu gestartet ist es in Sekundenbruchteilen
const RUHEZEIT: Duration = Duration::from_secs(600);

/// Wartende Anfragen nach Nummer
type Offen = Arc<Mutex<HashMap<i32, Arc<Briefkasten>>>>;

#[derive(Default)]
pub struct PortalRust {
    gestartet: bool,
    offen: Offen,
    /// Die Verbindung zum Bus, sobald der Name übernommen ist
    verbindung: Arc<Mutex<Option<Connection>>>,
}

fn busname() -> String {
    std::env::var("NEXPLORER_PORTAL_NAME").unwrap_or_else(|_| NAME.to_string())
}

/// Wie ein Dialog ausging
#[derive(Debug, PartialEq)]
enum Antwort {
    Gewaehlt(Ergebnis),
    Abgebrochen,
    Beendet,
    /// Nicht rechtzeitig zu sehen: weiter an den Ersatz
    Ersatz,
}

#[derive(Default)]
struct Stand {
    antwort: Option<Antwort>,
    wecker: Option<Waker>,
    beantwortet: bool,
    gezeigt: bool,
    /// Das Backend, an das der Aufruf ging (für `Close`)
    ersatz: Option<String>,
}

/// Wartet auf die erste Antwort; jede weitere zählt nicht
#[derive(Default)]
struct Briefkasten {
    stand: Mutex<Stand>,
}

impl Briefkasten {
    fn stand(&self) -> std::sync::MutexGuard<'_, Stand> {
        self.stand.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn einwerfen(&self, antwort: Antwort) {
        Self::werfen(&mut self.stand(), antwort);
    }

    fn werfen(s: &mut Stand, antwort: Antwort) {
        if s.beantwortet {
            return;
        }
        s.beantwortet = true;
        s.antwort = Some(antwort);
        if let Some(w) = s.wecker.take() {
            w.wake();
        }
    }

    /// Der Dialog ist zu sehen. `false`: Es gibt schon eine Antwort (etwa den Ersatz)
    fn zeigen(&self) -> bool {
        let mut s = self.stand();
        s.gezeigt = !s.beantwortet;
        s.gezeigt
    }

    /// Die Zeit ist um: ohne Dialog weiter an den Ersatz
    fn zeit_um(&self) {
        let mut s = self.stand();
        if !s.gezeigt {
            Self::werfen(&mut s, Antwort::Ersatz);
        }
    }

    async fn abholen(&self) -> Antwort {
        std::future::poll_fn(|cx| {
            let mut s = self.stand();
            match s.antwort.take() {
                Some(a) => Poll::Ready(a),
                None => {
                    s.wecker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
        .await
    }
}

type Filter = (String, Vec<(u32, String)>);

/// Eine Wahl, wie das Portal sie schickt: Kennung, Beschriftung, Werte (Kennung, Beschriftung; leer: ein Kästchen),
/// Vorgabe
type Portalwahl = (String, String, Vec<(String, String)>, String);

/// Was ein Programm mitgibt (alle Aufrufe; was eine Art nicht kennt, bleibt leer)
#[derive(Debug, Default, DeserializeDict, Type)]
#[zbus(signature = "a{sv}")]
pub struct Optionen {
    accept_label: Option<String>,
    multiple: Option<bool>,
    directory: Option<bool>,
    filters: Option<Vec<Filter>>,
    current_filter: Option<Filter>,
    choices: Option<Vec<Portalwahl>>,
    current_name: Option<String>,
    current_folder: Option<Vec<u8>>,
    current_file: Option<Vec<u8>>,
    files: Option<Vec<Vec<u8>>>,
}

/// Was zurückgeht
#[derive(Debug, Default, PartialEq, SerializeDict, Type)]
#[zbus(signature = "a{sv}")]
pub struct Ergebnisse {
    uris: Option<Vec<String>>,
    choices: Option<Vec<(String, String)>>,
    current_filter: Option<Filter>,
    /// Beim Öffnen: Abgeschottete Programme (Flatpak) dürfen die Datei auch ändern, sonst könnten sie nicht sichern
    writable: Option<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum Aufruf {
    Oeffnen,
    Speichern,
    Mehrere,
}

fn filter_aus((name, muster): &Filter) -> Typfilter {
    let muster = muster
        .iter()
        .map(|(art, m)| if *art == 1 { Muster::Mime(m.clone()) } else { Muster::Glob(m.clone()) })
        .collect();
    Typfilter { name: name.clone(), muster }
}

fn filter_nach(f: &Typfilter) -> Filter {
    let muster = f
        .muster
        .iter()
        .map(|m| match m {
            Muster::Glob(g) => (0, g.clone()),
            Muster::Mime(t) => (1, t.clone()),
        })
        .collect();
    (f.name.clone(), muster)
}

/// Pfade kommen als Bytes mit einer Null am Ende
fn pfad_aus(bytes: &[u8]) -> String {
    let ohne = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    OsStr::from_bytes(ohne).to_string_lossy().into_owned()
}

fn auftrag_aus(aufruf: Aufruf, programm: &str, titel: &str, o: Optionen) -> Auftrag {
    let art = match aufruf {
        Aufruf::Oeffnen if o.directory == Some(true) => Art::Ordner,
        Aufruf::Oeffnen => Art::Oeffnen,
        Aufruf::Speichern => Art::Speichern,
        Aufruf::Mehrere => Art::Mehrere,
    };
    let mut filter: Vec<Typfilter> = o.filters.iter().flatten().map(filter_aus).collect();
    let mut filter_aktiv = None;
    if let Some(jetzt) = o.current_filter.as_ref().map(filter_aus) {
        filter_aktiv = filter.iter().position(|f| *f == jetzt).or_else(|| filter.iter().position(|f| f.name == jetzt.name));
        // Ohne Liste gilt der Filter für sich
        if filter.is_empty() {
            filter.push(jetzt);
            filter_aktiv = Some(0);
        }
    }
    let wahl = o
        .choices
        .unwrap_or_default()
        .into_iter()
        .map(|(id, name, werte, wert)| {
            let wert = if werte.is_empty() {
                if wert == "true" { wert } else { "false".into() }
            } else if werte.iter().any(|w| w.0 == wert) {
                wert
            } else {
                werte[0].0.clone()
            };
            Wahl { id, name, werte, wert }
        })
        .collect();
    Auftrag {
        art,
        titel: titel.to_string(),
        knopf: o.accept_label.unwrap_or_default(),
        mehrfach: aufruf == Aufruf::Oeffnen && o.multiple == Some(true),
        filter,
        filter_aktiv,
        wahl,
        name: o.current_name.unwrap_or_default(),
        ordner: o.current_folder.as_deref().map(pfad_aus).unwrap_or_default(),
        datei: o.current_file.as_deref().map(pfad_aus).unwrap_or_default(),
        // Nur die Namen; wohin, sagt der Dialog
        dateien: o
            .files
            .iter()
            .flatten()
            .map(|f| pfad_aus(f))
            .filter_map(|p| Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect(),
        programm: programm.to_string(),
    }
}

fn antwort_fuer(auftrag: &Auftrag, antwort: Antwort) -> (u32, Ergebnisse) {
    match antwort {
        Antwort::Gewaehlt(e) => (
            0,
            Ergebnisse {
                uris: Some(e.uris()),
                choices: (!e.wahl.is_empty()).then(|| e.wahl.clone()),
                current_filter: e.filter.and_then(|i| auftrag.filter.get(i)).map(filter_nach),
                writable: matches!(auftrag.art, Art::Oeffnen | Art::Ordner).then_some(true),
            },
        ),
        Antwort::Abgebrochen => (1, Ergebnisse::default()),
        Antwort::Beendet | Antwort::Ersatz => (2, Ergebnisse::default()),
    }
}

/// Das Objekt unter `handle`, solange ein Dialog offen ist
/// Wandelt zwischen zwei Typen mit derselben D-Bus-Signatur (hier `a{sv}`) über die Form auf dem Bus
fn umpacken<A, B>(wert: &A) -> Option<B>
where
    A: serde::Serialize + Type,
    B: for<'d> serde::Deserialize<'d> + Type,
{
    let daten = to_bytes(Context::new(LE, 0), wert).ok()?;
    daten.deserialize::<B>().ok().map(|(b, _)| b)
}

type Karte = HashMap<String, OwnedVariant>;

/// Die Angaben des Programms. Hat eine den falschen Typ, fehlt nur sie; Name, Ordner und der Rest gelten weiter.
fn optionen_aus(karte: &Karte) -> Optionen {
    if let Some(o) = umpacken(karte) {
        return o;
    }
    let mut gut = Karte::new();
    for (name, wert) in karte {
        let Ok(wert) = wert.try_clone() else { continue };
        let eine = Karte::from([(name.clone(), wert)]);
        if umpacken::<_, Optionen>(&eine).is_some() {
            gut.extend(eine);
        } else {
            eprintln!("nexplorer --portal: Angabe {name} hat den falschen Typ und gilt nicht");
        }
    }
    umpacken(&gut).unwrap_or_default()
}

/// Ein Aufruf, wie er vom Portal kam; so geht er auch an den Ersatz
struct Aufrufdaten {
    methode: &'static str,
    handle: OwnedObjectPath,
    app_id: String,
    parent_window: String,
    title: String,
    options: Karte,
}

fn ersatz_namen() -> Vec<String> {
    match std::env::var("NEXPLORER_PORTAL_ERSATZ") {
        Ok(eigene) => eigene.split(':').filter(|n| !n.is_empty()).map(str::to_string).collect(),
        Err(_) => ERSATZ.iter().map(|n| n.to_string()).collect(),
    }
}

/// Der Aufruf an das erste Backend, das ihn annimmt; seine Antwort unverändert zurück. Keins: 2.
async fn weiterreichen(verbindung: &Connection, d: &Aufrufdaten, kasten: &Briefkasten) -> (u32, Karte) {
    for name in ersatz_namen() {
        kasten.stand().ersatz = Some(name.clone());
        let antwort = verbindung
            .call_method(
                Some(name.as_str()),
                PFAD,
                Some("org.freedesktop.impl.portal.FileChooser"),
                d.methode,
                &(&d.handle, &d.app_id, &d.parent_window, &d.title, &d.options),
            )
            .await;
        match antwort.map(|m| m.body().deserialize::<(u32, Karte)>()) {
            Ok(Ok(a)) => return a,
            Ok(Err(e)) | Err(e) => eprintln!("nexplorer --portal: Ersatz {name} ging nicht ({e})"),
        }
    }
    (2, Karte::new())
}

struct Anfrage {
    kasten: Arc<Briefkasten>,
    faden: CxxQtThread<qobject::Portal>,
    nummer: i32,
    handle: OwnedObjectPath,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Anfrage {
    async fn close(&self, #[zbus(connection)] verbindung: &Connection) {
        self.kasten.einwerfen(Antwort::Beendet);
        let nummer = self.nummer;
        let _ = self.faden.queue(move |p: Pin<&mut qobject::Portal>| p.schliessen(nummer));
        // Hat der Ersatz übernommen, schließt der seinen Dialog
        let ersatz = self.kasten.stand().ersatz.clone();
        if let Some(name) = ersatz {
            let _ = verbindung
                .call_method(Some(name.as_str()), &self.handle, Some("org.freedesktop.impl.portal.Request"), "Close", &())
                .await;
        }
    }
}

struct Dateiwahl {
    faden: CxxQtThread<qobject::Portal>,
    offen: Offen,
    naechste: AtomicI32,
}

impl Dateiwahl {
    async fn fragen(&self, server: &ObjectServer, verbindung: &Connection, aufruf: Aufruf, d: Aufrufdaten) -> (u32, Karte) {
        let optionen = optionen_aus(&d.options);
        let auftrag = auftrag_aus(aufruf, &d.app_id, &d.title, optionen);
        let nummer = self.naechste.fetch_add(1, Ordering::Relaxed);
        let kasten = Arc::new(Briefkasten::default());
        self.offen.lock().unwrap_or_else(|e| e.into_inner()).insert(nummer, kasten.clone());
        let anfrage = Anfrage { kasten: kasten.clone(), faden: self.faden.clone(), nummer, handle: d.handle.clone() };
        let angemeldet = server.at(&d.handle, anfrage).await.is_ok();
        let json = serde_json::to_string(&auftrag).unwrap_or_default();
        let eltern = d.parent_window.clone();
        let gestellt = self.faden.queue(move |p: Pin<&mut qobject::Portal>| {
            p.anfrage(nummer, QString::from(&json), QString::from(&eltern));
        });
        // Hängt die Oberfläche, kommt nach WARTEN der Ersatz
        let wecker = kasten.clone();
        let _ = thread::Builder::new().name("portal-warten".into()).spawn(move || {
            thread::sleep(WARTEN);
            wecker.zeit_um();
        });
        let antwort = if gestellt.is_ok() { kasten.abholen().await } else { Antwort::Ersatz };
        let ergebnis = match antwort {
            Antwort::Ersatz => weiterreichen(verbindung, &d, &kasten).await,
            a => {
                let (code, e) = antwort_fuer(&auftrag, a);
                (code, umpacken(&e).unwrap_or_default())
            }
        };
        self.offen.lock().unwrap_or_else(|e| e.into_inner()).remove(&nummer);
        if angemeldet {
            let _ = server.remove::<Anfrage, _>(&d.handle).await;
        }
        ergebnis
    }
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Dateiwahl {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] verbindung: &Connection,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Karte,
    ) -> (u32, Karte) {
        let d = Aufrufdaten { methode: "OpenFile", handle, app_id, parent_window, title, options };
        self.fragen(server, verbindung, Aufruf::Oeffnen, d).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] verbindung: &Connection,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Karte,
    ) -> (u32, Karte) {
        let d = Aufrufdaten { methode: "SaveFile", handle, app_id, parent_window, title, options };
        self.fragen(server, verbindung, Aufruf::Speichern, d).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(connection)] verbindung: &Connection,
        handle: OwnedObjectPath,
        app_id: String,
        parent_window: String,
        title: String,
        options: Karte,
    ) -> (u32, Karte) {
        let d = Aufrufdaten { methode: "SaveFiles", handle, app_id, parent_window, title, options };
        self.fragen(server, verbindung, Aufruf::Mehrere, d).await
    }
}

impl qobject::Portal {
    pub fn starten(mut self: Pin<&mut Self>) {
        if self.gestartet {
            return;
        }
        self.as_mut().rust_mut().gestartet = true;
        let dateiwahl = Dateiwahl { faden: self.qt_thread(), offen: self.offen.clone(), naechste: AtomicI32::new(1) };
        let name = busname();
        let merken = self.verbindung.clone();
        thread::Builder::new()
            .name("portal".into())
            .spawn(move || {
                let anmelden = name.clone();
                let ergebnis = zbus::block_on(async move {
                    // zbus würde einem laufenden Portal den Namen ab Werk wegnehmen; der zweite Start soll weichen
                    let verbindung = zbus::connection::Builder::session()
                        .serve_at(PFAD, dateiwahl)
                        .name(anmelden)
                        .allow_name_replacements(false)
                        .replace_existing_names(false)
                        .build()
                        .await?;
                    *merken.lock().unwrap_or_else(|e| e.into_inner()) = Some(verbindung.clone());
                    std::future::pending::<()>().await;
                    drop(verbindung);
                    Ok::<(), zbus::Error>(())
                });
                if let Err(e) = ergebnis {
                    // Läuft schon eins, ist dieses überflüssig
                    eprintln!("nexplorer --portal: {name} nicht übernommen ({e})");
                    std::process::exit(1);
                }
            })
            .ok();
    }

    pub fn antworten(&self, nummer: i32, ergebnis: &QString) {
        let kasten = self.offen.lock().unwrap_or_else(|e| e.into_inner()).get(&nummer).cloned();
        let Some(kasten) = kasten else { return };
        let text = ergebnis.to_string();
        let antwort = if text.is_empty() {
            Antwort::Abgebrochen
        } else {
            serde_json::from_str(&text).map(Antwort::Gewaehlt).unwrap_or(Antwort::Beendet)
        };
        match antwort {
            // Beim Speichern erst festhalten, was schon da liegt: Schlagworte kommen an die Datei, wenn sie geschrieben ist
            Antwort::Gewaehlt(e) => crate::nachtrag::begleiten(&e.clone(), move || kasten.einwerfen(Antwort::Gewaehlt(e))),
            a => kasten.einwerfen(a),
        }
    }

    pub fn zeigen(&self, nummer: i32) -> bool {
        let kasten = self.offen.lock().unwrap_or_else(|e| e.into_inner()).get(&nummer).cloned();
        kasten.is_some_and(|k| k.zeigen())
    }

    pub fn ruhezeit(&self) -> i32 {
        let eigene = std::env::var("NEXPLORER_PORTAL_RUHE").ok().and_then(|s| s.parse().ok()).map(Duration::from_secs);
        eigene.unwrap_or(RUHEZEIT).as_millis().try_into().unwrap_or(i32::MAX)
    }

    pub fn wartet(&self) -> bool {
        !self.offen.lock().unwrap_or_else(|e| e.into_inner()).is_empty() || crate::nachtrag::laeuft()
    }

    pub fn ablage_gehoert_uns(&self) -> bool {
        qobject::nex_zwischenablage_eigen()
    }

    pub fn abmelden(self: Pin<&mut Self>) {
        let Some(verbindung) = self.verbindung.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let faden = self.qt_thread();
        thread::spawn(move || {
            if zbus::block_on(verbindung.release_name(busname())).is_ok() {
                let _ = faden.queue(|p: Pin<&mut qobject::Portal>| p.abgemeldet());
            }
        });
    }

    pub fn unterordnen(&self, fenster: &QString, eltern: &QString) -> bool {
        qobject::nex_fenster_unterordnen(fenster, eltern)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(name: &str, muster: &[(u32, &str)]) -> Filter {
        (name.into(), muster.iter().map(|(a, m)| (*a, m.to_string())).collect())
    }

    #[test]
    fn oeffnen_mit_filtern_und_wahlen() {
        let o = Optionen {
            accept_label: Some("_Hochladen".into()),
            multiple: Some(true),
            filters: Some(vec![filter("Bilder", &[(0, "*.png"), (1, "image/jpeg")]), filter("Alle", &[(0, "*")])]),
            current_filter: Some(filter("Alle", &[(0, "*")])),
            choices: Some(vec![
                ("kod".into(), "Kodierung".into(), vec![("utf8".into(), "UTF-8".into()), ("l1".into(), "Latin-1".into())], "l1".into()),
                ("fremd".into(), "Unbekannt".into(), vec![("a".into(), "A".into())], "zz".into()),
                ("ro".into(), "Nur lesen".into(), vec![], "true".into()),
                ("leer".into(), "Kästchen".into(), vec![], "".into()),
            ]),
            current_folder: Some(b"/tmp/ordner\0".to_vec()),
            ..Default::default()
        };
        let a = auftrag_aus(Aufruf::Oeffnen, "org.kde.kate", "Datei öffnen", o);
        assert_eq!(a.art, Art::Oeffnen);
        assert!(a.mehrfach);
        assert_eq!((a.titel.as_str(), a.knopf.as_str(), a.programm.as_str()), ("Datei öffnen", "_Hochladen", "org.kde.kate"));
        assert_eq!(a.filter[0].muster, vec![Muster::Glob("*.png".into()), Muster::Mime("image/jpeg".into())]);
        assert_eq!(a.filter_aktiv, Some(1));
        assert_eq!(a.wahl.iter().map(|w| w.wert.as_str()).collect::<Vec<_>>(), ["l1", "a", "true", "false"]);
        assert_eq!(a.ordner, "/tmp/ordner");
        // Ordner wählen; mehrfach gibt es nur beim Öffnen
        let a = auftrag_aus(Aufruf::Oeffnen, "", "", Optionen { directory: Some(true), ..Default::default() });
        assert_eq!(a.art, Art::Ordner);
        let a = auftrag_aus(Aufruf::Speichern, "", "", Optionen { multiple: Some(true), ..Default::default() });
        assert!(!a.mehrfach);
    }

    #[test]
    fn filter_ohne_liste_gilt_fuer_sich() {
        let o = Optionen { current_filter: Some(filter("Texte", &[(1, "text/plain")])), ..Default::default() };
        let a = auftrag_aus(Aufruf::Oeffnen, "", "", o);
        assert_eq!(a.filter, vec![Typfilter { name: "Texte".into(), muster: vec![Muster::Mime("text/plain".into())] }]);
        assert_eq!(a.filter_aktiv, Some(0));
        // Gleicher Name, andere Muster: der aus der Liste
        let o = Optionen {
            filters: Some(vec![filter("A", &[(0, "*.a")]), filter("B", &[(0, "*.b")])]),
            current_filter: Some(filter("B", &[(0, "*.bb")])),
            ..Default::default()
        };
        assert_eq!(auftrag_aus(Aufruf::Oeffnen, "", "", o).filter_aktiv, Some(1));
    }

    #[test]
    fn speichern_und_mehrere() {
        let o = Optionen {
            current_name: Some("Brief.odt".into()),
            current_file: Some(b"/tmp/alt/Brief.odt\0".to_vec()),
            ..Default::default()
        };
        let a = auftrag_aus(Aufruf::Speichern, "", "", o);
        assert_eq!((a.art, a.name.as_str(), a.datei.as_str()), (Art::Speichern, "Brief.odt", "/tmp/alt/Brief.odt"));
        let o = Optionen { files: Some(vec![b"a.txt\0".to_vec(), b"/x/b c.png\0".to_vec()]), ..Default::default() };
        let a = auftrag_aus(Aufruf::Mehrere, "", "", o);
        assert_eq!(a.art, Art::Mehrere);
        assert_eq!(a.dateien, ["a.txt", "b c.png"]);
    }

    #[test]
    fn antwort_mit_adressen_wahlen_und_filter() {
        let auftrag = Auftrag {
            filter: vec![filter_aus(&filter("A", &[(0, "*.a")])), filter_aus(&filter("Bilder", &[(1, "image/png")]))],
            ..Default::default()
        };
        let e = Ergebnis { pfade: vec!["/tmp/b c.png".into()], wahl: vec![("kod".into(), "utf8".into())], filter: Some(1), schlagworte: None };
        let (code, r) = antwort_fuer(&auftrag, Antwort::Gewaehlt(e));
        assert_eq!(code, 0);
        assert_eq!(r.uris, Some(vec!["file:///tmp/b%20c.png".to_string()]));
        assert_eq!(r.choices, Some(vec![("kod".to_string(), "utf8".to_string())]));
        assert_eq!(r.current_filter, Some(filter("Bilder", &[(1, "image/png")])));
        let (code, r) = antwort_fuer(&auftrag, Antwort::Gewaehlt(Ergebnis { pfade: vec!["/a".into()], ..Default::default() }));
        assert_eq!((code, r.choices, r.current_filter), (0, None, None));
        // Nur beim Öffnen darf das Programm die Datei auch ändern; beim Speichern versteht es sich von selbst
        assert_eq!(r.writable, Some(true));
        let sichern = Auftrag { art: Art::Speichern, ..Default::default() };
        assert_eq!(antwort_fuer(&sichern, Antwort::Gewaehlt(Ergebnis { pfade: vec!["/a".into()], ..Default::default() })).1.writable, None);
        assert_eq!(antwort_fuer(&auftrag, Antwort::Abgebrochen), (1, Ergebnisse::default()));
        assert_eq!(antwort_fuer(&auftrag, Antwort::Beendet), (2, Ergebnisse::default()));
    }

    /// Optionen so einlesen, wie sie über den Bus kommen
    fn vom_bus(paare: Vec<(&str, zbus::Variant<'_>)>) -> Optionen {
        let karte: HashMap<&str, zbus::Variant<'_>> = paare.into_iter().collect();
        let karte: Karte = umpacken(&karte).unwrap();
        umpacken(&karte).unwrap()
    }

    #[test]
    fn eine_falsche_angabe_nimmt_die_anderen_nicht_mit() {
        let karte: HashMap<String, zbus::Variant> = [
            ("multiple", zbus::Variant::from("ja")),
            ("current_name", zbus::Variant::from("n.txt")),
            ("current_folder", zbus::Variant::from(b"/tmp\0".to_vec())),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let karte: Karte = umpacken(&karte).unwrap();
        let o = optionen_aus(&karte);
        assert_eq!(o.current_name.as_deref(), Some("n.txt"));
        assert_eq!(o.current_folder.as_deref(), Some(&b"/tmp\0"[..]));
        assert_eq!(o.multiple, None);
    }

    #[test]
    fn pfade_vom_bus() {
        let o = vom_bus(vec![
            ("current_folder", zbus::Variant::from(b"/tmp/x\0".to_vec())),
            ("files", zbus::Variant::from(vec![b"neu.txt\0".to_vec(), b"zwei.txt\0".to_vec()])),
            ("handle_token", zbus::Variant::from("t1")),
        ]);
        let a = auftrag_aus(Aufruf::Mehrere, "", "", o);
        assert_eq!(a.ordner, "/tmp/x");
        assert_eq!(a.dateien, ["neu.txt", "zwei.txt"]);
    }

    #[test]
    fn die_erste_antwort_gilt() {
        let k = Briefkasten::default();
        k.einwerfen(Antwort::Beendet);
        k.einwerfen(Antwort::Abgebrochen);
        assert_eq!(zbus::block_on(k.abholen()), Antwort::Beendet);
        // Auch wenn schon jemand wartet
        let k = Arc::new(Briefkasten::default());
        let k2 = k.clone();
        let t = thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(30));
            k2.einwerfen(Antwort::Abgebrochen);
        });
        assert_eq!(zbus::block_on(k.abholen()), Antwort::Abgebrochen);
        t.join().unwrap();
    }

    #[test]
    fn ersatz_nur_ohne_dialog() {
        // Nicht zu sehen: Ersatz; ein später Dialog soll wieder zu
        let k = Briefkasten::default();
        k.zeit_um();
        assert!(!k.zeigen());
        k.einwerfen(Antwort::Abgebrochen);
        assert_eq!(zbus::block_on(k.abholen()), Antwort::Ersatz);
        // Zu sehen: Die Zeit spielt keine Rolle mehr
        let k = Briefkasten::default();
        assert!(k.zeigen());
        k.zeit_um();
        k.einwerfen(Antwort::Abgebrochen);
        assert_eq!(zbus::block_on(k.abholen()), Antwort::Abgebrochen);
    }

    #[test]
    fn ergebnis_als_karte_fuer_den_bus() {
        let e = Ergebnisse {
            uris: Some(vec!["file:///a".into()]),
            current_filter: Some(filter("A", &[(0, "*.a")])),
            ..Default::default()
        };
        let k: Karte = umpacken(&e).unwrap();
        let mut schluessel: Vec<&str> = k.keys().map(String::as_str).collect();
        schluessel.sort();
        assert_eq!(schluessel, ["current_filter", "uris"]);
        let zurueck: Vec<String> = k["uris"].try_clone().unwrap().try_into().unwrap();
        assert_eq!(zurueck, ["file:///a"]);
    }
}
