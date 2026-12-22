//! Farbschema nur für nexplorer, wie in Dolphin (Einstellungen › Farbschema); die Arbeit tut KColorSchemeManager im
//! C++-Teil (cpp/system.cpp).

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("system.h");
        fn nex_farbschemata() -> QString;
        fn nex_farbschema_setzen(id: &QString) -> bool;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        type Darstellung = super::DarstellungRust;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// {"liste": [{id, name}], "aktiv": id}; die erste mit leerer id folgt dem System
        #[qinvokable]
        fn farbschemata(self: &Darstellung) -> QString;
        #[qinvokable]
        fn farbschema_setzen(self: &Darstellung, id: &QString) -> bool;
        /// Text mit Dateinamen darin für Kirigamis Meldungen und Dialoge, die sich kein `textFormat` geben lassen
        #[qinvokable]
        fn klartext(self: &Darstellung, text: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct DarstellungRust;

impl qobject::Darstellung {
    pub fn farbschemata(&self) -> cxx_qt_lib::QString {
        qobject::nex_farbschemata()
    }
    pub fn farbschema_setzen(&self, id: &cxx_qt_lib::QString) -> bool {
        qobject::nex_farbschema_setzen(id)
    }
    pub fn klartext(&self, text: &cxx_qt_lib::QString) -> cxx_qt_lib::QString {
        cxx_qt_lib::QString::from(&klartext(&text.to_string()))
    }
}

/// Sieht ein Text nach HTML aus, liest Qt ihn so: Eine Datei namens „<b>x</b>“ stünde fett da, „<img src=…>“ lüde ein
/// Bild. Solche Texte kommen maskiert zurück, alle anderen unverändert.
fn klartext(text: &str) -> String {
    if !text.contains(['<', '&']) {
        return text.to_string();
    }
    let sicher = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>");
    format!("<span style=\"white-space: pre-wrap\">{sicher}</span>")
}

#[cfg(test)]
mod tests {
    use super::klartext;

    #[test]
    fn namen_werden_kein_html() {
        assert_eq!(klartext("„Brief.odt“ gibt es dort schon."), "„Brief.odt“ gibt es dort schon.");
        assert_eq!(
            klartext("„<img src=x>&lt;“\nneu"),
            "<span style=\"white-space: pre-wrap\">„&lt;img src=x&gt;&amp;lt;“<br>neu</span>"
        );
    }
}
