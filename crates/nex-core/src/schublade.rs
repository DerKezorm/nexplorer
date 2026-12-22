//! nextrans-Schubladen als Orte: was die Seitenleiste von ihnen zeigt und wie die Dateiliste ihren Inhalt wie einen
//! Ordner liest. Ohne Netz: die Antworten von nextrans kommen als JSON herein (die Anfragen stellt die Oberfläche).
//!
//! Ein Ort in einer Schublade ist ein Pfad unter `nextrans:/`, mit der Nummer der Schublade und den Namen der Ordner
//! darin: `nextrans:/12/Fotos/Tag 1`. So gehen Zurück, Vor und Hoch wie sonst, und die Pfadleiste zeigt statt der Nummer
//! den Namen der Schublade. nextrans liefert eine Schublade in einer Antwort ganz (`GET /api/drawers/{id}`, alle
//! Einträge flach mit `parent_id`); daraus baut `Inhalt` den Baum.
//!
//! Geöffnet oder heruntergeladen wird eine Datei über ihre Nummer (`/api/downloads/entries/{id}`). Zum Öffnen landet sie
//! in `~/.cache/nexplorer/nextrans/<Nummer>-<Stand>/<Name>`; derselbe Stand ist dieselbe Datei, sie wird nicht noch
//! einmal geholt.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::eintrag::{Art, Eintrag};
use crate::suche::Anfrage;

/// Wie ein Ort in einer Schublade beginnt
pub const WURZEL: &str = "nextrans:";

/// Führt der Pfad in eine Schublade? Dann ihre Nummer und die Namen der Ordner darin (leer: ganz oben).
pub fn zerlegen(pfad: &Path) -> Option<(i64, Vec<String>)> {
    let mut teile = pfad.components();
    match teile.next()? {
        Component::Normal(n) if n == WURZEL => {}
        _ => return None,
    }
    let nummer = match teile.next()? {
        Component::Normal(n) => n.to_str()?.parse::<i64>().ok().filter(|n| *n > 0)?,
        _ => return None,
    };
    let mut weg = Vec::new();
    for t in teile {
        match t {
            Component::Normal(n) => weg.push(n.to_string_lossy().into_owned()),
            Component::CurDir => {}
            // „..“ gibt es in einer Schublade nicht; hinauf geht über Hoch
            _ => return None,
        }
    }
    Some((nummer, weg))
}

pub fn ist_drin(pfad: &Path) -> bool {
    zerlegen(pfad).is_some()
}

/// Der Ort `weg` in der Schublade `nummer`
pub fn pfad(nummer: i64, weg: &[String]) -> PathBuf {
    let mut p = PathBuf::from(format!("{WURZEL}/{nummer}"));
    for t in weg {
        p.push(t);
    }
    p
}

/// Was man in einer Schublade darf: nextrans' `level`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recht {
    /// Die eigene Schublade
    Besitzer,
    /// Geteilt mit „Bearbeiten“
    Bearbeiten,
    /// Geteilt mit „Lesen“
    Lesen,
}

impl Recht {
    fn aus(text: &str) -> Self {
        match text {
            "owner" => Recht::Besitzer,
            "edit" => Recht::Bearbeiten,
            _ => Recht::Lesen,
        }
    }

    /// Hineinlegen, Ordner anlegen, umbenennen, löschen
    pub fn schreiben(self) -> bool {
        self != Recht::Lesen
    }

    pub fn wort(self) -> &'static str {
        match self {
            Recht::Besitzer => "owner",
            Recht::Bearbeiten => "edit",
            Recht::Lesen => "read",
        }
    }
}

/// Eine Schublade, wie die Seitenleiste sie zeigt
#[derive(Clone, Debug, PartialEq)]
pub struct Schublade {
    pub nummer: i64,
    pub name: String,
    /// `#rrggbb`, leer ohne eigene Farbe
    pub farbe: String,
    /// Ein Lucide-Name, ab Werk `archive` wie in nextrans
    pub symbol: String,
    /// Wann sie abläuft; None bei einer, die bleibt
    pub ablauf: Option<SystemTime>,
    /// Bei einer, die bleibt: nach wie vielen Tagen jede Datei geht
    pub tage_je_datei: Option<i64>,
    pub recht: Recht,
    /// Wem sie gehört (bei geteilten)
    pub besitzer: String,
    pub dateien: u64,
    pub bytes: u64,
    /// Neue Dateien seit dem letzten Hineinschauen
    pub neu: u64,
}

/// Die zwölf Farben von nextrans (`frontend/src/drawers/palette.ts`)
const FARBEN: [(&str, &str); 12] = [
    ("honey", "#f2c14e"),
    ("orange", "#fb923c"),
    ("red", "#fb7185"),
    ("berry", "#e36fd8"),
    ("violet", "#a78bfa"),
    ("blue", "#60a5fa"),
    ("sky", "#38bdf8"),
    ("teal", "#2dd4bf"),
    ("green", "#4ade80"),
    ("lime", "#a3e635"),
    ("gray", "#9a9aa8"),
    ("silver", "#d4d4d8"),
];

/// Eine Farbe von nextrans als `#rrggbb`: einer der zwölf Namen oder eine eigene; sonst leer
pub fn farbe(wert: &str) -> String {
    if let Some((_, hex)) = FARBEN.iter().find(|(n, _)| *n == wert) {
        return (*hex).to_string();
    }
    let eigen = wert.len() == 7 && wert.starts_with('#') && wert[1..].chars().all(|z| z.is_ascii_hexdigit());
    if eigen { wert.to_lowercase() } else { String::new() }
}

/// Nur Lucide-Namen (Kleinbuchstaben, Ziffern, Striche), sonst das Symbol der Schublade
fn symbol(wert: &str) -> String {
    let gut = !wert.is_empty() && wert.len() <= 48 && wert.chars().all(|z| z.is_ascii_lowercase() || z.is_ascii_digit() || z == '-');
    if gut { wert.to_string() } else { "archive".to_string() }
}

impl Schublade {
    pub fn aus_json(w: &Value) -> Option<Self> {
        let zahl = |k: &str| w[k].as_u64().unwrap_or(0);
        let besitzer = &w["owner"];
        let besitzer = besitzer["display_name"].as_str().filter(|n| !n.is_empty())
            .or(besitzer["name"].as_str())
            .unwrap_or("");
        Some(Self {
            nummer: w["id"].as_i64().filter(|n| *n > 0)?,
            name: w["name"].as_str().unwrap_or("").to_string(),
            farbe: farbe(w["color"].as_str().unwrap_or("")),
            symbol: symbol(w["icon"].as_str().unwrap_or("")),
            ablauf: w["expires_at"].as_str().and_then(zeit_lesen),
            tage_je_datei: w["content_days"].as_i64(),
            recht: Recht::aus(w["level"].as_str().unwrap_or("")),
            besitzer: besitzer.to_string(),
            dateien: zahl("files"),
            bytes: zahl("bytes"),
            neu: zahl("new"),
        })
    }

    /// Ein Name, auch für eine Schublade ohne
    pub fn anzeigename(&self) -> String {
        if self.name.trim().is_empty() { format!("Schublade {}", self.nummer) } else { self.name.clone() }
    }

    /// Für die Seitenleiste (QML)
    pub fn als_json(&self, jetzt: SystemTime) -> Value {
        serde_json::json!({
            "nummer": self.nummer,
            "name": self.anzeigename(),
            "farbe": self.farbe,
            "symbol": self.symbol,
            "recht": self.recht.wort(),
            "eigen": self.recht == Recht::Besitzer,
            "besitzer": self.besitzer,
            "dateien": self.dateien,
            "bytes": self.bytes,
            "neu": self.neu,
            "ablauf": ablauf_text(self, jetzt),
            "dauerhaft": self.ablauf.is_none(),
            "bald": self.ablauf.is_some_and(|a| a.duration_since(jetzt).map_or(true, |d| d < Duration::from_secs(86_400))),
            "pfad": pfad(self.nummer, &[]).to_string_lossy(),
        })
    }
}

/// Die Antwort von `GET /api/drawers`: erst die eigenen, dann die geteilten (beide in der Reihenfolge von nextrans:
/// was bleibt nach Namen, dann was zuerst abläuft)
pub fn schubladen_lesen(antwort: &Value) -> Vec<Schublade> {
    let liste = |k: &str| antwort[k].as_array().cloned().unwrap_or_default();
    liste("own").iter().chain(liste("shared").iter()).filter_map(Schublade::aus_json).collect()
}

/// Wie lange noch, in Worten: „läuft in 3 Tagen ab“, „läuft heute ab“, „Dateien bleiben 7 Tage“
pub fn ablauf_text(s: &Schublade, jetzt: SystemTime) -> String {
    let Some(ablauf) = s.ablauf else {
        return match s.tage_je_datei {
            Some(1) => "Dateien bleiben einen Tag".to_string(),
            Some(t) => format!("Dateien bleiben {t} Tage"),
            None => "bleibt".to_string(),
        };
    };
    let Ok(rest) = ablauf.duration_since(jetzt) else { return "abgelaufen".to_string() };
    // Gerundet, nicht abgeschnitten: Wer eben um 7 Tage verlängert hat, liest „7 Tagen“, nicht „6 Tagen“
    let s = rest.as_secs();
    let stunden = (s + 1800) / 3600;
    let tage = (s + 43_200) / 86_400;
    match s {
        0..3600 => match s / 60 {
            0 | 1 => "läuft gleich ab".to_string(),
            m => format!("läuft in {m} Minuten ab"),
        },
        _ if stunden <= 1 => "läuft in einer Stunde ab".to_string(),
        _ if stunden < 24 => format!("läuft in {stunden} Stunden ab"),
        _ if tage <= 1 => "läuft in einem Tag ab".to_string(),
        _ => format!("läuft in {tage} Tagen ab"),
    }
}

/// Ein Zeitpunkt aus nextrans (ISO 8601 mit Versatz, wie Python `isoformat()` ihn schreibt)
pub fn zeit_lesen(text: &str) -> Option<SystemTime> {
    let t = text.trim();
    let (datum, rest) = t.split_once('T').or_else(|| t.split_once(' '))?;
    let mut d = datum.split('-');
    let jahr: i64 = d.next()?.parse().ok()?;
    let monat: i64 = d.next()?.parse().ok()?;
    let tag: i64 = d.next()?.parse().ok()?;
    // Versatz am Ende: Z, +01:00, -05:30
    let (uhr, versatz) = if let Some(u) = rest.strip_suffix('Z') {
        (u, 0)
    } else if let Some(i) = rest.rfind(['+', '-']) {
        let (u, v) = rest.split_at(i);
        let vorz = if v.starts_with('-') { -1 } else { 1 };
        let (h, m) = v[1..].split_once(':').unwrap_or((&v[1..], "0"));
        (u, vorz * (h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60))
    } else {
        (rest, 0)
    };
    let mut u = uhr.split(':');
    let stunde: i64 = u.next()?.parse().ok()?;
    let minute: i64 = u.next()?.parse().ok()?;
    let sekunde: f64 = u.next().unwrap_or("0").parse().ok()?;
    if !(1..=12).contains(&monat) || !(1..=31).contains(&tag) || stunde > 23 || minute > 59 {
        return None;
    }
    // Datum → Tage seit 1970 (Howard Hinnant)
    let y = jahr - i64::from(monat <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (monat + 9) % 12;
    let doy = (153 * mp + 2) / 5 + tag - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let tage = era * 146_097 + doe - 719_468;
    let sekunden = tage * 86_400 + stunde * 3600 + minute * 60 + sekunde as i64 - versatz;
    let ganz = UNIX_EPOCH + Duration::from_secs(u64::try_from(sekunden).ok()?);
    Some(ganz + Duration::from_secs_f64(sekunde.fract()))
}

// ---- Der Inhalt einer Schublade ----

/// Ein Eintrag einer Schublade: eine Datei oder ein Ordner
#[derive(Clone, Debug, PartialEq)]
pub struct Posten {
    pub nummer: i64,
    pub eltern: Option<i64>,
    pub ordner: bool,
    pub name: String,
    pub groesse: u64,
    pub erstellt: Option<SystemTime>,
    /// Die Datei fehlt auf dem Server (nur noch ihr Eintrag)
    pub fehlt: bool,
    /// Ändert sich, wenn die Datei sich ändert (für den Zwischenspeicher)
    pub stand: String,
    /// Von wem: Name des Kontos oder des Gasts am Briefkasten
    pub von: String,
}

/// Alles in einer Schublade
#[derive(Clone, Debug, Default)]
pub struct Inhalt {
    pub schublade: Option<Schublade>,
    pub posten: Vec<Posten>,
}

impl Inhalt {
    /// Aus der Antwort von `GET /api/drawers/{id}`
    pub fn aus_json(antwort: &Value) -> Self {
        let posten = antwort["entries"].as_array().into_iter().flatten().filter_map(|e| {
            let von = e["guest_name"].as_str().filter(|n| !n.is_empty())
                .or(e["added_by"]["display_name"].as_str().filter(|n| !n.is_empty()))
                .or(e["added_by"]["name"].as_str())
                .unwrap_or("");
            Some(Posten {
                nummer: e["id"].as_i64()?,
                eltern: e["parent_id"].as_i64(),
                ordner: e["kind"] == "folder",
                name: e["name"].as_str()?.to_string(),
                groesse: e["size"].as_u64().unwrap_or(0),
                erstellt: e["created_at"].as_str().and_then(zeit_lesen),
                fehlt: e["missing"].as_bool().unwrap_or(false),
                stand: e["stamp"].as_str().map(str::to_string).unwrap_or_else(|| e["stamp"].to_string()),
                von: von.to_string(),
            })
        }).collect();
        Self { schublade: Schublade::aus_json(antwort), posten }
    }

    pub fn kinder(&self, eltern: Option<i64>) -> impl Iterator<Item = &Posten> {
        self.posten.iter().filter(move |p| p.eltern == eltern)
    }

    /// Der Ordner am Ende von `weg`: Some(None) ganz oben, None wenn es ihn nicht gibt
    pub fn ordner(&self, weg: &[String]) -> Option<Option<i64>> {
        let mut hier = None;
        for name in weg {
            hier = Some(self.kinder(hier).find(|p| p.ordner && p.name == *name)?.nummer);
        }
        Some(hier)
    }

    /// Der Eintrag am Ende von `weg` (Datei oder Ordner)
    pub fn finden(&self, weg: &[String]) -> Option<&Posten> {
        let (letzter, davor) = weg.split_last()?;
        let eltern = self.ordner(davor)?;
        self.kinder(eltern).find(|p| p.name == *letzter)
    }

    pub fn nach_nummer(&self, nummer: i64) -> Option<&Posten> {
        self.posten.iter().find(|p| p.nummer == nummer)
    }

    /// Alles unter einem Ordner zusammen: Bytes und Dateien
    pub fn summe(&self, ordner: i64) -> (u64, u64) {
        let mut bytes = 0;
        let mut dateien = 0;
        let mut offen = vec![ordner];
        while let Some(o) = offen.pop() {
            for p in self.kinder(Some(o)) {
                if p.ordner {
                    offen.push(p.nummer);
                } else {
                    bytes += p.groesse;
                    dateien += 1;
                }
            }
        }
        (bytes, dateien)
    }

    /// Was im Ordner `weg` der Schublade `nummer` liegt, wie `eintrag::ordner_lesen`
    pub fn ordner_lesen(&self, nummer: i64, weg: &[String]) -> Result<Vec<Eintrag>, String> {
        let eltern = self.ordner(weg).ok_or_else(|| format!("„{}“ gibt es in der Schublade nicht (mehr).", weg.join("/")))?;
        let oben = pfad(nummer, weg);
        Ok(self.kinder(eltern).map(|p| als_eintrag(p, oben.join(&p.name))).collect())
    }
}

impl Inhalt {
    /// Alles unter `eltern`, jeweils mit dem Weg dorthin (ab `eltern`); ein Ordner steht vor seinem Inhalt
    pub fn darunter(&self, eltern: Option<i64>) -> Vec<(Vec<String>, &Posten)> {
        fn hinein<'a>(i: &'a Inhalt, eltern: Option<i64>, weg: &[String], aus: &mut Vec<(Vec<String>, &'a Posten)>) {
            for p in i.kinder(eltern) {
                let mut w = weg.to_vec();
                w.push(p.name.clone());
                aus.push((w.clone(), p));
                if p.ordner {
                    hinein(i, Some(p.nummer), &w, aus);
                }
            }
        }
        let mut aus = Vec::new();
        hinein(self, eltern, &[], &mut aus);
        aus
    }

    /// Sucht unter dem Ordner `weg` wie die Suche sonst nach Namen, Art, Größe und Zeit; die besten zuerst
    pub fn suchen(&self, nummer: i64, weg: &[String], anfrage: &Anfrage, versteckte: bool, grenze: usize) -> Result<Vec<Eintrag>, String> {
        let eltern = self.ordner(weg).ok_or_else(|| format!("„{}“ gibt es in der Schublade nicht (mehr).", weg.join("/")))?;
        let oben = pfad(nummer, weg);
        let mut funde: Vec<(u32, usize, Vec<String>, &Posten)> = self
            .darunter(eltern)
            .into_iter()
            .filter(|(w, _)| versteckte || !w.iter().any(|t| t.starts_with('.')))
            .filter_map(|(w, p)| {
                let rang = anfrage.rang_ohne_datei(&p.name, p.ordner, p.groesse, p.erstellt)?;
                Some((rang, w.len(), w, p))
            })
            .collect();
        if anfrage.neueste_zuerst() {
            funde.sort_by(|a, b| b.3.erstellt.cmp(&a.3.erstellt).then_with(|| a.2.cmp(&b.2)));
        } else {
            funde.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
        }
        funde.truncate(grenze);
        Ok(funde.into_iter().map(|(_, _, w, p)| als_eintrag(p, w.iter().fold(oben.clone(), |o, t| o.join(t)))).collect())
    }

    /// Was beim Herunterladen von `pfade` (Orte dieser Schublade) entsteht: Ordner samt Inhalt, Wege relativ zum Ziel
    pub fn holplan(&self, pfade: &[PathBuf]) -> Vec<Holschritt> {
        let mut plan = Vec::new();
        for p in pfade {
            let Some((_, weg)) = zerlegen(p) else { continue };
            let Some(posten) = self.finden(&weg) else { continue };
            let oben = PathBuf::from(sicherer_name(&posten.name));
            if !posten.ordner {
                if !posten.fehlt {
                    plan.push(Holschritt::Datei { nummer: posten.nummer, weg: oben, groesse: posten.groesse });
                }
                continue;
            }
            plan.push(Holschritt::Ordner { weg: oben.clone() });
            for (w, q) in self.darunter(Some(posten.nummer)) {
                let ziel = w.iter().fold(oben.clone(), |o, t| o.join(sicherer_name(t)));
                if q.ordner {
                    plan.push(Holschritt::Ordner { weg: ziel });
                } else if !q.fehlt {
                    plan.push(Holschritt::Datei { nummer: q.nummer, weg: ziel, groesse: q.groesse });
                }
            }
        }
        plan
    }
}

/// Ein Schritt beim Herunterladen
#[derive(Clone, Debug, PartialEq)]
pub enum Holschritt {
    Ordner { weg: PathBuf },
    Datei { nummer: i64, weg: PathBuf, groesse: u64 },
}

/// Ein Eintrag der Schublade als Eintrag der Liste
pub fn als_eintrag(p: &Posten, pfad: PathBuf) -> Eintrag {
    Eintrag {
        name: p.name.clone(),
        pfad,
        art: if p.ordner { Art::Ordner } else if p.fehlt { Art::Sonstiges } else { Art::Datei },
        groesse: if p.ordner { 0 } else { p.groesse },
        geaendert: p.erstellt,
        verknuepfung: false,
        ziel_fehlt: false,
        erstellt: p.erstellt,
        zugriff: None,
        // Lesen und Schreiben für alle, die die Schublade sehen; was man darf, sagt das Recht der Schublade
        modus: if p.ordner { 0o040755 } else { 0o100644 },
        uid: 0,
        gid: 0,
        ziel: None,
    }
}

// ---- Zum Öffnen geholt ----

/// Ein Name, der sicher in einen Ordner passt: ohne Schrägstrich und Nullzeichen, nie „.“ oder „..“
pub fn sicherer_name(name: &str) -> String {
    let n: String = name.chars().map(|z| if z == '/' || z == '\0' { '_' } else { z }).collect();
    match n.trim() {
        "" | "." | ".." => "Datei".to_string(),
        _ => n,
    }
}

/// Wo die Datei zum Öffnen liegt: je Eintrag und Stand ein eigener Ordner
pub fn ablage(wurzel: &Path, p: &Posten) -> PathBuf {
    let stand: String = p.stand.chars().filter(|z| z.is_ascii_alphanumeric()).take(32).collect();
    wurzel.join(format!("{}-{}", p.nummer, if stand.is_empty() { "0" } else { &stand })).join(sicherer_name(&p.name))
}

/// `~/.cache/nexplorer/nextrans`
pub fn ablage_wurzel() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("nexplorer").join("nextrans")
}

/// Ein freier Name in `ordner` für `name`: „Brief.pdf“, sonst „Brief (2).pdf“ …
pub fn freier_name(ordner: &Path, name: &str) -> PathBuf {
    let name = sicherer_name(name);
    let erst = ordner.join(&name);
    if !erst.exists() {
        return erst;
    }
    let (stamm, endung) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name.as_str(), ""),
    };
    (2..).map(|n| ordner.join(format!("{stamm} ({n}){endung}"))).find(|p| !p.exists()).unwrap_or(erst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn t(text: &str) -> SystemTime {
        zeit_lesen(text).unwrap()
    }

    #[test]
    fn orte_in_schubladen() {
        assert_eq!(zerlegen(Path::new("nextrans:/12")), Some((12, vec![])));
        assert_eq!(zerlegen(Path::new("nextrans:/12/")), Some((12, vec![])));
        assert_eq!(zerlegen(Path::new("nextrans:/12/Fotos/Tag 1")), Some((12, vec!["Fotos".into(), "Tag 1".into()])));
        assert_eq!(zerlegen(Path::new("nextrans:")), None);
        assert_eq!(zerlegen(Path::new("nextrans:/abc")), None);
        assert_eq!(zerlegen(Path::new("nextrans:/0")), None);
        assert_eq!(zerlegen(Path::new("nextrans:/3/../4")), None);
        assert_eq!(zerlegen(Path::new("/home/nextrans:/3")), None);
        assert_eq!(zerlegen(Path::new("trash:/")), None);
        let p = pfad(7, &["Fotos".into(), "Tag 1".into()]);
        assert_eq!(p, PathBuf::from("nextrans:/7/Fotos/Tag 1"));
        assert_eq!(zerlegen(&p), Some((7, vec!["Fotos".into(), "Tag 1".into()])));
        // Hoch geht über parent wie sonst
        assert_eq!(p.parent().and_then(zerlegen), Some((7, vec!["Fotos".into()])));
        assert!(!ist_drin(pfad(7, &[]).parent().unwrap()));
    }

    #[test]
    fn zeiten_wie_nextrans_sie_schreibt() {
        assert_eq!(t("1970-01-01T00:00:00+00:00"), UNIX_EPOCH);
        assert_eq!(t("2026-12-25T08:30:00+00:00"), UNIX_EPOCH + Duration::from_secs(1_798_187_400));
        assert_eq!(t("2026-12-25T09:30:00+01:00"), t("2026-12-25T08:30:00Z"));
        assert_eq!(t("2026-12-25T03:00:00-05:30"), t("2026-12-25T08:30:00Z"));
        assert_eq!(t("2024-02-29T12:00:00.250000+00:00"), t("2024-02-29T12:00:00Z") + Duration::from_millis(250));
        assert_eq!(t("2026-03-01T00:00:00"), t("2026-02-28T00:00:00Z") + Duration::from_secs(86_400));
        assert_eq!(zeit_lesen("gestern"), None);
        assert_eq!(zeit_lesen("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn schubladen_fuer_die_seitenleiste() {
        let antwort = json!({
            "own": [{ "id": 3, "name": "Urlaub", "color": "honey", "icon": "plane", "expires_at": "2026-12-23T12:00:00+00:00",
                      "content_days": null, "level": "owner", "owner": { "name": "paula" }, "files": 4, "bytes": 1200 },
                    { "id": 4, "name": "", "color": "#ABCDEF", "icon": "<script>", "expires_at": null, "content_days": 7,
                      "level": "owner", "files": 0, "bytes": 0 }],
            "shared": [{ "id": 9, "name": "Von Ben", "color": "pink", "icon": "", "expires_at": "2026-12-20T13:00:00+00:00",
                         "level": "read", "owner": { "name": "ben", "display_name": "Ben" }, "new": 2 },
                       { "id": "kaputt" }],
            "limits": { "longest_days": 90 }
        });
        let s = schubladen_lesen(&antwort);
        assert_eq!(s.iter().map(|s| s.nummer).collect::<Vec<_>>(), vec![3, 4, 9]);
        assert_eq!((s[0].farbe.as_str(), s[0].symbol.as_str(), s[0].recht), ("#f2c14e", "plane", Recht::Besitzer));
        assert_eq!((s[1].farbe.as_str(), s[1].symbol.as_str()), ("#abcdef", "archive"));
        assert_eq!(s[1].anzeigename(), "Schublade 4");
        assert_eq!((s[2].farbe.as_str(), s[2].recht, s[2].besitzer.as_str(), s[2].neu), ("", Recht::Lesen, "Ben", 2));
        assert!(!s[2].recht.schreiben() && s[0].recht.schreiben());
        let jetzt = t("2026-12-20T12:00:00Z");
        assert_eq!(ablauf_text(&s[0], jetzt), "läuft in 3 Tagen ab");
        assert_eq!(ablauf_text(&s[1], jetzt), "Dateien bleiben 7 Tage");
        assert_eq!(ablauf_text(&s[2], jetzt), "läuft in einer Stunde ab");
        assert_eq!(ablauf_text(&s[2], t("2026-12-20T12:59:30Z")), "läuft gleich ab");
        assert_eq!(ablauf_text(&s[2], t("2026-12-20T12:20:00Z")), "läuft in 40 Minuten ab");
        assert_eq!(ablauf_text(&s[2], t("2026-12-21T00:00:00Z")), "abgelaufen");
        assert_eq!(ablauf_text(&s[0], t("2026-12-23T08:00:00Z")), "läuft in 4 Stunden ab");
        assert_eq!(ablauf_text(&s[0], t("2026-12-22T08:00:00Z")), "läuft in einem Tag ab");
        assert_eq!(ablauf_text(&s[0], t("2026-12-20T13:00:00Z")), "läuft in 3 Tagen ab");
        assert_eq!(ablauf_text(&s[0], t("2026-12-22T00:00:00Z")), "läuft in 2 Tagen ab");
        assert_eq!(ablauf_text(&s[0], t("2026-12-22T12:20:00Z")), "läuft in einem Tag ab");
        assert_eq!(ablauf_text(&s[0], t("2026-12-22T13:00:00Z")), "läuft in 23 Stunden ab");
        let j = s[2].als_json(jetzt);
        assert_eq!((j["pfad"].as_str(), j["bald"].as_bool(), j["eigen"].as_bool()), (Some("nextrans:/9"), Some(true), Some(false)));
        assert_eq!(s[0].als_json(jetzt)["bald"], false);
    }

    fn beispiel() -> Inhalt {
        Inhalt::aus_json(&json!({
            "id": 3, "name": "Urlaub", "level": "edit",
            "entries": [
                { "id": 10, "parent_id": null, "kind": "folder", "name": "Fotos", "size": 0, "created_at": "2026-12-01T10:00:00+00:00" },
                { "id": 11, "parent_id": 10, "kind": "folder", "name": "Tag 1", "size": 0 },
                { "id": 12, "parent_id": 11, "kind": "file", "name": "a.jpg", "size": 5, "stamp": "ab12", "added_by": { "name": "ben" } },
                { "id": 13, "parent_id": 10, "kind": "file", "name": "b.jpg", "size": 7, "stamp": "cd/../34" },
                { "id": 14, "parent_id": null, "kind": "file", "name": "Brief.pdf", "size": 3, "missing": true,
                  "via_mailbox": true, "guest_name": "Oma" },
                { "id": 15, "parent_id": null, "kind": "file" }
            ]
        }))
    }

    #[test]
    fn inhalt_wie_ein_ordner() {
        let i = beispiel();
        assert_eq!(i.schublade.as_ref().map(|s| s.recht), Some(Recht::Bearbeiten));
        assert_eq!(i.posten.len(), 5, "ohne Namen zählt nicht");
        let oben = i.ordner_lesen(3, &[]).unwrap();
        assert_eq!(oben.iter().map(|e| (e.name.as_str(), e.art)).collect::<Vec<_>>(),
                   vec![("Fotos", Art::Ordner), ("Brief.pdf", Art::Sonstiges)]);
        assert_eq!(oben[0].pfad, PathBuf::from("nextrans:/3/Fotos"));
        let w = vec!["Fotos".to_string(), "Tag 1".to_string()];
        let tief = i.ordner_lesen(3, &w).unwrap();
        assert_eq!((tief[0].name.as_str(), tief[0].groesse, tief[0].pfad.clone()),
                   ("a.jpg", 5, PathBuf::from("nextrans:/3/Fotos/Tag 1/a.jpg")));
        assert!(i.ordner_lesen(3, &["Fehlt".into()]).is_err());
        assert!(i.ordner_lesen(3, &["Brief.pdf".into()]).is_err(), "eine Datei ist kein Ordner");
        assert_eq!(i.ordner(&w), Some(Some(11)));
        assert_eq!(i.finden(&["Fotos".into(), "b.jpg".into()]).map(|p| p.nummer), Some(13));
        assert_eq!(i.finden(&w).map(|p| p.nummer), Some(11));
        assert_eq!(i.finden(&[]), None);
        assert_eq!(i.summe(10), (12, 2));
        assert_eq!(i.nach_nummer(12).map(|p| p.von.as_str()), Some("ben"));
        assert_eq!(i.nach_nummer(14).map(|p| p.von.as_str()), Some("Oma"));
    }

    #[test]
    fn zum_oeffnen_geholt() {
        let i = beispiel();
        let w = Path::new("/c");
        assert_eq!(ablage(w, i.nach_nummer(12).unwrap()), PathBuf::from("/c/12-ab12/a.jpg"));
        assert_eq!(ablage(w, i.nach_nummer(13).unwrap()), PathBuf::from("/c/13-cd34/b.jpg"));
        assert_eq!(sicherer_name("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(sicherer_name(".."), "Datei");
        assert_eq!(farbe("pink"), "");
        let d = tempfile::tempdir().unwrap();
        assert_eq!(freier_name(d.path(), "Brief.pdf"), d.path().join("Brief.pdf"));
        std::fs::write(d.path().join("Brief.pdf"), b"").unwrap();
        std::fs::write(d.path().join("Brief (2).pdf"), b"").unwrap();
        assert_eq!(freier_name(d.path(), "Brief.pdf"), d.path().join("Brief (3).pdf"));
        std::fs::write(d.path().join("README"), b"").unwrap();
        assert_eq!(freier_name(d.path(), "README"), d.path().join("README (2)"));
    }

    #[test]
    fn suchen_und_herunterladen() {
        let i = beispiel();
        let alles: Vec<String> = i.darunter(None).iter().map(|(w, _)| w.join("/")).collect();
        assert_eq!(alles, vec!["Fotos", "Fotos/Tag 1", "Fotos/Tag 1/a.jpg", "Fotos/b.jpg", "Brief.pdf"]);
        let a = Anfrage::neu("jpg").unwrap();
        let f = i.suchen(3, &[], &a, false, 10).unwrap();
        let mut namen: Vec<PathBuf> = f.iter().map(|e| e.pfad.clone()).collect();
        namen.sort();
        assert_eq!(namen, vec![PathBuf::from("nextrans:/3/Fotos/Tag 1/a.jpg"), PathBuf::from("nextrans:/3/Fotos/b.jpg")]);
        assert_eq!(i.suchen(3, &["Fotos".into(), "Tag 1".into()], &a, false, 10).unwrap().len(), 1);
        assert_eq!(i.suchen(3, &[], &a, false, 1).unwrap().len(), 1);
        let plan = i.holplan(&[PathBuf::from("nextrans:/3/Fotos"), PathBuf::from("nextrans:/3/Brief.pdf"),
                               PathBuf::from("nextrans:/3/Fehlt")]);
        assert_eq!(plan, vec![
            Holschritt::Ordner { weg: "Fotos".into() },
            Holschritt::Ordner { weg: "Fotos/Tag 1".into() },
            Holschritt::Datei { nummer: 12, weg: "Fotos/Tag 1/a.jpg".into(), groesse: 5 },
            Holschritt::Datei { nummer: 13, weg: "Fotos/b.jpg".into(), groesse: 7 },
        ], "Brief.pdf fehlt auf dem Server");
    }
}
