//! PDF-Fenster (PdfFenster.qml): Dateien aufmachen, Fotos zu Seiten machen, das Umgestellte als Auftrag speichern. Die
//! Seiten selbst zeigt QtQuick.Pdf, umgebaut wird mit qpdf (nex-core/src/pdf.rs).

use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;
use std::thread;

use cxx_qt::Threading;
use cxx_qt_lib::{QString, QStringList};
use nex_core::dateiop::Steuerung;
use nex_core::eintrag::{aus_kennung, kennung};
use nex_core::pdf::{self, Plan, Quelle, Seite};
use nex_core::adresse;
use nex_core::{sprache, t};
use serde_json::{json, Value};

use crate::auftraege::{self, Arbeit, Fertig};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("bild.h");
        fn nex_bild_als_pdf(quelle: &QString, ziel: &QString, breite: f64, hoehe: f64) -> QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Pdfwerk = super::PdfwerkRust;
    }

    impl cxx_qt::Threading for Pdfwerk {}

    #[auto_cxx_name]
    extern "RustQt" {
        /// Ist qpdf installiert?
        #[qinvokable]
        fn da(self: &Pdfwerk) -> bool;
        /// Was von den Pfaden sich in eine PDF bringen lässt: "pdf", "bild" oder "" je Pfad
        #[qinvokable]
        fn arten(self: &Pdfwerk, pfade: &QStringList) -> QStringList;
        /// Macht Dateien auf (Pfade oder Adressen); die Antwort kommt als `aufgemacht` mit derselben Nummer
        #[qinvokable]
        fn aufmachen(self: Pin<&mut Pdfwerk>, dateien: &QStringList, passwort: &QString, nummer: i32);
        /// JSON [{pfad, name, adresse, seiten, signiert, stempel, passwort, brauchtPasswort, fehler}]
        #[qsignal]
        fn aufgemacht(self: Pin<&mut Pdfwerk>, nummer: i32, dateien: &QString);
        /// Speichert als Auftrag (Strg+Z geht). `plan`: {quellen: [{pfad, passwort, stempel}], seiten: [[quelle, nummer, drehung]], erbt}
        #[qinvokable]
        fn speichern(self: Pin<&mut Pdfwerk>, plan: &QString, ziel: &QString, ersetzen: bool);
        /// Fertig: der Pfad oder ein Satz, warum es nicht ging
        #[qsignal]
        fn gespeichert(self: Pin<&mut Pdfwerk>, pfad: &QString, fehler: &QString);
        /// Zieht die Seiten als eigene PDF: schreibt sie in einen Ordner nur für heute und beginnt das Ziehen. Kommt
        /// zurück, wenn losgelassen wurde.
        #[qinvokable]
        fn ziehen(self: &Pdfwerk, plan: &QString, name: &QString);
        /// „Vertrag (Seite 3).pdf“ für diese Seiten (Zahlen durch Komma)
        #[qinvokable]
        fn auszugsname(self: &Pdfwerk, pfad: &QString, nummern: &QString) -> QString;
        /// Der Ordner einer Datei
        #[qinvokable]
        fn ordner(self: &Pdfwerk, pfad: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct PdfwerkRust;

fn qs(p: &Path) -> QString {
    QString::from(p.to_string_lossy().as_ref())
}

fn art(pfad: &Path) -> &'static str {
    let mime = crate::ordnermodell::qobject::nex_mime(&qs(pfad), false).to_string();
    match mime.lines().nth(3) {
        Some("application/pdf") => "pdf",
        Some(m) if m.starts_with("image/") && m != "image/svg+xml" => "bild",
        _ => "",
    }
}

/// Ein neuer Ordner für Seiten aus Fotos, zum Herausziehen und für frühere Fassungen aus dem Papierkorb. Er bleibt, solange nexplorer läuft: Wer die Datei
/// bekommen hat, liest sie vielleicht erst später.
pub fn ablage() -> std::io::Result<PathBuf> {
    static ERSTER: Once = Once::new();
    static NUMMER: AtomicU64 = AtomicU64::new(0);
    let alle = dirs::cache_dir().ok_or(std::io::ErrorKind::NotFound)?.join("nexplorer/pdf");
    ERSTER.call_once(|| {
        // Von Läufen, die es nicht mehr gibt
        for e in fs::read_dir(&alle).into_iter().flatten().flatten() {
            let lauf = e.file_name().to_string_lossy().parse::<u32>();
            if lauf.is_ok_and(|p| p == std::process::id() || !Path::new("/proc").join(p.to_string()).exists()) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    });
    let hier = alle.join(std::process::id().to_string()).join(NUMMER.fetch_add(1, Ordering::Relaxed).to_string());
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&hier)?;
    Ok(hier)
}

fn foto_als_pdf(bild: &Path) -> Result<PathBuf, String> {
    let e = |e: std::io::Error| nex_core::dateiop::fehlertext(&e);
    let mut name = bild.file_stem().unwrap_or_default().to_os_string();
    name.push(".pdf");
    let ziel = ablage().map_err(e)?.join(name);
    if !pdf::jpeg_als_pdf(bild, &ziel).map_err(e)? {
        let (b, h) = crate::bild::abmessen(bild).ok_or(t!("Das Bild lässt sich nicht lesen."))?;
        let (b, h) = pdf::seitenmass(b, h);
        let fehler = qobject::nex_bild_als_pdf(&qs(bild), &qs(&ziel), b, h);
        if !fehler.is_empty() {
            return Err(fehler.to_string());
        }
    }
    Ok(ziel)
}

fn eine_datei(datei: &str, passwort: &str) -> Value {
    let pfad = if datei.starts_with("file:") { adresse::aus_uri(datei) } else { Some(aus_kennung(datei)) };
    let Some(pfad) = pfad else {
        return json!({ "name": datei, "fehler": t!("Das ist keine Datei auf diesem Rechner.") });
    };
    let name = pfad.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let nein = |fehler: String| json!({ "pfad": kennung(&pfad), "name": name, "fehler": fehler });
    let quelle = match art(&pfad) {
        "pdf" => pfad.clone(),
        "bild" => match foto_als_pdf(&pfad) {
            Ok(p) => p,
            Err(f) => return nein(f),
        },
        _ => return nein(t!("Nur PDFs und Bilder lassen sich einfügen.").into()),
    };
    // Vor dem Zählen: Ändert sich die Datei danach, fällt es beim Speichern auf
    let stempel = pdf::stempel(&quelle);
    match pdf::seitenzahl(&quelle, passwort) {
        Ok(seiten) => json!({ "pfad": kennung(&quelle), "name": name, "adresse": adresse::zu_uri(&quelle), "seiten": seiten,
                              "signiert": pdf::signiert(&quelle), "passwort": passwort, "brauchtPasswort": false,
                              "stempel": stempel.map(|(s, n, g)| json!([s.to_string(), n.to_string(), g.to_string()])) }),
        Err(f) if f == sprache::t(pdf::PASSWORT) => {
            let fehler = if passwort.is_empty() { "" } else { f.as_str() };
            json!({ "pfad": kennung(&pfad), "name": name, "brauchtPasswort": true, "fehler": fehler })
        }
        Err(f) => nein(f),
    }
}

/// Die Zahlen des Stempels kommen als Text: Nanosekunden und große Dateien passen nicht genau in eine JavaScript-Zahl
fn plan_aus(text: &str) -> Option<Plan> {
    let v: Value = serde_json::from_str(text).ok()?;
    let quellen = v["quellen"].as_array()?.iter().map(|q| {
        let zahl = |i: usize| q["stempel"][i].as_str()?.parse::<i64>().ok();
        Some(Quelle {
            pfad: aus_kennung(q["pfad"].as_str()?),
            passwort: q["passwort"].as_str().unwrap_or_default().to_string(),
            stempel: Some((zahl(0)?, zahl(1)?, zahl(2)? as u64)),
        })
    }).collect::<Option<Vec<_>>>()?;
    let seiten = v["seiten"].as_array()?.iter().map(|s| {
        Some(Seite { quelle: s[0].as_u64()? as usize, nummer: s[1].as_u64()? as u32, drehung: s[2].as_u64()? as u32 % 360 })
    }).collect::<Option<Vec<_>>>()?;
    Some(Plan { quellen, seiten, erbt: v["erbt"].as_bool()? })
}

impl qobject::Pdfwerk {
    pub fn da(&self) -> bool {
        pdf::da()
    }

    pub fn arten(&self, pfade: &QStringList) -> QStringList {
        pfade.iter().map(|p| QString::from(art(&aus_kennung(&p.to_string())))).collect()
    }

    pub fn aufmachen(self: Pin<&mut Self>, dateien: &QStringList, passwort: &QString, nummer: i32) {
        let dateien: Vec<String> = dateien.iter().map(|d| d.to_string()).collect();
        let passwort = passwort.to_string();
        let faden = self.qt_thread();
        thread::spawn(move || {
            let alle: Vec<Value> = dateien.iter().map(|d| eine_datei(d, &passwort)).collect();
            let text = Value::from(alle).to_string();
            let _ = faden.queue(move |w| w.aufgemacht(nummer, &QString::from(text.as_str())));
        });
    }

    pub fn speichern(self: Pin<&mut Self>, plan: &QString, ziel: &QString, ersetzen: bool) {
        let Some(plan) = plan_aus(&plan.to_string()) else {
            return self.gespeichert(&QString::default(), &QString::from(t!("Die Seiten lassen sich nicht lesen.")));
        };
        let faden = self.qt_thread();
        let fertig = Fertig::neu(move |ergebnis: Result<PathBuf, String>| {
            let _ = faden.queue(move |w| match ergebnis {
                Ok(p) => w.gespeichert(&QString::from(kennung(&p).as_str()), &QString::default()),
                Err(f) => w.gespeichert(&QString::default(), &QString::from(f.as_str())),
            });
        });
        auftraege::einreihen(Arbeit::Pdf { plan, ziel: aus_kennung(&ziel.to_string()), ersetzen, fertig }, None, false);
    }

    pub fn ziehen(&self, plan: &QString, name: &QString) {
        let Some(plan) = plan_aus(&plan.to_string()) else { return };
        let Ok(ordner) = ablage() else { return };
        let ziel = ordner.join(name.to_string());
        let uri = QString::from(adresse::zu_uri(&ziel).as_str());
        // Nebenher: Bis jemand die Seite über einem anderen Fenster loslässt, ist sie längst geschrieben. Erst fertig
        // bekommt sie ihren Namen.
        thread::spawn(move || {
            let halb = ordner.join(".halb.pdf");
            if pdf::schreiben(&plan, &halb, &Steuerung::default()).is_ok() {
                let _ = fs::rename(&halb, &ziel);
            }
        });
        let mut uris = QStringList::default();
        uris.append(uri);
        crate::ordnermodell::qobject::nex_ziehen(&uris, true);
    }

    pub fn auszugsname(&self, pfad: &QString, nummern: &QString) -> QString {
        let nummern: Vec<u32> = nummern.to_string().split(',').filter_map(|n| n.parse().ok()).collect();
        QString::from(kennung(Path::new(&pdf::auszugsname(&aus_kennung(&pfad.to_string()), &nummern))).as_str())
    }

    pub fn ordner(&self, pfad: &QString) -> QString {
        let pfad = aus_kennung(&pfad.to_string());
        QString::from(kennung(pfad.parent().unwrap_or(Path::new("/"))).as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_lesen() {
        let t = r#"{"quellen":[{"pfad":"/a b.pdf","passwort":"x","stempel":["1797955202","123456789","9007199254740993"]}],
                    "seiten":[[0,3,450],[0,1,0]],"erbt":true}"#;
        let p = plan_aus(t).unwrap();
        assert_eq!(p.quellen[0].stempel, Some((1797955202, 123456789, 9007199254740993)), "genau, auch über 2^53");
        assert_eq!(p.seiten[0], Seite { quelle: 0, nummer: 3, drehung: 90 });
        assert!(p.erbt);
        // Ohne Stempel nichts speichern
        assert_eq!(plan_aus(&t.replace("\"1797955202\"", "null")), None);
    }
}
