//! Teilen an nextrans: Dateien und Ordner in eine Schublade legen, wie das Widget und nexshot es tun.
//!
//! Verbunden wird einmal unter Einstellungen › Verbindungen, wie die iPhone-Apps es tun: nur die Adresse eingeben,
//! „Verbinden“ öffnet `<adresse>/app-connect?state=…&challenge=…` im Browser, dort meldet man sich an und klickt
//! „Verbinden“; nextrans schickt den Browser zu `nextrans://connected?code=…&state=…`, das öffnet nexplorer (als
//! Programm für diese Adressen eingetragen), und `rueckmeldung` holt mit dem Code und dem PKCE-Verifier einen eigenen
//! Geräteschlüssel (`POST /api/app/1/pairing/code`, Modul nexgeraete). Er erscheint in nextrans unter den Geräten und
//! lässt sich dort trennen. Wahlweise geht auch ein API-Schlüssel (`ntr_…`, Mein Konto › Verbindungen ›
//! API-Schlüssel). Die Adresse und der Name des Kontos stehen in `~/.config/nexplorer/nextrans.json`, der Schlüssel nur
//! im Schlüsselbund des Systems (secret-tool, über stdin). Hochgeladen wird über tus 1.0 (`/api/uploads`) in Stücken,
//! Ordner legt nexplorer vorher an (`POST /api/drawers/{id}/folders`). Alles, was ins Netz geht, läuft in eigenen
//! Threads; die Oberfläche erfährt das Ergebnis über Signale.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use nex_core::schublade::{self, Holschritt, Inhalt, Schublade};
use nex_core::{merk, sprache, t, tf, tn};
use serde_json::{json, Value};

use crate::netzwerk::schluessel;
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
        /// Ein Schlüssel ist eingetragen
        #[qproperty(bool, verbunden)]
        #[qproperty(QString, adresse)]
        /// Der Name des Kontos, für das der Schlüssel gilt
        #[qproperty(QString, konto)]
        /// Der Schlüssel darf Schubladen anlegen („Lesen und schreiben“)
        #[qproperty(bool, darf_anlegen)]
        /// Ein Hochladen läuft
        #[qproperty(bool, laeuft)]
        /// Bytes, die schon angekommen sind, und alle zusammen
        #[qproperty(f64, gesendet)]
        #[qproperty(f64, gesamt)]
        /// Die Datei, die gerade hinausgeht oder hereinkommt
        #[qproperty(QString, datei)]
        /// "hoch" oder "runter", solange etwas läuft
        #[qproperty(QString, richtung)]
        /// Die Schublade, mit der gerade etwas läuft (0: keine)
        #[qproperty(i32, schublade_aktiv)]
        /// Aus der Dateiliste begonnen (nicht aus dem Teilen-Fenster): die Seite zeigt den Fortschritt
        #[qproperty(bool, aus_liste)]
        /// Zählt hoch, wenn sich die Liste der Schubladen geändert hat
        #[qproperty(i32, stand)]
        #[qproperty(bool, liste_laedt)]
        /// Warum die Liste fehlt (nicht erreichbar, Schlüssel ungültig); leer, wenn sie da ist
        #[qproperty(QString, liste_fehler)]
        type Nextrans = super::NextransRust;
    }

    impl cxx_qt::Threading for Nextrans {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Beginnt die Anmeldung im Browser: prüft die Adresse, dann `browser` mit der Seite zum Anmelden
        #[qinvokable]
        fn anmelden(self: Pin<&mut Nextrans>, adresse: &QString);

        /// Die Rückmeldung des Browsers (`nextrans://connected?…`); Antwort über verbindung
        #[qinvokable]
        fn rueckmeldung(self: Pin<&mut Nextrans>, adresse: &QString);

        /// Prüft Adresse und API-Schlüssel und merkt sie sich; Antwort über verbindung
        #[qinvokable]
        fn verbinden(self: Pin<&mut Nextrans>, adresse: &QString, schluessel: &QString);

        /// Vergisst Adresse und Schlüssel
        #[qinvokable]
        fn trennen(self: Pin<&mut Nextrans>);

        /// Holt die Schubladen; Antwort über schubladen
        #[qinvokable]
        fn schubladen_laden(self: Pin<&mut Nextrans>);

        /// Legt eine Schublade an, die nach `tage` Tagen abläuft; Antwort über angelegt
        #[qinvokable]
        fn neue_schublade(self: Pin<&mut Nextrans>, name: &QString, tage: i32);

        /// Legt Dateien und Ordner (JSON-Liste lokaler Pfade) in die Schublade; Fortschritt über die Eigenschaften,
        /// Ende über fertig
        #[qinvokable]
        fn senden(self: Pin<&mut Nextrans>, schublade: i32, pfade: &QString);

        /// Bricht das Hochladen ab; was schon angekommen ist, bleibt
        #[qinvokable]
        fn abbrechen(self: Pin<&mut Nextrans>);

        /// Holt den Link für Gäste (legt ihn an, wenn es keinen gibt); Antwort über gastlink
        #[qinvokable]
        fn gastlink_holen(self: Pin<&mut Nextrans>, schublade: i32);

        /// Die Adresse einer Schublade in der Web-App
        #[qinvokable]
        fn schublade_adresse(self: &Nextrans, schublade: i32) -> QString;

        /// Holt alle Schubladen für die Seitenleiste (auch die geteilten zum Lesen); Ende über stand oder liste_fehler
        #[qinvokable]
        fn liste_laden(self: Pin<&mut Nextrans>);

        /// Die Schubladen der Seitenleiste als JSON-Liste
        #[qinvokable]
        fn liste(self: &Nextrans) -> QString;

        /// Legt Dateien und Ordner (JSON-Liste lokaler Pfade) an einen Ort in einer Schublade (`nextrans:/12/Fotos`)
        #[qinvokable]
        fn senden_nach(self: Pin<&mut Nextrans>, ort: &QString, pfade: &QString);

        /// Lädt Orte einer Schublade (JSON-Liste) herunter, Ordner samt Inhalt. `zweck` "oeffnen": in den
        /// Zwischenspeicher (`ziel` egal); sonst nach `ziel`. Ende über geholt.
        #[qinvokable]
        fn holen(self: Pin<&mut Nextrans>, pfade: &QString, ziel: &QString, zweck: &QString);

        /// Der Ordner für Heruntergeladenes (Downloads)
        #[qinvokable]
        fn downloads(self: &Nextrans) -> QString;

        /// Benennt eine eigene Schublade um; Antwort über geaendert
        #[qinvokable]
        fn schublade_umbenennen(self: Pin<&mut Nextrans>, schublade: i32, name: &QString);

        /// Gibt einer eigenen Schublade `tage` Tage von jetzt an; Antwort über geaendert
        #[qinvokable]
        fn verlaengern(self: Pin<&mut Nextrans>, schublade: i32, tage: i32);

        /// Löscht eine eigene Schublade samt Inhalt, endgültig; Antwort über geaendert
        #[qinvokable]
        fn schublade_loeschen(self: Pin<&mut Nextrans>, schublade: i32);

        /// Die Seite zum Anmelden, im Browser zu öffnen
        #[qsignal]
        fn browser(self: Pin<&mut Nextrans>, adresse: QString);
        /// `fehler` leer: verbunden
        #[qsignal]
        fn verbindung(self: Pin<&mut Nextrans>, fehler: QString);
        /// JSON mit own, shared (nur die, in die man etwas legen darf), longest_days oder fehler
        #[qsignal]
        fn schubladen(self: Pin<&mut Nextrans>, antwort: QString);
        /// JSON der neuen Schublade oder mit fehler
        #[qsignal]
        fn angelegt(self: Pin<&mut Nextrans>, antwort: QString);
        /// `fehler` leer: alles angekommen; `anzahl` Dateien, die angekommen sind
        #[qsignal]
        fn fertig(self: Pin<&mut Nextrans>, fehler: QString, anzahl: i32);
        #[qsignal]
        fn gastlink(self: Pin<&mut Nextrans>, adresse: QString, fehler: QString);
        /// Herunterladen fertig: `fehler` leer, `pfade` die lokalen Pfade (JSON) dessen, was oben lag
        #[qsignal]
        fn geholt(self: Pin<&mut Nextrans>, fehler: QString, zweck: QString, pfade: QString);
        /// Eine Schublade geändert (umbenannt, verlängert, gelöscht); `fehler` leer: geklappt
        #[qsignal]
        fn geaendert(self: Pin<&mut Nextrans>, fehler: QString, schublade: i32);
    }
}

pub struct NextransRust {
    verbunden: bool,
    adresse: QString,
    konto: QString,
    darf_anlegen: bool,
    laeuft: bool,
    gesendet: f64,
    gesamt: f64,
    datei: QString,
    richtung: QString,
    schublade_aktiv: i32,
    aus_liste: bool,
    stand: i32,
    liste_laedt: bool,
    liste_fehler: QString,
    /// Die Schubladen der Seitenleiste
    schubladen: Vec<Schublade>,
    abbruch: Arc<AtomicBool>,
    /// Die begonnene Anmeldung im Browser: Adresse, state, PKCE-Verifier
    anmeldung: Option<(String, String, String)>,
}

impl Default for NextransRust {
    fn default() -> Self {
        let z = zugang_lesen();
        let adresse = z["adresse"].as_str().unwrap_or("").to_string();
        let verbunden = !adresse.is_empty() && schluessel::holen(&schluessel_name(&adresse)).is_some();
        Self {
            verbunden,
            adresse: QString::from(&adresse),
            konto: QString::from(z["konto"].as_str().unwrap_or("")),
            darf_anlegen: matches!(z["recht"].as_str(), Some("write" | "geraet")),
            laeuft: false,
            gesendet: 0.0,
            gesamt: 0.0,
            datei: QString::default(),
            richtung: QString::default(),
            schublade_aktiv: 0,
            aus_liste: false,
            stand: 0,
            liste_laedt: false,
            liste_fehler: QString::default(),
            schubladen: Vec::new(),
            abbruch: Arc::new(AtomicBool::new(false)),
            anmeldung: None,
        }
    }
}

// ---- Zugang ----

fn speicherort() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("nexplorer").join("nextrans.json"))
}

fn zugang_lesen() -> Value {
    speicherort()
        .and_then(|d| std::fs::read_to_string(d).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

fn zugang_schreiben(wert: &Value) -> Result<(), String> {
    let datei = speicherort().ok_or(t!("Kein Ordner für Einstellungen gefunden."))?;
    nex_core::konfigdatei::sichern(&datei, wert).map_err(|e| e.to_string())
}

/// Unter welchem Namen der Schlüssel im Schlüsselbund steht (neben den Passwörtern der Netzlaufwerke)
fn schluessel_name(adresse: &str) -> String {
    format!("nextrans:{adresse}")
}

/// Adresse und Schlüssel, wenn verbunden
fn zugang() -> Option<(String, String)> {
    let adresse = zugang_lesen()["adresse"].as_str()?.to_string();
    let schluessel = schluessel::holen(&schluessel_name(&adresse))?;
    Some((adresse, schluessel.trim().to_string()))
}

/// `nextrans.example.org/` → `https://nextrans.example.org`
pub fn normalisieren(adresse: &str) -> String {
    let a = adresse.trim().trim_end_matches('/');
    if a.is_empty() || a.contains("://") { a.to_string() } else { format!("https://{a}") }
}

// ---- Anmelden im Browser (PKCE wie die iPhone-Apps) ----

/// Zufällige Bytes aus dem Kern
pub fn zufall(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    if let Ok(mut f) = File::open("/dev/urandom") {
        let _ = f.read_exact(&mut b);
    }
    b
}

/// Base64url ohne Auffüllung (state, Verifier, Challenge)
pub fn base64url(daten: &[u8]) -> String {
    base64(daten).trim_end_matches('=').replace('+', "-").replace('/', "_")
}

/// RFC 7636 S256: die Challenge zum Verifier
pub fn challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    base64url(&Sha256::digest(verifier.as_bytes()))
}

/// Ein Wert aus der Anfrage einer Adresse wie `nextrans://connected?code=…&state=…`
pub fn parameter(adresse: &str, name: &str) -> Option<String> {
    let anfrage = adresse.split_once('?')?.1.split('#').next()?;
    anfrage.split('&').find_map(|teil| {
        let (k, v) = teil.split_once('=').unwrap_or((teil, ""));
        (k == name).then(|| prozent_weg(v))
    })
}

fn prozent_weg(text: &str) -> String {
    let b = text.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("x"), 16) {
                    Ok(z) => {
                        aus.push(z);
                        i += 3;
                        continue;
                    }
                    Err(_) => aus.push(b'%'),
                }
            }
            b'+' => aus.push(b' '),
            z => aus.push(z),
        }
        i += 1;
    }
    String::from_utf8_lossy(&aus).into_owned()
}

/// Wie das Gerät in nextrans heißt: „nexplorer auf <Rechner>“
fn geraetename() -> String {
    let rechner = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let rechner = rechner.trim();
    if rechner.is_empty() { "nexplorer".into() } else { tf!("nexplorer auf {}", rechner) }
}

/// Kopf `X-Nex-App`: Programm, Fassung, Gerät und System (für die Geräteliste in nextrans)
pub fn nex_app() -> String {
    format!("nexplorer/{} (PC; Linux)", env!("CARGO_PKG_VERSION"))
}

// ---- Anfragen ----

/// Löst den Code aus dem Browser gegen einen eigenen Geräteschlüssel ein; Schlüssel und Name des Kontos
pub fn geraet_holen(server: &str, code: &str, verifier: &str) -> Result<(String, String), Fehler> {
    let daten = json!({ "code": code, "verifier": verifier, "device_name": geraetename() });
    let a = antwort(agent().post(format!("{server}/api/app/1/pairing/code")).header("X-Nex-App", nex_app()).send_json(&daten))?;
    let schluessel = a.json["token"].as_str().or(a.json["key"].as_str()).unwrap_or("").to_string();
    if schluessel.is_empty() {
        return Err(Fehler::von("no_key"));
    }
    Ok((schluessel, a.json["account"]["name"].as_str().unwrap_or("").to_string()))
}

pub fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .user_agent(concat!("nexplorer/", env!("CARGO_PKG_VERSION")))
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .new_agent()
}

pub struct Antwort {
    ort: Option<String>,
    offset: Option<u64>,
    pub json: Value,
}

/// Eine Ablehnung: der Code von nextrans und die Werte dazu
#[derive(Debug)]
pub struct Fehler {
    pub status: u16,
    pub code: String,
    werte: Value,
}

impl Fehler {
    fn netz() -> Self {
        Self { status: 0, code: "network".into(), werte: Value::Null }
    }
    pub fn von(code: &str) -> Self {
        Self { status: 0, code: code.into(), werte: Value::Null }
    }
}

pub fn antwort(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Antwort, Fehler> {
    let mut r = r.map_err(|_| Fehler::netz())?;
    let status = r.status().as_u16();
    let kopf = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
    let ort = kopf("location");
    let offset = kopf("upload-offset").and_then(|v| v.parse().ok());
    let text = r.body_mut().read_to_string().unwrap_or_default();
    let json = serde_json::from_str(&text).unwrap_or(Value::Null);
    let a = Antwort { ort, offset, json };
    if (200..300).contains(&status) {
        return Ok(a);
    }
    let d = &a.json["detail"];
    let code = d["code"].as_str().unwrap_or(if status == 404 && a.json.is_null() { "not_nextrans" } else { "" });
    Err(Fehler { status, code: code.to_string(), werte: d.clone() })
}

/// Was die Oberfläche zu einer Ablehnung sagt (Wortlaute wie im Widget)
pub fn fehlertext(f: &Fehler) -> String {
    let recht = f.werte["right"].as_str().unwrap_or("");
    let text = match f.code.as_str() {
        "network" => t!("nextrans ist nicht erreichbar."),
        "no_key" => t!("nextrans hat keinen Schlüssel geschickt."),
        "not_nextrans" => t!("Unter dieser Adresse antwortet kein nextrans."),
        "sign_in_required" | "token_invalid" => t!("Der Schlüssel gilt nicht (falsch, abgelaufen oder widerrufen)."),
        "account_blocked" => t!("Dieses Konto ist gesperrt. Wende dich an den Betreiber."),
        "api_off" => t!("Der Betreiber hat die Schnittstelle von nextrans ausgeschaltet."),
        "scope_missing" if recht == "write" => {
            t!("Für eine neue Schublade braucht der Schlüssel „Lesen und schreiben“. Ändere sein Recht in nextrans.")
        }
        "scope_missing" | "key_right" => {
            t!(
                "Zum Hineinlegen braucht der Schlüssel „Lesen und hochladen“ oder „Lesen und schreiben“. \
                 Ändere sein Recht in nextrans."
            )
        }
        "drawer_gone" | "not_found" => t!("Die Schublade gibt es nicht mehr."),
        "drawer_expired" => t!("Diese Schublade ist abgelaufen."),
        "folder_gone" => t!("Den Ordner gibt es nicht mehr."),
        "read_only" => t!("Mit „Lesen“ legst du nichts hinein."),
        "file_too_large" | "too_large" => t!("Eine Datei ist zu groß für nextrans."),
        "room_full" => t!("Das passt nicht mehr in den Platz des Kontos."),
        "server_full" => t!("Auf dem Server ist kein Platz mehr."),
        "expiry_too_far" => {
            let tage = f.werte["days"].as_u64().unwrap_or(90);
            return tn!(
                tage,
                "Eine Schublade läuft hier höchstens 1 Tag.|Eine Schublade läuft hier höchstens {n} Tage."
            );
        }
        "name_invalid" => t!("Dieser Name geht nicht."),
        "name_too_long" => t!("Der Name ist zu lang."),
        "name_empty" => t!("Der Name ist leer."),
        "too_many_attempts" => t!("Zu viele Versuche. Warte einen Moment."),
        "busy" => t!("nextrans ist gerade beschäftigt."),
        "guest_links_off" => t!("Links für Gäste sind auf diesem Server ausgeschaltet."),
        "guest_needs_https" => t!("Links für Gäste gibt nextrans nur, wenn es über https erreichbar ist."),
        "unreadable" => t!("Eine Datei lässt sich nicht lesen."),
        _ if f.status == 401 => t!("Der Schlüssel gilt nicht (falsch, abgelaufen oder widerrufen)."),
        _ if f.status == 403 => t!("Der Schlüssel darf das nicht. Prüf sein Recht in nextrans."),
        _ if f.status > 0 => return tf!("nextrans antwortet mit {}.", f.status),
        _ => t!("Das hat nicht geklappt."),
    };
    text.to_string()
}

pub struct Server {
    adresse: String,
    pub auth: String,
    pub agent: ureq::Agent,
}

impl Server {
    pub fn neu(adresse: &str, schluessel: &str) -> Self {
        Self { adresse: adresse.to_string(), auth: format!("Bearer {schluessel}"), agent: agent() }
    }

    pub fn url(&self, weg: &str) -> String {
        if weg.contains("://") { weg.to_string() } else { format!("{}/{}", self.adresse, weg.trim_start_matches('/')) }
    }

    pub fn holen(&self, weg: &str) -> Result<Value, Fehler> {
        Ok(antwort(self.agent.get(self.url(weg)).header("Authorization", &self.auth).call())?.json)
    }

    fn schicken(&self, weg: &str, daten: &Value) -> Result<Value, Fehler> {
        Ok(antwort(self.agent.post(self.url(weg)).header("Authorization", &self.auth).send_json(daten))?.json)
    }
}

/// Prüft den Schlüssel; der Name des Kontos und sein Recht
fn pruefen(s: &Server) -> Result<(String, String), Fehler> {
    let me = s.holen("/api/auth/me")?;
    let recht = me["right"].as_str().unwrap_or("").to_string();
    if !me.is_object() || me["id"].is_null() {
        return Err(Fehler::von("not_nextrans"));
    }
    if recht != "write" && recht != "upload" {
        return Err(Fehler::von("key_right"));
    }
    let name = me["display_name"].as_str().filter(|n| !n.is_empty()).or(me["name"].as_str()).unwrap_or("");
    Ok((name.to_string(), recht))
}

// ---- Was hinausgeht ----

/// Ein Schritt beim Hochladen: ein Ordner, der angelegt wird, oder eine Datei. `eltern` zeigt auf den Schritt des
/// Ordners, in dem es liegt (None: oben in der Schublade).
#[derive(Debug, PartialEq)]
pub enum Schritt {
    Ordner { name: String, eltern: Option<usize> },
    Datei { pfad: PathBuf, name: String, groesse: u64, eltern: Option<usize> },
}

/// Was aus den gewählten Pfaden hinausgeht: Ordner samt Inhalt (auch leere Ordner), Verknüpfungen auf Dateien als
/// die Datei, Verknüpfungen auf Ordner nicht (sie könnten im Kreis führen).
pub fn planen(pfade: &[PathBuf]) -> Vec<Schritt> {
    fn hinein(p: &Path, eltern: Option<usize>, plan: &mut Vec<Schritt>) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(link) = std::fs::symlink_metadata(p) else { return };
        let Ok(meta) = std::fs::metadata(p) else { return };
        if meta.is_dir() {
            if link.file_type().is_symlink() {
                return;
            }
            plan.push(Schritt::Ordner { name, eltern });
            let hier = plan.len() - 1;
            let Ok(inhalt) = std::fs::read_dir(p) else { return };
            let mut kinder: Vec<PathBuf> = inhalt.flatten().map(|e| e.path()).collect();
            kinder.sort();
            for k in kinder {
                hinein(&k, Some(hier), plan);
            }
        } else if meta.is_file() {
            plan.push(Schritt::Datei { pfad: p.to_path_buf(), name, groesse: meta.len(), eltern });
        }
    }
    let mut plan = Vec::new();
    for p in pfade {
        hinein(p, None, &mut plan);
    }
    plan
}

/// Base64 für die Metadaten von tus
pub fn base64(daten: &[u8]) -> String {
    const Z: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut aus = String::with_capacity(daten.len().div_ceil(3) * 4);
    for stueck in daten.chunks(3) {
        let b = [stueck[0], *stueck.get(1).unwrap_or(&0), *stueck.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= stueck.len() {
                aus.push(Z[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                aus.push('=');
            }
        }
    }
    aus
}

const STUECK: usize = 8 * 1024 * 1024;

struct Stand {
    gesendet: AtomicU64,
}

/// Legt eine Datei über tus hinein; bricht zwischen den Stücken ab, wenn verlangt
#[allow(clippy::too_many_arguments)]
fn datei_senden(
    s: &Server,
    schublade: i32,
    ordner: Option<i64>,
    pfad: &Path,
    name: &str,
    groesse: u64,
    stand: &Stand,
    abbruch: &AtomicBool,
) -> Result<(), Fehler> {
    let mut meta = format!("drawer {},name {}", base64(schublade.to_string().as_bytes()), base64(name.as_bytes()));
    if let Some(o) = ordner {
        meta.push_str(&format!(",folder {}", base64(o.to_string().as_bytes())));
    }
    let a = antwort(
        s.agent
            .post(s.url("/api/uploads"))
            .header("Authorization", &s.auth)
            .header("Tus-Resumable", "1.0.0")
            .header("Upload-Length", groesse.to_string())
            .header("Upload-Metadata", meta)
            .send_empty(),
    )?;
    let ort = a.ort.ok_or_else(|| Fehler::von("internal_error"))?;
    if ort.ends_with("/api/uploads/done") {
        return Ok(());
    }
    let ziel = s.url(&ort);
    let mut datei = File::open(pfad).map_err(|_| Fehler::von("unreadable"))?;
    let mut puffer = vec![0u8; STUECK.min(groesse as usize).max(1)];
    let mut offset = 0u64;
    while offset < groesse {
        if abbruch.load(Ordering::Relaxed) {
            let _ = s.agent.delete(&ziel).header("Authorization", &s.auth).header("Tus-Resumable", "1.0.0").call();
            return Err(Fehler::von("abgebrochen"));
        }
        let n = (groesse - offset).min(puffer.len() as u64) as usize;
        datei.read_exact(&mut puffer[..n]).map_err(|_| Fehler::von("unreadable"))?;
        let a = antwort(
            s.agent
                .patch(&ziel)
                .header("Authorization", &s.auth)
                .header("Tus-Resumable", "1.0.0")
                .header("Upload-Offset", offset.to_string())
                .header("Content-Type", "application/offset+octet-stream")
                .send(&puffer[..n]),
        )?;
        let neu = a.offset.unwrap_or(offset + n as u64);
        stand.gesendet.fetch_add(neu - offset, Ordering::Relaxed);
        offset = neu;
    }
    Ok(())
}

/// Alles hinein; die Zahl der angekommenen Dateien und der erste Fehler
fn alles_senden(
    s: &Server,
    schublade: i32,
    basis: Option<i64>,
    plan: &[Schritt],
    stand: &Stand,
    aktuell: &std::sync::Mutex<String>,
    abbruch: &AtomicBool,
) -> (i32, Option<Fehler>) {
    let mut ordner_ids: Vec<Option<i64>> = Vec::with_capacity(plan.len());
    let mut angekommen = 0;
    for schritt in plan {
        if abbruch.load(Ordering::Relaxed) {
            return (angekommen, Some(Fehler::von("abgebrochen")));
        }
        // Oben liegt es im Basisordner (None: in der Schublade selbst)
        let id = |e: &Option<usize>, ids: &[Option<i64>]| match e {
            Some(i) => ids[*i],
            None => basis,
        };
        match schritt {
            Schritt::Ordner { name, eltern } => {
                let antwort = s.schicken(
                    &format!("/api/drawers/{schublade}/folders"),
                    &json!({ "name": name, "parent_id": id(eltern, &ordner_ids) }),
                );
                match antwort {
                    Ok(o) => ordner_ids.push(o["id"].as_i64()),
                    Err(f) => return (angekommen, Some(f)),
                }
            }
            Schritt::Datei { pfad, name, groesse, eltern } => {
                let ordner = id(eltern, &ordner_ids);
                ordner_ids.push(None);
                if let Ok(mut a) = aktuell.lock() {
                    *a = name.clone();
                }
                if let Err(f) = datei_senden(s, schublade, ordner, pfad, name, *groesse, stand, abbruch) {
                    return (angekommen, Some(f));
                }
                angekommen += 1;
            }
        }
    }
    (angekommen, None)
}

/// Schlüssel in den Schlüsselbund, Adresse und Konto in die Datei. `recht`: write, upload (API-Schlüssel) oder geraet
/// Trennen und gleich wieder verbinden: Das Vergessen des alten Schlüssels darf den neuen nicht treffen
static SCHLUESSELBUND: Mutex<()> = Mutex::new(());

fn merken(adresse: &str, konto: &str, recht: &str, schluessel_text: &str) -> Result<(), String> {
    let _bund = SCHLUESSELBUND.lock().unwrap_or_else(|e| e.into_inner());
    let alt = zugang_lesen()["adresse"].as_str().map(schluessel_name);
    if !schluessel::merken(&schluessel_name(adresse), "nextrans", schluessel_text) {
        return Err(t!("Der Schlüsselbund des Systems nimmt den Schlüssel nicht an (secret-tool).").into());
    }
    // Der Schlüssel zur alten Adresse geht erst, wenn der neue sicher liegt
    if let Some(alt) = alt.filter(|a| *a != schluessel_name(adresse)) {
        schluessel::vergessen(&alt);
    }
    zugang_schreiben(&json!({ "adresse": adresse, "konto": konto, "recht": recht }))
}

fn verbunden_setzen(mut n: Pin<&mut qobject::Nextrans>, adresse: &str, konto: &str, recht: &str) {
    n.as_mut().set_adresse(qs(adresse));
    n.as_mut().set_konto(qs(konto));
    // Ein Gerät darf, was sein Konto darf
    n.as_mut().set_darf_anlegen(recht != "upload");
    n.as_mut().set_verbunden(true);
    n.verbindung(QString::default());
}

fn qs(s: &str) -> QString {
    QString::from(s)
}

/// Hat es lang gedauert und ist nexplorer nicht vorn, meldet es der Desktop (wie bei den Aufträgen)
pub fn bescheid_geben(titel: &str, fehler: &str, seit: std::time::Instant) {
    if seit.elapsed() >= wach::LANG && fehler != t!("Abgebrochen.") && !crate::auftraege::fenster_vorn() {
        let fehler = if fehler.is_empty() { Vec::new() } else { vec![fehler.to_string()] };
        wach::bescheid(&[wach::Fertig { titel: titel.to_string(), fehler }]);
    }
}

impl qobject::Nextrans {
    pub fn verbinden(self: Pin<&mut Self>, adresse: &QString, schluessel_text: &QString) {
        let adresse = normalisieren(&adresse.to_string());
        let schluessel_text = schluessel_text.to_string().trim().to_string();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = if adresse.is_empty() || schluessel_text.is_empty() {
                Err(t!("Trag die Adresse von nextrans und einen API-Schlüssel ein.").to_string())
            } else {
                pruefen(&Server::neu(&adresse, &schluessel_text)).map_err(|f| fehlertext(&f))
            };
            let ergebnis = ergebnis.and_then(|(konto, recht)| {
                merken(&adresse, &konto, &recht, &schluessel_text)?;
                Ok((konto, recht))
            });
            let _ = faden.queue(move |n: Pin<&mut qobject::Nextrans>| match ergebnis {
                Ok((konto, recht)) => verbunden_setzen(n, &adresse, &konto, &recht),
                Err(text) => n.verbindung(qs(&text)),
            });
        });
    }

    pub fn anmelden(mut self: Pin<&mut Self>, adresse: &QString) {
        let adresse = normalisieren(&adresse.to_string());
        let state = base64url(&zufall(24));
        let verifier = base64url(&zufall(48));
        self.as_mut().rust_mut().anmeldung = Some((adresse.clone(), state.clone(), verifier.clone()));
        let faden = self.qt_thread();
        thread::spawn(move || {
            // Erst sehen, ob dort überhaupt nextrans antwortet; sonst öffnete der Browser eine fremde Seite
            let hallo = if adresse.is_empty() {
                Err(t!("Trag die Adresse von nextrans ein.").to_string())
            } else {
                match antwort(agent().get(format!("{adresse}/api/app/1/hello")).header("X-Nex-App", nex_app()).call()) {
                    Ok(a) if a.json["app"] == "nextrans" => Ok(()),
                    Ok(_) => Err(t!("Unter dieser Adresse antwortet kein nextrans.").to_string()),
                    Err(f) if f.status == 404 => Err(t!("Unter dieser Adresse antwortet kein nextrans.").to_string()),
                    Err(f) => Err(fehlertext(&f)),
                }
            };
            let seite = format!("{adresse}/app-connect?state={state}&challenge={}", challenge(&verifier));
            let _ = faden.queue(move |n: Pin<&mut qobject::Nextrans>| match hallo {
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
        if parameter(&adresse, "state").as_deref() != Some(state.as_str()) {
            self.verbindung(qs(t!("Die Rückmeldung passt nicht zur Anmeldung. Versuch es noch einmal.")));
            return;
        }
        if parameter(&adresse, "error").is_some() {
            self.verbindung(qs(t!("Im Browser abgebrochen.")));
            return;
        }
        let Some(code) = parameter(&adresse, "code") else {
            self.verbindung(qs(t!("nextrans hat keinen Code geschickt.")));
            return;
        };
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = geraet_holen(&server, &code, &verifier).map_err(|f| fehlertext(&f)).and_then(|(schluessel, konto)| {
                merken(&server, &konto, "geraet", &schluessel)?;
                Ok(konto)
            });
            let _ = faden.queue(move |n: Pin<&mut qobject::Nextrans>| match ergebnis {
                Ok(konto) => verbunden_setzen(n, &server, &konto, "geraet"),
                Err(text) => n.verbindung(qs(&text)),
            });
        });
    }

    pub fn trennen(mut self: Pin<&mut Self>) {
        let zugang = zugang_lesen();
        let server = zugang["adresse"].as_str().map_or_else(|| self.adresse().to_string(), str::to_string);
        let geraet = zugang["recht"].as_str() == Some("geraet");
        if !server.is_empty() {
            // Der Schlüsselbund kann lange auf sein Passwort warten
            thread::spawn(move || {
                let schluessel = {
                    let _bund = SCHLUESSELBUND.lock().unwrap_or_else(|e| e.into_inner());
                    let name = schluessel_name(&server);
                    let alt = if geraet { schluessel::holen(&name) } else { None };
                    schluessel::vergessen(&name);
                    alt
                };
                // Ein Geräteschlüssel meldet sich in nextrans selbst ab, damit er nicht in der Geräteliste stehen bleibt
                if let Some(schluessel) = schluessel {
                    let _ = agent()
                        .delete(format!("{server}/api/app/1/device"))
                        .header("Authorization", format!("Bearer {}", schluessel.trim()))
                        .header("X-Nex-App", nex_app())
                        .call();
                }
            });
        }
        if let Some(d) = speicherort() {
            let _ = std::fs::remove_file(d);
        }
        self.as_mut().set_konto(QString::default());
        self.as_mut().set_darf_anlegen(false);
        self.as_mut().set_verbunden(false);
    }

    pub fn schubladen_laden(self: Pin<&mut Self>) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            let antwort = match zugang() {
                None => json!({ "fehler": t!("Nicht mit nextrans verbunden.") }),
                Some((adresse, schluessel)) => match Server::neu(&adresse, &schluessel).holen("/api/drawers") {
                    Ok(d) => {
                        let beschreibbar = |liste: &Value| -> Vec<Value> {
                            liste.as_array().into_iter().flatten()
                                .filter(|s| matches!(s["level"].as_str(), Some("owner" | "edit")))
                                .cloned().collect()
                        };
                        json!({ "own": beschreibbar(&d["own"]), "shared": beschreibbar(&d["shared"]),
                                "longest_days": d["limits"]["longest_days"].as_i64().unwrap_or(90) })
                    }
                    Err(f) => json!({ "fehler": fehlertext(&f) }),
                },
            };
            let text = antwort.to_string();
            let _ = faden.queue(move |n: Pin<&mut qobject::Nextrans>| n.schubladen(qs(&text)));
        });
    }

    pub fn neue_schublade(self: Pin<&mut Self>, name: &QString, tage: i32) {
        let name = name.to_string().trim().to_string();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let antwort = match zugang() {
                None => json!({ "fehler": t!("Nicht mit nextrans verbunden.") }),
                Some((adresse, schluessel)) => {
                    // Wie „Neue Schublade“ der App: dieselbe Uhrzeit nach `tage` Tagen, auf die Minute
                    let jetzt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                    let ablauf = (jetzt.as_secs() / 60) * 60 + u64::from(tage.clamp(1, 3650) as u32) * 86_400;
                    let daten = json!({ "name": name, "expires_at": rfc3339(ablauf), "color": "", "icon": "",
                                        "key": schubladen_kennung() });
                    match Server::neu(&adresse, &schluessel).schicken("/api/drawers", &daten) {
                        Ok(d) => d,
                        Err(f) => json!({ "fehler": fehlertext(&f) }),
                    }
                }
            };
            let text = antwort.to_string();
            let _ = faden.queue(move |n: Pin<&mut qobject::Nextrans>| n.angelegt(qs(&text)));
        });
    }

    pub fn senden(self: Pin<&mut Self>, schublade: i32, pfade: &QString) {
        let pfade = pfade_lesen(pfade);
        self.senden_intern(schublade, None, pfade, false);
    }

    pub fn senden_nach(mut self: Pin<&mut Self>, ort: &QString, pfade: &QString) {
        let Some((nummer, weg)) = schublade::zerlegen(Path::new(&ort.to_string())) else { return };
        let pfade = pfade_lesen(pfade);
        if *self.laeuft() {
            self.fertig(qs(sprache::t(BESCHAEFTIGT)), 0);
            return;
        }
        // Der Ordner in der Schublade: aus dem zuletzt gelesenen Inhalt (die Liste zeigt ihn gerade)
        let basis = match inhalt_gemerkt(nummer).map(|i| i.ordner(&weg)) {
            Some(Some(b)) => b,
            _ if weg.is_empty() => None,
            _ => {
                self.fertig(qs(t!("Den Ordner gibt es in der Schublade nicht mehr.")), 0);
                return;
            }
        };
        self.as_mut().set_aus_liste(true);
        self.senden_intern(nummer as i32, basis, pfade, true);
    }

    fn senden_intern(mut self: Pin<&mut Self>, schublade: i32, basis: Option<i64>, pfade: Vec<PathBuf>, aus_liste: bool) {
        if *self.laeuft() {
            return;
        }
        let abbruch = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().abbruch = abbruch.clone();
        self.as_mut().set_aus_liste(aus_liste);
        self.as_mut().set_schublade_aktiv(schublade);
        self.as_mut().set_richtung(qs("hoch"));
        self.as_mut().set_laeuft(true);
        wach::halten(wach::Wer::Nextrans, true);
        let seit = std::time::Instant::now();
        self.as_mut().set_gesendet(0.0);
        self.as_mut().set_gesamt(0.0);
        self.as_mut().set_datei(QString::default());
        let faden = self.qt_thread();
        thread::spawn(move || {
            let Some((adresse, schluessel)) = zugang() else {
                let _ = faden.queue(|mut n: Pin<&mut qobject::Nextrans>| {
                    n.as_mut().set_laeuft(false);
                    wach::halten(wach::Wer::Nextrans, false);
                    n.as_mut().set_richtung(QString::default());
                    n.fertig(qs(t!("Nicht mit nextrans verbunden.")), 0);
                });
                return;
            };
            let plan = planen(&pfade);
            let gesamt: u64 = plan.iter().map(|s| if let Schritt::Datei { groesse, .. } = s { *groesse } else { 0 }).sum();
            let (stand, aktuell, fertig) = fortschritt_zeigen(&faden, gesamt);
            let s = Server::neu(&adresse, &schluessel);
            let (anzahl, fehler) = if plan.is_empty() {
                (0, Some(Fehler::von("unreadable")))
            } else {
                alles_senden(&s, schublade, basis, &plan, &stand, &aktuell, &abbruch)
            };
            fertig.store(true, Ordering::Relaxed);
            let text = match &fehler {
                None => String::new(),
                Some(f) if f.code == "abgebrochen" => t!("Abgebrochen.").to_string(),
                Some(f) => fehlertext(f),
            };
            bescheid_geben(t!("Hochladen in eine Schublade von nextrans"), &text, seit);
            let g = stand.gesendet.load(Ordering::Relaxed) as f64;
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nextrans>| {
                n.as_mut().set_gesamt(gesamt as f64);
                n.as_mut().set_gesendet(g);
                n.as_mut().set_laeuft(false);
                wach::halten(wach::Wer::Nextrans, false);
                n.as_mut().set_richtung(QString::default());
                n.fertig(qs(&text), anzahl);
            });
        });
    }

    pub fn abbrechen(self: Pin<&mut Self>) {
        self.rust().abbruch.store(true, Ordering::Relaxed);
    }

    pub fn gastlink_holen(self: Pin<&mut Self>, schublade: i32) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            let (link, fehler) = match zugang() {
                None => (String::new(), t!("Nicht mit nextrans verbunden.").to_string()),
                Some((adresse, schluessel)) => {
                    let s = Server::neu(&adresse, &schluessel);
                    match s.schicken(&format!("/api/drawers/{schublade}/guest-link/ensure"), &json!({})) {
                        Ok(a) => match a["link"]["url"].as_str() {
                            Some(u) => (s.url(u), String::new()),
                            None if a["allowed"] == false => {
                                (String::new(), t!("Links für Gäste sind auf diesem Server ausgeschaltet.").into())
                            }
                            None => (String::new(), t!("nextrans hat keinen Link geschickt.").into()),
                        },
                        Err(f) => (String::new(), fehlertext(&f)),
                    }
                }
            };
            let _ = faden.queue(move |n: Pin<&mut qobject::Nextrans>| n.gastlink(qs(&link), qs(&fehler)));
        });
    }

    pub fn schublade_adresse(&self, schublade: i32) -> QString {
        qs(&format!("{}/d/{schublade}", self.adresse()))
    }
}

const BESCHAEFTIGT: &str = merk!("Mit nextrans läuft schon eine Übertragung. Warte, bis sie fertig ist.");

pub fn pfade_lesen(pfade: &QString) -> Vec<PathBuf> {
    serde_json::from_str::<Vec<String>>(&pfade.to_string()).unwrap_or_default().iter().map(|p| nex_core::eintrag::aus_kennung(p)).collect()
}

/// Zeigt den Fortschritt fünfmal in der Sekunde, bis `fertig` gesetzt ist
fn fortschritt_zeigen(
    faden: &cxx_qt::CxxQtThread<qobject::Nextrans>,
    gesamt: u64,
) -> (Arc<Stand>, Arc<std::sync::Mutex<String>>, Arc<AtomicBool>) {
    let stand = Arc::new(Stand { gesendet: AtomicU64::new(0) });
    let aktuell = Arc::new(std::sync::Mutex::new(String::new()));
    let fertig = Arc::new(AtomicBool::new(false));
    let (s, a, f, faden) = (stand.clone(), aktuell.clone(), fertig.clone(), faden.clone());
    thread::spawn(move || {
        while !f.load(Ordering::Relaxed) {
            let g = s.gesendet.load(Ordering::Relaxed) as f64;
            let d = a.lock().map(|a| a.clone()).unwrap_or_default();
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nextrans>| {
                if *n.laeuft() {
                    n.as_mut().set_gesamt(gesamt as f64);
                    n.as_mut().set_gesendet(g);
                    n.as_mut().set_datei(qs(&d));
                }
            });
            thread::sleep(Duration::from_millis(200));
        }
    });
    (stand, aktuell, fertig)
}

// ---- Schubladen als Orte (Seitenleiste und Dateiliste) ----

/// Für Listen und kleine Änderungen: nach 20 Sekunden ohne Antwort aufgeben, statt die Liste hängen zu lassen
fn agent_kurz() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("nexplorer/", env!("CARGO_PKG_VERSION")))
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .new_agent()
}

fn server_kurz() -> Result<Server, String> {
    let (adresse, schluessel) = zugang().ok_or(t!("Nicht mit nextrans verbunden."))?;
    let mut s = Server::neu(&adresse, &schluessel);
    s.agent = agent_kurz();
    Ok(s)
}

/// Der zuletzt gelesene Inhalt je Schublade: die Liste zeigt ihn, Öffnen und Hochladen finden darin die Nummern
static INHALTE: std::sync::Mutex<Vec<(i64, Arc<Inhalt>)>> = std::sync::Mutex::new(Vec::new());

pub fn inhalt_gemerkt(nummer: i64) -> Option<Arc<Inhalt>> {
    INHALTE.lock().ok()?.iter().find(|(n, _)| *n == nummer).map(|(_, i)| i.clone())
}

/// Liest eine Schublade ganz (eine Anfrage) und merkt sie sich
pub fn inhalt_holen(nummer: i64) -> Result<Arc<Inhalt>, String> {
    let s = server_kurz()?;
    let antwort = s.holen(&format!("/api/drawers/{nummer}")).map_err(|f| fehlertext(&f))?;
    let inhalt = Arc::new(Inhalt::aus_json(&antwort));
    if let Ok(mut g) = INHALTE.lock() {
        g.retain(|(n, _)| *n != nummer);
        g.insert(0, (nummer, inhalt.clone()));
        g.truncate(20);
    }
    Ok(inhalt)
}

/// Ein neuer Ordner in der Schublade
pub fn ordner_anlegen(nummer: i64, eltern: Option<i64>, name: &str) -> Result<(), String> {
    server_kurz()?
        .schicken(&format!("/api/drawers/{nummer}/folders"), &json!({ "name": name, "parent_id": eltern }))
        .map(|_| ())
        .map_err(|f| fehlertext(&f))
}

/// Eine Datei oder einen Ordner der Schublade umbenennen
pub fn eintrag_umbenennen(nummer: i64, eintrag: i64, name: &str) -> Result<(), String> {
    let s = server_kurz()?;
    let r = s.agent.patch(s.url(&format!("/api/drawers/{nummer}/entries/{eintrag}")))
        .header("Authorization", &s.auth)
        .send_json(json!({ "name": name }));
    antwort(r).map(|_| ()).map_err(|f| fehlertext(&f))
}

/// Dateien und Ordner der Schublade löschen, endgültig (nextrans hat keinen Papierkorb)
pub fn eintraege_loeschen(nummer: i64, ids: &[i64]) -> Result<u64, String> {
    server_kurz()?
        .schicken(&format!("/api/drawers/{nummer}/entries/delete"), &json!({ "ids": ids }))
        .map(|a| a["deleted"].as_u64().unwrap_or(0))
        .map_err(|f| fehlertext(&f))
}

/// Holt eine Datei nach `ziel` (erst unter einem Namen mit `.teil`, dann umbenannt)
fn datei_holen(s: &Server, nummer: i64, ziel: &Path, stand: &Stand, abbruch: &AtomicBool) -> Result<(), Fehler> {
    use std::io::Write;
    let r = s.agent.get(s.url(&format!("/api/downloads/entries/{nummer}"))).header("Authorization", &s.auth).call()
        .map_err(|_| Fehler::netz())?;
    if !r.status().is_success() {
        return antwort(Ok(r)).map(|_| ());
    }
    let name = ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let teil = ziel.with_file_name(format!(".{name}.teil"));
    let ergebnis = (|| {
        let mut aus = File::create(&teil).map_err(|_| Fehler::von("not_writable"))?;
        let mut leser = r.into_body().into_reader();
        let mut puffer = vec![0u8; 256 * 1024];
        loop {
            if abbruch.load(Ordering::Relaxed) {
                return Err(Fehler::von("abgebrochen"));
            }
            let n = leser.read(&mut puffer).map_err(|_| Fehler::netz())?;
            if n == 0 {
                break;
            }
            aus.write_all(&puffer[..n]).map_err(|_| Fehler::von("not_writable"))?;
            stand.gesendet.fetch_add(n as u64, Ordering::Relaxed);
        }
        aus.flush().map_err(|_| Fehler::von("not_writable"))?;
        std::fs::rename(&teil, ziel).map_err(|_| Fehler::von("not_writable"))
    })();
    if ergebnis.is_err() {
        let _ = std::fs::remove_file(&teil);
    }
    ergebnis
}

/// Alles aus `plan` nach `ziel`; was oben lag (lokale Pfade) und der erste Fehler. Oben vorhandene Namen bekommen
/// „(2)“; darunter liegt alles im frisch angelegten Ordner.
fn alles_holen(
    s: &Server,
    plan: &[Holschritt],
    ziel: &Path,
    stand: &Stand,
    aktuell: &std::sync::Mutex<String>,
    abbruch: &AtomicBool,
) -> (Vec<PathBuf>, Option<Fehler>) {
    let mut oben: Vec<PathBuf> = Vec::new();
    // Der Name, unter dem ein oberer Eintrag tatsächlich landet
    let mut umbenannt: Vec<(PathBuf, PathBuf)> = Vec::new();
    let wohin = |weg: &Path, umbenannt: &mut Vec<(PathBuf, PathBuf)>, oben: &mut Vec<PathBuf>| -> PathBuf {
        let mut teile = weg.components();
        let erster = PathBuf::from(teile.next().map(|c| c.as_os_str()).unwrap_or_default());
        let rest: PathBuf = teile.collect();
        if rest.as_os_str().is_empty() {
            let frei = schublade::freier_name(ziel, &erster.to_string_lossy());
            umbenannt.push((erster, frei.clone()));
            oben.push(frei.clone());
            return frei;
        }
        let basis = umbenannt.iter().rev().find(|(e, _)| *e == erster).map(|(_, f)| f.clone()).unwrap_or_else(|| ziel.join(&erster));
        basis.join(rest)
    };
    if std::fs::create_dir_all(ziel).is_err() {
        return (oben, Some(Fehler::von("not_writable")));
    }
    for schritt in plan {
        if abbruch.load(Ordering::Relaxed) {
            return (oben, Some(Fehler::von("abgebrochen")));
        }
        match schritt {
            Holschritt::Ordner { weg } => {
                let p = wohin(weg, &mut umbenannt, &mut oben);
                if std::fs::create_dir_all(&p).is_err() {
                    return (oben, Some(Fehler::von("not_writable")));
                }
            }
            Holschritt::Datei { nummer, weg, .. } => {
                let p = wohin(weg, &mut umbenannt, &mut oben);
                if let Ok(mut a) = aktuell.lock() {
                    *a = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                }
                if let Err(f) = datei_holen(s, *nummer, &p, stand, abbruch) {
                    return (oben, Some(f));
                }
            }
        }
    }
    (oben, None)
}

impl qobject::Nextrans {
    pub fn liste_laden(mut self: Pin<&mut Self>) {
        if !*self.verbunden() {
            self.as_mut().rust_mut().schubladen.clear();
            self.as_mut().set_liste_fehler(QString::default());
            let n = *self.stand() + 1;
            self.set_stand(n);
            return;
        }
        if *self.liste_laedt() {
            return;
        }
        self.as_mut().set_liste_laedt(true);
        let faden = self.qt_thread();
        thread::spawn(move || {
            let ergebnis = server_kurz().and_then(|s| s.holen("/api/drawers").map_err(|f| fehlertext(&f)));
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nextrans>| {
                n.as_mut().set_liste_laedt(false);
                match ergebnis {
                    Ok(a) => {
                        n.as_mut().rust_mut().schubladen = schublade::schubladen_lesen(&a);
                        n.as_mut().set_liste_fehler(QString::default());
                    }
                    // Was schon da war, bleibt stehen; die Seitenleiste sagt, dass es nicht aktuell ist
                    Err(text) => n.as_mut().set_liste_fehler(qs(&text)),
                }
                let stand = *n.stand() + 1;
                n.set_stand(stand);
            });
        });
    }

    pub fn liste(&self) -> QString {
        let jetzt = std::time::SystemTime::now();
        let liste: Vec<Value> = self.schubladen.iter().map(|s| s.als_json(jetzt)).collect();
        qs(&Value::Array(liste).to_string())
    }

    pub fn downloads(&self) -> QString {
        let ort = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
        qs(&ort.to_string_lossy())
    }

    pub fn holen(mut self: Pin<&mut Self>, pfade: &QString, ziel: &QString, zweck: &QString) {
        let zweck = zweck.to_string();
        let pfade = pfade_lesen(pfade);
        if *self.laeuft() {
            self.geholt(qs(sprache::t(BESCHAEFTIGT)), qs(&zweck), qs("[]"));
            return;
        }
        let Some((nummer, _)) = pfade.first().and_then(|p| schublade::zerlegen(p)) else { return };
        let Some(inhalt) = inhalt_gemerkt(nummer) else {
            self.geholt(qs(t!("Die Schublade ist noch nicht gelesen.")), qs(&zweck), qs("[]"));
            return;
        };
        let plan = inhalt.holplan(&pfade);
        if plan.is_empty() {
            self.geholt(qs(t!("Das liegt nicht (mehr) auf dem Server.")), qs(&zweck), qs("[]"));
            return;
        }
        // Zum Öffnen: je Datei und Stand ein eigener Ordner im Zwischenspeicher; schon da, wird nichts geholt.
        // Was einen Tag nicht gebraucht wurde, kommt weg.
        let oeffnen = zweck == "oeffnen";
        if oeffnen {
            nex_core::archivordner::aufraeumen(&schublade::ablage_wurzel(), Duration::from_secs(86_400));
            let einzeln: Vec<PathBuf> = pfade.iter()
                .filter_map(|p| inhalt.finden(&schublade::zerlegen(p)?.1))
                .filter(|p| !p.ordner)
                .map(|p| schublade::ablage(&schublade::ablage_wurzel(), p))
                .collect();
            let alle_da = einzeln.len() == pfade.len()
                && einzeln.iter().zip(&plan).all(|(e, s)| matches!(s, Holschritt::Datei { groesse, .. }
                    if std::fs::metadata(e).is_ok_and(|m| m.len() == *groesse)));
            if alle_da {
                let liste = serde_json::to_string(&einzeln.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()).unwrap_or_default();
                self.geholt(QString::default(), qs(&zweck), qs(&liste));
                return;
            }
        }
        let gesamt: u64 = plan.iter().map(|s| if let Holschritt::Datei { groesse, .. } = s { *groesse } else { 0 }).sum();
        let abbruch = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().abbruch = abbruch.clone();
        self.as_mut().set_aus_liste(true);
        self.as_mut().set_schublade_aktiv(nummer as i32);
        self.as_mut().set_richtung(qs("runter"));
        self.as_mut().set_laeuft(true);
        wach::halten(wach::Wer::Nextrans, true);
        let seit = std::time::Instant::now();
        self.as_mut().set_gesendet(0.0);
        self.as_mut().set_gesamt(gesamt as f64);
        self.as_mut().set_datei(QString::default());
        let ziel = PathBuf::from(ziel.to_string());
        let faden = self.qt_thread();
        thread::spawn(move || {
            let (stand, aktuell, fertig) = fortschritt_zeigen(&faden, gesamt);
            let (geholt, fehler) = match zugang() {
                None => (Vec::new(), Some(Fehler::von("nicht_verbunden"))),
                Some((adresse, schluessel)) => {
                    let s = Server::neu(&adresse, &schluessel);
                    if oeffnen {
                        // Jede Datei in ihren eigenen Ordner
                        let mut geholt = Vec::new();
                        let mut fehler = None;
                        for schritt in &plan {
                            let Holschritt::Datei { nummer, .. } = schritt else { continue };
                            let Some(p) = inhalt.nach_nummer(*nummer) else { continue };
                            let ort = schublade::ablage(&schublade::ablage_wurzel(), p);
                            if let Ok(mut a) = aktuell.lock() {
                                *a = p.name.clone();
                            }
                            let _ = ort.parent().map(std::fs::create_dir_all);
                            match datei_holen(&s, *nummer, &ort, &stand, &abbruch) {
                                Ok(()) => {
                                    // Schreibgeschützt: Ein Programm warnt dann, dass Änderungen nicht zurückgehen
                                    use std::os::unix::fs::PermissionsExt;
                                    let _ = std::fs::set_permissions(&ort, std::fs::Permissions::from_mode(0o444));
                                    geholt.push(ort)
                                }
                                Err(f) => {
                                    fehler = Some(f);
                                    break;
                                }
                            }
                        }
                        (geholt, fehler)
                    } else {
                        alles_holen(&s, &plan, &ziel, &stand, &aktuell, &abbruch)
                    }
                }
            };
            fertig.store(true, Ordering::Relaxed);
            let text = match &fehler {
                None => String::new(),
                Some(f) if f.code == "abgebrochen" => t!("Abgebrochen.").to_string(),
                Some(f) if f.code == "nicht_verbunden" => t!("Nicht mit nextrans verbunden.").to_string(),
                Some(f) if f.code == "not_writable" => t!("Am Ziel lässt sich nichts schreiben.").to_string(),
                Some(f) => fehlertext(f),
            };
            bescheid_geben(t!("Herunterladen aus einer Schublade von nextrans"), &text, seit);
            let liste = serde_json::to_string(&geholt.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>()).unwrap_or_default();
            let g = stand.gesendet.load(Ordering::Relaxed) as f64;
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nextrans>| {
                n.as_mut().set_gesendet(g);
                n.as_mut().set_laeuft(false);
                wach::halten(wach::Wer::Nextrans, false);
                n.as_mut().set_richtung(QString::default());
                n.geholt(qs(&text), qs(&zweck), qs(&liste));
            });
        });
    }

    /// Eine Änderung an einer Schublade im Hintergrund; danach die Liste neu
    fn aendern(self: Pin<&mut Self>, schublade: i32, tun: impl FnOnce(&Server) -> Result<(), Fehler> + Send + 'static) {
        let faden = self.qt_thread();
        thread::spawn(move || {
            let text = match server_kurz() {
                Ok(s) => tun(&s).err().map(|f| fehlertext(&f)).unwrap_or_default(),
                Err(t) => t,
            };
            let _ = faden.queue(move |mut n: Pin<&mut qobject::Nextrans>| {
                n.as_mut().geaendert(qs(&text), schublade);
                n.liste_laden();
            });
        });
    }

    pub fn schublade_umbenennen(self: Pin<&mut Self>, schublade: i32, name: &QString) {
        let name = name.to_string().trim().to_string();
        self.aendern(schublade, move |s| {
            antwort(s.agent.patch(s.url(&format!("/api/drawers/{schublade}"))).header("Authorization", &s.auth)
                .send_json(json!({ "name": name }))).map(|_| ())
        });
    }

    pub fn verlaengern(self: Pin<&mut Self>, schublade: i32, tage: i32) {
        self.aendern(schublade, move |s| {
            let jetzt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            let ablauf = (jetzt.as_secs() / 60) * 60 + u64::from(tage.clamp(1, 3650) as u32) * 86_400;
            s.schicken(&format!("/api/drawers/{schublade}/extend"), &json!({ "expires_at": rfc3339(ablauf) })).map(|_| ())
        });
    }

    pub fn schublade_loeschen(self: Pin<&mut Self>, schublade: i32) {
        self.aendern(schublade, move |s| {
            antwort(s.agent.delete(s.url(&format!("/api/drawers/{schublade}"))).header("Authorization", &s.auth).call())
                .map(|_| ())
        });
    }
}

/// Eine zufällige Kennung für eine neue Schublade (wie die App: 24 Hexzeichen)
fn schubladen_kennung() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut aus = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i ^ std::time::SystemTime::now().elapsed().map(|d| d.as_nanos() as u64).unwrap_or(i));
        aus.push_str(&format!("{:016x}", h.finish()));
    }
    aus.truncate(24);
    aus
}

/// Sekunden seit 1970 als RFC 3339 in UTC
pub fn rfc3339(sekunden: u64) -> String {
    let tage = (sekunden / 86_400) as i64;
    let rest = sekunden % 86_400;
    // Tage seit 1970 → Datum (Howard Hinnant)
    let z = tage + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let tag = doy - (153 * mp + 2) / 5 + 1;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    let jahr = yoe + era * 400 + i64::from(monat <= 2);
    format!("{jahr:04}-{monat:02}-{tag:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_wie_ueblich() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("Äpfel 7.txt".as_bytes()), "w4RwZmVsIDcudHh0");
    }

    #[test]
    fn anmeldung_im_browser() {
        // RFC 7636, Anhang B
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let v = base64url(&zufall(48));
        assert_eq!(v.len(), 64);
        assert!(v.chars().all(|z| z.is_ascii_alphanumeric() || z == '-' || z == '_'));
        let r = "nextrans://connected?code=a%2Bb%3D&state=xyz_-1";
        assert_eq!(parameter(r, "code").as_deref(), Some("a+b="));
        assert_eq!(parameter(r, "state").as_deref(), Some("xyz_-1"));
        assert_eq!(parameter(r, "error"), None);
        assert_eq!(parameter("nextrans://connected?error=cancelled&state=s", "error").as_deref(), Some("cancelled"));
        assert_eq!(parameter("nextrans://connected?code=%4", "code").as_deref(), Some("%4"));
    }

    #[test]
    fn adressen_und_zeiten() {
        assert_eq!(normalisieren(" nextrans.example.org/ "), "https://nextrans.example.org");
        assert_eq!(normalisieren("http://127.0.0.1:8799"), "http://127.0.0.1:8799");
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_798_187_400), "2026-12-25T08:30:00Z");
        assert_eq!(schubladen_kennung().len(), 24);
    }

    #[test]
    fn ordner_samt_inhalt_und_leeren_ordnern() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("Urlaub");
        std::fs::create_dir_all(a.join("Tag 1")).unwrap();
        std::fs::create_dir_all(a.join("leer")).unwrap();
        std::fs::write(a.join("Tag 1/b.jpg"), b"12345").unwrap();
        std::fs::write(t.path().join("brief.txt"), b"hallo").unwrap();
        std::os::unix::fs::symlink(&a, t.path().join("schleife")).unwrap();
        let plan = planen(&[a.clone(), t.path().join("brief.txt"), t.path().join("schleife")]);
        assert_eq!(plan, vec![
            Schritt::Ordner { name: "Urlaub".into(), eltern: None },
            Schritt::Ordner { name: "Tag 1".into(), eltern: Some(0) },
            Schritt::Datei { pfad: a.join("Tag 1/b.jpg"), name: "b.jpg".into(), groesse: 5, eltern: Some(1) },
            Schritt::Ordner { name: "leer".into(), eltern: Some(0) },
            Schritt::Datei { pfad: t.path().join("brief.txt"), name: "brief.txt".into(), groesse: 5, eltern: None },
        ]);
    }

    /// Gegen einen laufenden nextrans: `NEXTRANS_TESTSERVER=<adresse> <schlüssel> cargo test -- --ignored gegen_nextrans`
    #[test]
    #[ignore]
    fn gegen_nextrans() {
        let server = std::env::var("NEXTRANS_TESTSERVER").expect("NEXTRANS_TESTSERVER fehlt");
        let (adresse, schluessel) = server.split_once(' ').unwrap();
        let s = Server::neu(&normalisieren(adresse), schluessel);
        let (konto, recht) = pruefen(&s).unwrap();
        assert!(!konto.is_empty() && recht == "write", "{konto} {recht}");
        assert_eq!(pruefen(&Server::neu(&normalisieren(adresse), "ntr_falsch")).unwrap_err().status, 401);
        let jetzt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let neu = s.schicken("/api/drawers", &json!({ "name": "Probe nexplorer", "expires_at": rfc3339(jetzt / 60 * 60
                             + 7 * 86_400), "color": "", "icon": "", "key": schubladen_kennung() })).unwrap();
        let id = neu["id"].as_i64().unwrap() as i32;
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("Urlaub");
        std::fs::create_dir_all(a.join("leer")).unwrap();
        let gross: Vec<u8> = (0..(STUECK + 12_345)).map(|i| (i % 251) as u8).collect();
        std::fs::write(a.join("gross.bin"), &gross).unwrap();
        std::fs::write(t.path().join("Äpfel.txt"), b"").unwrap();
        let plan = planen(&[a, t.path().join("Äpfel.txt")]);
        let stand = Stand { gesendet: AtomicU64::new(0) };
        let (n, f) = alles_senden(&s, id, None, &plan, &stand, &std::sync::Mutex::new(String::new()), &AtomicBool::new(false));
        assert!(f.is_none(), "{f:?}");
        assert_eq!(n, 2);
        assert_eq!(stand.gesendet.load(Ordering::Relaxed), gross.len() as u64);
        let inhalt = s.holen(&format!("/api/drawers/{id}")).unwrap();
        let namen: Vec<&str> = inhalt["entries"].as_array().unwrap().iter().filter_map(|e| e["name"].as_str()).collect();
        assert!(namen.contains(&"Äpfel.txt"), "{inhalt}");
        let ordner = inhalt["folders"].as_array().map(|o| o.len()).unwrap_or(0);
        println!("Einträge: {namen:?}, Ordner: {ordner}");
        for e in inhalt["entries"].as_array().unwrap() {
            println!("  {} {} {} {}", e["id"], e["name"], e["parent_id"], e["kind"]);
        }
        // In einen Ordner der Schublade legen, wie Strg+V in nextrans:/<id>/Urlaub
        let urlaub = Inhalt::aus_json(&inhalt).ordner(&["Urlaub".into()]).flatten().expect("Ordner Urlaub");
        std::fs::write(t.path().join("Nachtrag.txt"), b"spaeter").unwrap();
        let (n, f) = alles_senden(&s, id, Some(urlaub), &planen(&[t.path().join("Nachtrag.txt")]), &stand,
                                  &std::sync::Mutex::new(String::new()), &AtomicBool::new(false));
        assert_eq!((n, f.map(|f| f.code)), (1, None));
        let inhalt = Inhalt::aus_json(&s.holen(&format!("/api/drawers/{id}")).unwrap());
        assert!(inhalt.finden(&["Urlaub".into(), "Nachtrag.txt".into()]).is_some());
        // Herunterladen, auch zweimal: das zweite Mal unter „Urlaub (2)“, die Bytes wie hochgeladen
        let ziel = t.path().join("geholt");
        let plan_holen = inhalt.holplan(&[schublade::pfad(id as i64, &["Urlaub".into()])]);
        for _ in 0..2 {
            let (oben, f) = alles_holen(&s, &plan_holen, &ziel, &stand, &std::sync::Mutex::new(String::new()),
                                        &AtomicBool::new(false));
            assert!(f.is_none(), "{f:?}");
            assert_eq!(oben.len(), 1);
        }
        assert_eq!(std::fs::read(ziel.join("Urlaub/gross.bin")).unwrap(), gross);
        assert_eq!(std::fs::read(ziel.join("Urlaub (2)/Nachtrag.txt")).unwrap(), b"spaeter");
        assert!(ziel.join("Urlaub/leer").is_dir());
        // Umbenennen und Löschen über die Wege, die die Liste nimmt
        let nachtrag = inhalt.finden(&["Urlaub".into(), "Nachtrag.txt".into()]).unwrap().nummer;
        s.schicken(&format!("/api/drawers/{id}/entries/delete"), &json!({ "ids": [nachtrag] })).unwrap();
        let inhalt = Inhalt::aus_json(&s.holen(&format!("/api/drawers/{id}")).unwrap());
        assert!(inhalt.finden(&["Urlaub".into(), "Nachtrag.txt".into()]).is_none());
        // Abbrechen vor dem ersten Stück: nichts kommt an
        let (n, f) = alles_senden(&s, id, None, &plan[2..3], &stand, &std::sync::Mutex::new(String::new()), &AtomicBool::new(true));
        assert_eq!((n, f.map(|f| f.code)), (0, Some("abgebrochen".into())));
        let link = s.schicken(&format!("/api/drawers/{id}/guest-link/ensure"), &json!({}));
        println!("Gast-Link: {:?}", link.map_err(|f| (f.status, f.code.clone(), fehlertext(&f))));
    }

    /// Die Anmeldung im Browser gegen einen laufenden nextrans; die Sitzung des Browsers kommt aus
    /// `NEXTRANS_TESTSITZUNG` (Cookie), Adresse wie bei `gegen_nextrans`
    #[test]
    #[ignore]
    fn anmeldung_gegen_nextrans() {
        let server = std::env::var("NEXTRANS_TESTSERVER").expect("NEXTRANS_TESTSERVER fehlt");
        let adresse = normalisieren(server.split(' ').next().unwrap());
        let sitzung = std::env::var("NEXTRANS_TESTSITZUNG").expect("NEXTRANS_TESTSITZUNG fehlt");
        let hallo = antwort(agent().get(format!("{adresse}/api/app/1/hello")).call()).unwrap();
        assert_eq!(hallo.json["app"], "nextrans");
        let state = base64url(&zufall(24));
        let verifier = base64url(&zufall(48));
        // Was die Seite /app-connect beim Klick auf „Verbinden“ schickt
        let bestaetigt = antwort(
            agent().post(format!("{adresse}/api/app-connect")).header("Cookie", sitzung.trim())
                .header("X-Nextrans-Client", "probe-tab-1")
                .send_json(json!({ "state": state, "challenge": challenge(&verifier) })),
        ).unwrap();
        let zurueck = bestaetigt.json["redirect"].as_str().unwrap().to_string();
        assert!(zurueck.starts_with("nextrans://connected?"), "{zurueck}");
        assert_eq!(parameter(&zurueck, "state").as_deref(), Some(state.as_str()));
        let code = parameter(&zurueck, "code").unwrap();
        // Ein falscher Verifier bekommt nichts, und der Code gilt danach trotzdem nur einmal
        assert!(geraet_holen(&adresse, &code, &base64url(&zufall(48))).is_err());
        let bestaetigt = antwort(
            agent().post(format!("{adresse}/api/app-connect")).header("Cookie", sitzung.trim())
                .header("X-Nextrans-Client", "probe-tab-1")
                .send_json(json!({ "state": state, "challenge": challenge(&verifier) })),
        ).unwrap();
        let code = parameter(bestaetigt.json["redirect"].as_str().unwrap(), "code").unwrap();
        let (schluessel, konto) = geraet_holen(&adresse, &code, &verifier).unwrap();
        assert!(!konto.is_empty());
        assert!(geraet_holen(&adresse, &code, &verifier).is_err(), "ein Code zweimal");
        // Mit dem Geräteschlüssel: Schubladen sehen, anlegen, hineinlegen
        let s = Server::neu(&adresse, &schluessel);
        assert!(s.holen("/api/drawers").unwrap()["own"].is_array());
        let jetzt = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let neu = s.schicken("/api/drawers", &json!({ "name": "Vom Gerät", "expires_at": rfc3339(jetzt / 60 * 60
                             + 86_400), "color": "", "icon": "", "key": schubladen_kennung() })).unwrap();
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a.txt"), b"hallo").unwrap();
        let plan = planen(&[t.path().join("a.txt")]);
        let (n, f) = alles_senden(&s, neu["id"].as_i64().unwrap() as i32, None, &plan, &Stand { gesendet: AtomicU64::new(0) },
                                  &std::sync::Mutex::new(String::new()), &AtomicBool::new(false));
        assert_eq!((n, f.is_none()), (1, true));
        // Trennen: das Gerät meldet sich selbst ab, danach gilt der Schlüssel nicht mehr
        let weg = agent().delete(format!("{adresse}/api/app/1/device")).header("Authorization", format!("Bearer {schluessel}"))
            .header("X-Nex-App", nex_app()).call().unwrap();
        assert!(weg.status().is_success(), "{}", weg.status());
        assert_eq!(s.holen("/api/drawers").unwrap_err().status, 401);
    }

    #[test]
    fn ablehnungen_in_worten() {
        let f = |status, code: &str, werte| fehlertext(&Fehler { status, code: code.into(), werte });
        assert!(f(403, "scope_missing", json!({"right": "write"})).contains("Lesen und schreiben"));
        assert!(f(403, "scope_missing", json!({"right": "upload"})).contains("Lesen und hochladen"));
        assert_eq!(f(400, "expiry_too_far", json!({"days": 30})), "Eine Schublade läuft hier höchstens 30 Tage.");
        assert_eq!(f(502, "", Value::Null), "nextrans antwortet mit 502.");
    }
}
