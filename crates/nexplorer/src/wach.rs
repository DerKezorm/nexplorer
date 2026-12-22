//! Lange Übertragungen: der Rechner schläft dabei nicht ein, und am Ende gibt es Bescheid.
//!
//! Solange etwas arbeitet (Aufträge, nextrans), hält nexplorer die Schlafsperre der Energieverwaltung
//! (`org.freedesktop.PowerManagement.Inhibit`), wie ein Videoplayer; der Bildschirm darf trotzdem ausgehen. Was
//! angehalten ist oder auf eine Antwort wartet, hält nichts wach. Kurzes löst gar nichts aus: Die Sperre kommt erst
//! nach `ANLAUF`. Endet das Programm, löst die Energieverwaltung sie von selbst.
//!
//! Hat etwas mindestens `LANG` gedauert und ist gerade kein Fenster von nexplorer vorn, sagt eine Mitteilung des
//! Desktops, dass es fertig ist.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::Duration;

use nex_core::{t, tf, tn};
use zbus::Variant;

/// So lange muss etwas arbeiten, bevor die Sperre kommt
const ANLAUF: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 2000 });
/// Ab hier lohnt sich eine Mitteilung
pub const LANG: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// Wer den Rechner wach hält
#[derive(Clone, Copy)]
pub enum Wer {
    Auftraege = 0,
    Nextrans = 1,
    Nexpaper = 2,
}

struct Sperre {
    wer: [bool; 3],
    an: Sender<bool>,
}

static SPERRE: LazyLock<Mutex<Sperre>> = LazyLock::new(|| {
    let (an, rx) = mpsc::channel();
    let _ = thread::Builder::new().name("wach".into()).spawn(move || {
        let mut bus = Energie::default();
        waechter(&rx, ANLAUF, |halten| bus.setzen(halten));
    });
    Mutex::new(Sperre { wer: [false; 3], an })
});

/// Sagt, ob `wer` gerade arbeitet. Darf beliebig oft kommen, nur Änderungen zählen.
pub fn halten(wer: Wer, arbeitet: bool) {
    let mut s = SPERRE.lock().unwrap_or_else(|e| e.into_inner());
    let vorher = s.wer.contains(&true);
    s.wer[wer as usize] = arbeitet;
    let jetzt = s.wer.contains(&true);
    if vorher != jetzt {
        let _ = s.an.send(jetzt);
    }
}

/// Nimmt die Sperre, wenn `anlauf` lang gearbeitet wird, und löst sie sofort, wenn nichts mehr arbeitet
fn waechter(rx: &Receiver<bool>, anlauf: Duration, mut setzen: impl FnMut(bool)) {
    let (mut soll, mut haelt) = (false, false);
    loop {
        if soll && !haelt {
            match rx.recv_timeout(anlauf) {
                Ok(neu) => soll = neu,
                Err(RecvTimeoutError::Timeout) => {
                    setzen(true);
                    haelt = true;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
            continue;
        }
        match rx.recv() {
            Ok(neu) => soll = neu,
            Err(_) => return,
        }
        if !soll && haelt {
            setzen(false);
            haelt = false;
        }
    }
}

async fn verbinden() -> zbus::Result<zbus::Connection> {
    zbus::connection::Builder::session().method_timeout(Duration::from_secs(3)).build().await
}

/// Die Sperre bei der Energieverwaltung; sie gilt, solange die Verbindung lebt, höchstens bis zum Lösen
#[derive(Default)]
struct Energie {
    gehalten: Option<(zbus::Connection, u32)>,
}

impl Energie {
    const DIENST: &str = "org.freedesktop.PowerManagement.Inhibit";
    const PFAD: &str = "/org/freedesktop/PowerManagement/Inhibit";

    fn setzen(&mut self, halten: bool) {
        let ergebnis = zbus::block_on(async {
            if halten {
                let v = verbinden().await?;
                let wofuer = ("nexplorer", t!("Dateien werden übertragen"));
                let antwort = v
                    .call_method(Some(Self::DIENST), Self::PFAD, Some(Self::DIENST), "Inhibit", &wofuer)
                    .await?;
                let marke: u32 = antwort.body().deserialize()?;
                self.gehalten = Some((v, marke));
            } else if let Some((v, marke)) = self.gehalten.take() {
                v.call_method(Some(Self::DIENST), Self::PFAD, Some(Self::DIENST), "UnInhibit", &(marke,)).await?;
            }
            Ok::<(), zbus::Error>(())
        });
        if let Err(e) = ergebnis {
            // Ohne Energieverwaltung geht die Übertragung trotzdem weiter
            eprintln!("nexplorer: Schlafsperre nicht {} ({e})", if halten { "bekommen" } else { "gelöst" });
        }
    }
}

/// Etwas Langes, das fertig ist: sein Titel und was dabei nicht ging
#[derive(Debug, Clone, PartialEq)]
pub struct Fertig {
    pub titel: String,
    pub fehler: Vec<String>,
}

/// Überschrift und Text der Mitteilung
fn wortlaut(fertig: &[Fertig]) -> (String, String) {
    const ZEILEN: usize = 4;
    let schief = fertig.iter().filter(|f| !f.fehler.is_empty()).count();
    let kopf = match (fertig.len(), schief) {
        (1, 0) => t!("Fertig").to_string(),
        (1, _) => t!("Fertig, aber nicht alles ging").to_string(),
        (n, 0) => tn!(n, "1 Auftrag fertig|{n} Aufträge fertig"),
        (n, _) => tn!(n, "1 Auftrag fertig, nicht alles ging|{n} Aufträge fertig, nicht alles ging"),
    };
    let mut zeilen: Vec<String> = fertig.iter().take(ZEILEN).map(|f| f.titel.clone()).collect();
    if fertig.len() > ZEILEN {
        zeilen.push(tf!("und {} weitere", fertig.len() - ZEILEN));
    }
    if let [Fertig { fehler, .. }] = fertig {
        match fehler.as_slice() {
            [] => {}
            [f] => zeilen.push(f.clone()),
            [fehler, rest @ ..] => zeilen.push(tf!("{fehler} (und {} weitere)", fehler, rest.len())),
        }
    }
    // Der Text darf Auszeichnung enthalten; Dateinamen sind keine
    let text = zeilen.join("\n").replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    (kopf, text)
}

/// Zeigt die Mitteilung. Wartet, bis sie angekommen ist: Gleich danach kann das Programm enden.
pub fn bescheid(fertig: &[Fertig]) {
    if fertig.is_empty() {
        return;
    }
    let (kopf, text) = wortlaut(fertig);
    let zeichen = "dev.nexapps.nexplorer";
    let ergebnis = zbus::block_on(async {
        let hinweise: HashMap<&str, Variant> = HashMap::from([("desktop-entry", Variant::from(zeichen))]);
        let dienst = "org.freedesktop.Notifications";
        verbinden()
            .await?
            .call_method(
                Some(dienst),
                "/org/freedesktop/Notifications",
                Some(dienst),
                "Notify",
                &("nexplorer", 0u32, zeichen, kopf.as_str(), text.as_str(), Vec::<&str>::new(), hinweise, -1i32),
            )
            .await?;
        Ok::<(), zbus::Error>(())
    });
    if let Err(e) = ergebnis {
        eprintln!("nexplorer: Mitteilung nicht angekommen ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ablauf(schritte: &[(bool, u64)]) -> Vec<bool> {
        let (tx, rx) = mpsc::channel();
        let faden = thread::spawn(move || {
            let mut aus = Vec::new();
            waechter(&rx, Duration::from_millis(100), |h| aus.push(h));
            aus
        });
        for (an, ms) in schritte {
            tx.send(*an).unwrap();
            thread::sleep(Duration::from_millis(*ms));
        }
        drop(tx);
        faden.join().unwrap()
    }

    #[test]
    fn kurzes_haelt_nichts_wach() {
        assert!(ablauf(&[(true, 10), (false, 200), (true, 10), (false, 200)]).is_empty());
    }

    #[test]
    fn langes_nimmt_und_loest_die_sperre_einmal() {
        assert_eq!(ablauf(&[(true, 300), (false, 50), (true, 300), (false, 50)]), [true, false, true, false]);
    }

    #[test]
    fn mitteilung() {
        let f = |t: &str, fehler: &[&str]| Fertig { titel: t.into(), fehler: fehler.iter().map(|s| s.to_string()).collect() };
        assert_eq!(wortlaut(&[f("„a <b>&“ kopieren", &[])]), ("Fertig".into(), "„a &lt;b&gt;&amp;“ kopieren".into()));
        let (kopf, text) = wortlaut(&[f("x", &["„y“: kein Platz", "z"])]);
        assert_eq!((kopf.as_str(), text.as_str()), ("Fertig, aber nicht alles ging", "x\n„y“: kein Platz (und 1 weitere)"));
        let viele: Vec<Fertig> = (0..6).map(|i| f(&i.to_string(), &[])).collect();
        assert_eq!(wortlaut(&viele), ("6 Aufträge fertig".into(), "0\n1\n2\n3\nund 2 weitere".into()));
    }
}
