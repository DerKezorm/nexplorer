//! Wie schnell eine Übertragung gerade ist und wie sie bisher lief: für die Anzeige der Geschwindigkeit, eine
//! Restzeit, die sich nach dem aktuellen Tempo richtet, und einen Verlauf wie im Windows-Explorer (x: wie weit,
//! y: wie schnell).

/// Misst höchstens einmal je Sekunde; dazwischen gemeldete Stände werden zusammengefasst
const TAKT: f64 = 1.0;
/// Gewicht einer neuen Messung in der geglätteten Geschwindigkeit
const GLAETTUNG: f64 = 0.3;
/// Höchstens ein Punkt je halbem Prozent: der Verlauf bleibt bei jeder Größe klein
const SCHRITT: f32 = 0.005;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tempomesser {
    /// Zeit in Sekunden und Bytes bei der letzten Messung
    basis: Option<(f64, u64)>,
    /// geglättete Geschwindigkeit in Bytes je Sekunde
    geglaettet: Option<f64>,
    /// (Anteil 0 bis 1, Bytes je Sekunde)
    verlauf: Vec<(f32, f32)>,
}

impl Tempomesser {
    /// Ein neuer Stand: `jetzt` in Sekunden seit einem beliebigen festen Zeitpunkt
    pub fn messen(&mut self, jetzt: f64, bytes: u64, gesamt: u64) {
        let Some((t0, b0)) = self.basis else {
            self.basis = Some((jetzt, bytes));
            return;
        };
        let dt = jetzt - t0;
        if dt < TAKT {
            return;
        }
        let tempo = bytes.saturating_sub(b0) as f64 / dt;
        self.geglaettet = Some(match self.geglaettet {
            Some(alt) => alt + GLAETTUNG * (tempo - alt),
            None => tempo,
        });
        self.basis = Some((jetzt, bytes));
        if gesamt == 0 {
            return;
        }
        let anteil = (bytes as f64 / gesamt as f64).min(1.0) as f32;
        match self.verlauf.last_mut() {
            // Zu nah am letzten Punkt: zusammenfassen statt anhängen
            Some(letzter) if anteil - letzter.0 < SCHRITT => {
                letzter.1 = (letzter.1 + tempo as f32) / 2.0;
            }
            _ => self.verlauf.push((anteil, tempo as f32)),
        }
    }

    /// Nach einer Pause neu ansetzen, damit sie nicht als Einbruch zählt
    pub fn neu_ansetzen(&mut self) {
        self.basis = None;
    }

    /// Geschwindigkeit in Bytes je Sekunde, sobald einmal gemessen
    pub fn tempo(&self) -> Option<f64> {
        self.geglaettet
    }

    /// Restzeit in Sekunden nach dem aktuellen Tempo
    pub fn restzeit(&self, bytes: u64, gesamt: u64) -> Option<f64> {
        let tempo = self.geglaettet.filter(|t| *t > 0.0)?;
        Some(gesamt.saturating_sub(bytes) as f64 / tempo)
    }

    pub fn verlauf(&self) -> &[(f32, f32)] {
        &self.verlauf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misst_je_sekunde_und_glaettet() {
        let mut m = Tempomesser::default();
        m.messen(0.0, 0, 1000);
        m.messen(0.5, 50, 1000);
        assert_eq!(m.tempo(), None, "vor der ersten vollen Sekunde gibt es noch kein Tempo");
        m.messen(1.0, 100, 1000);
        assert_eq!(m.tempo(), Some(100.0));
        assert_eq!(m.restzeit(100, 1000), Some(9.0));
        // Ein Sprung auf 200 B/s wird geglättet, nicht übernommen
        m.messen(2.0, 300, 1000);
        assert!((m.tempo().unwrap() - 130.0).abs() < 1e-9);
        assert_eq!(m.verlauf(), &[(0.1, 100.0), (0.3, 200.0)]);
    }

    #[test]
    fn verlauf_bleibt_klein_und_pause_zaehlt_nicht() {
        let mut m = Tempomesser::default();
        let gesamt = 1_000_000_000;
        m.messen(0.0, 0, gesamt);
        // 5.000 Sekunden mit je 100 kB: 0,01 % je Messung, also nur ein Punkt je halbem Prozent
        for i in 1..=5_000u64 {
            m.messen(i as f64, i * 100_000, gesamt);
        }
        assert!(m.verlauf().len() <= 101, "{} Punkte", m.verlauf().len());
        assert!(m.verlauf().windows(2).all(|w| w[1].0 > w[0].0));
        assert_eq!(m.tempo(), Some(100_000.0));
        // Pause: eine Minute ohne Meldung, danach weiter mit demselben Tempo
        m.neu_ansetzen();
        m.messen(5_060.0, 500_000_000, gesamt);
        m.messen(5_061.0, 500_100_000, gesamt);
        assert_eq!(m.tempo(), Some(100_000.0));
    }
}
