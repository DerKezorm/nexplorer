//! Gruppen für „Gruppieren nach“ wie in Dolphin und im Finder: zu welcher Gruppe ein Eintrag gehört, wie sie heißt
//! und an welcher Stelle sie steht. Die Reihenfolge der Gruppen ist fest und sinnvoll (Heute vor Gestern, Ordner vor
//! Dokumenten, A vor B), innerhalb einer Gruppe gilt die gewählte Sortierung.

use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{merk, sprache, t, tk, tn};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nach {
    Name,
    Art,
    Groesse,
    Geaendert,
    Erstellt,
    Zugriff,
    Bewertung,
    Schlagworte,
    Kommentar,
    /// Nach dem Text einer Spalte (Besitzer, Gruppe, Rechte …)
    Wert,
}

impl Nach {
    /// Aus dem Schlüssel, den die Oberfläche merkt
    pub fn von(schluessel: &str) -> Option<Nach> {
        Some(match schluessel {
            "name" => Nach::Name,
            "art" => Nach::Art,
            "groesse" => Nach::Groesse,
            "geaendert" => Nach::Geaendert,
            "erstellt" => Nach::Erstellt,
            "zugriff" => Nach::Zugriff,
            "bewertung" => Nach::Bewertung,
            "schlagworte" => Nach::Schlagworte,
            "kommentar" => Nach::Kommentar,
            "wert" => Nach::Wert,
            _ => return None,
        })
    }
}

/// Eine Gruppe: Rang (kleiner steht weiter oben), dann der Name
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Gruppe {
    pub rang: i64,
    pub name: String,
}

impl Gruppe {
    fn neu(rang: i64, name: impl Into<String>) -> Gruppe {
        Gruppe { rang, name: name.into() }
    }

    pub fn vergleichen(&self, andere: &Gruppe) -> Ordering {
        self.rang.cmp(&andere.rang).then_with(|| crate::sortierung::natuerlich(&self.name, &andere.name))
    }
}

/// Was über einen Eintrag bekannt ist
pub struct Angaben<'a> {
    pub name: &'a str,
    pub ordner: bool,
    pub mime: &'a str,
    pub groesse: u64,
    pub zeit: Option<SystemTime>,
    /// 0 bis 10 wie bei Baloo (zwei je Stern)
    pub bewertung: u8,
    pub schlagworte: &'a [String],
    pub kommentar: &'a str,
    /// Bei `Nach::Wert`: der Text der Spalte
    pub wert: &'a str,
}

/// Ein Tag in Ortszeit, als Zahl (Tage seit 1970) samt Jahr und Monat
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    pub nummer: i64,
    pub jahr: i32,
    /// 1 bis 12
    pub monat: u32,
}

/// Der Tag, an dem `zeit` in der Ortszeit liegt
pub fn tag(zeit: SystemTime) -> Tag {
    let sekunden = match zeit.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    };
    // SAFETY: localtime_r mit gültigen Zeigern auf eigene Variablen
    let tm = unsafe {
        let t = sekunden as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    Tag { nummer: (sekunden + tm.tm_gmtoff).div_euclid(86_400), jahr: tm.tm_year + 1900, monat: tm.tm_mon as u32 + 1 }
}

const MONATE: [&str; 12] = [
    merk!("Januar"), merk!("Februar"), merk!("März"), merk!("April"), merk!("Mai"), merk!("Juni"),
    merk!("Juli"), merk!("August"), merk!("September"), merk!("Oktober"), merk!("November"), merk!("Dezember"),
];

/// Die Gruppen eines Eintrags; mehrere nur bei Schlagworten (dann steht er in jeder)
pub fn gruppen(nach: Nach, a: &Angaben, heute: Tag) -> Vec<Gruppe> {
    vec![match nach {
        Nach::Name => nach_name(a.name),
        Nach::Art => nach_art(a.ordner, a.mime),
        Nach::Groesse => nach_groesse(a.ordner, a.groesse),
        Nach::Geaendert | Nach::Erstellt | Nach::Zugriff => nach_datum(a.zeit.map(tag), heute),
        Nach::Bewertung => match a.bewertung.min(10).div_ceil(2) {
            0 => Gruppe::neu(10, t!("Ohne Bewertung")),
            n => Gruppe::neu(5 - i64::from(n), tn!(n, "1 Stern|{n} Sterne")),
        },
        Nach::Schlagworte => {
            if a.schlagworte.is_empty() {
                Gruppe::neu(1, t!("Ohne Schlagwort"))
            } else {
                return a.schlagworte.iter().map(|s| Gruppe::neu(0, s.clone())).collect();
            }
        }
        Nach::Kommentar => {
            let erste = a.kommentar.lines().map(str::trim).find(|z| !z.is_empty()).unwrap_or("");
            if erste.is_empty() {
                Gruppe::neu(1, t!("Ohne Kommentar"))
            } else {
                Gruppe::neu(0, erste.chars().take(60).collect::<String>())
            }
        }
        Nach::Wert => {
            if a.wert.is_empty() {
                Gruppe::neu(1, t!("Ohne Angabe"))
            } else {
                Gruppe::neu(0, a.wert)
            }
        }
    }]
}

fn nach_name(name: &str) -> Gruppe {
    let Some(erster) = name.trim_start_matches('.').chars().next() else { return Gruppe::neu(3, t!("Sonstige")) };
    if erster.is_ascii_digit() {
        return Gruppe::neu(0, "0–9");
    }
    if !erster.is_alphabetic() {
        return Gruppe::neu(3, t!("Sonstige"));
    }
    // Umlaute stehen beim Grundbuchstaben, wie im Telefonbuch
    let gross = match erster.to_uppercase().next().unwrap_or(erster) {
        'Ä' | 'À' | 'Á' | 'Â' | 'Å' => 'A',
        'Ö' | 'Ò' | 'Ó' | 'Ô' => 'O',
        'Ü' | 'Ù' | 'Ú' | 'Û' => 'U',
        'É' | 'È' | 'Ê' => 'E',
        'ß' => 'S',
        b => b,
    };
    Gruppe::neu(if gross.is_ascii_uppercase() { 1 } else { 2 }, gross.to_string())
}

/// Die Arten, in der Reihenfolge, in der sie stehen
fn art_name(rang: usize) -> &'static str {
    match rang {
        0 => tk!("mehrere", "Ordner"),
        1 => t!("Dokumente"),
        2 => t!("Bilder"),
        3 => t!("Videos"),
        4 => t!("Musik"),
        5 => t!("Archive"),
        6 => t!("Programme und Skripte"),
        _ => t!("Andere"),
    }
}

fn nach_art(ordner: bool, mime: &str) -> Gruppe {
    let i = if ordner || mime == "inode/directory" {
        0
    } else if mime.starts_with("image/") {
        2
    } else if mime.starts_with("video/") {
        3
    } else if mime.starts_with("audio/") {
        4
    } else if [
        "zip", "x-tar", "gzip", "x-7z", "x-rar", "vnd.rar", "x-xz", "x-bzip", "zstd", "x-compressed-tar", "x-lzma",
        "x-cpio", "x-zstd", "x-archive", "java-archive", "x-iso9660-image",
    ]
    .iter()
    .any(|a| mime.strip_prefix("application/").is_some_and(|m| m.starts_with(a)))
    {
        5
    } else if mime.contains("script")
        || mime.contains("executable")
        || mime.contains("x-sharedlib")
        || mime.contains("python")
        || mime.contains("perl")
        || mime.contains("ruby")
        || mime.contains("x-desktop")
        || mime.contains("appimage")
        || mime.contains("x-rpm")
        || mime.contains("debian.binary-package")
        || mime.contains("x-msdownload")
    {
        6
    } else if mime.starts_with("text/")
        || mime == "application/pdf"
        || mime.contains("opendocument")
        || mime.contains("officedocument")
        || mime.contains("msword")
        || mime.contains("ms-excel")
        || mime.contains("ms-powerpoint")
        || mime.contains("rtf")
        || mime.contains("epub")
        || mime == "application/json"
        || mime.contains("xml")
    {
        1
    } else {
        7
    };
    Gruppe::neu(i as i64, art_name(i))
}

fn nach_groesse(ordner: bool, groesse: u64) -> Gruppe {
    // Wie die Spalte „Größe“ und die Suche
    const KB: u64 = 1024;
    let (rang, name) = if ordner {
        (0, tk!("mehrere", "Ordner"))
    } else if groesse == 0 {
        (1, t!("Leer"))
    } else if groesse < 10 * KB {
        (2, t!("Winzig (unter 10 KiB)"))
    } else if groesse < KB * KB {
        (3, t!("Klein (unter 1 MiB)"))
    } else if groesse < 100 * KB * KB {
        (4, t!("Mittel (unter 100 MiB)"))
    } else if groesse < KB * KB * KB {
        (5, t!("Groß (unter 1 GiB)"))
    } else {
        (6, t!("Riesig (ab 1 GiB)"))
    };
    Gruppe::neu(rang, name)
}

fn nach_datum(t: Option<Tag>, heute: Tag) -> Gruppe {
    let Some(t) = t else { return Gruppe::neu(i64::MAX, t!("Unbekannt")) };
    let alter = heute.nummer - t.nummer;
    if alter < 0 {
        return Gruppe::neu(-1, t!("In der Zukunft"));
    }
    match alter {
        0 => return Gruppe::neu(0, t!("Heute")),
        1 => return Gruppe::neu(1, t!("Gestern")),
        2..=6 => return Gruppe::neu(2, t!("Letzte 7 Tage")),
        7..=29 => return Gruppe::neu(3, t!("Letzte 30 Tage")),
        _ => {}
    }
    // Danach Monate (die letzten zwölf), dann ganze Jahre
    let monate = i64::from(heute.jahr - t.jahr) * 12 + i64::from(heute.monat) - i64::from(t.monat);
    if monate < 12 {
        Gruppe::neu(100 + monate, format!("{} {}", sprache::t(MONATE[t.monat as usize - 1]), t.jahr))
    } else {
        Gruppe::neu(1000 + i64::from(heute.jahr - t.jahr), t.jahr.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angaben<'a>(name: &'a str, mime: &'a str) -> Angaben<'a> {
        Angaben {
            name,
            ordner: false,
            mime,
            groesse: 0,
            zeit: None,
            bewertung: 0,
            schlagworte: &[],
            kommentar: "",
            wert: "",
        }
    }

    fn eine(nach: Nach, a: &Angaben) -> String {
        let heute = Tag { nummer: 20_000, jahr: 2026, monat: 12 };
        gruppen(nach, a, heute).into_iter().map(|g| g.name).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn gruppen_wie_im_finder() {
        assert_eq!(eine(Nach::Name, &angaben("Äpfel.txt", "")), "A");
        assert_eq!(eine(Nach::Name, &angaben("2026-Bericht", "")), "0–9");
        assert_eq!(eine(Nach::Name, &angaben("_x", "")), "Sonstige");
        assert_eq!(eine(Nach::Art, &angaben("a", "image/png")), "Bilder");
        assert_eq!(eine(Nach::Art, &angaben("a", "application/pdf")), "Dokumente");
        assert_eq!(eine(Nach::Art, &angaben("a", "application/x-shellscript")), "Programme und Skripte");
        assert_eq!(eine(Nach::Art, &angaben("a", "text/x-python3")), "Programme und Skripte");
        assert_eq!(eine(Nach::Art, &angaben("a", "application/x-compressed-tar")), "Archive");
        let mut g = angaben("a", "");
        g.groesse = 5_000_000;
        assert_eq!(eine(Nach::Groesse, &g), "Mittel (unter 100 MiB)");
        g.bewertung = 7;
        assert_eq!(eine(Nach::Bewertung, &g), "4 Sterne");
        let s = ["rot".to_string(), "blau".to_string()];
        g.schlagworte = &s;
        assert_eq!(eine(Nach::Schlagworte, &g), "rot|blau");

        // Datum: Heute, Gestern, 7 und 30 Tage, Monate, Jahre, und so stehen sie
        let heute = Tag { nummer: 20_000, jahr: 2026, monat: 12 };
        let am = |nummer, jahr, monat| nach_datum(Some(Tag { nummer, jahr, monat }), heute);
        let reihe = [
            am(20_000, 2026, 12),
            am(19_999, 2026, 12),
            am(19_995, 2026, 12),
            am(19_980, 2026, 11),
            am(19_900, 2026, 9),
            am(19_700, 2026, 1),
            am(19_600, 2025, 11),
            am(19_000, 2024, 3),
        ];
        let namen: Vec<&str> = reihe.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(
            namen,
            ["Heute", "Gestern", "Letzte 7 Tage", "Letzte 30 Tage", "September 2026", "Januar 2026", "2025", "2024"]
        );
        assert!(reihe.windows(2).all(|w| w[0].vergleichen(&w[1]) == Ordering::Less));
        assert_eq!(nach_datum(None, heute).name, "Unbekannt");
    }

    #[test]
    fn tag_in_ortszeit() {
        let t = tag(SystemTime::now());
        assert!(t.jahr >= 2024 && (1..=12).contains(&t.monat));
    }
}
