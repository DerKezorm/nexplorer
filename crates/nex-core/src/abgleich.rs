//! Abgleich zweier sortierter Listen, damit die Oberfläche nach einer Änderung im Ordner nur die betroffenen Zeilen
//! entfernt und einfügt. So bleiben Auswahl und Bildlauf erhalten.

use std::collections::HashSet;
use std::hash::Hash;

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    /// Zeilen der alten Liste, die wegfallen, von hinten nach vorn (so verschieben sich die übrigen nicht)
    pub entfernen: Vec<usize>,
    /// Zeilen der neuen Liste, die dazukommen, von vorn nach hinten
    pub einfuegen: Vec<usize>,
}

/// Plant den Weg von `alt` nach `neu`. Erst entfernen, dann einfügen; danach entspricht die Liste `neu`.
///
/// `None`, wenn gebliebene Einträge die Reihenfolge gewechselt haben (etwa beim Sortieren nach Größe, wenn eine Datei
/// wächst). Dann muss die Oberfläche die ganze Liste neu setzen. Schlüssel müssen eindeutig sein (der Pfad).
pub fn planen<K: Eq + Hash>(alt: &[K], neu: &[K]) -> Option<Plan> {
    let in_neu: HashSet<&K> = neu.iter().collect();
    let in_alt: HashSet<&K> = alt.iter().collect();
    let gebliebene_alt = alt.iter().filter(|k| in_neu.contains(k));
    let gebliebene_neu = neu.iter().filter(|k| in_alt.contains(k));
    if !gebliebene_alt.eq(gebliebene_neu) {
        return None;
    }
    Some(Plan {
        entfernen: (0..alt.len()).rev().filter(|&i| !in_neu.contains(&alt[i])).collect(),
        einfuegen: (0..neu.len()).filter(|&j| !in_alt.contains(&neu[j])).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Führt den Plan aus wie die Oberfläche und prüft, dass `neu` herauskommt.
    fn ausfuehren(alt: &[&str], neu: &[&str]) -> Option<Vec<String>> {
        let plan = planen(alt, neu)?;
        let mut l: Vec<String> = alt.iter().map(|s| s.to_string()).collect();
        for i in plan.entfernen {
            l.remove(i);
        }
        for j in plan.einfuegen {
            l.insert(j, neu[j].to_string());
        }
        Some(l)
    }

    #[test]
    fn einfuegen_und_entfernen() {
        let alt = ["a", "b", "c", "d"];
        let neu = ["a", "b2", "c", "e", "f"];
        assert_eq!(ausfuehren(&alt, &neu).unwrap(), neu);
        assert_eq!(planen(&alt, &neu).unwrap(), Plan { entfernen: vec![3, 1], einfuegen: vec![1, 3, 4] });
    }

    #[test]
    fn leer_und_voll() {
        assert_eq!(ausfuehren(&[], &["a", "b"]).unwrap(), ["a", "b"]);
        assert_eq!(ausfuehren(&["a", "b"], &[]).unwrap(), Vec::<String>::new());
        assert_eq!(planen(&["a"], &["a"]).unwrap(), Plan { entfernen: vec![], einfuegen: vec![] });
    }

    #[test]
    fn umgestellte_reihenfolge_braucht_neuaufbau() {
        assert_eq!(planen(&["a", "b", "c"], &["b", "a", "c"]), None);
    }
}
