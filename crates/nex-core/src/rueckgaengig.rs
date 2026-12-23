//! Rückgängig und Wiederholen (Strg+Z, Strg+Umschalt+Z) für alles, was sich umkehren lässt: Kopieren, Verschieben,
//! Umbenennen, neuer Ordner, Wegwerfen, Zurücklegen. Endgültig Gelöschtes kommt nicht wieder; das fragt die Oberfläche
//! vorher.
//!
//! Umkehren überschreibt nie: Liegt am alten Ort inzwischen etwas Neues, bleibt der Eintrag, wo er ist, und es gibt
//! eine Meldung. Kopien und neue Ordner gehen beim Rückgängigmachen in den Papierkorb, nicht ins Nichts.

use std::collections::HashSet;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::dateiop::{self, Aufgeloest, Bericht, Stand, Steuerung};
use crate::papierkorb::{self, ImPapierkorb, Weggelegt};
use crate::{merk, sprache, tf};

/// Etwas, das geschehen ist, mit allem, was zum Umkehren nötig ist
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schritt {
    /// Die Kopien, die entstanden sind
    Kopiert(Vec<PathBuf>),
    /// Je Eintrag (vorher, nachher)
    Verschoben(Vec<(PathBuf, PathBuf)>),
    Umbenannt { vorher: PathBuf, nachher: PathBuf },
    /// Umbenennen in Serie: je Eintrag (vorher, nachher), im selben Ordner
    Serie(Vec<(PathBuf, PathBuf)>),
    Angelegt(PathBuf),
    /// Ordner, die beim Verschieben nebenbei entstanden, die äußeren zuerst: verschwinden wieder, wenn sie leer sind
    Leerordner(Vec<PathBuf>),
    /// Ordner, die beim Verschieben in gleichnamigen aufgingen, die inneren zuerst. `weg`: umkehren legt sie mit ihren
    /// Rechten wieder an, sonst verschwinden sie wieder, wenn sie leer sind.
    Aufgeloest { ordner: Vec<Aufgeloest>, weg: bool },
    /// Verknüpfungen, die entstanden
    Verknuepft(Vec<PathBuf>),
    Weggeworfen(Vec<Weggelegt>),
    /// Aus dem Papierkorb zurückgelegt, an diese Orte
    Zurueckgelegt(Vec<PathBuf>),
    /// Schlagworte geändert: je Eintrag vorher und nachher
    Beschlagwortet(Vec<crate::schlagworte::Aenderung>),
    /// Ordnersymbole geändert: je Ordner vorher und nachher
    Symbol(Vec<crate::ordnersymbol::Aenderung>),
    /// Rechte oder Gruppe geändert: je Eintrag vorher und nachher
    Rechte(Vec<crate::rechte::Aenderung>),
    /// Fotos über die Angabe in der Datei gedreht (was neu geschrieben wurde, steht als Ersetztes daneben)
    Gedreht(Vec<crate::drehen::Drehung>),
    /// Fotos von einer Karte oder einem Telefon geholt
    Importiert(crate::fotoimport::Geholt),
    /// Ein Archiv, das gepackt wurde
    Gepackt(PathBuf),
    /// Was beim Entpacken entstand (je Archiv ein Ordner oder ein Eintrag)
    Entpackt(Vec<PathBuf>),
    /// Mehrere Schritte nacheinander (Ersetzen: erst das Alte weg, dann das Neue hin); umgekehrt von hinten
    Folge(Vec<Schritt>),
}

/// Eine Menge von Orten; `trifft` sagt, ob einer davon derselbe ist, darin liegt oder darüber
#[derive(Default)]
struct Orte {
    selbst: HashSet<PathBuf>,
    darueber: HashSet<PathBuf>,
}

impl Orte {
    fn dazu(&mut self, ort: &Path) {
        for o in ort.ancestors().skip(1) {
            if !self.darueber.insert(o.to_path_buf()) {
                break;
            }
        }
        self.selbst.insert(ort.to_path_buf());
    }

    fn trifft(&self, ort: &Path) -> bool {
        !self.selbst.is_empty() && (self.darueber.contains(ort) || ort.ancestors().any(|o| self.selbst.contains(o)))
    }
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

/// Bei einem Eintrag `eins` mit seinem Namen, sonst `viele` mit der Anzahl (beide mit `merk!`)
fn was(eins: &'static str, viele: &'static str, anzahl: usize, erster: Option<&Path>) -> String {
    match (anzahl, erster) {
        (1, Some(p)) => sprache::fuellen(sprache::t(eins), &[("name", &name(p))]),
        (n, _) => sprache::fuellen(sprache::t(viele), &[("n", &sprache::zahl(n as u64))]),
    }
}

/// Was beim Umkehren herauskam
#[derive(Debug, Default)]
pub struct Umkehrung {
    pub bericht: Bericht,
    /// Hebt das, was geklappt hat, wieder auf
    pub gegen: Option<Schritt>,
    /// Was nicht ging, sich aber noch einmal versuchen lässt. Was es gar nicht mehr gibt, fehlt darin.
    pub rest: Option<Schritt>,
}

/// Legt einen aufgelösten Ordner mit seinen Rechten wieder an, wenn das Laufwerk noch da ist
fn wieder_anlegen(o: &Aufgeloest) -> bool {
    let oben = o.pfad.parent().and_then(|p| std::fs::symlink_metadata(p).ok());
    oben.is_some_and(|m| m.dev() == o.geraet)
        && std::fs::DirBuilder::new().mode(o.modus & 0o777).create(&o.pfad).is_ok()
        && {
            let _ = std::fs::set_permissions(&o.pfad, std::fs::Permissions::from_mode(o.modus));
            true
        }
}

fn da(pfad: &Path) -> bool {
    std::fs::symlink_metadata(pfad).is_ok()
}

impl Schritt {
    /// Was eine Übertragung rückgängig macht, in der Reihenfolge des Geschehens: erst ging das Ersetzte weg, dann kam
    /// das Neue. Blieb beim Verschieben etwas am alten Ort, geht erst das wirklich Verschobene zurück, dann der Rest der
    /// Kopie in den Papierkorb. Ersetzte ein Eintrag einen, der im selben Auftrag erst ankam (zwei gleichnamige aus zwei
    /// Ordnern), beginnt dort ein neuer Abschnitt.
    pub fn aus_uebertragung(b: &Bericht, art: dateiop::Art) -> Option<Schritt> {
        let art = if b.nur_kopiert { dateiop::Art::Kopieren } else { art };
        let mut teile = Vec::new();
        let mut geblieben = Some(&b.geblieben).filter(|g| !g.is_empty());
        let mut abschnitt = |weg: &[Weggelegt], von: usize, bis: usize| {
            if !weg.is_empty() {
                teile.push(Schritt::Weggeworfen(weg.to_vec()));
            }
            if let Some(g) = geblieben.take() {
                teile.push(Schritt::Kopiert(g.clone()));
            }
            if von < bis {
                teile.push(match art {
                    dateiop::Art::Kopieren => Schritt::Kopiert(b.ziele[von..bis].to_vec()),
                    dateiop::Art::Verschieben => {
                        Schritt::Verschoben(b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).take(bis).skip(von).collect())
                    }
                });
            }
        };
        let (mut weg_ab, mut ziel_ab, mut gesehen) = (0, 0, 0);
        let mut angekommen = Orte::default();
        for (i, w) in b.ersetzt.iter().enumerate() {
            let nach = b.ersetzt_nach.get(i).copied().unwrap_or(0).min(b.ziele.len());
            while gesehen < nach {
                angekommen.dazu(&b.ziele[gesehen]);
                gesehen += 1;
            }
            if angekommen.trifft(&w.herkunft) {
                abschnitt(&b.ersetzt[weg_ab..i], ziel_ab, nach);
                (weg_ab, ziel_ab) = (i, nach);
                angekommen = Orte::default();
            }
        }
        abschnitt(&b.ersetzt[weg_ab..], ziel_ab, b.ziele.len());
        if !b.aufgeloest.is_empty() {
            teile.push(Schritt::Aufgeloest { ordner: b.aufgeloest.clone(), weg: true });
        }
        Schritt::folge(teile)
    }

    /// Mehrere Schritte als einer; ein einzelner bleibt, was er ist
    pub fn folge(mut teile: Vec<Schritt>) -> Option<Schritt> {
        match teile.len() {
            0 => None,
            1 => teile.pop(),
            _ => Some(Schritt::Folge(teile)),
        }
    }

    /// Für das Menü: „Rückgängig: Kopieren von 3 Elementen“
    pub fn beschreibung(&self) -> String {
        match self {
            Schritt::Kopiert(z) => was(
                merk!("Kopieren von „{name}“"),
                merk!("Kopieren von {n} Elementen"),
                z.len(),
                z.first().map(PathBuf::as_path),
            ),
            Schritt::Verschoben(p) => was(
                merk!("Verschieben von „{name}“"),
                merk!("Verschieben von {n} Elementen"),
                p.len(),
                p.first().map(|(v, _)| v.as_path()),
            ),
            Schritt::Umbenannt { vorher, nachher } => tf!("Umbenennen von „{}“ in „{}“", name(vorher), name(nachher)),
            Schritt::Serie(p) => was(
                merk!("Umbenennen von „{name}“"),
                merk!("Umbenennen von {n} Elementen"),
                p.len(),
                p.first().map(|(v, _)| v.as_path()),
            ),
            Schritt::Angelegt(o) => was(
                merk!("Anlegen von „{name}“"),
                merk!("Anlegen von {n} Elementen"),
                1,
                Some(o),
            ),
            Schritt::Leerordner(o) => was(
                merk!("Anlegen von „{name}“"),
                merk!("Anlegen von {n} Elementen"),
                o.len(),
                o.first().map(PathBuf::as_path),
            ),
            Schritt::Aufgeloest { ordner, .. } => was(
                merk!("Zusammenführen von „{name}“"),
                merk!("Zusammenführen von {n} Ordnern"),
                ordner.len(),
                ordner.first().map(|o| o.pfad.as_path()),
            ),
            Schritt::Verknuepft(z) => was(
                merk!("Verknüpfen von „{name}“"),
                merk!("Verknüpfen von {n} Elementen"),
                z.len(),
                z.first().map(PathBuf::as_path),
            ),
            Schritt::Gepackt(a) => was(
                merk!("Komprimieren von „{name}“"),
                merk!("Komprimieren von {n} Elementen"),
                1,
                Some(a),
            ),
            Schritt::Entpackt(z) => was(
                merk!("Entpacken von „{name}“"),
                merk!("Entpacken von {n} Elementen"),
                z.len(),
                z.first().map(PathBuf::as_path),
            ),
            Schritt::Weggeworfen(w) => was(
                merk!("Wegwerfen von „{name}“"),
                merk!("Wegwerfen von {n} Elementen"),
                w.len(),
                w.first().map(|w| w.herkunft.as_path()),
            ),
            Schritt::Zurueckgelegt(z) => was(
                merk!("Zurücklegen von „{name}“"),
                merk!("Zurücklegen von {n} Elementen"),
                z.len(),
                z.first().map(PathBuf::as_path),
            ),
            Schritt::Beschlagwortet(a) => was(
                merk!("Ändern der Schlagworte von „{name}“"),
                merk!("Ändern der Schlagworte von {n} Elementen"),
                a.len(),
                a.first().map(|(p, _, _)| p.as_path()),
            ),
            Schritt::Symbol(a) => was(
                merk!("Ändern des Symbols von „{name}“"),
                merk!("Ändern des Symbols von {n} Elementen"),
                a.len(),
                a.first().map(|(p, _, _)| p.as_path()),
            ),
            Schritt::Rechte(a) => was(
                merk!("Ändern der Rechte von „{name}“"),
                merk!("Ändern der Rechte von {n} Elementen"),
                a.len(),
                a.first().map(|a| a.pfad.as_path()),
            ),
            Schritt::Gedreht(d) => was(
                merk!("Drehen von „{name}“"),
                merk!("Drehen von {n} Elementen"),
                d.len(),
                d.first().map(|d| d.pfad.as_path()),
            ),
            Schritt::Importiert(g) => was(
                merk!("Importieren von „{name}“"),
                merk!("Importieren von {n} Elementen"),
                g.kopien.len(),
                g.kopien.first().map(|k| k.0.as_path()),
            ),
            Schritt::Folge(teile) => match teile.as_slice() {
                // Was dabei an leeren Ordnern wegfiel, gehört dazu
                [vorn @ .., Schritt::Aufgeloest { .. }] if !vorn.is_empty() => {
                    Schritt::folge(vorn.to_vec()).map(|s| s.beschreibung()).unwrap_or_default()
                }
                // Eine geänderte Datei anstelle der alten (Bilder umwandeln, PDF-Seiten)
                [Schritt::Weggeworfen(w), Schritt::Kopiert(z)] if w.len() == z.len() => was(
                    merk!("Ersetzen von „{name}“"),
                    merk!("Ersetzen von {n} Elementen"),
                    z.len(),
                    z.first().map(PathBuf::as_path),
                ),
                // Gedreht, ein Teil davon neu geschrieben
                [Schritt::Weggeworfen(_), Schritt::Kopiert(z), Schritt::Gedreht(d)] => was(
                    merk!("Drehen von „{name}“"),
                    merk!("Drehen von {n} Elementen"),
                    z.len() + d.len(),
                    None,
                ),
                // In Abschnitten verschoben oder kopiert: zusammen, was gleich ist
                [.., Schritt::Verschoben(_)] => {
                    let paare = |t: &Schritt| if let Schritt::Verschoben(p) = t { p.clone() } else { Vec::new() };
                    Schritt::Verschoben(teile.iter().flat_map(paare).collect()).beschreibung()
                }
                [vorn @ .., Schritt::Kopiert(_)] if vorn.iter().all(|t| matches!(t, Schritt::Weggeworfen(_) | Schritt::Kopiert(_))) => {
                    let ziele = |t: &Schritt| if let Schritt::Kopiert(z) = t { z.clone() } else { Vec::new() };
                    Schritt::Kopiert(teile.iter().flat_map(ziele).collect()).beschreibung()
                }
                _ => teile.last().map(Schritt::beschreibung).unwrap_or_default(),
            },
        }
    }

    /// Alle Orte, die der Schritt berührt hat (vorher und nachher)
    pub fn pfade(&self) -> Vec<PathBuf> {
        match self {
            Schritt::Kopiert(p) | Schritt::Zurueckgelegt(p) | Schritt::Entpackt(p) | Schritt::Verknuepft(p) => p.clone(),
            Schritt::Leerordner(o) => o.clone(),
            Schritt::Aufgeloest { ordner, .. } => ordner.iter().map(|o| o.pfad.clone()).collect(),
            Schritt::Verschoben(paare) | Schritt::Serie(paare) => {
                paare.iter().flat_map(|(v, n)| [v.clone(), n.clone()]).collect()
            }
            Schritt::Umbenannt { vorher, nachher } => vec![vorher.clone(), nachher.clone()],
            Schritt::Angelegt(p) | Schritt::Gepackt(p) => vec![p.clone()],
            Schritt::Weggeworfen(w) => w.iter().flat_map(|w| [w.herkunft.clone(), w.im_papierkorb.clone()]).collect(),
            Schritt::Beschlagwortet(a) => a.iter().map(|(p, _, _)| p.clone()).collect(),
            Schritt::Symbol(a) => a.iter().map(|(p, _, _)| p.clone()).collect(),
            Schritt::Rechte(a) => a.iter().map(|a| a.pfad.clone()).collect(),
            Schritt::Gedreht(d) => d.iter().map(|d| d.pfad.clone()).collect(),
            Schritt::Importiert(g) => g.kopien.iter().map(|k| k.0.clone()).collect(),
            Schritt::Folge(teile) => teile.iter().flat_map(Schritt::pfade).collect(),
        }
    }

    /// Was beim Rückgängigmachen (sonst: beim Wiederholen) von seinem Platz verschwindet
    pub fn nimmt_weg(&self, rueckgaengig: bool) -> Vec<PathBuf> {
        match self {
            Schritt::Verschoben(paare) | Schritt::Serie(paare) => {
                paare.iter().map(|(v, n)| if rueckgaengig { n } else { v }.clone()).collect()
            }
            Schritt::Umbenannt { vorher, nachher } => vec![if rueckgaengig { nachher } else { vorher }.clone()],
            Schritt::Weggeworfen(w) => w.iter().map(|w| if rueckgaengig { &w.im_papierkorb } else { &w.herkunft }.clone()).collect(),
            Schritt::Folge(teile) => teile.iter().flat_map(|t| t.nimmt_weg(rueckgaengig)).collect(),
            Schritt::Aufgeloest { weg, .. } => if rueckgaengig != *weg { self.pfade() } else { Vec::new() },
            // Ändert nur etwas an den Einträgen
            Schritt::Beschlagwortet(_) | Schritt::Symbol(_) | Schritt::Rechte(_) | Schritt::Gedreht(_) => Vec::new(),
            Schritt::Kopiert(_)
            | Schritt::Angelegt(_)
            | Schritt::Leerordner(_)
            | Schritt::Verknuepft(_)
            | Schritt::Zurueckgelegt(_)
            | Schritt::Importiert(_)
            | Schritt::Gepackt(_)
            | Schritt::Entpackt(_) => if rueckgaengig { self.pfade() } else { Vec::new() },
        }
    }

    /// Braucht das Umkehren Zeit (zurück auf ein anderes Laufwerk; ohne Papierkorb am Ort in den im Heimverzeichnis)?
    /// Dann gehört es in die Warteschlange.
    pub fn schwer(&self) -> bool {
        let geraet = |p: &Path| std::fs::symlink_metadata(p).ok().map(|d| d.dev());
        let anderswo = |vorher: &Path, nachher: &Path| {
            let ordner = vorher.ancestors().skip(1).find(|o| o.exists());
            ordner.and_then(geraet) != geraet(nachher)
        };
        match self {
            Schritt::Verschoben(paare) => paare.iter().any(|(vorher, nachher)| anderswo(vorher, nachher)),
            Schritt::Weggeworfen(w) => w.iter().any(|w| anderswo(&w.herkunft, &w.im_papierkorb)),
            Schritt::Kopiert(p) | Schritt::Zurueckgelegt(p) | Schritt::Entpackt(p) | Schritt::Verknuepft(p) => {
                papierkorb::fehlt_je_ordner(p).any(|f| f)
            }
            Schritt::Importiert(_) => papierkorb::fehlt_je_ordner(&self.pfade()).any(|f| f),
            Schritt::Angelegt(p) | Schritt::Gepackt(p) => papierkorb::fehlt(p),
            Schritt::Folge(teile) => teile.iter().any(Schritt::schwer),
            _ => false,
        }
    }

    /// Legt das Umkehren etwas in den Papierkorb? Nach einem gescheiterten Teil einer Folge darf das nicht geschehen:
    /// Im neuen Ordner lägen dann noch die Dateien, die nicht zurückkonnten.
    fn wirft_weg(&self) -> bool {
        match self {
            Schritt::Kopiert(_)
            | Schritt::Zurueckgelegt(_)
            | Schritt::Entpackt(_)
            | Schritt::Gepackt(_)
            | Schritt::Verknuepft(_)
            | Schritt::Importiert(_)
            | Schritt::Angelegt(_) => true,
            Schritt::Folge(teile) => teile.iter().any(Schritt::wirft_weg),
            _ => false,
        }
    }

    /// Macht den Schritt rückgängig. `heim` ersetzt den Heim-Papierkorb (für Tests).
    pub fn umkehren(
        &self,
        heim: Option<&Path>,
        steuerung: &Steuerung,
        melden: &mut dyn FnMut(&Stand),
    ) -> Umkehrung {
        match self {
            Schritt::Folge(teile) => {
                let mut bericht = Bericht::default();
                let (mut gegen, mut rest): (_, Vec<Schritt>) = (Vec::new(), Vec::new());
                // Wo noch etwas liegt, das nicht zurückkonnte: Ein früherer Schritt nähme es sonst für seines
                let mut besetzt = Orte::default();
                for teil in teile.iter().rev() {
                    let im_weg = !rest.is_empty()
                        && (teil.wirft_weg() || teil.nimmt_weg(true).iter().any(|p| besetzt.trifft(p)));
                    let uebrig = if bericht.abgebrochen || im_weg {
                        Some(teil.clone())
                    } else {
                        let u = teil.umkehren(heim, steuerung, melden);
                        bericht.anhaengen(u.bericht);
                        gegen.extend(u.gegen);
                        u.rest
                    };
                    if let Some(r) = uebrig {
                        r.pfade().iter().for_each(|p| besetzt.dazu(p));
                        rest.push(r);
                    }
                }
                rest.reverse();
                Umkehrung { bericht, gegen: Schritt::folge(gegen), rest: Schritt::folge(rest) }
            }
            Schritt::Kopiert(pfade) => wegwerfen(pfade, Schritt::Kopiert, heim, steuerung, melden),
            Schritt::Zurueckgelegt(pfade) => wegwerfen(pfade, Schritt::Zurueckgelegt, heim, steuerung, melden),
            Schritt::Entpackt(pfade) => wegwerfen(pfade, Schritt::Entpackt, heim, steuerung, melden),
            Schritt::Verknuepft(pfade) => wegwerfen(pfade, Schritt::Verknuepft, heim, steuerung, melden),
            Schritt::Gepackt(p) | Schritt::Angelegt(p) => {
                wegwerfen(std::slice::from_ref(p), |_| self.clone(), heim, steuerung, melden)
            }
            Schritt::Leerordner(ordner) => {
                // Was nicht leer ist, bleibt: remove_dir nimmt nichts mit. Beim Wiederholen legt das Verschieben sie neu an,
                // und auch danach sollen sie wieder verschwinden können.
                for o in ordner.iter().rev() {
                    let _ = std::fs::remove_dir(o);
                }
                let weg = ordner.iter().filter(|o| !da(o)).cloned().collect();
                Umkehrung { gegen: nicht_leer(weg, Schritt::Leerordner), ..Default::default() }
            }
            Schritt::Aufgeloest { ordner, weg } => {
                let mut geklappt: Vec<Aufgeloest> = if *weg {
                    ordner.iter().rev().filter(|o| wieder_anlegen(o)).cloned().collect()
                } else {
                    ordner.iter().filter(|o| std::fs::remove_dir(&o.pfad).is_ok()).cloned().collect()
                };
                if *weg {
                    geklappt.reverse();
                }
                let gegen = nicht_leer(geklappt, |ordner| Schritt::Aufgeloest { ordner, weg: !weg });
                Umkehrung { gegen, ..Default::default() }
            }
            Schritt::Symbol(aenderungen) => {
                // Gespeichert ist die Hinrichtung; umkehren heißt: vorher und nachher tauschen
                let zurueck: Vec<_> = aenderungen.iter().map(|(o, v, n)| (o.clone(), n.clone(), v.clone())).collect();
                let (bericht, gegen) = crate::ordnersymbol::anwenden(&zurueck);
                let rest: Vec<_> = nicht_dabei(aenderungen, &gegen, |a| &a.0, &bericht);
                Umkehrung { bericht, gegen: nicht_leer(gegen, Schritt::Symbol), rest: nicht_leer(rest, Schritt::Symbol) }
            }
            Schritt::Rechte(aenderungen) => {
                let (bericht, geklappt) = crate::rechte::anwenden(aenderungen, true);
                // Der Gegenschritt ist dieselbe Änderung mit vertauschtem vorher und nachher
                let gegen: Vec<_> = geklappt
                    .into_iter()
                    .map(|a| crate::rechte::Aenderung {
                        pfad: a.pfad,
                        modus_vorher: a.modus_nachher,
                        modus_nachher: a.modus_vorher,
                        gid_vorher: a.gid_nachher,
                        gid_nachher: a.gid_vorher,
                    })
                    .collect();
                let rest = nicht_dabei(aenderungen, &gegen, |a| &a.pfad, &bericht);
                Umkehrung { bericht, gegen: nicht_leer(gegen, Schritt::Rechte), rest: nicht_leer(rest, Schritt::Rechte) }
            }
            Schritt::Importiert(geholt) => {
                let merkdatei = crate::fotoimport::merkdatei();
                let (bericht, rest) = crate::fotoimport::zurueck(geholt, merkdatei.as_deref(), heim, steuerung, melden);
                let gegen = nicht_leer(bericht.weggelegt.clone(), Schritt::Weggeworfen);
                Umkehrung { bericht, gegen, rest: rest.map(Schritt::Importiert) }
            }
            Schritt::Gedreht(drehungen) => {
                let (bericht, gegen, rest) = crate::drehen::zurueck(drehungen, steuerung);
                Umkehrung { bericht, gegen: nicht_leer(gegen, Schritt::Gedreht), rest: nicht_leer(rest, Schritt::Gedreht) }
            }
            Schritt::Beschlagwortet(aenderungen) => {
                let (bericht, gegen) = crate::schlagworte::zuruecksetzen(aenderungen);
                let rest = nicht_dabei(aenderungen, &gegen, |a| &a.0, &bericht);
                let (gegen, rest) = (nicht_leer(gegen, Schritt::Beschlagwortet), nicht_leer(rest, Schritt::Beschlagwortet));
                Umkehrung { bericht, gegen, rest }
            }
            Schritt::Weggeworfen(weggelegt) => {
                let mut bericht = Bericht::default();
                let mut rest = Vec::new();
                // Das Letzte zuerst, wie überall hier: Eine Datei kann in dem Ordner gelegen haben, der danach wegging
                for w in weggelegt.iter().rev() {
                    if bericht.abgebrochen {
                        rest.push(w.clone());
                        continue;
                    }
                    // Nach dem Leeren kann unter demselben Namen etwas ganz anderes im Papierkorb liegen
                    if !w.noch_da() {
                        bericht.fehler.push(tf!("„{}“ liegt nicht mehr im Papierkorb.", name(&w.herkunft)));
                        continue;
                    }
                    let eintrag = ImPapierkorb {
                        name: w.herkunft.file_name().unwrap_or_default().to_os_string(),
                        herkunft: w.herkunft.clone(),
                        geloescht: None,
                        datei: w.im_papierkorb.clone(),
                        info: w.info.clone(),
                    };
                    match papierkorb::zuruecklegen_mit(&eintrag, steuerung, melden) {
                        Ok(ort) => {
                            bericht.ziele.push(ort);
                            bericht.erledigt += 1;
                        }
                        Err(e) => {
                            rest.push(w.clone());
                            if e.kind() == std::io::ErrorKind::Interrupted {
                                bericht.abgebrochen = true;
                            } else {
                                bericht.fehler.push(fehler(&w.herkunft, &e));
                            }
                        }
                    }
                }
                rest.reverse();
                let gegen = nicht_leer(bericht.ziele.clone(), Schritt::Zurueckgelegt);
                Umkehrung { bericht, gegen, rest: nicht_leer(rest, Schritt::Weggeworfen) }
            }
            Schritt::Serie(paare) => {
                let zurueck: Vec<_> = paare.iter().map(|(v, n)| (n.clone(), v.clone())).collect();
                let b = crate::serienname::ausfuehren(&zurueck);
                let gegen: Vec<_> = b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).map(|(n, v)| (v, n)).collect();
                let rest = paare.iter().filter(|(_, n)| !b.quellen.contains(n) && da(n)).cloned().collect();
                Umkehrung { bericht: b, gegen: nicht_leer(gegen, Schritt::Serie), rest: nicht_leer(rest, Schritt::Serie) }
            }
            Schritt::Verschoben(paare) => {
                // Von hinten: Kam erst ein Ordner und dann noch etwas in ihn hinein, geht das zuerst wieder heraus
                let zurueck: Vec<_> = paare.iter().rev().map(|(vorher, nachher)| (nachher.clone(), vorher.clone())).collect();
                let bericht = dateiop::verschieben_genau(&zurueck, steuerung, melden);
                let gegen = Schritt::aus_uebertragung(&bericht, dateiop::Art::Verschieben);
                let fertig: HashSet<&PathBuf> = bericht.quellen.iter().collect();
                // Was nur zum Teil ging, steht schon in `gegen`
                let teilweise: HashSet<&PathBuf> = bericht.geblieben.iter().collect();
                let rest = paare
                    .iter()
                    .filter(|(vorher, nachher)| !fertig.contains(nachher) && !teilweise.contains(vorher) && da(nachher))
                    .cloned()
                    .collect();
                let rest = nicht_leer(rest, Schritt::Verschoben);
                Umkehrung { bericht, gegen, rest }
            }
            Schritt::Umbenannt { vorher, nachher } => {
                let mut bericht = Bericht::default();
                match dateiop::umbenennen_genau(nachher, vorher) {
                    Ok(()) => {
                        bericht.ziele.push(vorher.clone());
                        bericht.quellen.push(nachher.clone());
                        bericht.erledigt += 1;
                        let gegen = Schritt::Umbenannt { vorher: nachher.clone(), nachher: vorher.clone() };
                        Umkehrung { bericht, gegen: Some(gegen), rest: None }
                    }
                    Err(e) => {
                        bericht.fehler.push(fehler(nachher, &e));
                        Umkehrung { bericht, gegen: None, rest: da(nachher).then(|| self.clone()) }
                    }
                }
            }
        }
    }
}

fn wegwerfen(
    pfade: &[PathBuf],
    schritt: impl Fn(Vec<PathBuf>) -> Schritt,
    heim: Option<&Path>,
    steuerung: &Steuerung,
    melden: &mut dyn FnMut(&Stand),
) -> Umkehrung {
    let von_hinten: Vec<PathBuf> = pfade.iter().rev().cloned().collect();
    let bericht = dateiop::weglegen_in(&von_hinten, heim, steuerung, melden);
    let gegen = nicht_leer(bericht.weggelegt.clone(), Schritt::Weggeworfen);
    // Was weggelegt ist, ist nicht mehr da
    let rest = pfade.iter().filter(|p| da(p)).cloned().collect();
    Umkehrung { bericht, gegen, rest: nicht_leer(rest, schritt) }
}

fn nicht_leer<T>(liste: Vec<T>, schritt: impl Fn(Vec<T>) -> Schritt) -> Option<Schritt> {
    (!liste.is_empty()).then(|| schritt(liste))
}

/// Die Änderungen, die nicht zurückgingen, obwohl es ihre Einträge noch gibt
fn nicht_dabei<T: Clone>(alle: &[T], geklappt: &[T], pfad: impl Fn(&T) -> &PathBuf, bericht: &Bericht) -> Vec<T> {
    if bericht.fehler.is_empty() {
        return Vec::new();
    }
    let geklappt: HashSet<&PathBuf> = geklappt.iter().map(&pfad).collect();
    alle.iter().filter(|a| !geklappt.contains(pfad(a)) && da(pfad(a))).cloned().collect()
}

fn fehler(pfad: &Path, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::AlreadyExists {
        return e.to_string();
    }
    tf!("„{}“: {}", name(pfad), dateiop::fehlertext(e))
}

/// Ein Eintrag im Journal: der Text bleibt der des ursprünglichen Schritts, auch wenn er schon einmal umgekehrt wurde
/// („Wiederholen: Kopieren von 3 Elementen“, nicht „Wiederholen: Wegwerfen …“).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Eintrag {
    pub text: String,
    pub schritt: Schritt,
    /// Fest für die Sitzung, damit der Verlauf einen bestimmten Schritt nennen kann
    pub nummer: u64,
    /// Wann es geschah
    pub zeit: std::time::SystemTime,
}

const REST: &str = merk!(" (Rest)");

/// Wie weit sich zurückgehen lässt
pub const TIEFE: usize = 100;

/// Die beiden Stapel für Rückgängig und Wiederholen
#[derive(Debug, Default)]
pub struct Journal {
    rueck: Vec<Eintrag>,
    vor: Vec<Eintrag>,
    zaehler: u64,
}

impl Journal {
    /// Etwas Neues ist geschehen: lässt sich rückgängig machen, und Wiederholen fängt neu an
    pub fn eintragen(&mut self, schritt: Schritt) {
        let text = schritt.beschreibung();
        self.eintragen_als(text, schritt);
    }

    /// Wie [`Journal::eintragen`], mit eigenem Text für das Menü
    pub fn eintragen_als(&mut self, text: String, schritt: Schritt) {
        let eintrag = self.neu(text, schritt);
        Self::drauf(&mut self.rueck, eintrag);
        self.vor.clear();
    }

    /// Nimmt den Schritt, den Strg+Z umkehrt
    pub fn rueckgaengig_nehmen(&mut self) -> Option<Eintrag> {
        self.rueck.pop()
    }

    /// Nimmt den Schritt, den Strg+Umschalt+Z umkehrt
    pub fn wiederholen_nehmen(&mut self) -> Option<Eintrag> {
        self.vor.pop()
    }

    /// Nach dem Umkehren: `gegen` hebt es wieder auf. `war_rueckgaengig` sagt, auf welchen Stapel das gehört.
    pub fn umgekehrt(&mut self, text: String, gegen: Schritt, war_rueckgaengig: bool) {
        let eintrag = self.neu(text, gegen);
        if war_rueckgaengig {
            Self::drauf(&mut self.vor, eintrag);
        } else {
            Self::drauf(&mut self.rueck, eintrag);
        }
    }

    /// Legt zurück, was sich nicht umkehren ließ, an seine alte Stelle im selben Stapel; ging ein Teil, sagt das der Text
    pub fn zuruecklegen(&mut self, eintrag: Eintrag, rest: Schritt, ganz: bool, rueckgaengig: bool) {
        let mut text = eintrag.text;
        if !ganz && !text.ends_with(sprache::t(REST)) {
            text.push_str(sprache::t(REST));
        }
        let stapel = if rueckgaengig { &mut self.rueck } else { &mut self.vor };
        let i = stapel.partition_point(|e| e.nummer < eintrag.nummer);
        stapel.insert(i, Eintrag { text, schritt: rest, ..eintrag });
        if stapel.len() > TIEFE {
            stapel.remove(0);
        }
    }

    /// Der jüngste Schritt, der genau diese Einträge (oder einen Teil davon) in den Papierkorb gelegt hat. Als Text
    /// verglichen, weil die Oberfläche die Pfade so kennt.
    pub fn wurf(&self, pfade: &[String]) -> Option<u64> {
        let pfade: HashSet<&str> = pfade.iter().map(String::as_str).collect();
        let passt = |w: &Weggelegt| pfade.contains(&*w.herkunft.to_string_lossy());
        self.rueck
            .iter()
            .rev()
            .find(|e| matches!(&e.schritt, Schritt::Weggeworfen(w) if !w.is_empty() && w.iter().all(&passt)))
            .map(|e| e.nummer)
    }

    /// Streicht das Wegwerfen von Dingen, die nicht mehr im Papierkorb liegen (nach dem Leeren)
    pub fn geleertes_streichen(&mut self) {
        for stapel in [&mut self.rueck, &mut self.vor] {
            stapel.retain(|e| !matches!(&e.schritt, Schritt::Weggeworfen(w) if !w.iter().any(Weggelegt::noch_da)));
        }
    }

    pub fn rueckgaengig_text(&self) -> Option<&str> {
        self.rueck.last().map(|e| e.text.as_str())
    }

    pub fn wiederholen_text(&self) -> Option<&str> {
        self.vor.last().map(|e| e.text.as_str())
    }

    fn neu(&mut self, text: String, schritt: Schritt) -> Eintrag {
        self.zaehler += 1;
        Eintrag { text, schritt, nummer: self.zaehler, zeit: std::time::SystemTime::now() }
    }

    /// Was sich rückgängig machen lässt (`rueckgaengig`) oder wiederholen, das Neueste zuletzt
    pub fn stapel(&self, rueckgaengig: bool) -> &[Eintrag] {
        if rueckgaengig { &self.rueck } else { &self.vor }
    }

    /// Nimmt einen bestimmten Schritt aus dem Verlauf, auch einen älteren, zum Umkehren
    pub fn nehmen(&mut self, nummer: u64, rueckgaengig: bool) -> Option<Eintrag> {
        let stapel = if rueckgaengig { &mut self.rueck } else { &mut self.vor };
        let i = stapel.iter().position(|e| e.nummer == nummer)?;
        Some(stapel.remove(i))
    }

    /// Die späteren Schritte im selben Stapel, die dieselben Dateien oder Ordner berührt haben (oder etwas darin): Wer
    /// einen älteren Schritt umkehrt, sollte sie kennen. Das Umkehren selbst überschreibt trotzdem nie.
    pub fn spaeter_beruehrt(&self, nummer: u64, rueckgaengig: bool) -> Vec<&Eintrag> {
        let stapel = self.stapel(rueckgaengig);
        let Some(i) = stapel.iter().position(|e| e.nummer == nummer) else { return Vec::new() };
        let eigene = stapel[i].schritt.pfade();
        let ueberlappt = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
        stapel[i + 1..]
            .iter()
            .filter(|e| e.schritt.pfade().iter().any(|p| eigene.iter().any(|q| ueberlappt(p, q))))
            .collect()
    }

    fn drauf(stapel: &mut Vec<Eintrag>, eintrag: Eintrag) {
        stapel.push(eintrag);
        if stapel.len() > TIEFE {
            stapel.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dateiop::Art;
    use std::fs;

    #[test]
    fn verlauf_nimmt_auch_aeltere_und_nennt_spaetere() {
        let mut j = Journal::default();
        let p = |s: &str| PathBuf::from(s);
        j.eintragen(Schritt::Angelegt(p("/a/Ordner")));
        j.eintragen(Schritt::Kopiert(vec![p("/b/x.txt")]));
        j.eintragen(Schritt::Verschoben(vec![(p("/c/y.txt"), p("/a/Ordner/y.txt"))]));
        j.eintragen(Schritt::Umbenannt { vorher: p("/b/z"), nachher: p("/b/zz") });
        let nummern: Vec<u64> = j.stapel(true).iter().map(|e| e.nummer).collect();
        assert_eq!(nummern.len(), 4);
        // Der Ordner von Schritt 1 hat danach Inhalt bekommen (Schritt 3), Schritt 2 berührt nichts Späteres
        let spaeter: Vec<&str> = j.spaeter_beruehrt(nummern[0], true).iter().map(|e| e.text.as_str()).collect();
        assert_eq!(spaeter, ["Verschieben von „y.txt“"]);
        assert!(j.spaeter_beruehrt(nummern[1], true).is_empty(), "/b/x.txt und /b/z sind verschieden");
        // Ein älterer Schritt lässt sich herausnehmen, der Rest bleibt in der Reihenfolge
        let e = j.nehmen(nummern[1], true).unwrap();
        assert_eq!(e.text, "Kopieren von „x.txt“");
        assert_eq!(j.stapel(true).iter().map(|e| e.nummer).collect::<Vec<_>>(), [nummern[0], nummern[2], nummern[3]]);
        assert!(j.nehmen(nummern[1], true).is_none());
        j.umgekehrt(e.text, Schritt::Kopiert(vec![p("/b/x.txt")]), true);
        assert_eq!(j.stapel(false).len(), 1);
        assert!(j.stapel(false)[0].nummer > nummern[3], "neue Nummer");
    }

    fn umkehren(s: &Schritt, korb: &Path) -> (Bericht, Option<Schritt>) {
        let u = s.umkehren(Some(korb), &Steuerung::default(), &mut |_| {});
        (u.bericht, u.gegen)
    }

    #[test]
    fn kopieren_hin_und_zurueck() {
        let tmp = tempfile::tempdir().unwrap();
        let (d, korb) = (tmp.path().join("d"), tmp.path().join("Korb"));
        fs::create_dir(&d).unwrap();
        fs::write(d.join("a.txt"), "a").unwrap();
        let b = dateiop::uebertragen(&[d.join("a.txt")], &d, Art::Kopieren);
        let s = Schritt::Kopiert(b.ziele.clone());
        assert_eq!(s.beschreibung(), "Kopieren von „a (2).txt“");

        let (b, gegen) = umkehren(&s, &korb);
        assert_eq!(b.erledigt, 1);
        assert!(!d.join("a (2).txt").exists() && d.join("a.txt").exists());
        assert!(korb.join("files/a (2).txt").exists(), "Kopie liegt im Papierkorb, nicht im Nichts");

        // Wiederholen holt die Kopie aus dem Papierkorb zurück
        let (b, gegen) = umkehren(&gegen.unwrap(), &korb);
        assert_eq!(b.ziele, [d.join("a (2).txt")]);
        assert!(d.join("a (2).txt").exists() && !korb.join("files/a (2).txt").exists());
        assert_eq!(gegen, Some(Schritt::Zurueckgelegt(vec![d.join("a (2).txt")])));
    }

    #[test]
    fn verschieben_zurueck_und_wieder_hin() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z) = (tmp.path().join("q"), tmp.path().join("z"));
        fs::create_dir_all(q.join("Projekt/tief")).unwrap();
        fs::create_dir(&z).unwrap();
        fs::write(q.join("Projekt/tief/x"), "x").unwrap();
        let b = dateiop::uebertragen(&[q.join("Projekt")], &z, Art::Verschieben);
        let s = Schritt::Verschoben(b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).collect());
        assert_eq!(s, Schritt::Verschoben(vec![(q.join("Projekt"), z.join("Projekt"))]));
        assert!(!s.schwer());

        let (b, gegen) = umkehren(&s, tmp.path());
        assert_eq!(b.ziele, [q.join("Projekt")]);
        assert!(q.join("Projekt/tief/x").exists() && !z.join("Projekt").exists());

        let (_, gegen) = umkehren(&gegen.unwrap(), tmp.path());
        assert!(z.join("Projekt/tief/x").exists() && !q.join("Projekt").exists());
        assert_eq!(gegen, Some(s));
    }

    #[test]
    fn umkehren_ueberschreibt_nie() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("alt.txt"), "erste").unwrap();
        let b = dateiop::umbenennen(&d.join("alt.txt"), "neu.txt");
        let s = Schritt::Umbenannt { vorher: b.quellen[0].clone(), nachher: b.ziele[0].clone() };
        // Inzwischen liegt unter dem alten Namen etwas anderes
        fs::write(d.join("alt.txt"), "zweite").unwrap();
        let (b, gegen) = umkehren(&s, d);
        assert_eq!((b.erledigt, b.fehler.len(), gegen), (0, 1, None));
        assert_eq!(fs::read_to_string(d.join("alt.txt")).unwrap(), "zweite");
        assert_eq!(fs::read_to_string(d.join("neu.txt")).unwrap(), "erste");

        fs::remove_file(d.join("alt.txt")).unwrap();
        let (b, gegen) = umkehren(&s, d);
        assert_eq!(b.erledigt, 1);
        assert_eq!(fs::read_to_string(d.join("alt.txt")).unwrap(), "erste");
        assert_eq!(gegen.unwrap().beschreibung(), "Umbenennen von „neu.txt“ in „alt.txt“");
    }

    #[test]
    fn neuer_ordner_und_wegwerfen() {
        let tmp = tempfile::tempdir().unwrap();
        let (d, korb) = (tmp.path().join("d"), tmp.path().join("Korb"));
        fs::create_dir(&d).unwrap();
        let b = dateiop::neuer_ordner(&d, "Neu");
        let (_, gegen) = umkehren(&Schritt::Angelegt(b.ziele[0].clone()), &korb);
        assert!(!d.join("Neu").exists());
        assert!(matches!(gegen, Some(Schritt::Weggeworfen(_))));

        // Eine Verknüpfung auf einen Ordner: Zurück nimmt nur sie weg, nicht was darin liegt
        let echt = d.join("echt");
        fs::create_dir(&echt).unwrap();
        fs::write(echt.join("bleibt.txt"), "b").unwrap();
        let b = dateiop::verknuepfen(&[echt.clone(), echt.clone(), d.join("fehlt")], &d);
        assert_eq!((b.erledigt, b.fehler.len()), (2, 1), "{:?}", b.fehler);
        assert_eq!(b.ziele, [d.join("echt (2)"), d.join("echt (3)")]);
        assert_eq!(fs::read_link(&b.ziele[0]).unwrap(), echt);
        let s = Schritt::Verknuepft(b.ziele.clone());
        assert_eq!(s.beschreibung(), "Verknüpfen von 2 Elementen");
        let (_, gegen) = umkehren(&s, &korb);
        assert!(b.ziele.iter().all(|z| fs::symlink_metadata(z).is_err()));
        assert_eq!(fs::read_to_string(echt.join("bleibt.txt")).unwrap(), "b");
        umkehren(&gegen.unwrap(), &korb);
        assert_eq!(fs::read_link(&b.ziele[1]).unwrap(), echt, "Wiederholen bringt sie zurück");

        // Aus der Zwischenablage: vorhandene Namen bleiben unberührt
        let b = dateiop::datei_mit_inhalt(&d, "Text.txt", "Grüße\n".as_bytes());
        let c = dateiop::datei_mit_inhalt(&d, "Text.txt", b"zwei");
        assert_eq!((&b.ziele[0], &c.ziele[0]), (&d.join("Text.txt"), &d.join("Text (2).txt")));
        assert_eq!(fs::read_to_string(&b.ziele[0]).unwrap(), "Grüße\n");
        assert_eq!(dateiop::datei_mit_inhalt(&d.join("fehlt"), "a", b"x").fehler.len(), 1);

        fs::write(d.join("weg.txt"), "w").unwrap();
        let b = dateiop::wegwerfen_in(&[d.join("weg.txt")], Some(&korb));
        let s = Schritt::Weggeworfen(b.weggelegt);
        assert_eq!(s.beschreibung(), "Wegwerfen von „weg.txt“");
        let (b, _) = umkehren(&s, &korb);
        assert_eq!(b.ziele, [d.join("weg.txt")]);
        assert_eq!(fs::read_to_string(d.join("weg.txt")).unwrap(), "w");
        assert!(!korb.join("info/weg.txt.trashinfo").exists(), "Info-Datei ist weg");
        assert!(korb.join("info/Neu.trashinfo").exists());
    }

    #[test]
    fn ersetzen_hin_und_zurueck() {
        let tmp = tempfile::tempdir().unwrap();
        let (q, z, heim) = (tmp.path().join("q"), tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(&z).unwrap();
        fs::write(q.join("a.txt"), "neu").unwrap();
        fs::write(z.join("a.txt"), "alt").unwrap();
        let b = dateiop::uebertragen_voll(&[q.join("a.txt")], &z, Art::Verschieben, &Steuerung::default(), &mut |_| {}, &mut |_| {
            (dateiop::Entscheidung::Ersetzen, false)
        }, Some(&heim));
        // So baut es die Oberfläche: erst das Ersetzte weg, dann das Neue hin
        let schritt = Schritt::Folge(vec![
            Schritt::Weggeworfen(b.ersetzt.clone()),
            Schritt::Verschoben(b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).collect()),
        ]);
        assert_eq!(schritt.beschreibung(), "Verschieben von „a.txt“");
        let (b, gegen) = umkehren(&schritt, &heim);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(z.join("a.txt")).unwrap(), "alt");
        assert_eq!(fs::read_to_string(q.join("a.txt")).unwrap(), "neu");
        // Und wieder hin
        let (b, _) = umkehren(&gegen.unwrap(), &heim);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(z.join("a.txt")).unwrap(), "neu");
        assert!(!q.join("a.txt").exists());
    }

    /// Alle Dateien unter `ordner` mit ihrem Inhalt
    fn stand(ordner: &Path) -> Vec<(String, String)> {
        fn sammeln(wurzel: &Path, ordner: &Path, liste: &mut Vec<(String, String)>) {
            for e in fs::read_dir(ordner).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    sammeln(wurzel, &p, liste);
                } else {
                    let name = p.strip_prefix(wurzel).unwrap().to_string_lossy().into_owned();
                    liste.push((name, fs::read_to_string(&p).unwrap()));
                }
            }
        }
        let mut liste = Vec::new();
        sammeln(ordner, ordner, &mut liste);
        liste.sort();
        liste
    }

    /// Überträgt aus x und y nach z (Vorhandenes: `antwort`), nimmt es zurück, wiederholt es und nimmt es wieder zurück:
    /// Jedes Mal ist alles wie vorher
    fn hin_und_her(x: &Path, y: &Path, quellen: &[&str], art: Art, antwort: dateiop::Entscheidung) {
        let tmp = tempfile::tempdir().unwrap();
        let (z, heim) = (tmp.path().join("z"), tmp.path().join("korb"));
        fs::create_dir_all(z.join("da")).unwrap();
        fs::write(z.join("brief.txt"), "altes Z").unwrap();
        fs::write(z.join("da/c.txt"), "altes C").unwrap();
        for (o, wer) in [(x, "X"), (y, "Y")] {
            for n in ["brief.txt", "mappe/a.txt", "da/c.txt"] {
                fs::create_dir_all(o.join(n).parent().unwrap()).unwrap();
                fs::write(o.join(n), format!("{wer} {n}")).unwrap();
            }
            fs::write(o.join("mappe").join(wer), wer).unwrap();
        }
        let alles = || (stand(x), stand(y), stand(&z));
        let vorher = alles();
        let quellen: Vec<PathBuf> = quellen.iter().flat_map(|n| [x.join(n), y.join(n)]).collect();
        let b = dateiop::uebertragen_voll(&quellen, &z, art, &Steuerung::default(), &mut |_| {}, &mut |k| {
            (if k.beide_ordner { dateiop::Entscheidung::Zusammenfuehren } else { antwort }, true)
        }, Some(&heim));
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        let nachher = alles();
        assert_ne!(vorher, nachher);
        let mut schritt = Schritt::aus_uebertragung(&b, art).unwrap();
        let was = if art == Art::Kopieren { "Kopieren von " } else { "Verschieben von " };
        assert_eq!(schritt.beschreibung(), format!("{was}{} Elementen", b.ziele.len()));
        for soll in [&vorher, &nachher, &vorher, &nachher, &vorher] {
            let (b, gegen) = umkehren(&schritt, &heim);
            assert!(b.fehler.is_empty(), "{art:?} {quellen:?}: {:?}", b.fehler);
            assert_eq!(&alles(), soll, "{art:?} {quellen:?}");
            schritt = gegen.unwrap();
        }
    }

    #[test]
    fn gleichnamige_aus_zwei_ordnern() {
        for art in [Art::Verschieben, Art::Kopieren] {
            for quellen in [&["brief.txt"][..], &["mappe"], &["da"], &["mappe", "brief.txt", "da"]] {
                for antwort in [dateiop::Entscheidung::Ersetzen, dateiop::Entscheidung::BeideBehalten] {
                    let (x, y) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
                    hin_und_her(x.path(), y.path(), quellen, art, antwort);
                }
            }
        }
        // Eines davon oder beide auf einem anderen Laufwerk
        let Some((hier, dort)) = dateiop::tests::zwei_laufwerke() else { return };
        let nah = tempfile::tempdir().unwrap();
        for (nr, (x, y)) in [(&nah, &hier), (&hier, &nah), (&nah, &dort), (&dort, &nah), (&dort, &hier)].into_iter().enumerate() {
            let (x, y) = (x.path().join(format!("x{nr}")), y.path().join(format!("y{nr}")));
            for o in [&x, &y] {
                fs::create_dir(o).unwrap();
            }
            hin_und_her(&x, &y, &["mappe", "brief.txt", "da"], Art::Verschieben, dateiop::Entscheidung::Ersetzen);
        }
    }

    #[test]
    fn was_nicht_zurueckgeht_bleibt_seins() {
        let tmp = tempfile::tempdir().unwrap();
        let (x, y, z, heim) = (tmp.path().join("x"), tmp.path().join("y"), tmp.path().join("z"), tmp.path().join("korb"));
        for o in [&x, &y, &z] {
            fs::create_dir(o).unwrap();
        }
        fs::write(x.join("brief.txt"), "X").unwrap();
        fs::write(y.join("brief.txt"), "Y").unwrap();
        let b = dateiop::uebertragen_voll(&[x.join("brief.txt"), y.join("brief.txt")], &z, Art::Verschieben, &Steuerung::default(),
            &mut |_| {}, &mut |_| (dateiop::Entscheidung::Ersetzen, true), Some(&heim));
        let schritt = Schritt::aus_uebertragung(&b, Art::Verschieben).unwrap();
        // In y liegt inzwischen etwas anderes: Der Inhalt von y darf deshalb nicht nach x geraten
        fs::write(y.join("brief.txt"), "neu in y").unwrap();
        let u = schritt.umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(!u.bericht.fehler.is_empty());
        assert!(!x.join("brief.txt").exists());
        assert_eq!(fs::read_to_string(z.join("brief.txt")).unwrap(), "Y");
        // Platz gemacht: Jetzt geht alles
        fs::remove_file(y.join("brief.txt")).unwrap();
        let u = u.rest.unwrap().umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(u.bericht.fehler.is_empty() && u.rest.is_none(), "{:?}", u.bericht.fehler);
        assert_eq!((stand(&x), stand(&y)), (vec![("brief.txt".into(), "X".into())], vec![("brief.txt".into(), "Y".into())]));
        assert!(stand(&z).is_empty());
    }

    #[test]
    fn in_neuen_ordner_hin_und_zurueck() {
        let tmp = tempfile::tempdir().unwrap();
        let (d, heim) = (tmp.path().join("d"), tmp.path().join("korb"));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.txt"), "a").unwrap();
        fs::write(d.join("b.txt"), "b").unwrap();
        // So baut es die Oberfläche: Ordner anlegen, dann hinein verschieben, als ein Schritt
        let neu = dateiop::neuer_ordner(&d, "Sammlung").ziele[0].clone();
        let quellen = [d.join("a.txt"), d.join("b.txt")];
        let b = dateiop::uebertragen_mit(&quellen, &neu, Art::Verschieben, &Steuerung::default(), &mut |_| {}, &mut |_| {
            (dateiop::Entscheidung::Ersetzen, false)
        });
        let schritt = Schritt::Folge(vec![
            Schritt::Angelegt(neu.clone()),
            Schritt::Verschoben(b.quellen.iter().cloned().zip(b.ziele.iter().cloned()).collect()),
        ]);
        assert!(neu.join("a.txt").exists() && !d.join("a.txt").exists());
        // Strg+Z: erst zurück, dann der leere Ordner weg
        let (b, gegen) = umkehren(&schritt, &heim);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "a");
        assert!(d.join("b.txt").exists() && !neu.exists());
        // Strg+Umschalt+Z: Ordner wieder da, Dateien wieder darin
        let (b, _) = umkehren(&gegen.unwrap(), &heim);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert!(neu.join("a.txt").exists() && neu.join("b.txt").exists() && !d.join("a.txt").exists());
    }

    #[test]
    fn teilweise_verschoben_laesst_sich_zuruecknehmen() {
        let Some((q, z)) = dateiop::tests::zwei_laufwerke() else { return };
        let (q, korb) = (q.path().join("q"), z.path().join("korb"));
        let z = z.path().join("z");
        fs::create_dir(&z).unwrap();
        fs::create_dir_all(q.join("Fotos/tief")).unwrap();
        for n in ["a", "b", "tief/c"] {
            fs::write(q.join("Fotos").join(n), n).unwrap();
        }
        let b = dateiop::uebertragen_mit(&[q.join("Fotos")], &z, Art::Verschieben, &Steuerung::default(), &mut |s| {
            if s.phase == dateiop::Phase::Festschreiben {
                fs::write(q.join("Fotos/a"), "geändert").unwrap();
            }
        }, &mut |_| (dateiop::Entscheidung::Abbrechen, false));
        assert_eq!(b.fehler.len(), 1);
        assert!(!q.join("Fotos/tief").exists());
        let schritt = Schritt::aus_uebertragung(&b, Art::Verschieben).unwrap();
        let (b, gegen) = umkehren(&schritt, &korb);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        // Alles wieder am alten Ort, das Geänderte unberührt, am Ziel nichts mehr
        for (n, inhalt) in [("a", "geändert"), ("b", "b"), ("tief/c", "tief/c")] {
            assert_eq!(fs::read_to_string(q.join("Fotos").join(n)).unwrap(), inhalt);
        }
        assert!(!z.join("Fotos").exists());
        assert_eq!(fs::read_to_string(korb.join("files/Fotos/a")).unwrap(), "a");
        // Und wieder hin
        let (b, _) = umkehren(&gegen.unwrap(), &korb);
        assert!(b.fehler.is_empty(), "{:?}", b.fehler);
        assert!(z.join("Fotos/tief/c").exists() && !q.join("Fotos/tief").exists() && q.join("Fotos/a").exists());
    }

    #[test]
    fn gescheitertes_bleibt_im_verlauf() {
        let tmp = tempfile::tempdir().unwrap();
        let (d, heim) = (tmp.path().join("d"), tmp.path().join("korb"));
        let neu = d.join("Neu");
        fs::create_dir_all(&neu).unwrap();
        for n in ["a", "b"] {
            fs::write(neu.join(n), n).unwrap();
        }
        // Am alten Platz von „a“ liegt inzwischen etwas anderes
        fs::write(d.join("a"), "fremd").unwrap();
        let paare = vec![(d.join("a"), neu.join("a")), (d.join("b"), neu.join("b"))];
        let mut j = Journal::default();
        j.eintragen(Schritt::Folge(vec![Schritt::Angelegt(neu.clone()), Schritt::Verschoben(paare.clone())]));
        j.eintragen(Schritt::Angelegt(d.join("später")));
        let nummer = j.stapel(true)[0].nummer;

        let e = j.nehmen(nummer, true).unwrap();
        let u = e.schritt.umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert_eq!((u.bericht.erledigt, u.bericht.fehler.len()), (1, 1), "{:?}", u.bericht.fehler);
        // Der neue Ordner bleibt: „a“ liegt noch darin
        assert!(neu.join("a").exists() && d.join("b").exists());
        assert_eq!(u.gegen, Some(Schritt::Verschoben(vec![(neu.join("b"), d.join("b"))])));
        let rest = u.rest.unwrap();
        assert_eq!(rest, Schritt::Folge(vec![Schritt::Angelegt(neu.clone()), Schritt::Verschoben(vec![paare[0].clone()])]));
        j.zuruecklegen(e, rest, false, true);
        assert_eq!((j.stapel(true)[0].nummer, j.stapel(true).len()), (nummer, 2), "an der alten Stelle");
        assert!(j.stapel(true)[0].text.ends_with(" (Rest)"));

        // Platz gemacht: Der Rest geht, danach auch der leere Ordner
        fs::remove_file(d.join("a")).unwrap();
        let e = j.nehmen(nummer, true).unwrap();
        let u = e.schritt.umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(u.bericht.fehler.is_empty() && u.rest.is_none(), "{:?}", u.bericht.fehler);
        assert_eq!(fs::read_to_string(d.join("a")).unwrap(), "a");
        assert!(!neu.exists());

        // Was es nicht mehr gibt, lässt sich auch später nicht umkehren
        let u = Schritt::Verschoben(paare).umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(u.rest.is_none() && u.bericht.fehler.len() == 2);

        // Ebenso Weggeworfenes, dessen Platz belegt ist
        let weg = Schritt::Weggeworfen(dateiop::wegwerfen_in(&[d.join("a"), d.join("b")], Some(&heim)).weggelegt);
        fs::write(d.join("a"), "fremd").unwrap();
        let u = weg.umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert_eq!((u.bericht.erledigt, u.bericht.fehler.len()), (1, 1), "{:?}", u.bericht.fehler);
        fs::remove_file(d.join("a")).unwrap();
        let u = u.rest.unwrap().umkehren(Some(&heim), &Steuerung::default(), &mut |_| {});
        assert!(u.bericht.fehler.is_empty() && u.rest.is_none(), "{:?}", u.bericht.fehler);
        assert_eq!(fs::read_to_string(d.join("a")).unwrap(), "a");
    }

    #[test]
    fn abgebrochenes_umkehren_bleibt_ganz() {
        let tmp = tempfile::tempdir().unwrap();
        let (d, heim) = (tmp.path().join("d"), tmp.path().join("korb"));
        fs::create_dir(&d).unwrap();
        fs::write(d.join("neu"), "x").unwrap();
        let st = Steuerung::default();
        st.abbruch.store(true, std::sync::atomic::Ordering::Relaxed);
        let schritt = Schritt::Folge(vec![Schritt::Angelegt(d.clone()), Schritt::Verschoben(vec![(d.join("alt"), d.join("neu"))])]);
        let u = schritt.umkehren(Some(&heim), &st, &mut |_| {});
        assert!(u.bericht.abgebrochen && u.gegen.is_none());
        assert_eq!(u.rest, Some(schritt));
        assert!(d.join("neu").exists(), "nach einem Abbruch geht nichts mehr in den Papierkorb");
    }

    #[test]
    fn nach_dem_leeren_kommt_nichts_falsches_zurueck() {
        let tmp = tempfile::tempdir().unwrap();
        let (d, korb) = (tmp.path().join("d"), tmp.path().join("korb"));
        fs::create_dir_all(d.join("anderswo")).unwrap();
        fs::write(d.join("a.txt"), "erste").unwrap();
        let schritt = Schritt::Weggeworfen(dateiop::wegwerfen_in(&[d.join("a.txt")], Some(&korb)).weggelegt);
        let mut j = Journal::default();
        j.eintragen(schritt.clone());
        j.geleertes_streichen();
        assert_eq!(j.stapel(true).len(), 1);
        // Den Eintrag endgültig weg, dann eine andere Datei gleichen Namens hinein
        papierkorb::endgueltig(&papierkorb::inhalt_von(&korb, None)[0]).unwrap();
        fs::write(d.join("anderswo/a.txt"), "zweite").unwrap();
        dateiop::wegwerfen_in(&[d.join("anderswo/a.txt")], Some(&korb));
        let u = schritt.umkehren(Some(&korb), &Steuerung::default(), &mut |_| {});
        assert_eq!(u.bericht.fehler, ["„a.txt“ liegt nicht mehr im Papierkorb."]);
        assert!(u.gegen.is_none() && u.rest.is_none() && !d.join("a.txt").exists());
        assert_eq!(fs::read_to_string(korb.join("files/a.txt")).unwrap(), "zweite");
        j.geleertes_streichen();
        assert!(j.stapel(true).is_empty());
    }

    #[test]
    fn wurf_findet_den_eigenen_schritt() {
        let w = |p: &str| Weggelegt {
            herkunft: p.into(),
            im_papierkorb: "/korb/x".into(),
            info: "/korb/x.trashinfo".into(),
            text: String::new(),
        };
        let mut j = Journal::default();
        j.eintragen(Schritt::Weggeworfen(vec![w("/a"), w("/b")]));
        j.eintragen(Schritt::Weggeworfen(vec![w("/c")]));
        j.eintragen(Schritt::Angelegt("/a".into()));
        let nummer = j.stapel(true)[0].nummer;
        let texte = |p: &[&str]| p.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(j.wurf(&texte(&["/a", "/b"])), Some(nummer));
        // „/d“ ließ sich nicht wegwerfen: derselbe Schritt
        assert_eq!(j.wurf(&texte(&["/a", "/b", "/d"])), Some(nummer));
        assert_eq!(j.wurf(&texte(&["/a"])), None);
        j.nehmen(nummer, true);
        assert_eq!(j.wurf(&texte(&["/a", "/b"])), None);
    }

    #[test]
    fn journal_stapel() {
        let s = |n: &str| Schritt::Angelegt(PathBuf::from(n));
        let mut j = Journal::default();
        j.eintragen(s("/a"));
        j.eintragen(s("/b"));
        assert_eq!(j.rueckgaengig_text(), Some("Anlegen von „b“"));
        let e = j.rueckgaengig_nehmen().unwrap();
        j.umgekehrt(e.text, s("/gegen-b"), true);
        assert_eq!(j.wiederholen_text(), Some("Anlegen von „b“"), "Text bleibt der ursprüngliche");
        assert_eq!(j.rueckgaengig_text(), Some("Anlegen von „a“"));

        let e = j.wiederholen_nehmen().unwrap();
        assert_eq!(e.schritt, s("/gegen-b"));
        j.umgekehrt(e.text, s("/b"), false);
        assert_eq!((j.rueckgaengig_text(), j.wiederholen_text()), (Some("Anlegen von „b“"), None));

        // Etwas Neues löscht das Wiederholen
        let e = j.rueckgaengig_nehmen().unwrap();
        j.umgekehrt(e.text, s("/x"), true);
        j.eintragen(s("/c"));
        assert_eq!(j.wiederholen_text(), None);

        for i in 0..TIEFE + 10 {
            j.eintragen(s(&format!("/{i}")));
        }
        let mut n = 0;
        while j.rueckgaengig_nehmen().is_some() {
            n += 1;
        }
        assert_eq!(n, TIEFE);
    }
}
