//! Teilen an nexpaper: PDFs, Bilder und E-Rechnungen (XML) in den Eingang schicken.
//!
//! Verbunden wird wie bei nextrans (nextrans.rs): Adresse unter Einstellungen › Verbindungen, Anmelden im Browser über
//! `<adresse>/app-connect`, Rückweg über `nexpaper://connected?code=…&state=…`, Schlüssel nur im Schlüsselbund. In
//! `~/.config/nexplorer/nexpaper.json` stehen Adresse, Konto und der gewählte Tresor. Hochgeladen wird Datei für Datei
//! (`POST /api/v1/documents`, multipart); die Originale bleiben, wo sie sind.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::{t, tf, tn};
use serde_json::{json, Value};

use crate::netzwerk::schluessel;
use crate::nextrans::{self, Fehler, Server};
use crate::wach;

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
        #[qproperty(bool, verbunden)]
        #[qproperty(QString, adresse)]
        #[qproperty(QString, konto)]
        /// Der Tresor, in dessen Eingang alles kommt; 0: der eigene des Kontos
        #[qproperty(i32, tresor)]
        /// Ein Hochladen läuft
        #[qproperty(bool, laeuft)]
        /// Von 0 bis 1
        #[qproperty(f64, anteil)]
        type Nexpaper = super::NexpaperRust;
    }

    impl cxx_qt::Threading for Nexpaper {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Beginnt die Anmeldung im Browser: prüft die Adresse, dann `browser` mit der Seite zum Anmelden
        #[qinvokable]
        fn anmelden(self: Pin<&mut Nexpaper>, adresse: &QString);
        /// Die Rückmeldung des Browsers (`nexpaper://connected?…`); Antwort über verbindung
        #[qinvokable]
        fn rueckmeldung(self: Pin<&mut Nexpaper>, adresse: &QString);
        /// Vergisst Adresse und Schlüssel und meldet das Gerät in nexpaper ab
        #[qinvokable]
        fn trennen(self: Pin<&mut Nexpaper>);
        /// Holt die Tresore, in die man etwas legen darf; Antwort über tresore
        #[qinvokable]
        fn tresore_laden(self: Pin<&mut Nexpaper>);
        #[qinvokable]
        fn tresor_waehlen(self: Pin<&mut Nexpaper>, nummer: i32);
        /// Schickt Dateien (JSON-Liste lokaler Pfade) in den Eingang; Ende über fertig
        #[qinvokable]
        fn senden(self: Pin<&mut Nexpaper>, pfade: &QString);
        /// Hört auf; was schon angekommen ist, bleibt
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Nexpaper>);

        /// Die Seite zum Anmelden, im Browser zu öffnen
        #[qsignal]
        fn browser(self: Pin<&mut Nexpaper>, adresse: QString);
        /// `fehler` leer: verbunden
        #[qsignal]
        fn verbindung(self: Pin<&mut Nexpaper>, fehler: QString);
        /// JSON-Liste [{id, name}]; leer, wenn nexpaper nicht antwortet
        #[qsignal]
        fn tresore(self: Pin<&mut Nexpaper>, liste: QString);
        /// Was angekommen ist (Satz für die Statuszeile, kann leer sein) und was nicht (kann leer sein)
        #[qsignal]
        fn fertig(self: Pin<&mut Nexpaper>, text: QString, fehler: QString);
    }
}

pub struct NexpaperRust {
    verbunden: bool,
    adresse: QString,
    konto: QString,
    tresor: i32,
    laeuft: bool,
    anteil: f64,
    abbruch: Arc<AtomicBool>,
    /// Die begonnene Anmeldung im Browser: Adresse, state, PKCE-Verifier
    anmeldung: Option<(String, String, String)>,
}

impl Default for NexpaperRust {
    fn default() -> Self {
        let z = zugang_lesen();
        let adresse = z["adresse"].as_str().unwrap_or("").to_string();
        Self {
            verbunden: !adresse.is_empty() && schluessel::holen(&schluessel_name(&adresse)).is_some(),
            adresse: qs(&adresse),
            konto: qs(z["konto"].as_str().unwrap_or("")),
            tresor: z["tresor"].as_i64().unwrap_or(0) as i32,
            laeuft: false,
            anteil: 0.0,
            abbruch: Arc::default(),
            anmeldung: None,
        }
    }
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

// ---- Zugang ----

fn speicherort() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("nexplorer").join("nexpaper.json"))
}

fn zugang_lesen() -> Value {
    speicherort()
        .and_then(|d| std::fs::read_to_string(d).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

fn zugang_schreiben(wert: &Value) -> Result<(), String> {
    let datei = speicherort().ok_or(t!("Kein Ordner für Einstellungen gefunden."))?;
    if let Some(ordner) = datei.parent() {
        std::fs::create_dir_all(ordner).map_err(|e| e.to_string())?;
    }
    std::fs::write(datei, serde_json::to_string_pretty(wert).unwrap_or_default() + "\n").map_err(|e| e.to_string())
}

fn schluessel_name(adresse: &str) -> String {
    format!("nexpaper:{adresse}")
}

fn server() -> Option<Server> {
    let adresse = zugang_lesen()["adresse"].as_str()?.to_string();
    let schluessel = schluessel::holen(&schluessel_name(&adresse))?;
    Some(Server::neu(&adresse, schluessel.trim()))
}

fn merken(adresse: &str, konto: &str, schluessel_text: &str) -> Result<(), String> {
    if let Some(alt) = zugang_lesen()["adresse"].as_str() {
        schluessel::vergessen(&schluessel_name(alt));
    }
    if !schluessel::merken(&schluessel_name(adresse), "nexpaper", schluessel_text) {
        return Err(t!("Der Schlüsselbund des Systems nimmt den Schlüssel nicht an (secret-tool).").into());
    }
    zugang_schreiben(&json!({ "adresse": adresse, "konto": konto, "tresor": 0 }))
}

fn fehlertext(f: &Fehler) -> String {
    let text = match f.code.as_str() {
        "network" => t!("nexpaper ist nicht erreichbar."),
        "no_key" => t!("nexpaper hat keinen Schlüssel geschickt."),
        "not_nextrans" => t!("Unter dieser Adresse antwortet kein nexpaper."),
        "unsupported_type" => t!("nexpaper nimmt nur PDF, Bilder und E-Rechnungen (XML)."),
        "too_large" => t!("zu groß für nexpaper."),
        "storage_limit_reached" => t!("der Platz des Kontos ist voll."),
        "upload_limit" => t!("zu viele Dateien in dieser Stunde. Versuch es später noch einmal."),
        "unreadable" => t!("lässt sich nicht lesen."),
        "not_found" => {
            t!("Den gewählten Tresor gibt es nicht mehr. Wähl unter Einstellungen › Verbindungen einen anderen.")
        }
        "forbidden" => {
            t!("In diesen Tresor darfst du nichts legen. Wähl unter Einstellungen › Verbindungen einen anderen.")
        }
        _ if f.status == 415 => t!("nexpaper nimmt nur PDF, Bilder und E-Rechnungen (XML)."),
        _ if f.status == 413 => t!("zu groß für nexpaper."),
        _ if f.status == 401 => {
            t!("nexpaper kennt dieses Gerät nicht mehr. Verbinde es unter Einstellungen › Verbindungen neu.")
        }
        _ if f.status > 0 => return tf!("nexpaper antwortet mit {}.", f.status),
        _ => t!("Das hat nicht geklappt."),
    };
    text.to_string()
}

/// Gilt der Fehler für jede weitere Datei auch?
fn hoffnungslos(f: &Fehler) -> bool {
    f.code == "network" || f.code == "upload_limit" || f.code == "storage_limit_reached" || matches!(f.status, 401 | 403 | 404) || f.status >= 500
}

// ---- Hochladen ----

/// Was nexpaper annimmt (backend/app/services/filetypes.py), nach der Endung
fn passt(pfad: &Path) -> bool {
    let endung = pfad.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    matches!(endung.as_str(), "pdf" | "jpg" | "jpeg" | "png" | "tif" | "tiff" | "heic" | "heif" | "webp" | "avif" | "xml")
}

/// Zählt mit, was hinausgeht, und hört auf Wunsch auf
struct Mitlesen<'a, R> {
    innen: R,
    gesendet: &'a AtomicU64,
    abbruch: &'a AtomicBool,
}

impl<R: Read> Read for Mitlesen<'_, R> {
    fn read(&mut self, puffer: &mut [u8]) -> std::io::Result<usize> {
        if self.abbruch.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("abgebrochen"));
        }
        let n = self.innen.read(puffer)?;
        self.gesendet.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Eine Datei in den Eingang; `true`: Es gibt sie in nexpaper schon
fn datei_senden(s: &Server, pfad: &Path, tresor: i32, gesendet: &AtomicU64, abbruch: &AtomicBool) -> Result<bool, Fehler> {
    let datei = File::open(pfad).map_err(|_| Fehler::von("unreadable"))?;
    let grenze = format!("nexplorer-{}", nextrans::base64url(&nextrans::zufall(18)));
    let name = pfad.file_name().unwrap_or_default().to_string_lossy();
    let name = name.replace('"', "%22").replace(['\r', '\n'], " ");
    let kopf = format!(
        "--{grenze}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    );
    let fuss = format!("\r\n--{grenze}--\r\n");
    let mut inhalt = kopf.as_bytes().chain(Mitlesen { innen: datei, gesendet, abbruch }).chain(fuss.as_bytes());
    let weg = if tresor > 0 { format!("/api/v1/documents?vault_id={tresor}") } else { "/api/v1/documents".to_string() };
    let antwort = nextrans::antwort(
        s.agent
            .post(s.url(&weg))
            .header("Authorization", &s.auth)
            .header("X-Nex-App", nextrans::nex_app())
            .header("Content-Type", format!("multipart/form-data; boundary={grenze}"))
            .send(ureq::SendBody::from_reader(&mut inhalt)),
    );
    let j = antwort.map_err(|f| if abbruch.load(Ordering::Relaxed) { Fehler::von("abgebrochen") } else { f })?.json;
    let posten = &j["items"][0];
    if let Some(code) = posten["error"]["code"].as_str() {
        return Err(Fehler::von(code));
    }
    if posten["document"].is_null() {
        return Err(Fehler::von("not_nextrans"));
    }
    Ok(!posten["duplicate"].is_null())
}

/// Alle Dateien nacheinander: der Satz über das Angekommene und der über das, was fehlt
fn alles_senden(s: &Server, pfade: &[PathBuf], tresor: i32, gesendet: &AtomicU64, abbruch: &AtomicBool) -> (String, String) {
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (mut da, mut doppelt, mut fehler) = (Vec::new(), 0, Vec::new());
    for p in pfade {
        if abbruch.load(Ordering::Relaxed) {
            fehler.push(t!("Abgebrochen.").to_string());
            break;
        }
        let ergebnis = if p.is_dir() || !passt(p) { Err(Fehler::von("unsupported_type")) } else { datei_senden(s, p, tresor, gesendet, abbruch) };
        match ergebnis {
            Ok(schon) => {
                da.push(name(p));
                doppelt += usize::from(schon);
            }
            Err(f) if f.code == "abgebrochen" => {
                fehler.push(t!("Abgebrochen.").to_string());
                break;
            }
            Err(f) if hoffnungslos(&f) => {
                fehler.push(fehlertext(&f));
                break;
            }
            Err(f) => fehler.push(tf!("„{}“: {}", name(p), fehlertext(&f))),
        }
    }
    let mut text = match da.as_slice() {
        [] => String::new(),
        [eine] => tf!("„{eine}“ liegt jetzt im Eingang von nexpaper.", eine),
        viele => tn!(
            viele.len(),
            "1 Datei liegt jetzt im Eingang von nexpaper.|{n} Dateien liegen jetzt im Eingang von nexpaper."
        ),
    };
    if doppelt > 0 {
        text.push(' ');
        text.push_str(&if da.len() == 1 {
            t!("Dieselbe Datei gab es dort schon.").to_string()
        } else {
            tn!(doppelt, "Eine davon gab es dort schon.|{n} davon gab es dort schon.")
        });
    }
    let mehr = fehler.len().saturating_sub(3);
    fehler.truncate(3);
    if mehr > 0 {
        fehler.push(tf!("Und {mehr} weitere.", mehr));
    }
    (text, fehler.join(" "))
}

/// Die Tresore, in die man etwas legen darf: [{id, name}], der eigene zuerst
fn tresore_lesen(s: &Server) -> Result<Vec<Value>, Fehler> {
    let v = s.holen("/api/v1/vaults")?;
    let darf = |t: &&Value| matches!(t["my_right"].as_str(), Some("edit" | "manage"));
    Ok(v.as_array().into_iter().flatten().filter(darf).map(|t| json!({ "id": t["id"], "name": t["name"] })).collect())
}

fn hallo(adresse: &str) -> Result<(), String> {
    if adresse.is_empty() {
        return Err(t!("Trag die Adresse von nexpaper ein.").to_string());
    }
    let kein = || Err(t!("Unter dieser Adresse antwortet kein nexpaper.").to_string());
    match nextrans::antwort(nextrans::agent().get(format!("{adresse}/api/app/1/hello")).header("X-Nex-App", nextrans::nex_app()).call()) {
        Ok(a) if a.json["app"] == "nexpaper" => Ok(()),
        Ok(_) => kein(),
        Err(f) if f.status == 404 => kein(),
        Err(f) => Err(fehlertext(&f)),
    }
}

fn abmelden(s: &Server) {
    let _ = s
        .agent
        .delete(s.url("/api/app/1/device"))
        .header("Authorization", &s.auth)
        .header("X-Nex-App", nextrans::nex_app())
        .call();
}

impl qobject::Nexpaper {
    pub fn anmelden(mut self: Pin<&mut Self>, adresse: &QString) {
        let adresse = nextrans::normalisieren(&adresse.to_string());
        let state = nextrans::base64url(&nextrans::zufall(24));
        let verifier = nextrans::base64url(&nextrans::zufall(48));
        self.as_mut().rust_mut().anmeldung = Some((adresse.clone(), state.clone(), verifier.clone()));
        let faden = self.qt_thread();
        thread::spawn(move || {
            let hallo = hallo(&adresse);
            let seite = format!("{adresse}/app-connect?state={state}&challenge={}", nextrans::challenge(&verifier));
            let _ = faden.queue(move |n: Pin<&mut qobject::Nexpaper>| match hallo {
                Ok(()) => n.browser(qs(&seite)),
                Err(text) => n.verbindung(qs(&text)),
            });
        });
    }

    pub fn rueckmeldung(mut self: Pin<&mut Self>, adresse: &QString) {
        let adresse = adresse.to_string();
        let Some((server, state, verifier)) = self.as_mut().rust_mut().anmeldung.take() else {
            self.verbindung(qs(t!(
                "Diese Anmeldung hat nexplorer nicht begonnen. Klick unter Einstellungen › Verbindungen \
                 noch einmal auf „Verbinden“."
            )));
            return;
        };
        if nextrans::parameter(&adresse, "state").as_deref() != Some(state.as_str()) {
            self.verbindung(qs(t!("Die Rückmeldung passt nicht zur Anmeldung. Versuch es noch einmal.")));
            return;
        }
        let Some(code) = nextrans::parameter(&adresse, "code").filter(|_| nextrans::parameter(&adresse, "error").is_none()) else {
            self.verbindung(qs(t!("Im Browser abgebrochen.")));
            return;
        };
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = nextrans::geraet_holen(&server, &code, &verifier).map_err(|f| fehlertext(&f)).and_then(|(schluessel, konto)| {
                merken(&server, &konto, &schluessel)?;
                Ok(konto)
            });
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nexpaper>| match ergebnis {
                Ok(konto) => {
                    n.as_mut().set_adresse(qs(&server));
                    n.as_mut().set_konto(qs(&konto));
                    n.as_mut().set_tresor(0);
                    n.as_mut().set_verbunden(true);
                    n.verbindung(QString::default());
                }
                Err(text) => n.verbindung(qs(&text)),
            });
        });
    }

    pub fn trennen(mut self: Pin<&mut Self>) {
        let adresse = self.adresse().to_string();
        let s = server();
        thread::spawn(move || {
            if let Some(s) = s {
                abmelden(&s);
            }
            schluessel::vergessen(&schluessel_name(&adresse));
        });
        if let Some(d) = speicherort() {
            let _ = std::fs::remove_file(d);
        }
        self.as_mut().set_konto(QString::default());
        self.as_mut().set_tresor(0);
        self.as_mut().set_verbunden(false);
    }

    pub fn tresore_laden(self: Pin<&mut Self>) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            let liste = server().and_then(|s| tresore_lesen(&s).ok()).unwrap_or_default();
            let text = Value::from(liste).to_string();
            let _ = faden.queue(move |n: Pin<&mut qobject::Nexpaper>| n.tresore(qs(&text)));
        });
    }

    pub fn tresor_waehlen(mut self: Pin<&mut Self>, nummer: i32) {
        self.as_mut().set_tresor(nummer);
        let mut z = zugang_lesen();
        if z.is_object() {
            z["tresor"] = json!(nummer);
            let _ = zugang_schreiben(&z);
        }
    }

    pub fn senden(mut self: Pin<&mut Self>, pfade: &QString) {
        if *self.laeuft() {
            let text = t!("Nach nexpaper läuft schon eine Übertragung. Warte, bis sie fertig ist.");
            self.fertig(QString::default(), qs(text));
            return;
        }
        let pfade = nextrans::pfade_lesen(pfade);
        let tresor = *self.tresor();
        let abbruch = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().abbruch = abbruch.clone();
        self.as_mut().set_anteil(0.0);
        self.as_mut().set_laeuft(true);
        wach::halten(wach::Wer::Nexpaper, true);
        let faden = self.qt_thread();
        let (gesendet, zu_ende) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let gesamt: u64 = pfade.iter().filter(|p| passt(p)).filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
        {
            let (faden, gesendet, zu_ende) = (faden.clone(), gesendet.clone(), zu_ende.clone());
            thread::spawn(move || {
                while !zu_ende.load(Ordering::Relaxed) {
                    let anteil = gesendet.load(Ordering::Relaxed) as f64 / gesamt.max(1) as f64;
                    let _ = faden.queue(move |n: Pin<&mut qobject::Nexpaper>| n.set_anteil(anteil.min(1.0)));
                    thread::sleep(Duration::from_millis(200));
                }
            });
        }
        thread::spawn(move || {
            let seit = std::time::Instant::now();
            let (text, fehler) = match server() {
                None => (String::new(), t!("Nicht mit nexpaper verbunden.").to_string()),
                Some(s) => alles_senden(&s, &pfade, tresor, &gesendet, &abbruch),
            };
            zu_ende.store(true, Ordering::Relaxed);
            nextrans::bescheid_geben(t!("Hochladen zu nexpaper"), &fehler, seit);
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nexpaper>| {
                n.as_mut().set_laeuft(false);
                wach::halten(wach::Wer::Nexpaper, false);
                n.fertig(qs(&text), qs(&fehler));
            });
        });
    }

    pub fn abbrechen(self: Pin<&mut Self>) {
        self.rust().abbruch.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// Ein Server, der je Anfrage die nächste Antwort gibt und die Anfragen zurückgibt
    fn server_mit(antworten: Vec<(u16, &'static str)>) -> (Server, thread::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let s = Server::neu(&format!("http://{}", l.local_addr().unwrap()), "geheim");
        let faden = thread::spawn(move || {
            let mut anfragen = Vec::new();
            for (status, text) in antworten {
                let (mut c, _) = l.accept().unwrap();
                c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let (mut alles, mut puffer) = (Vec::new(), [0u8; 4096]);
                // Mit dem Umbruch davor: Auch der Kopf kann auf „0“ enden (die Trennmarke ist zufällig)
                while !alles.ends_with(b"\r\n0\r\n\r\n") {
                    match c.read(&mut puffer) {
                        Ok(n) if n > 0 => alles.extend_from_slice(&puffer[..n]),
                        _ => break,
                    }
                }
                anfragen.push(String::from_utf8_lossy(&alles).into_owned());
                write!(c, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).unwrap();
            }
            anfragen
        });
        (s, faden)
    }

    #[test]
    fn in_den_eingang() {
        let t = tempfile::tempdir().unwrap();
        let datei = |n: &str| {
            let p = t.path().join(n);
            std::fs::write(&p, format!("Inhalt von {n}")).unwrap();
            p
        };
        let (a, b, c, d) = (datei("Rechnung ä.PDF"), datei("schon da.jpg"), datei("zu gross.png"), datei("notiz.txt"));
        let (s, faden) = server_mit(vec![
            (201, r#"{"items":[{"status":"accepted","document":{"id":1},"duplicate":null}]}"#),
            (201, r#"{"items":[{"status":"accepted","document":{"id":2},"duplicate":{"document_id":1}}]}"#),
            (413, r#"{"detail":{"code":"too_large","message":"x"}}"#),
        ]);
        let gesendet = AtomicU64::new(0);
        let (text, fehler) = alles_senden(&s, &[a, d.clone(), b, c], 7, &gesendet, &AtomicBool::new(false));
        assert_eq!(text, "2 Dateien liegen jetzt im Eingang von nexpaper. Eine davon gab es dort schon.");
        assert_eq!(fehler, "„notiz.txt“: nexpaper nimmt nur PDF, Bilder und E-Rechnungen (XML). „zu gross.png“: zu groß für nexpaper.");
        let anfragen = faden.join().unwrap();
        assert!(anfragen[0].starts_with("POST /api/v1/documents?vault_id=7 "), "{}", anfragen[0]);
        assert!(anfragen[0].to_lowercase().contains("authorization: bearer geheim"));
        assert!(anfragen[0].contains("filename=\"Rechnung ä.PDF\"") && anfragen[0].contains("Inhalt von Rechnung ä.PDF"));
        assert_eq!(gesendet.load(Ordering::Relaxed), ["Rechnung ä.PDF", "schon da.jpg", "zu gross.png"].iter().map(|n| 11 + n.len() as u64).sum::<u64>());
        assert!(d.exists());
    }

    #[test]
    fn aufhoeren_wenn_es_keinen_sinn_hat() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.pdf");
        std::fs::write(&p, "a").unwrap();
        // Nur eine Anfrage: Mit einem ungültigen Schlüssel braucht es die zweite nicht
        let (s, faden) = server_mit(vec![(401, r#"{"detail":{"code":"sign_in_required"}}"#)]);
        let (text, fehler) = alles_senden(&s, &[p.clone(), p.clone()], 0, &AtomicU64::new(0), &AtomicBool::new(false));
        assert_eq!(text, "");
        assert!(fehler.contains("kennt dieses Gerät nicht mehr"), "{fehler}");
        assert!(faden.join().unwrap()[0].starts_with("POST /api/v1/documents "));
        let (_, fehler) = alles_senden(&s, &[p], 0, &AtomicU64::new(0), &AtomicBool::new(true));
        assert_eq!(fehler, "Abgebrochen.");
    }

    /// Gegen einen laufenden nexpaper: `NEXPAPER_TESTSERVER=<adresse> NEXPAPER_TESTSITZUNG=<cookie> cargo test -- --ignored gegen_nexpaper`
    #[test]
    #[ignore]
    fn gegen_nexpaper() {
        let adresse = std::env::var("NEXPAPER_TESTSERVER").expect("NEXPAPER_TESTSERVER fehlt");
        let sitzung = std::env::var("NEXPAPER_TESTSITZUNG").expect("NEXPAPER_TESTSITZUNG fehlt");
        hallo(&adresse).unwrap();
        let (state, verifier) = (nextrans::base64url(&nextrans::zufall(24)), nextrans::base64url(&nextrans::zufall(48)));
        // Was die Seite /app-connect beim Klick auf „Verbinden“ schickt
        let j = nextrans::antwort(
            nextrans::agent().post(format!("{adresse}/api/v1/app-connect")).header("Cookie", sitzung.trim()).header("X-Nexpaper-Client", "probe-tab-1")
                .send_json(json!({ "state": state, "challenge": nextrans::challenge(&verifier) })),
        ).unwrap().json;
        let zurueck = j["redirect"].as_str().unwrap();
        assert!(zurueck.starts_with("nexpaper://connected?"), "{zurueck}");
        assert_eq!(nextrans::parameter(zurueck, "state").as_deref(), Some(state.as_str()));
        let (schluessel, konto) = nextrans::geraet_holen(&adresse, &nextrans::parameter(zurueck, "code").unwrap(), &verifier).unwrap();
        assert!(!konto.is_empty());
        let s = Server::neu(&adresse, &schluessel);
        let tresore = tresore_lesen(&s).unwrap();
        assert!(!tresore.is_empty());
        let t = tempfile::tempdir().unwrap();
        let (gut, falsch) = (t.path().join("Rechnung ä \"1\".pdf"), t.path().join("kein.pdf"));
        std::fs::write(&gut, format!("%PDF-1.4\n%{state}\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n")).unwrap();
        std::fs::write(&falsch, "nur Text").unwrap();
        let senden = |p: &[PathBuf], tresor| alles_senden(&s, p, tresor, &AtomicU64::new(0), &AtomicBool::new(false));
        let nummer = tresore[0]["id"].as_i64().unwrap() as i32;
        let (text, fehler) = senden(&[gut.clone(), falsch], nummer);
        assert_eq!(text, "„Rechnung ä \"1\".pdf“ liegt jetzt im Eingang von nexpaper.");
        assert_eq!(fehler, "„kein.pdf“: nexpaper nimmt nur PDF, Bilder und E-Rechnungen (XML).");
        let (text, fehler) = senden(std::slice::from_ref(&gut), 0);
        assert!(text.ends_with("Dieselbe Datei gab es dort schon.") && fehler.is_empty(), "{text} {fehler}");
        assert!(senden(std::slice::from_ref(&gut), 9999).1.starts_with("Den gewählten Tresor"));
        assert!(s.holen("/api/v1/documents").unwrap().to_string().contains("Rechnung ä"));
        abmelden(&s);
        assert!(senden(&[gut], 0).1.contains("kennt dieses Gerät nicht mehr"));
    }
}
