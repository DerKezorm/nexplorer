//! Die Anordnung eines Fensters für QML (Anordnung.qml): Bereiche teilen, andocken, Tabs hinein und heraus, Flächen
//! ausrechnen. Die Logik steht in `nex_core::anordnung`; hier kommt der Baum als JSON herein und geht als JSON zurück,
//! so wie QML ihn als einfaches Objekt hält.

use cxx_qt_lib::QString;
use nex_core::anordnung::{self as a, Knoten, Masse, Rechteck, Seite, Ziel};
use serde_json::Value;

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
        type Anordnungsbaum = super::AnordnungsbaumRust;
    }

    // `masse` ist immer ein JSON-Objekt mit fuge, mitte, mindestBreite und mindestHoehe (Pixel)
    #[auto_cxx_name]
    extern "RustQt" {
        /// Wo Bereiche, Nähte und Mittelleiste liegen (JSON: bereiche und teilungen als {id: {x, y, w, h}}, naehte
        /// als Liste mit teilung, i, d und r, mitte oder null, reihe: die Bereiche in Lesereihenfolge)
        #[qinvokable]
        fn flaechen(self: &Anordnungsbaum, baum: &QString, masse: &QString, breite: f64, hoehe: f64) -> QString;
        /// Den Bereich `ziel` halbieren, `neu` (ein Bereich als JSON) an die Seite `seite` (l, r, t, b)
        #[qinvokable]
        fn teilen(self: &Anordnungsbaum, baum: &QString, ziel: &QString, seite: &QString, neu: &QString) -> QString;
        /// `neu` ganz außen an der Seite des Fensters
        #[qinvokable]
        fn rand(self: &Anordnungsbaum, baum: &QString, seite: &QString, neu: &QString) -> QString;
        /// `neu` in die Naht zwischen Teil `i` und `i + 1` der Teilung
        #[qinvokable]
        fn naht(self: &Anordnungsbaum, baum: &QString, teilung: &QString, i: i32, neu: &QString) -> QString;
        /// Den Tab herausnehmen; leer, wenn danach kein Tab mehr übrig ist
        #[qinvokable]
        fn tab_entfernen(self: &Anordnungsbaum, baum: &QString, tab: &QString) -> QString;
        /// Den Tab in den Bereich einreihen, an `stelle` (-1: am Ende), und dort zeigen
        #[qinvokable]
        fn tab_einfuegen(self: &Anordnungsbaum, baum: &QString, bereich: &QString, stelle: i32, tab: &QString) -> QString;
        #[qinvokable]
        fn tab_zeigen(self: &Anordnungsbaum, baum: &QString, tab: &QString) -> QString;
        #[qinvokable]
        fn gleich_verteilen(self: &Anordnungsbaum, baum: &QString, teilung: &QString) -> QString;
        /// Die Naht zwischen Teil `i` und `i + 1` so setzen, dass sie bei `pos` beginnt, nie unter die Mindestgröße;
        /// `masse` nennt hier auch breite und hoehe der ganzen Anordnung
        #[qinvokable]
        fn naht_ziehen(self: &Anordnungsbaum, baum: &QString, masse: &QString, teilung: &QString, i: i32, pos: f64)
            -> QString;
        /// Die Ziele beim Ziehen dieses Tabs (JSON-Liste: k, die Angaben des Ziels, bei und vorschau als Rechteck);
        /// `masse` nennt auch breite und hoehe
        #[qinvokable]
        fn ziele(self: &Anordnungsbaum, baum: &QString, masse: &QString, tab: &QString, kopieren: bool) -> QString;
        /// Den Tab am Ziel (JSON wie aus `ziele`) ablegen; mit `kopie` (nicht leer) kommt dieser neue Tab dorthin und
        /// der alte bleibt. Ein neuer Bereich heißt `neuer_bereich`.
        #[qinvokable]
        fn ablegen(self: &Anordnungsbaum, baum: &QString, tab: &QString, kopie: &QString, ziel: &QString,
                   neuer_bereich: &QString) -> QString;
        /// Der Nachbarbereich in Richtung `seite` (l, r, t, b) oder leer; `masse` nennt auch breite und hoehe
        #[qinvokable]
        fn nachbar(self: &Anordnungsbaum, baum: &QString, masse: &QString, bereich: &QString, seite: &QString)
            -> QString;
        /// Ein gespeicherter Baum aufgeräumt, oder leer, wenn er unbrauchbar ist (für die Sitzung)
        #[qinvokable]
        fn pruefen(self: &Anordnungsbaum, baum: &QString) -> QString;
    }
}

#[derive(Default)]
pub struct AnordnungsbaumRust;

fn lesen(baum: &QString) -> Option<Knoten> {
    match serde_json::from_str(&baum.to_string()) {
        Ok(k) => Some(k),
        Err(e) => {
            eprintln!("nexplorer: Anordnung nicht lesbar ({e})");
            None
        }
    }
}

fn schreiben(baum: &Knoten) -> QString {
    QString::from(&serde_json::to_string(baum).unwrap_or_default())
}

/// Liest den Baum, wendet `tun` an und gibt das Ergebnis zurück; ist etwas nicht lesbar, bleibt der Baum, wie er war
fn mit(baum: &QString, tun: impl FnOnce(Knoten) -> Knoten) -> QString {
    match lesen(baum) {
        Some(k) => schreiben(&tun(k)),
        None => baum.clone(),
    }
}

fn masse_aus(masse: &QString) -> Masse {
    let v: Value = serde_json::from_str(&masse.to_string()).unwrap_or(Value::Null);
    let zahl = |name: &str, sonst: f64| v.get(name).and_then(Value::as_f64).unwrap_or(sonst);
    Masse {
        fuge: zahl("fuge", 1.0),
        mitte: zahl("mitte", 0.0),
        mindest_breite: zahl("mindestBreite", 200.0),
        mindest_hoehe: zahl("mindestHoehe", 160.0),
    }
}

impl qobject::Anordnungsbaum {
    fn nachbar(&self, baum: &QString, masse: &QString, bereich: &QString, seite: &QString) -> QString {
        let (Some(k), Some(s)) = (lesen(baum), Seite::aus(&seite.to_string())) else { return QString::default() };
        let m = masse_aus(masse);
        let f = a::flaechen(&k, ganz_aus(masse), &m);
        QString::from(&a::nachbar(&f, &bereich.to_string(), s, m.fuge.max(m.mitte)).unwrap_or_default())
    }

    fn pruefen(&self, baum: &QString) -> QString {
        match serde_json::from_str::<Knoten>(&baum.to_string()).ok().and_then(a::pruefen) {
            Some(k) => schreiben(&k),
            None => QString::default(),
        }
    }
}

/// Die ganze Fläche der Anordnung, aus breite und hoehe in `masse`
fn ganz_aus(masse: &QString) -> Rechteck {
    let v: Value = serde_json::from_str(&masse.to_string()).unwrap_or(Value::Null);
    let zahl = |name: &str| v.get(name).and_then(Value::as_f64).unwrap_or(0.0);
    Rechteck::neu(0.0, 0.0, zahl("breite"), zahl("hoehe"))
}

fn bereich_aus(neu: &QString) -> Option<Knoten> {
    lesen(neu).filter(|k| matches!(k, Knoten::Bereich { .. }))
}

impl qobject::Anordnungsbaum {
    fn flaechen(&self, baum: &QString, masse: &QString, breite: f64, hoehe: f64) -> QString {
        let Some(k) = lesen(baum) else { return QString::from("{}") };
        let f = a::flaechen(&k, Rechteck::neu(0.0, 0.0, breite, hoehe), &masse_aus(masse));
        QString::from(&serde_json::to_string(&f).unwrap_or_default())
    }

    fn teilen(&self, baum: &QString, ziel: &QString, seite: &QString, neu: &QString) -> QString {
        let (Some(s), Some(n)) = (Seite::aus(&seite.to_string()), bereich_aus(neu)) else { return baum.clone() };
        mit(baum, |k| a::teilen(k, &ziel.to_string(), s, n))
    }

    fn rand(&self, baum: &QString, seite: &QString, neu: &QString) -> QString {
        let (Some(s), Some(n)) = (Seite::aus(&seite.to_string()), bereich_aus(neu)) else { return baum.clone() };
        mit(baum, |k| a::rand(k, s, n))
    }

    fn naht(&self, baum: &QString, teilung: &QString, i: i32, neu: &QString) -> QString {
        let Some(n) = bereich_aus(neu) else { return baum.clone() };
        mit(baum, |k| a::naht(k, &teilung.to_string(), i.max(0) as usize, n))
    }

    fn tab_entfernen(&self, baum: &QString, tab: &QString) -> QString {
        match lesen(baum) {
            Some(k) => a::tab_entfernen(k, &tab.to_string()).map(|k| schreiben(&k)).unwrap_or_default(),
            None => baum.clone(),
        }
    }

    fn tab_einfuegen(&self, baum: &QString, bereich: &QString, stelle: i32, tab: &QString) -> QString {
        let stelle = usize::try_from(stelle).ok();
        mit(baum, |k| a::tab_einfuegen(k, &bereich.to_string(), stelle, &tab.to_string()))
    }

    fn tab_zeigen(&self, baum: &QString, tab: &QString) -> QString {
        mit(baum, |k| a::tab_zeigen(k, &tab.to_string()))
    }

    fn gleich_verteilen(&self, baum: &QString, teilung: &QString) -> QString {
        mit(baum, |k| a::gleich_verteilen(k, &teilung.to_string()))
    }

    fn naht_ziehen(&self, baum: &QString, masse: &QString, teilung: &QString, i: i32, pos: f64) -> QString {
        let ganz = ganz_aus(masse);
        mit(baum, |k| a::naht_ziehen(k, ganz, &masse_aus(masse), &teilung.to_string(), i.max(0) as usize, pos))
    }

    fn ziele(&self, baum: &QString, masse: &QString, tab: &QString, kopieren: bool) -> QString {
        let Some(k) = lesen(baum) else { return QString::from("[]") };
        let alle = a::ziele(&k, ganz_aus(masse), &masse_aus(masse), &tab.to_string(), kopieren);
        QString::from(&serde_json::to_string(&alle).unwrap_or_else(|_| "[]".into()))
    }

    fn ablegen(&self, baum: &QString, tab: &QString, kopie: &QString, ziel: &QString, neuer_bereich: &QString)
        -> QString {
        let ziel: Ziel = match serde_json::from_str(&ziel.to_string()) {
            Ok(z) => z,
            Err(e) => {
                eprintln!("nexplorer: Ziel nicht lesbar ({e})");
                return baum.clone();
            }
        };
        let kopie = kopie.to_string();
        let kopie = (!kopie.is_empty()).then_some(kopie.as_str());
        mit(baum, |k| a::ablegen(k, &tab.to_string(), kopie, &ziel, &neuer_bereich.to_string()))
    }
}
