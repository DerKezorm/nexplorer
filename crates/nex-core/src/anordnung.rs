//! Die Anordnung eines Fensters: ein Baum aus Teilungen und Bereichen. Eine Teilung teilt eine Fläche nebeneinander
//! oder untereinander in zwei oder mehr Teile mit Anteilen; ein Bereich ist ein Blatt mit seinen Tabs (nur deren
//! Kennungen, die Seiten dazu hält die Oberfläche) und dem aktiven Tab.
//!
//! Als JSON so, wie die Oberfläche ihn hält und die Sitzung ihn speichert:
//! `{"t":"s","id":"s1","d":"r","k":[…],"z":[0.5,0.5]}` für eine Teilung (`d`: `r` nebeneinander, `c` untereinander)
//! und `{"t":"p","id":"b1","tabs":["t1","t2"],"a":0}` für einen Bereich.
//!
//! Alles hier ist rein: Jede Funktion nimmt einen Baum und gibt den neuen zurück, aufgeräumt mit [`norm`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Richtung {
    #[serde(rename = "r")]
    Nebeneinander,
    #[serde(rename = "c")]
    Untereinander,
}

/// Eine Seite eines Bereichs oder des Fensters, an der etwas andockt
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Seite {
    #[serde(rename = "l")]
    Links,
    #[serde(rename = "r")]
    Rechts,
    #[serde(rename = "t")]
    Oben,
    #[serde(rename = "b")]
    Unten,
}

impl Seite {
    /// Aus den Kürzeln der Oberfläche: `l`, `r`, `t`, `b`
    pub fn aus(kuerzel: &str) -> Option<Seite> {
        match kuerzel {
            "l" => Some(Seite::Links),
            "r" => Some(Seite::Rechts),
            "t" => Some(Seite::Oben),
            "b" => Some(Seite::Unten),
            _ => None,
        }
    }

    pub fn richtung(self) -> Richtung {
        match self {
            Seite::Links | Seite::Rechts => Richtung::Nebeneinander,
            Seite::Oben | Seite::Unten => Richtung::Untereinander,
        }
    }

    /// Kommt das Neue vor das Bestehende (links, oben)?
    fn davor(self) -> bool {
        matches!(self, Seite::Links | Seite::Oben)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Knoten {
    #[serde(rename = "s")]
    Teilung {
        #[serde(default)]
        id: String,
        d: Richtung,
        k: Vec<Knoten>,
        #[serde(default)]
        z: Vec<f64>,
    },
    #[serde(rename = "p")]
    Bereich {
        id: String,
        tabs: Vec<String>,
        #[serde(default)]
        a: usize,
    },
}

/// Ein neuer Bereich mit diesen Tabs, der erste aktiv
pub fn bereich(id: &str, tabs: &[&str]) -> Knoten {
    Knoten::Bereich { id: id.to_string(), tabs: tabs.iter().map(|t| t.to_string()).collect(), a: 0 }
}

impl Knoten {
    pub fn id(&self) -> &str {
        match self {
            Knoten::Teilung { id, .. } | Knoten::Bereich { id, .. } => id,
        }
    }

    /// Alle Bereiche in Lesereihenfolge (von links nach rechts, von oben nach unten)
    pub fn bereiche(&self) -> Vec<&Knoten> {
        let mut alle = Vec::new();
        self.sammeln(&mut alle);
        alle
    }

    fn sammeln<'a>(&'a self, alle: &mut Vec<&'a Knoten>) {
        match self {
            Knoten::Bereich { .. } => alle.push(self),
            Knoten::Teilung { k, .. } => k.iter().for_each(|c| c.sammeln(alle)),
        }
    }

    /// Der Bereich, in dem dieser Tab steht
    pub fn bereich_von(&self, tab: &str) -> Option<&str> {
        self.bereiche().into_iter().find_map(|b| match b {
            Knoten::Bereich { id, tabs, .. } if tabs.iter().any(|t| t == tab) => Some(id.as_str()),
            _ => None,
        })
    }

    fn finden_mut(&mut self, gesucht: &str) -> Option<&mut Knoten> {
        if self.id() == gesucht {
            return Some(self);
        }
        match self {
            Knoten::Teilung { k, .. } => k.iter_mut().find_map(|c| c.finden_mut(gesucht)),
            Knoten::Bereich { .. } => None,
        }
    }

    fn ids(&self, alle: &mut Vec<String>) {
        alle.push(self.id().to_string());
        if let Knoten::Teilung { k, .. } = self {
            k.iter().for_each(|c| c.ids(alle));
        }
    }

    /// Eine Kennung für eine neue Teilung, die es im Baum noch nicht gibt
    fn neue_teilung(&self) -> String {
        let mut alle = Vec::new();
        self.ids(&mut alle);
        let hoechste = alle.iter().filter_map(|i| i.strip_prefix('s')?.parse::<u64>().ok()).max().unwrap_or(0);
        format!("s{}", hoechste + 1)
    }
}

fn teilung(id: String, d: Richtung, k: Vec<Knoten>, z: Vec<f64>) -> Knoten {
    Knoten::Teilung { id, d, k, z }
}

/// Aufräumen: leere Bereiche entfallen, eine Teilung mit nur einem Teil wird durch ihn ersetzt, eine Teilung in einer
/// Teilung derselben Richtung geht in ihr auf (Anteile multipliziert). Anteile summieren danach auf 1, der aktive Tab
/// liegt in der Liste. Ganz leer: nichts.
pub fn norm(knoten: Knoten) -> Option<Knoten> {
    match knoten {
        Knoten::Bereich { id, tabs, a } => {
            if tabs.is_empty() {
                None
            } else {
                let a = a.min(tabs.len() - 1);
                Some(Knoten::Bereich { id, tabs, a })
            }
        }
        Knoten::Teilung { id, d, k, z } => {
            let n = k.len();
            // Fehlen Anteile oder sind sie unbrauchbar, bekommt jeder Teil gleich viel
            let z: Vec<f64> = if z.len() == n && z.iter().all(|v| v.is_finite() && *v > 0.0) {
                z
            } else {
                vec![1.0; n]
            };
            let (mut kinder, mut anteile) = (Vec::new(), Vec::new());
            for (kind, anteil) in k.into_iter().zip(z) {
                match norm(kind) {
                    None => {}
                    Some(Knoten::Teilung { d: dk, k: kk, z: zk, .. }) if dk == d => {
                        for (enkel, ze) in kk.into_iter().zip(zk) {
                            kinder.push(enkel);
                            anteile.push(ze * anteil);
                        }
                    }
                    Some(m) => {
                        kinder.push(m);
                        anteile.push(anteil);
                    }
                }
            }
            match kinder.len() {
                0 => None,
                1 => kinder.pop(),
                _ => {
                    let summe: f64 = anteile.iter().sum();
                    Some(teilung(id, d, kinder, anteile.into_iter().map(|v| v / summe).collect()))
                }
            }
        }
    }
}

fn aufgeraeumt(baum: Knoten, sonst: Knoten) -> Knoten {
    norm(baum).unwrap_or(sonst)
}

/// `ziel` (ein Bereich) wird halbiert, `neu` kommt an die `seite` daneben. Hat die Teilung darüber dieselbe Richtung,
/// wird `neu` ihr Geschwister und bekommt die Hälfte vom Anteil des Ziels; sonst wird das Ziel durch eine neue Teilung
/// [Ziel, neu] ersetzt, halb und halb.
pub fn teilen(baum: Knoten, ziel: &str, seite: Seite, neu: Knoten) -> Knoten {
    let sid = baum.neue_teilung();
    let mut neu = Some(neu);
    let ergebnis = teilen_in(baum, ziel, seite, &mut neu, &sid);
    aufgeraeumt(ergebnis.clone(), ergebnis)
}

fn teilen_in(knoten: Knoten, ziel: &str, seite: Seite, neu: &mut Option<Knoten>, sid: &str) -> Knoten {
    match knoten {
        Knoten::Bereich { ref id, .. } if id == ziel => match neu.take() {
            Some(n) => {
                let k = if seite.davor() { vec![n, knoten] } else { vec![knoten, n] };
                teilung(sid.to_string(), seite.richtung(), k, vec![0.5, 0.5])
            }
            None => knoten,
        },
        Knoten::Bereich { .. } => knoten,
        Knoten::Teilung { id, d, mut k, mut z } => {
            let stelle = k.iter().position(|c| matches!(c, Knoten::Bereich { id, .. } if id == ziel));
            if let (Some(i), true) = (stelle, d == seite.richtung()) {
                if let Some(n) = neu.take() {
                    let halb = z.get(i).copied().unwrap_or(1.0 / k.len() as f64) / 2.0;
                    if let Some(v) = z.get_mut(i) {
                        *v = halb;
                    }
                    let wo = if seite.davor() { i } else { i + 1 };
                    k.insert(wo, n);
                    if z.len() + 1 == k.len() {
                        z.insert(wo, halb);
                    }
                }
                return teilung(id, d, k, z);
            }
            let k = k.into_iter().map(|c| teilen_in(c, ziel, seite, neu, sid)).collect();
            teilung(id, d, k, z)
        }
    }
}

/// `neu` dockt ganz außen an der `seite` des Fensters an, über die volle Höhe oder Breite. Hat die Wurzel dieselbe
/// Richtung, kommt es vorn oder hinten dazu (Anteil 1/(n+1), die anderen schrumpfen gleichmäßig); sonst entsteht eine
/// neue Wurzel aus [neu, alte Wurzel], mit der Hälfte bei einem einzigen Bereich, sonst einem Drittel.
pub fn rand(baum: Knoten, seite: Seite, neu: Knoten) -> Knoten {
    let sid = baum.neue_teilung();
    let ergebnis = match baum {
        Knoten::Teilung { id, d, mut k, z } if d == seite.richtung() => {
            let n = k.len() as f64;
            let mut z: Vec<f64> = z.into_iter().map(|v| v * n / (n + 1.0)).collect();
            if seite.davor() {
                k.insert(0, neu);
                z.insert(0, 1.0 / (n + 1.0));
            } else {
                k.push(neu);
                z.push(1.0 / (n + 1.0));
            }
            teilung(id, d, k, z)
        }
        alt => {
            let anteil = if matches!(alt, Knoten::Bereich { .. }) { 0.5 } else { 1.0 / 3.0 };
            if seite.davor() {
                teilung(sid, seite.richtung(), vec![neu, alt], vec![anteil, 1.0 - anteil])
            } else {
                teilung(sid, seite.richtung(), vec![alt, neu], vec![1.0 - anteil, anteil])
            }
        }
    };
    aufgeraeumt(ergebnis.clone(), ergebnis)
}

/// `neu` kommt in der Teilung `teilung_id` zwischen Teil `i` und `i + 1`; beide geben je ein Drittel ab
pub fn naht(mut baum: Knoten, teilung_id: &str, i: usize, neu: Knoten) -> Knoten {
    if let Some(Knoten::Teilung { k, z, .. }) = baum.finden_mut(teilung_id) {
        if i + 1 < k.len() && z.len() == k.len() {
            let (a, b) = (z[i], z[i + 1]);
            z[i] = a * 2.0 / 3.0;
            z[i + 1] = b * 2.0 / 3.0;
            k.insert(i + 1, neu);
            z.insert(i + 1, (a + b) / 3.0);
        }
    }
    aufgeraeumt(baum.clone(), baum)
}

/// Nimmt den Tab aus seinem Bereich. Der aktive Tab bleibt derselbe, wenn es ihn noch gibt, sonst wird der rechte
/// Nachbar aktiv (am Ende der linke). Ein leer gewordener Bereich verschwindet, die Nachbarn rücken zusammen. Ohne
/// irgendeinen Tab: nichts.
pub fn tab_entfernen(baum: Knoten, tab: &str) -> Option<Knoten> {
    norm(tab_entfernen_in(baum, tab))
}

fn tab_entfernen_in(knoten: Knoten, tab: &str) -> Knoten {
    match knoten {
        Knoten::Bereich { id, mut tabs, mut a } => {
            if let Some(i) = tabs.iter().position(|t| t == tab) {
                tabs.remove(i);
                if i < a {
                    a -= 1;
                }
                a = a.min(tabs.len().saturating_sub(1));
            }
            Knoten::Bereich { id, tabs, a }
        }
        Knoten::Teilung { id, d, k, z } => {
            teilung(id, d, k.into_iter().map(|c| tab_entfernen_in(c, tab)).collect(), z)
        }
    }
}

/// Reiht den Tab in den Bereich ein, an `stelle` (sonst am Ende), und macht ihn dort aktiv
pub fn tab_einfuegen(mut baum: Knoten, bereich_id: &str, stelle: Option<usize>, tab: &str) -> Knoten {
    if let Some(Knoten::Bereich { tabs, a, .. }) = baum.finden_mut(bereich_id) {
        let wo = stelle.unwrap_or(tabs.len()).min(tabs.len());
        tabs.insert(wo, tab.to_string());
        *a = wo;
    }
    baum
}

/// Macht den Tab in seinem Bereich zum aktiven
pub fn tab_zeigen(mut baum: Knoten, tab: &str) -> Knoten {
    if let Some(bid) = baum.bereich_von(tab).map(str::to_string) {
        if let Some(Knoten::Bereich { tabs, a, .. }) = baum.finden_mut(&bid) {
            if let Some(i) = tabs.iter().position(|t| t == tab) {
                *a = i;
            }
        }
    }
    baum
}

/// Teilt die Teilung wieder gleichmäßig auf (Doppelklick auf eine Naht)
pub fn gleich_verteilen(mut baum: Knoten, teilung_id: &str) -> Knoten {
    if let Some(Knoten::Teilung { k, z, .. }) = baum.finden_mut(teilung_id) {
        *z = vec![1.0 / k.len() as f64; k.len()];
    }
    baum
}

// ── Flächen: wo jeder Bereich und jede Naht auf dem Bildschirm liegt ──

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rechteck {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rechteck {
    pub fn neu(x: f64, y: f64, w: f64, h: f64) -> Rechteck {
        Rechteck { x, y, w, h }
    }

    fn laenge(&self, d: Richtung) -> f64 {
        match d {
            Richtung::Nebeneinander => self.w,
            Richtung::Untereinander => self.h,
        }
    }

    fn anfang(&self, d: Richtung) -> f64 {
        match d {
            Richtung::Nebeneinander => self.x,
            Richtung::Untereinander => self.y,
        }
    }

    /// Ein Streifen dieses Rechtecks entlang `d`, von `von` bis `bis` (absolut)
    fn streifen(&self, d: Richtung, von: f64, bis: f64) -> Rechteck {
        match d {
            Richtung::Nebeneinander => Rechteck::neu(von, self.y, bis - von, self.h),
            Richtung::Untereinander => Rechteck::neu(self.x, von, self.w, bis - von),
        }
    }
}

/// Wie dick die Linie zwischen zwei Teilen ist und wie klein ein Bereich höchstens werden darf
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Masse {
    /// Breite der Linie zwischen zwei Teilen
    pub fuge: f64,
    /// Breite der Mittelleiste; stehen genau zwei Bereiche nebeneinander, steht sie statt der Linie dazwischen
    /// (0: nie)
    pub mitte: f64,
    pub mindest_breite: f64,
    pub mindest_hoehe: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Naht {
    pub teilung: String,
    /// Zwischen Teil `i` und `i + 1`
    pub i: usize,
    pub d: Richtung,
    pub r: Rechteck,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Flaechen {
    pub bereiche: BTreeMap<String, Rechteck>,
    pub teilungen: BTreeMap<String, Rechteck>,
    pub naehte: Vec<Naht>,
    /// Wo die Mittelleiste steht, wenn es sie gibt
    pub mitte: Option<Rechteck>,
    /// Die Bereiche in Lesereihenfolge
    pub reihe: Vec<String>,
}

/// Steht die Mittelleiste zwischen den Bereichen? (Genau zwei Bereiche nebeneinander)
pub fn mit_mitte(baum: &Knoten) -> bool {
    matches!(baum, Knoten::Teilung { d: Richtung::Nebeneinander, k, .. }
        if k.len() == 2 && k.iter().all(|c| matches!(c, Knoten::Bereich { .. })))
}

fn fuge_von(baum: &Knoten, teil: &Knoten, m: &Masse) -> f64 {
    if m.mitte > 0.0 && std::ptr::eq(baum, teil) && mit_mitte(baum) {
        m.mitte
    } else {
        m.fuge
    }
}

/// Die Grenzen der Teile einer Teilung, ganze Pixel, ohne Lücke außer den Fugen: je Teil (Anfang, Ende), absolut
fn grenzen(r: &Rechteck, d: Richtung, z: &[f64], fuge: f64) -> Vec<(f64, f64)> {
    let n = z.len();
    let frei = (r.laenge(d) - fuge * (n.saturating_sub(1)) as f64).max(0.0);
    let summe: f64 = z.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    let mut bisher = 0.0;
    let mut teile = Vec::with_capacity(n);
    for (i, v) in z.iter().enumerate() {
        let von = (bisher / summe * frei).round();
        bisher += v;
        let bis = if i + 1 == n { frei } else { (bisher / summe * frei).round() };
        let versatz = r.anfang(d) + fuge * i as f64;
        teile.push((versatz + von, versatz + bis));
    }
    teile
}

/// Wo alles liegt, wenn die Anordnung das Rechteck `ganz` füllt
pub fn flaechen(baum: &Knoten, ganz: Rechteck, m: &Masse) -> Flaechen {
    let mut f = Flaechen::default();
    flaechen_in(baum, baum, ganz, m, &mut f);
    f
}

fn flaechen_in(wurzel: &Knoten, knoten: &Knoten, r: Rechteck, m: &Masse, f: &mut Flaechen) {
    match knoten {
        Knoten::Bereich { id, .. } => {
            f.bereiche.insert(id.clone(), r);
            f.reihe.push(id.clone());
        }
        Knoten::Teilung { id, d, k, z } => {
            f.teilungen.insert(id.clone(), r);
            let fuge = fuge_von(wurzel, knoten, m);
            let teile = grenzen(&r, *d, z, fuge);
            for (i, (kind, (von, bis))) in k.iter().zip(&teile).enumerate() {
                flaechen_in(wurzel, kind, r.streifen(*d, *von, *bis), m, f);
                if i + 1 < k.len() {
                    let naht = r.streifen(*d, *bis, *bis + fuge);
                    if fuge == m.fuge {
                        f.naehte.push(Naht { teilung: id.clone(), i, d: *d, r: naht });
                    } else {
                        f.mitte = Some(naht);
                    }
                }
            }
        }
    }
}

/// Wie viel Platz ein Teil entlang `d` mindestens braucht, damit kein Bereich darin zu klein wird
pub fn mindestens(knoten: &Knoten, d: Richtung, m: &Masse) -> f64 {
    match knoten {
        Knoten::Bereich { .. } => match d {
            Richtung::Nebeneinander => m.mindest_breite,
            Richtung::Untereinander => m.mindest_hoehe,
        },
        Knoten::Teilung { d: dk, k, .. } if *dk == d => {
            k.iter().map(|c| mindestens(c, d, m)).sum::<f64>() + m.fuge * (k.len().saturating_sub(1)) as f64
        }
        Knoten::Teilung { k, .. } => k.iter().map(|c| mindestens(c, d, m)).fold(0.0, f64::max),
    }
}

/// An der Naht zwischen Teil `i` und `i + 1` der Teilung ziehen: `pos` ist, wo die Naht beginnen soll (absolut, in
/// derselben Fläche wie `ganz`). Keiner der beiden Teile wird kleiner, als seine Bereiche es erlauben; geht das gar
/// nicht, bleibt alles, wie es ist.
pub fn naht_ziehen(mut baum: Knoten, ganz: Rechteck, m: &Masse, teilung_id: &str, i: usize, pos: f64) -> Knoten {
    let f = flaechen(&baum, ganz, m);
    let Some(r) = f.teilungen.get(teilung_id).copied() else {
        return baum;
    };
    let fuge = if baum.id() == teilung_id { fuge_von(&baum, &baum, m) } else { m.fuge };
    if let Some(Knoten::Teilung { d, k, z, .. }) = baum.finden_mut(teilung_id) {
        if i + 1 >= k.len() || z.len() != k.len() {
            return baum;
        }
        let n = k.len();
        let frei = (r.laenge(*d) - fuge * (n - 1) as f64).max(1.0);
        let summe: f64 = z.iter().sum();
        let vorher: f64 = z[..i].iter().sum::<f64>() / summe * frei;
        let zusammen = (z[i] + z[i + 1]) / summe * frei;
        let (min_a, min_b) = (mindestens(&k[i], *d, m), mindestens(&k[i + 1], *d, m));
        if zusammen < min_a + min_b {
            return baum;
        }
        let gewollt = pos - r.anfang(*d) - fuge * i as f64 - vorher;
        let a = gewollt.clamp(min_a, zusammen - min_b);
        let anteil = (z[i] + z[i + 1]) / summe;
        z[i] = a / frei;
        z[i + 1] = anteil - z[i];
        let neu_summe: f64 = z.iter().sum();
        z.iter_mut().for_each(|v| *v /= neu_summe);
    }
    baum
}

// ── Einen Tab ziehen und ablegen ──

/// Wohin ein gezogener Tab fallen kann
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k")]
pub enum Ziel {
    /// In die Tab-Leiste eines Bereichs, vor den Tab an `stelle` (so viele wie Tabs: ans Ende). Auch das Umsortieren.
    #[serde(rename = "leiste")]
    Leiste { bereich: String, stelle: usize },
    /// Ins Andock-Kreuz eines Bereichs: ohne Seite in die Mitte (als letzter Tab dorthin), sonst den Bereich teilen
    #[serde(rename = "kreuz")]
    Kreuz {
        bereich: String,
        #[serde(default)]
        seite: Option<Seite>,
    },
    /// Auf die Naht zwischen Teil `i` und `i + 1` einer Teilung
    #[serde(rename = "naht")]
    Naht { teilung: String, i: usize },
    /// Ganz außen an einen Rand des Fensters
    #[serde(rename = "rand")]
    Rand { seite: Seite },
}

/// Legt den Tab am Ziel ab. Mit `kopie` bleibt er, wo er ist, und `kopie` (ein neuer Tab mit demselben Ordner) kommt
/// dorthin; sonst zieht er selbst um, und sein Bereich verschwindet, wenn er der letzte war. Entsteht ein neuer
/// Bereich, heißt er `neuer_bereich`. Der Tab ist danach in seinem Bereich der aktive.
pub fn ablegen(baum: Knoten, tab: &str, kopie: Option<&str>, ziel: &Ziel, neuer_bereich: &str) -> Knoten {
    let (quelle, alte_stelle) = match baum.bereiche().into_iter().find_map(|b| match b {
        Knoten::Bereich { id, tabs, .. } => tabs.iter().position(|t| t == tab).map(|i| (id.clone(), i)),
        _ => None,
    }) {
        Some(q) => q,
        None => return baum,
    };
    let vorher = baum.clone();
    let wandert = kopie.unwrap_or(tab);
    // Erst herausnehmen, aufgeräumt wird zuletzt: so gibt es Bereich und Naht des Ziels noch
    let baum = if kopie.is_some() { baum } else { tab_entfernen_in(baum, tab) };
    let neu = || bereich(neuer_bereich, &[wandert]);
    let ergebnis = match ziel {
        Ziel::Leiste { bereich: b, stelle } => {
            let stelle = if kopie.is_none() && *b == quelle && alte_stelle < *stelle { stelle - 1 } else { *stelle };
            tab_einfuegen(baum, b, Some(stelle), wandert)
        }
        Ziel::Kreuz { bereich: b, seite: None } => tab_einfuegen(baum, b, None, wandert),
        Ziel::Kreuz { bereich: b, seite: Some(s) } => teilen(baum, b, *s, neu()),
        Ziel::Naht { teilung, i } => naht(baum, teilung, *i, neu()),
        Ziel::Rand { seite } => rand(baum, *seite, neu()),
    };
    match norm(ergebnis) {
        Some(n) if n.bereich_von(wandert).is_some() => n,
        _ => vorher,
    }
}

/// Ein Ziel, das beim Ziehen angeboten wird: wo es hingehört (`bei`: der Bereich, die Naht, das ganze Fenster) und wo
/// der Tab danach steht (`vorschau`: genau das Rechteck, das sein Bereich nach dem Ablegen hat)
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Angebot {
    #[serde(flatten)]
    pub ziel: Ziel,
    pub bei: Rechteck,
    pub vorschau: Rechteck,
}

/// Die Ziele, die beim Ziehen dieses Tabs angeboten werden (ohne die Tab-Leisten, die gehen immer): das Kreuz jedes
/// Bereichs, jede Naht, die vier Ränder. Ein Ziel, nach dem ein Bereich zu klein würde, fehlt; ebenso alles am eigenen
/// Bereich, wenn der Tab dort allein ist und nicht kopiert wird (es änderte sich nichts).
pub fn ziele(baum: &Knoten, ganz: Rechteck, m: &Masse, tab: &str, kopieren: bool) -> Vec<Angebot> {
    let Some(quelle) = baum.bereich_von(tab).map(str::to_string) else {
        return Vec::new();
    };
    let allein = !kopieren
        && matches!(baum.bereiche().into_iter().find(|b| b.id() == quelle), Some(Knoten::Bereich { tabs, .. }) if tabs.len() == 1);
    let jetzt = flaechen(baum, ganz, m);
    let kopie = "_kopie";
    let neuer = "_neu";
    let mut moeglich: Vec<(Ziel, Rechteck)> = Vec::new();
    for b in &jetzt.reihe {
        if allein && *b == quelle {
            continue;
        }
        for seite in [None, Some(Seite::Links), Some(Seite::Rechts), Some(Seite::Oben), Some(Seite::Unten)] {
            moeglich.push((Ziel::Kreuz { bereich: b.clone(), seite }, jetzt.bereiche[b]));
        }
    }
    for n in &jetzt.naehte {
        moeglich.push((Ziel::Naht { teilung: n.teilung.clone(), i: n.i }, n.r));
    }
    if let (Some(r), Knoten::Teilung { id, .. }) = (jetzt.mitte, baum) {
        moeglich.push((Ziel::Naht { teilung: id.clone(), i: 0 }, r));
    }
    if !(allein && matches!(baum, Knoten::Bereich { .. })) {
        for seite in [Seite::Links, Seite::Rechts, Seite::Oben, Seite::Unten] {
            moeglich.push((Ziel::Rand { seite }, ganz));
        }
    }
    let wandert = if kopieren { kopie } else { tab };
    moeglich
        .into_iter()
        .filter_map(|(ziel, bei)| {
            let danach = ablegen(baum.clone(), tab, kopieren.then_some(kopie), &ziel, neuer);
            let f = flaechen(&danach, ganz, m);
            let vorschau = *f.bereiche.get(danach.bereich_von(wandert)?)?;
            gross_genug(&jetzt, &f, m).then_some(Angebot { ziel, bei, vorschau })
        })
        .collect()
}

/// Ist nach dem Ablegen jeder Bereich mindestens so groß wie verlangt? Einer, der es vorher schon nicht war, darf es
/// bleiben, solange er nicht noch kleiner wird.
fn gross_genug(vorher: &Flaechen, nachher: &Flaechen, m: &Masse) -> bool {
    nachher.bereiche.iter().all(|(id, r)| {
        let alt = vorher.bereiche.get(id);
        let breit = r.w >= m.mindest_breite || alt.is_some_and(|a| r.w >= a.w);
        let hoch = r.h >= m.mindest_hoehe || alt.is_some_and(|a| r.h >= a.h);
        breit && hoch
    })
}

/// Der Nachbarbereich von `von` in Richtung `seite` (für Strg+Alt+Pfeil): einer, der an dieser Kante anliegt und mit
/// ihr überlappt. Gibt es mehrere, der auf Höhe (bzw. Breite) der Mitte von `von`, sonst der mit der größten
/// Überlappung. `luecke` ist, wie breit es zwischen zwei Bereichen höchstens sein kann (Fuge oder Mittelleiste).
pub fn nachbar(f: &Flaechen, von: &str, seite: Seite, luecke: f64) -> Option<String> {
    let r = *f.bereiche.get(von)?;
    let quer = seite.richtung() == Richtung::Nebeneinander;
    // (Kante von r, Kante des Nachbarn) entlang der Richtung; dazu die Spanne quer dazu
    let kante = |q: &Rechteck| match seite {
        Seite::Links => (r.x, q.x + q.w),
        Seite::Rechts => (q.x, r.x + r.w),
        Seite::Oben => (r.y, q.y + q.h),
        Seite::Unten => (q.y, r.y + r.h),
    };
    let spanne = |q: &Rechteck| if quer { (q.y, q.y + q.h) } else { (q.x, q.x + q.w) };
    let (von_a, von_b) = spanne(&r);
    let mitte = (von_a + von_b) / 2.0;
    f.reihe
        .iter()
        .filter(|id| id.as_str() != von)
        .filter_map(|id| {
            let q = f.bereiche.get(id)?;
            let (weiter, nah) = kante(q);
            let abstand = weiter - nah;
            let (a, b) = spanne(q);
            let ueberlapp = von_b.min(b) - von_a.max(a);
            (abstand >= -0.5 && abstand <= luecke + 0.5 && ueberlapp > 0.0).then(|| {
                let auf_mitte = a <= mitte && mitte < b;
                (id.clone(), auf_mitte, ueberlapp)
            })
        })
        .max_by(|x, y| (x.1, x.2).partial_cmp(&(y.1, y.2)).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(id, ..)| id)
}

/// Eine gespeicherte Anordnung (Sitzung), aufgeräumt; `None`, wenn sie nicht zu gebrauchen ist: leer, oder ein Bereich
/// oder Tab kommt doppelt vor
pub fn pruefen(baum: Knoten) -> Option<Knoten> {
    let k = norm(baum)?;
    let mut gesehen = std::collections::HashSet::new();
    let doppelt = k.bereiche().iter().any(|b| match b {
        Knoten::Bereich { id, tabs, .. } => !gesehen.insert(id.clone()) || tabs.iter().any(|t| !gesehen.insert(t.clone())),
        _ => false,
    });
    (!doppelt).then_some(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str) -> Knoten {
        bereich(id, &[&format!("t{id}")])
    }

    fn masse() -> Masse {
        Masse { fuge: 1.0, mitte: 0.0, mindest_breite: 100.0, mindest_hoehe: 80.0 }
    }

    fn anteile(k: &Knoten) -> Vec<f64> {
        match k {
            Knoten::Teilung { z, .. } => z.iter().map(|v| (v * 1000.0).round() / 1000.0).collect(),
            _ => vec![],
        }
    }

    fn kinder(k: &Knoten) -> Vec<String> {
        match k {
            Knoten::Teilung { k, .. } => k.iter().map(|c| c.id().to_string()).collect(),
            _ => vec![],
        }
    }

    #[test]
    fn liest_und_schreibt_das_json_der_attrappe() {
        let text = r#"{"t":"s","id":"s1","d":"r","k":[{"t":"p","id":"b1","tabs":["t1","t2"],"a":1},
                      {"t":"p","id":"b2","tabs":["t3"],"a":0}],"z":[0.55,0.45]}"#;
        let baum: Knoten = serde_json::from_str(text).unwrap();
        assert_eq!(baum.bereiche().len(), 2);
        assert_eq!(baum.bereich_von("t3"), Some("b2"));
        let zurueck: Knoten = serde_json::from_str(&serde_json::to_string(&baum).unwrap()).unwrap();
        assert_eq!(zurueck, baum);
    }

    #[test]
    fn norm_raeumt_leere_einzelne_und_gleichgerichtete_teilungen_auf() {
        let innen = teilung("s2".into(), Richtung::Nebeneinander, vec![p("b2"), p("b3")], vec![0.5, 0.5]);
        let leer = bereich("b4", &[]);
        let einzeln = teilung("s3".into(), Richtung::Untereinander, vec![p("b5")], vec![1.0]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), innen, leer, einzeln],
                           vec![0.25, 0.5, 0.1, 0.15]);
        let n = norm(baum).unwrap();
        assert_eq!(kinder(&n), ["b1", "b2", "b3", "b5"]);
        // b2 und b3 teilen sich die Hälfte, der leere Bereich gibt seinen Anteil an alle ab
        let s = 0.9;
        assert_eq!(anteile(&n), [0.25 / s, 0.25 / s, 0.25 / s, 0.15 / s].map(|v| (v * 1000.0_f64).round() / 1000.0));
        assert_eq!(norm(bereich("b1", &[])), None);
    }

    #[test]
    fn norm_holt_den_aktiven_tab_in_die_liste() {
        let b = Knoten::Bereich { id: "b1".into(), tabs: vec!["t1".into()], a: 5 };
        assert!(matches!(norm(b), Some(Knoten::Bereich { a: 0, .. })));
    }

    #[test]
    fn teilen_eines_einzelnen_bereichs_ergibt_halb_und_halb() {
        let n = teilen(p("b1"), "b1", Seite::Rechts, p("b2"));
        assert_eq!(kinder(&n), ["b1", "b2"]);
        assert_eq!(anteile(&n), [0.5, 0.5]);
        assert!(matches!(n, Knoten::Teilung { d: Richtung::Nebeneinander, .. }));
        let n = teilen(p("b1"), "b1", Seite::Oben, p("b2"));
        assert_eq!(kinder(&n), ["b2", "b1"]);
        assert!(matches!(n, Knoten::Teilung { d: Richtung::Untereinander, .. }));
    }

    #[test]
    fn teilen_in_gleicher_richtung_gibt_die_haelfte_des_ziels_ab() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.6, 0.4]);
        let n = teilen(baum, "b1", Seite::Rechts, p("b3"));
        assert_eq!(kinder(&n), ["b1", "b3", "b2"]);
        assert_eq!(anteile(&n), [0.3, 0.3, 0.4]);
    }

    #[test]
    fn teilen_quer_ersetzt_das_ziel_durch_eine_neue_teilung() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.6, 0.4]);
        let n = teilen(baum, "b2", Seite::Unten, p("b3"));
        assert_eq!(kinder(&n), ["b1", "s2"]);
        assert_eq!(anteile(&n), [0.6, 0.4]);
        let Knoten::Teilung { k, .. } = &n else { panic!() };
        assert_eq!(kinder(&k[1]), ["b2", "b3"]);
        assert!(matches!(k[1], Knoten::Teilung { d: Richtung::Untereinander, .. }));
    }

    #[test]
    fn rand_an_einem_bereich_halbiert() {
        let n = rand(p("b1"), Seite::Links, p("b2"));
        assert_eq!(kinder(&n), ["b2", "b1"]);
        assert_eq!(anteile(&n), [0.5, 0.5]);
    }

    #[test]
    fn rand_in_gleicher_richtung_haengt_an_und_alle_schrumpfen() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.6, 0.4]);
        let n = rand(baum, Seite::Rechts, p("b3"));
        assert_eq!(kinder(&n), ["b1", "b2", "b3"]);
        assert_eq!(anteile(&n), [0.4, 0.267, 0.333]);
    }

    #[test]
    fn rand_quer_macht_eine_neue_wurzel_mit_einem_drittel() {
        let baum = teilung("s1".into(), Richtung::Untereinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        let n = rand(baum, Seite::Links, p("b3"));
        assert_eq!(kinder(&n), ["b3", "s1"]);
        assert_eq!(anteile(&n), [0.333, 0.667]);
        assert!(matches!(n, Knoten::Teilung { d: Richtung::Nebeneinander, .. }));
        assert_ne!(n.id(), "s1");
    }

    #[test]
    fn naht_nimmt_beiden_nachbarn_je_ein_drittel() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.6, 0.4]);
        let n = naht(baum, "s1", 0, p("b3"));
        assert_eq!(kinder(&n), ["b1", "b3", "b2"]);
        assert_eq!(anteile(&n), [0.4, 0.333, 0.267]);
    }

    #[test]
    fn der_letzte_tab_eines_bereichs_nimmt_den_bereich_mit() {
        let unten = teilung("s2".into(), Richtung::Untereinander, vec![p("b2"), p("b3")], vec![0.5, 0.5]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), unten], vec![0.5, 0.5]);
        let n = tab_entfernen(baum, "tb3").unwrap();
        // Die untere Teilung hat nur noch b2, also steht b2 direkt neben b1
        assert_eq!(kinder(&n), ["b1", "b2"]);
        let n = tab_entfernen(n, "tb1").unwrap();
        assert_eq!(n.id(), "b2");
        assert_eq!(tab_entfernen(n, "tb2"), None);
    }

    #[test]
    fn tab_entfernen_behaelt_den_aktiven_tab() {
        let b = Knoten::Bereich { id: "b1".into(), tabs: vec!["t1".into(), "t2".into(), "t3".into()], a: 2 };
        let Some(Knoten::Bereich { tabs, a, .. }) = tab_entfernen(b.clone(), "t1") else { panic!() };
        assert_eq!(tabs[a], "t3");
        // Der aktive geht: sein rechter Nachbar, am Ende der linke
        let Some(Knoten::Bereich { tabs, a, .. }) = tab_entfernen(b, "t3") else { panic!() };
        assert_eq!(tabs[a], "t2");
    }

    #[test]
    fn einfuegen_und_zeigen() {
        let b = bereich("b1", &["t1", "t2"]);
        let b = tab_einfuegen(b, "b1", Some(1), "t9");
        let Knoten::Bereich { tabs, a, .. } = &b else { panic!() };
        assert_eq!(tabs, &["t1", "t9", "t2"]);
        assert_eq!(*a, 1);
        let Knoten::Bereich { a, .. } = tab_zeigen(b, "t2") else { panic!() };
        assert_eq!(a, 2);
    }

    #[test]
    fn flaechen_fuellen_alles_ohne_luecke() {
        let unten = teilung("s2".into(), Richtung::Untereinander, vec![p("b2"), p("b3")], vec![0.5, 0.5]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), unten], vec![1.0 / 3.0, 2.0 / 3.0]);
        let f = flaechen(&baum, Rechteck::neu(0.0, 0.0, 901.0, 601.0), &masse());
        assert_eq!(f.reihe, ["b1", "b2", "b3"]);
        assert_eq!(f.bereiche["b1"], Rechteck::neu(0.0, 0.0, 300.0, 601.0));
        assert_eq!(f.bereiche["b2"], Rechteck::neu(301.0, 0.0, 600.0, 300.0));
        assert_eq!(f.bereiche["b3"], Rechteck::neu(301.0, 301.0, 600.0, 300.0));
        assert_eq!(f.naehte.len(), 2);
        assert_eq!(f.naehte[0].r, Rechteck::neu(300.0, 0.0, 1.0, 601.0));
        assert_eq!(f.naehte[1].r, Rechteck::neu(301.0, 300.0, 600.0, 1.0));
        assert_eq!(f.mitte, None);
    }

    #[test]
    fn zwei_nebeneinander_haben_die_mittelleiste_statt_der_naht() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        let m = Masse { mitte: 40.0, ..masse() };
        let f = flaechen(&baum, Rechteck::neu(0.0, 0.0, 1040.0, 500.0), &m);
        assert_eq!(f.mitte, Some(Rechteck::neu(500.0, 0.0, 40.0, 500.0)));
        assert!(f.naehte.is_empty());
        assert_eq!(f.bereiche["b2"].x, 540.0);
        // Untereinander gibt es keine Mittelleiste
        let baum = teilung("s1".into(), Richtung::Untereinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        assert_eq!(flaechen(&baum, Rechteck::neu(0.0, 0.0, 1040.0, 500.0), &m).mitte, None);
    }

    #[test]
    fn mindestens_zaehlt_verschachtelte_bereiche() {
        let unten = teilung("s2".into(), Richtung::Untereinander, vec![p("b2"), p("b3")], vec![0.5, 0.5]);
        let quer = teilung("s3".into(), Richtung::Nebeneinander, vec![p("b4"), p("b5")], vec![0.5, 0.5]);
        assert_eq!(mindestens(&unten, Richtung::Untereinander, &masse()), 161.0);
        assert_eq!(mindestens(&unten, Richtung::Nebeneinander, &masse()), 100.0);
        assert_eq!(mindestens(&quer, Richtung::Nebeneinander, &masse()), 201.0);
    }

    #[test]
    fn naht_ziehen_haelt_die_mindestgroesse() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        let ganz = Rechteck::neu(0.0, 0.0, 1001.0, 400.0);
        let n = naht_ziehen(baum.clone(), ganz, &masse(), "s1", 0, 250.0);
        assert_eq!(flaechen(&n, ganz, &masse()).bereiche["b1"].w, 250.0);
        let n = naht_ziehen(baum.clone(), ganz, &masse(), "s1", 0, 10.0);
        assert_eq!(flaechen(&n, ganz, &masse()).bereiche["b1"].w, 100.0);
        let n = naht_ziehen(baum.clone(), ganz, &masse(), "s1", 0, 990.0);
        assert_eq!(flaechen(&n, ganz, &masse()).bereiche["b2"].w, 100.0);
        // Zu eng für beide: es bleibt, wie es ist
        let eng = Rechteck::neu(0.0, 0.0, 150.0, 400.0);
        assert_eq!(naht_ziehen(baum, eng, &masse(), "s1", 0, 20.0), teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]));
    }

    #[test]
    fn naht_ziehen_an_der_mittelleiste_und_tief_im_baum() {
        let m = Masse { mitte: 40.0, ..masse() };
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        let ganz = Rechteck::neu(0.0, 0.0, 1040.0, 400.0);
        let n = naht_ziehen(baum, ganz, &m, "s1", 0, 300.0);
        assert_eq!(flaechen(&n, ganz, &m).mitte, Some(Rechteck::neu(300.0, 0.0, 40.0, 400.0)));

        let unten = teilung("s2".into(), Richtung::Untereinander, vec![p("b2"), p("b3")], vec![0.5, 0.5]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), unten], vec![0.5, 0.5]);
        let ganz = Rechteck::neu(0.0, 0.0, 1001.0, 501.0);
        let n = naht_ziehen(baum, ganz, &masse(), "s2", 0, 400.0);
        let f = flaechen(&n, ganz, &masse());
        assert_eq!(f.bereiche["b2"].h, 400.0);
        assert_eq!(f.bereiche["b3"].h, 100.0);
    }

    #[test]
    fn gleich_verteilen_setzt_alle_anteile_gleich() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2"), p("b3")], vec![0.6, 0.3, 0.1]);
        assert_eq!(anteile(&gleich_verteilen(baum, "s1")), [0.333, 0.333, 0.333]);
    }
    fn tabs_von(baum: &Knoten, bid: &str) -> Vec<String> {
        baum.bereiche()
            .into_iter()
            .find_map(|b| match b {
                Knoten::Bereich { id, tabs, .. } if id == bid => Some(tabs.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    fn aktiv_in(baum: &Knoten, bid: &str) -> String {
        baum.bereiche()
            .into_iter()
            .find_map(|b| match b {
                Knoten::Bereich { id, tabs, a } if id == bid => Some(tabs[*a].clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    fn kreuz(b: &str, s: Option<Seite>) -> Ziel {
        Ziel::Kreuz { bereich: b.into(), seite: s }
    }

    #[test]
    fn ablegen_rechts_im_kreuz_teilt_den_bereich() {
        let baum = bereich("b1", &["t1", "t2"]);
        let n = ablegen(baum, "t2", None, &kreuz("b1", Some(Seite::Rechts)), "b2");
        assert_eq!(kinder(&n), vec!["b1", "b2"]);
        assert_eq!(tabs_von(&n, "b1"), vec!["t1"]);
        assert_eq!(tabs_von(&n, "b2"), vec!["t2"]);
        assert_eq!(anteile(&n), vec![0.5, 0.5]);
    }

    #[test]
    fn der_letzte_tab_nimmt_seinen_bereich_mit_ohne_leere_teilungen() {
        // b1 | (b2 über b3); der einzige Tab von b3 geht in die Mitte von b1
        let rechts = teilung("s2".into(), Richtung::Untereinander, vec![p("b2"), p("b3")], vec![0.5, 0.5]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), rechts], vec![0.5, 0.5]);
        let n = ablegen(baum, "tb3", None, &kreuz("b1", None), "b9");
        assert_eq!(kinder(&n), vec!["b1", "b2"]);
        assert_eq!(tabs_von(&n, "b1"), vec!["tb1", "tb3"]);
        assert_eq!(aktiv_in(&n, "b1"), "tb3");
        assert_eq!(n.bereiche().len(), 2);
    }

    #[test]
    fn umsortieren_in_derselben_leiste() {
        let baum = bereich("b1", &["t1", "t2", "t3"]);
        let ans_ende = ablegen(baum.clone(), "t1", None, &Ziel::Leiste { bereich: "b1".into(), stelle: 3 }, "x");
        assert_eq!(tabs_von(&ans_ende, "b1"), vec!["t2", "t3", "t1"]);
        assert_eq!(aktiv_in(&ans_ende, "b1"), "t1");
        let nach_vorn = ablegen(baum.clone(), "t3", None, &Ziel::Leiste { bereich: "b1".into(), stelle: 0 }, "x");
        assert_eq!(tabs_von(&nach_vorn, "b1"), vec!["t3", "t1", "t2"]);
        // Vor sich selbst oder hinter sich abgelegt: bleibt, wo er ist
        let gleich = ablegen(baum, "t2", None, &Ziel::Leiste { bereich: "b1".into(), stelle: 2 }, "x");
        assert_eq!(tabs_von(&gleich, "b1"), vec!["t1", "t2", "t3"]);
    }

    #[test]
    fn mit_kopie_bleibt_der_tab_und_die_kopie_kommt_dazu() {
        let baum = bereich("b1", &["t1"]);
        let n = ablegen(baum, "t1", Some("t7"), &Ziel::Rand { seite: Seite::Unten }, "b2");
        assert_eq!(tabs_von(&n, "b1"), vec!["t1"]);
        assert_eq!(tabs_von(&n, "b2"), vec!["t7"]);
        assert!(matches!(n, Knoten::Teilung { d: Richtung::Untereinander, .. }));
    }

    #[test]
    fn auf_die_naht_kommt_ein_dritter_dazwischen() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![bereich("b1", &["t1", "t2"]), p("b2")],
                           vec![0.5, 0.5]);
        let n = ablegen(baum, "t2", None, &Ziel::Naht { teilung: "s1".into(), i: 0 }, "b3");
        assert_eq!(kinder(&n), vec!["b1", "b3", "b2"]);
        assert_eq!(anteile(&n), vec![0.333, 0.333, 0.333]);
    }

    #[test]
    fn am_rand_ueber_die_volle_hoehe() {
        let rechts = teilung("s2".into(), Richtung::Untereinander, vec![bereich("b2", &["t2", "t3"]), p("b3")],
                             vec![0.5, 0.5]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), rechts], vec![0.5, 0.5]);
        let n = ablegen(baum, "t3", None, &Ziel::Rand { seite: Seite::Links }, "b4");
        assert_eq!(kinder(&n), vec!["b4", "b1", "s2"]);
        let f = flaechen(&n, Rechteck::neu(0.0, 0.0, 900.0, 600.0), &masse());
        assert_eq!(f.bereiche["b4"].h, 600.0);
        assert_eq!(f.bereiche["b4"].x, 0.0);
    }

    #[test]
    fn ablegen_mit_unbekanntem_tab_aendert_nichts() {
        let baum = bereich("b1", &["t1"]);
        assert_eq!(ablegen(baum.clone(), "t9", None, &kreuz("b1", Some(Seite::Links)), "b2"), baum);
    }

    fn ganz() -> Rechteck {
        Rechteck::neu(0.0, 0.0, 901.0, 601.0)
    }

    fn hat(a: &[Angebot], z: &Ziel) -> bool {
        a.iter().any(|x| x.ziel == *z)
    }

    #[test]
    fn der_einzige_tab_hat_an_seinem_bereich_keine_ziele_ausser_mit_strg() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        let a = ziele(&baum, ganz(), &masse(), "tb1", false);
        assert!(!a.iter().any(|x| matches!(&x.ziel, Ziel::Kreuz { bereich, .. } if bereich == "b1")));
        assert!(hat(&a, &kreuz("b2", None)));
        assert!(hat(&a, &Ziel::Naht { teilung: "s1".into(), i: 0 }));
        assert!(hat(&a, &Ziel::Rand { seite: Seite::Oben }));
        let k = ziele(&baum, ganz(), &masse(), "tb1", true);
        assert!(hat(&k, &kreuz("b1", Some(Seite::Unten))));

        // Ein einziger Bereich mit einem Tab: gar nichts, mit Strg das volle Kreuz und die Ränder
        let allein = p("b1");
        assert!(ziele(&allein, ganz(), &masse(), "tb1", false).is_empty());
        assert_eq!(ziele(&allein, ganz(), &masse(), "tb1", true).len(), 9);
    }

    #[test]
    fn zu_kleine_ziele_werden_nicht_angeboten() {
        // 150 breit: halbiert wären es 75, weniger als 100; untereinander passt es (300 hoch, halb 150)
        let baum = bereich("b1", &["t1", "t2"]);
        let r = Rechteck::neu(0.0, 0.0, 150.0, 300.0);
        let a = ziele(&baum, r, &masse(), "t2", false);
        assert!(!hat(&a, &kreuz("b1", Some(Seite::Links))));
        assert!(!hat(&a, &kreuz("b1", Some(Seite::Rechts))));
        assert!(!hat(&a, &Ziel::Rand { seite: Seite::Rechts }));
        assert!(hat(&a, &kreuz("b1", Some(Seite::Oben))));
        assert!(hat(&a, &kreuz("b1", None)));
        // Eine Naht, deren Drittel zu schmal wäre, auch nicht
        let zwei = teilung("s1".into(), Richtung::Nebeneinander, vec![bereich("b1", &["t1", "t2"]), p("b2")],
                           vec![0.5, 0.5]);
        let eng = ziele(&zwei, Rechteck::neu(0.0, 0.0, 280.0, 300.0), &masse(), "t2", false);
        assert!(!hat(&eng, &Ziel::Naht { teilung: "s1".into(), i: 0 }));
        let weit = ziele(&zwei, Rechteck::neu(0.0, 0.0, 400.0, 300.0), &masse(), "t2", false);
        assert!(hat(&weit, &Ziel::Naht { teilung: "s1".into(), i: 0 }));
    }

    #[test]
    fn die_vorschau_ist_genau_der_bereich_nach_dem_ablegen() {
        let rechts = teilung("s2".into(), Richtung::Untereinander, vec![bereich("b2", &["t2", "t3"]), p("b3")],
                             vec![0.5, 0.5]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), rechts], vec![0.4, 0.6]);
        let a = ziele(&baum, ganz(), &masse(), "t3", false);
        assert!(a.len() > 10);
        for x in &a {
            let n = ablegen(baum.clone(), "t3", None, &x.ziel, "b9");
            let f = flaechen(&n, ganz(), &masse());
            assert_eq!(f.bereiche[n.bereich_von("t3").unwrap()], x.vorschau, "{:?}", x.ziel);
        }
        // Rechts im Kreuz von b1: die rechte Hälfte von b1
        let r = a.iter().find(|x| x.ziel == kreuz("b1", Some(Seite::Rechts))).unwrap();
        assert_eq!((r.vorschau.x, r.vorschau.w), (181.0, 180.0));
        assert_eq!(r.bei, flaechen(&baum, ganz(), &masse()).bereiche["b1"]);
    }

    #[test]
    fn die_mittelleiste_ist_auch_eine_naht() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![bereich("b1", &["t1", "t2"]), p("b2")],
                           vec![0.5, 0.5]);
        let m = Masse { mitte: 40.0, ..masse() };
        let a = ziele(&baum, ganz(), &m, "t2", false);
        let naht = a.iter().find(|x| x.ziel == Ziel::Naht { teilung: "s1".into(), i: 0 }).unwrap();
        assert_eq!(naht.bei.w, 40.0);
    }

    #[test]
    fn ziele_als_json_fuer_die_oberflaeche() {
        let z: Ziel = serde_json::from_str(r#"{"k":"kreuz","bereich":"b1","seite":"t"}"#).unwrap();
        assert_eq!(z, kreuz("b1", Some(Seite::Oben)));
        let mitte: Ziel = serde_json::from_str(r#"{"k":"kreuz","bereich":"b1"}"#).unwrap();
        assert_eq!(mitte, kreuz("b1", None));
        let a = Angebot { ziel: Ziel::Rand { seite: Seite::Links }, bei: ganz(), vorschau: ganz() };
        let text = serde_json::to_string(&a).unwrap();
        assert!(text.starts_with(r#"{"k":"rand","seite":"l","bei":"#), "{text}");
    }
    #[test]
    fn nachbarn_in_jeder_richtung() {
        // b1 links über die volle Höhe, rechts b2 über b3
        let rechts = teilung("s2".into(), Richtung::Untereinander, vec![p("b2"), p("b3")], vec![0.3, 0.7]);
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), rechts], vec![0.5, 0.5]);
        let f = flaechen(&baum, ganz(), &masse());
        // Rechts von b1 liegen beide; die Mitte von b1 (Höhe 300) liegt in b3
        assert_eq!(nachbar(&f, "b1", Seite::Rechts, 1.0).as_deref(), Some("b3"));
        assert_eq!(nachbar(&f, "b2", Seite::Links, 1.0).as_deref(), Some("b1"));
        assert_eq!(nachbar(&f, "b2", Seite::Unten, 1.0).as_deref(), Some("b3"));
        assert_eq!(nachbar(&f, "b3", Seite::Oben, 1.0).as_deref(), Some("b2"));
        assert_eq!(nachbar(&f, "b1", Seite::Links, 1.0), None);
        assert_eq!(nachbar(&f, "b2", Seite::Oben, 1.0), None);
        assert_eq!(nachbar(&f, "b3", Seite::Rechts, 1.0), None);
        assert_eq!(nachbar(&f, "b9", Seite::Rechts, 1.0), None);
    }

    #[test]
    fn nachbar_ueber_die_mittelleiste() {
        let baum = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), p("b2")], vec![0.5, 0.5]);
        let m = Masse { mitte: 40.0, ..masse() };
        let f = flaechen(&baum, ganz(), &m);
        assert_eq!(nachbar(&f, "b1", Seite::Rechts, 1.0), None);
        assert_eq!(nachbar(&f, "b1", Seite::Rechts, 40.0).as_deref(), Some("b2"));
        assert_eq!(nachbar(&f, "b2", Seite::Links, 40.0).as_deref(), Some("b1"));
    }

    #[test]
    fn ohne_mitte_gewinnt_die_groesste_ueberlappung() {
        // Oben b1 über die volle Breite, unten b2 | b3 mit 0.4 | 0.6; die Mitte von b1 (450) liegt in b3
        let unten = teilung("s2".into(), Richtung::Nebeneinander, vec![p("b2"), p("b3")], vec![0.4, 0.6]);
        let baum = teilung("s1".into(), Richtung::Untereinander, vec![p("b1"), unten], vec![0.5, 0.5]);
        let f = flaechen(&baum, ganz(), &masse());
        assert_eq!(nachbar(&f, "b1", Seite::Unten, 1.0).as_deref(), Some("b3"));
        // b3 nach oben: nur b1
        assert_eq!(nachbar(&f, "b3", Seite::Oben, 1.0).as_deref(), Some("b1"));
        // Liegt die Mitte bei keinem, zählt die größte Überlappung
        let mut f = Flaechen::default();
        for (id, r) in [("v", Rechteck::neu(0.0, 0.0, 100.0, 100.0)), ("a", Rechteck::neu(0.0, 101.0, 30.0, 50.0)),
                        ("b", Rechteck::neu(31.0, 101.0, 10.0, 50.0)), ("c", Rechteck::neu(70.0, 101.0, 20.0, 50.0))] {
            f.bereiche.insert(id.to_string(), r);
            f.reihe.push(id.to_string());
        }
        assert_eq!(nachbar(&f, "v", Seite::Unten, 1.0).as_deref(), Some("a"));
        // Die Mitte zählt vor der Überlappung: rechts liegt x oben mit 45 gemeinsam, y schmal, aber auf Höhe der Mitte
        let mut f = Flaechen::default();
        for (id, r) in [("v", Rechteck::neu(0.0, 0.0, 100.0, 100.0)), ("x", Rechteck::neu(101.0, 0.0, 100.0, 45.0)),
                        ("y", Rechteck::neu(101.0, 46.0, 100.0, 20.0)),
                        // An der Kante, aber ganz darunter: kein Nachbar
                        ("z", Rechteck::neu(0.0, 300.0, 100.0, 50.0)), ("w", Rechteck::neu(101.0, 150.0, 100.0, 50.0))] {
            f.bereiche.insert(id.to_string(), r);
            f.reihe.push(id.to_string());
        }
        assert_eq!(nachbar(&f, "v", Seite::Rechts, 1.0).as_deref(), Some("y"));
        assert_eq!(nachbar(&f, "w", Seite::Links, 1.0), None);
    }
    #[test]
    fn eine_gespeicherte_anordnung_pruefen() {
        let gut = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), bereich("b2", &[]), p("b3")], vec![]);
        let n = pruefen(gut).unwrap();
        assert_eq!(kinder(&n), vec!["b1", "b3"]);
        assert_eq!(anteile(&n), vec![0.5, 0.5]);
        assert_eq!(pruefen(bereich("b1", &[])), None);
        let doppelter_tab = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), bereich("b2", &["tb1"])],
                                    vec![0.5, 0.5]);
        assert_eq!(pruefen(doppelter_tab), None);
        let doppelter_bereich = teilung("s1".into(), Richtung::Nebeneinander, vec![p("b1"), bereich("b1", &["t9"])],
                                        vec![0.5, 0.5]);
        assert_eq!(pruefen(doppelter_bereich), None);
    }
}
