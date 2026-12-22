//! Das Fenster „Über nexplorer“ (qml/Ueberfenster.qml): Fassung, Angaben zum System, und worauf nexplorer baut, mit
//! Adresse und Lizenz. Die Tests unten vergleichen die Listen mit `cargo metadata` und mit paket/PKGBUILD: Kommt eine
//! Bibliothek oder ein Hilfsprogramm dazu, fällt es dort auf.

use cxx_qt_lib::QString;
use nex_core::{merk, sprache, tf};
use serde_json::json;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("system.h");
        fn nex_umgebung() -> QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Ueber = super::UeberRust;

        /// Die Fassung, etwa „0.1.0.r12.g3f37629“ aus dem Paket
        #[qinvokable]
        fn fassung(self: &Ueber) -> QString;
        /// Qt, System und Sitzung, je eine Zeile „Name: Wert“
        #[qinvokable]
        fn umgebung(self: &Ueber) -> QString;
        /// Fassung und System in die Zwischenablage, für eine Fehlermeldung
        #[qinvokable]
        fn angaben_kopieren(self: &Ueber);
        /// JSON {oberflaeche, bibliotheken, programme}, je [{name, zweck, lizenz, adresse}]; dazu {weitere}, die
        /// übrigen Lizenzen als Text
        #[qinvokable]
        fn bausteine(self: &Ueber) -> QString;
    }
}

#[derive(Default)]
pub struct UeberRust;

struct Teil {
    name: &'static str,
    zweck: &'static str,
    lizenz: &'static str,
    adresse: &'static str,
}

const fn t(name: &'static str, zweck: &'static str, lizenz: &'static str, adresse: &'static str) -> Teil {
    Teil { name, zweck, lizenz, adresse }
}

/// Womit die Oberfläche gebaut ist, und was sonst vom System eingebunden wird
const OBERFLAECHE: &[Teil] = &[
    t("Qt 6", merk!("Fenster, Bedienung, Videos und PDFs"), "LGPL-3.0", "https://www.qt.io"),
    t("Kirigami", merk!("Bausteine im Stil von KDE"), "LGPL", "https://develop.kde.org/frameworks/kirigami/"),
    t("KDE Frameworks", merk!("Farbschemata und Fenster"), "LGPL", "https://develop.kde.org/products/frameworks/"),
    t(
        "KSyntaxHighlighting",
        merk!("Farbiger Quelltext"),
        "MIT",
        "https://invent.kde.org/frameworks/syntax-highlighting",
    ),
    t("Lucide", merk!("Symbole"), "ISC", "https://lucide.dev"),
    t("libarchive", merk!("Archive öffnen und packen"), "BSD-2-Clause", "https://libarchive.org"),
];

/// Die Rust-Bibliotheken aus den beiden Cargo.toml, mit ihrer Lizenz wie dort angegeben
const BIBLIOTHEKEN: &[Teil] = &[
    t("cxx", merk!("Brücke zwischen Rust und C++"), "MIT OR Apache-2.0", "https://github.com/dtolnay/cxx"),
    t("cxx-qt", merk!("Brücke zwischen Rust und Qt"), "MIT OR Apache-2.0", "https://github.com/KDAB/cxx-qt"),
    t("cxx-qt-lib", merk!("Datentypen von Qt"), "MIT OR Apache-2.0", "https://github.com/KDAB/cxx-qt"),
    t("cxx-qt-lib-extras", merk!("Anwendungsrahmen von Qt"), "MIT OR Apache-2.0", "https://github.com/KDAB/cxx-qt"),
    t("dirs", merk!("Ordner des Benutzers"), "MIT OR Apache-2.0", "https://codeberg.org/dirs/dirs-rs"),
    t("kamadak-exif", merk!("Aufnahmedaten von Fotos"), "BSD-2-Clause", "https://github.com/kamadak/exif-rs"),
    t("libc", merk!("Aufrufe an Linux"), "MIT OR Apache-2.0", "https://github.com/rust-lang/libc"),
    t("notify", merk!("Ordner beobachten"), "CC0-1.0", "https://github.com/notify-rs/notify"),
    t("percent-encoding", merk!("Sonderzeichen in Adressen"), "MIT OR Apache-2.0", "https://github.com/servo/rust-url"),
    t("regex", merk!("Muster in Suche und Filter"), "MIT OR Apache-2.0", "https://github.com/rust-lang/regex"),
    t("serde", merk!("Einstellungen lesen und schreiben"), "MIT OR Apache-2.0", "https://github.com/serde-rs/serde"),
    t("serde_json", merk!("Einstellungen als JSON"), "MIT OR Apache-2.0", "https://github.com/serde-rs/json"),
    t("sha2", merk!("Prüfsummen"), "MIT OR Apache-2.0", "https://github.com/RustCrypto/hashes"),
    t("ureq", merk!("Verbindung zu nextrans und nexpaper"), "MIT OR Apache-2.0", "https://github.com/algesten/ureq"),
    t("url", merk!("Adressen"), "MIT OR Apache-2.0", "https://github.com/servo/rust-url"),
    t("zbus", merk!("Gespräch mit dem Desktop"), "MIT", "https://github.com/z-galaxy/zbus"),
];

/// Lizenzen, die nur über Bibliotheken der Bibliotheken dazukommen
const WEITERE: &[&str] = &["BSD-3-Clause", "CDLA-Permissive-2.0", "ISC", "MIT-0", "MPL-2.0", "Unicode-3.0", "Unlicense", "Zlib"];

/// Eigenständige Programme, die nexplorer aufruft oder über Qt nutzt; nichts davon steckt in nexplorer selbst.
/// Vorn die Namen der Pakete, die dazugehören.
const PROGRAMME: &[(&[&str], Teil)] = &[
    (&["7zip"], t("7-Zip", merk!("Archive mit Passwort"), "LGPL-2.1", "https://www.7-zip.org")),
    (&["kio-fuse", "kio-extras"], t("KIO FUSE", merk!("Netzlaufwerke, iPhone und iPad"), "GPL-3.0, LGPL-2.0", "https://invent.kde.org/system/kio-fuse")),
    (&["usbmuxd", "libimobiledevice"], t("libimobiledevice", merk!("iPhone und iPad am Kabel"), "LGPL-2.1, GPL", "https://libimobiledevice.org")),
    (&["udisks2"], t("UDisks", merk!("Sticks und Karten einhängen"), "GPL-2.0, LGPL-2.0", "https://www.freedesktop.org/wiki/Software/udisks/")),
    (&["polkit"], t("polkit", merk!("Geschützte Ordner"), "LGPL-2.0", "https://github.com/polkit-org/polkit")),
    (&["kimageformats", "libheif"], t("libheif", merk!("Fotos vom iPhone"), "LGPL-3.0", "https://github.com/strukturag/libheif")),
    (&["ffmpegthumbnailer"], t("ffmpegthumbnailer", merk!("Vorschaubilder von Videos"), "GPL-2.0", "https://github.com/dirkvdb/ffmpegthumbnailer")),
    (&["poppler"], t("Poppler", merk!("PDFs: Vorschau und Suche"), "GPL", "https://poppler.freedesktop.org")),
    (&["qpdf"], t("qpdf", merk!("PDF-Seiten bearbeiten"), "Apache-2.0", "https://github.com/qpdf/qpdf")),
    (&["bubblewrap"], t("bubblewrap", merk!("Vorschauen abgeschottet erzeugen"), "LGPL-2.1", "https://github.com/containers/bubblewrap")),
    (&["ffmpeg"], t("FFmpeg", merk!("Angaben zu Musik und Videos"), "GPL-3.0", "https://ffmpeg.org")),
    (&["exiv2"], t("Exiv2", merk!("Aufnahmedaten mitnehmen"), "GPL-2.0", "https://exiv2.org")),
    (&["tesseract", "tesseract-data-deu", "tesseract-data-eng"], t("Tesseract", merk!("Text in Bildern finden"), "Apache-2.0", "https://github.com/tesseract-ocr/tesseract")),
    (&["kdeconnect"], t("KDE Connect", merk!("Handys im Netz"), "GPL-2.0", "https://kdeconnect.kde.org")),
    (&["purpose"], t("Purpose", merk!("Teilen"), "LGPL", "https://invent.kde.org/frameworks/purpose")),
    (&["avahi"], t("Avahi", merk!("Server im Netz finden"), "LGPL-2.1", "https://github.com/avahi/avahi")),
    (&["libsecret"], t("libsecret", merk!("Passwörter im Schlüsselbund"), "LGPL-2.1", "https://gnome.pages.gitlab.gnome.org/libsecret/")),
    (&["sqlite"], t("SQLite", merk!("Ordner von Synology Drive"), merk!("gemeinfrei"), "https://www.sqlite.org")),
];

fn fassung() -> String {
    // Das Paket gibt seine Nummer beim Bauen mit (paket/PKGBUILD)
    match option_env!("NEXPLORER_FASSUNG") {
        Some(f) if !f.is_empty() => f.to_string(),
        _ => tf!("{} (selbst gebaut)", env!("CARGO_PKG_VERSION")),
    }
}

/// „MIT OR Apache-2.0“ liest sich als „MIT / Apache-2.0“
fn lizenzname(spdx: &str) -> String {
    spdx.replace(" OR ", " / ")
}

fn als_json(teile: impl Iterator<Item = &'static Teil>) -> serde_json::Value {
    teile
        .map(|t| {
            let lizenz = lizenzname(sprache::t(t.lizenz));
            json!({ "name": t.name, "zweck": sprache::t(t.zweck), "lizenz": lizenz, "adresse": t.adresse })
        })
        .collect()
}

impl qobject::Ueber {
    pub fn fassung(&self) -> QString {
        QString::from(fassung().as_str())
    }

    pub fn umgebung(&self) -> QString {
        qobject::nex_umgebung()
    }

    pub fn angaben_kopieren(&self) {
        let text = format!("nexplorer {}\n{}", fassung(), qobject::nex_umgebung());
        crate::ordnermodell::qobject::nex_text_kopieren(&QString::from(text.as_str()));
    }

    pub fn bausteine(&self) -> QString {
        let alles = json!({
            "oberflaeche": als_json(OBERFLAECHE.iter()),
            "bibliotheken": als_json(BIBLIOTHEKEN.iter()),
            "programme": als_json(PROGRAMME.iter().map(|(_, t)| t)),
            "weitere": WEITERE.join(", "),
        });
        QString::from(alles.to_string().as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashMap};

    /// Die Pakete, die nexplorer und nex-core im fertigen Programm brauchen: (direkt genannte, alle) als Name → Lizenz
    fn pakete() -> (HashMap<String, String>, HashMap<String, String>) {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let ziel = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
        let aus = std::process::Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", &ziel])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .expect("cargo metadata läuft");
        assert!(aus.status.success(), "{}", String::from_utf8_lossy(&aus.stderr));
        let m: serde_json::Value = serde_json::from_slice(&aus.stdout).unwrap();
        let info: HashMap<&str, (&str, &str)> = m["packages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["id"].as_str().unwrap(), (p["name"].as_str().unwrap(), p["license"].as_str().unwrap_or("?"))))
            .collect();
        let knoten: HashMap<&str, Vec<&str>> = m["resolve"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| {
                let d = n["deps"].as_array().unwrap().iter();
                let d = d.filter(|d| d["dep_kinds"].as_array().unwrap().iter().any(|k| k["kind"].is_null()));
                (n["id"].as_str().unwrap(), d.map(|d| d["pkg"].as_str().unwrap()).collect())
            })
            .collect();
        let eigen = |id: &str| matches!(info[id].0, "nexplorer" | "nex-core");
        let (mut direkt, mut alle) = (HashMap::new(), HashMap::new());
        let mut offen: Vec<&str> = info.keys().copied().filter(|id| eigen(id)).collect();
        let mut gesehen = BTreeSet::new();
        while let Some(id) = offen.pop() {
            if !gesehen.insert(id) {
                continue;
            }
            for d in &knoten[id] {
                let (name, lizenz) = info[d];
                if !eigen(d) {
                    alle.insert(name.to_string(), lizenz.to_string());
                    if eigen(id) {
                        direkt.insert(name.to_string(), lizenz.to_string());
                    }
                }
                offen.push(d);
            }
        }
        (direkt, alle)
    }

    fn kennungen(ausdruck: &str) -> Vec<String> {
        ausdruck
            .replace(['(', ')', '/'], " ")
            .split_whitespace()
            .filter(|w| !matches!(*w, "OR" | "AND" | "WITH"))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn nennt_jede_bibliothek_mit_ihrer_lizenz() {
        let (direkt, alle) = pakete();
        let genannt: HashMap<String, String> = BIBLIOTHEKEN.iter().map(|t| (t.name.into(), t.lizenz.into())).collect();
        assert_eq!(genannt, direkt, "BIBLIOTHEKEN muss zu den Cargo.toml passen");
        let eigene: BTreeSet<String> = BIBLIOTHEKEN.iter().flat_map(|t| kennungen(t.lizenz)).collect();
        let soll: BTreeSet<String> = alle.values().flat_map(|l| kennungen(l)).filter(|l| !eigene.contains(l)).collect();
        let ist: BTreeSet<String> = WEITERE.iter().map(|s| s.to_string()).collect();
        assert_eq!(ist, soll, "WEITERE muss zu den Lizenzen der übrigen Bibliotheken passen");
    }

    #[test]
    fn nennt_jedes_hilfsprogramm_aus_dem_paket() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../paket/PKGBUILD")).unwrap();
        let block = |name: &str| {
            let ab = text.find(&format!("\n{name}=(")).unwrap() + name.len() + 3;
            text[ab..ab + text[ab..].find("\n)").unwrap()].to_string()
        };
        let mut pakete: BTreeSet<String> = block("depends")
            .lines()
            .flat_map(|z| z.split('#').next().unwrap().split_whitespace().map(str::to_string).collect::<Vec<_>>())
            .collect();
        pakete.extend(block("optdepends").lines().filter_map(|z| Some(z.trim().strip_prefix('\'')?.split(':').next()?.to_string())));
        assert!(pakete.contains("qpdf") && pakete.contains("avahi"), "{pakete:?}");
        // Das System selbst und was unter „Oberfläche“ steht
        let bekannt = ["coreutils", "util-linux", "systemd", "plasma-workspace", "kconfig", "konsole", "kirigami",
            "qqc2-desktop-style", "ki18n", "kcolorscheme", "kwindowsystem", "syntax-highlighting", "libarchive"];
        pakete.retain(|p| !p.starts_with("qt6-") && !bekannt.contains(&p.as_str()));
        let genannt: BTreeSet<String> = PROGRAMME.iter().flat_map(|(p, _)| p.iter().map(|s| s.to_string())).collect();
        assert_eq!(genannt, pakete, "PROGRAMME muss zu paket/PKGBUILD passen");
    }

    #[test]
    fn alles_hat_eine_adresse() {
        for t in OBERFLAECHE.iter().chain(BIBLIOTHEKEN).chain(PROGRAMME.iter().map(|(_, t)| t)) {
            assert!(t.adresse.starts_with("https://") && !t.zweck.is_empty() && !t.lizenz.is_empty(), "{}", t.name);
        }
        assert_eq!(lizenzname("MIT OR Apache-2.0"), "MIT / Apache-2.0");
    }
}
