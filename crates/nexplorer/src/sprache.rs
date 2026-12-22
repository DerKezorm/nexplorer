//! Die Sprache der Oberfläche: verbindet Qt mit den Texten in nex-core (`sprache.rs`). `qsTr()` in QML landet über den
//! Übersetzer in `cpp/sprache.cpp` bei [`nex_text`]. Gewählt wird sie unter Einstellungen › Allgemein, sonst gilt die
//! des Systems; ein Wechsel gilt ab dem nächsten Start.

use std::ffi::{c_char, c_int, CStr};

use cxx_qt_lib::{QString, QStringList};
use cxx_qt_lib_extras::QApplication;
use nex_core::sprache;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("sprache.h");
        fn nex_sprache_einrichten(kuerzel: &QString);
        fn nex_dezimalzeichen() -> QString;
        fn nex_tausenderzeichen() -> QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Sprache = super::SpracheRust;

        /// Alle Sprachen als JSON: [{kuerzel, name}], der Name in der Sprache selbst
        #[qinvokable]
        fn alle(self: &Sprache) -> QString;
        /// Ersetzt %1, %2 … in einem Zug, für Texte mit mehreren fremden Namen: `.arg(a).arg(b)` fände ein „%2“ auch in
        /// einem Dateinamen
        #[qinvokable]
        fn fuellen(self: &Sprache, text: &QString, werte: &QStringList) -> QString;
    }
}

#[derive(Default)]
pub struct SpracheRust;

impl qobject::Sprache {
    pub fn alle(&self) -> QString {
        let liste: Vec<_> = sprache::alle().map(|(k, n)| serde_json::json!({ "kuerzel": k, "name": n })).collect();
        QString::from(&serde_json::Value::from(liste).to_string())
    }
    pub fn fuellen(&self, text: &QString, werte: &QStringList) -> QString {
        let werte: Vec<String> = werte.iter().map(|w| w.to_string()).collect();
        QString::from(&fuellen(&text.to_string(), &werte))
    }
}

fn fuellen(text: &str, werte: &[String]) -> String {
    let mut aus = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(i) = rest.find('%') {
        aus.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let ziffer = rest.chars().next().and_then(|c| c.to_digit(10)).filter(|z| *z > 0);
        match ziffer.and_then(|z| werte.get(z as usize - 1)) {
            Some(w) => {
                aus.push_str(w);
                rest = &rest[1..];
            }
            None => aus.push('%'),
        }
    }
    aus + rest
}

/// Legt die Anwendung an, in der Sprache des Benutzers. Kirigami und Qt lesen `LANGUAGE`, während die Anwendung entsteht;
/// danach steht dort wieder, was vorher da war, denn Programme, die nexplorer startet, sollen die eigene Sprache behalten.
pub fn anwendung() -> cxx::UniquePtr<QApplication> {
    let vorher = std::env::var_os("LANGUAGE");
    std::env::set_var("LANGUAGE", sprache::kuerzel());
    let app = QApplication::new();
    match vorher {
        Some(v) => std::env::set_var("LANGUAGE", v),
        None => std::env::remove_var("LANGUAGE"),
    }
    qobject::nex_sprache_einrichten(&QString::from(sprache::kuerzel()));
    sprache::zeichen_setzen(qobject::nex_dezimalzeichen().to_string(), qobject::nex_tausenderzeichen().to_string());
    app
}

/// Für den Übersetzer in `cpp/sprache.cpp`: die Übersetzung oder null, wenn der Quelltext gilt. `n` ist -1 ohne Anzahl.
///
/// # Safety
/// `kontext` und `quelle` sind mit 0 beendete Texte, `laenge` zeigt auf eine eigene Zahl.
#[no_mangle]
pub unsafe extern "C" fn nex_text(kontext: *const c_char, quelle: *const c_char, n: c_int, laenge: *mut usize) -> *const c_char {
    // SAFETY: siehe oben
    let (kontext, quelle) = unsafe { (CStr::from_ptr(kontext), CStr::from_ptr(quelle)) };
    let (Ok(kontext), Ok(quelle)) = (kontext.to_str(), quelle.to_str()) else { return std::ptr::null() };
    let anzahl = u64::try_from(n).ok();
    let text = sprache::suchen(kontext, quelle, anzahl).or_else(|| sprache::tasten(quelle)).or(match anzahl {
        // Auch auf Deutsch steht die Einzahl oder die Mehrzahl da, nicht beides
        Some(n) if quelle.contains('|') => Some(sprache::form(quelle, n)),
        _ => None,
    });
    match text {
        Some(t) => {
            // SAFETY: siehe oben
            unsafe { *laenge = t.len() };
            t.as_ptr().cast()
        }
        None => std::ptr::null(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werte_kommen_in_einem_zug_hinein() {
        let w = ["100%2.txt".to_string(), "b".to_string()];
        assert_eq!(fuellen("„%1“ in „%2“, %3, 5 %", &w), "„100%2.txt“ in „b“, %3, 5 %");
    }

    fn text(quelle: &CStr, n: c_int) -> Option<String> {
        let mut laenge = 0;
        // SAFETY: gültige Zeiger, der Text bleibt so lange gültig wie die Quelle
        unsafe {
            let t = nex_text(c"".as_ptr(), quelle.as_ptr(), n, &mut laenge);
            (!t.is_null()).then(|| String::from_utf8_lossy(std::slice::from_raw_parts(t.cast::<u8>(), laenge)).into_owned())
        }
    }

    #[test]
    fn qt_bekommt_einzahl_mehrzahl_und_tasten() {
        assert_eq!(text(c"Kopieren", -1), None);
        assert_eq!(text(c"1 Ding|%Ln Dinge", 1).as_deref(), Some("1 Ding"));
        assert_eq!(text(c"1 Ding|%Ln Dinge", 0).as_deref(), Some("%Ln Dinge"));
        assert_eq!(text(c"Strg+C", -1), None);
        sprache::mit("en", || assert_eq!(text(c"Strg+C", -1).as_deref(), Some("Ctrl+C")));
    }
}
