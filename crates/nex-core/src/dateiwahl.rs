//! Öffnen- und Speichern-Dialog: was ein Programm wissen will (der Auftrag), welche Dateien ein Typfilter zeigt, wie
//! sich die Endung beim Wechsel des Filters ändert und was zurückgeht. Ohne Oberfläche; der Dialog selbst steht in
//! `Dateidialog.qml`, der Auftrag kommt von der Befehlszeile (`nexplorer --dialog …`) oder übers Portal.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::eintrag::{aus_kennung, kennung};
use crate::namensfilter::{Art as FilterArt, Namensfilter};
use crate::{t, tf};

/// Was gewählt werden soll
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Art {
    /// Eine Datei (oder mehrere) öffnen
    #[default]
    Oeffnen,
    /// Einen Ordner (oder mehrere) wählen
    Ordner,
    /// Eine Datei speichern: Ordner und Name
    Speichern,
    /// Mehrere Dateien speichern: nur der Ordner, die Namen stehen fest
    Mehrere,
}

/// Ein Muster eines Typfilters: Glob auf den Namen (`*.png`) oder ein MIME-Typ (`image/png`, `image/*`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Muster {
    Glob(String),
    Mime(String),
}

/// Ein Eintrag der Auswahl „Dateityp“: „Bilder“ mit `*.png`, `image/jpeg` …
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Typfilter {
    pub name: String,
    pub muster: Vec<Muster>,
}

/// Eine Wahl, die das Programm mitgibt (`choices` im Portal): ohne `werte` ein Kästchen („true“/„false“), sonst eine
/// Auswahlliste aus (Kennung, Beschriftung)
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wahl {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub werte: Vec<(String, String)>,
    #[serde(default)]
    pub wert: String,
}

/// Der Auftrag an den Dialog
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Auftrag {
    pub art: Art,
    /// Fenstertitel; leer: „Öffnen“, „Speichern“ …
    pub titel: String,
    /// Beschriftung des Knopfs; leer: passend zur Art
    pub knopf: String,
    /// Mehrere Einträge wählbar (Öffnen, Ordner)
    pub mehrfach: bool,
    pub filter: Vec<Typfilter>,
    /// Welcher Filter zu Beginn gilt
    pub filter_aktiv: Option<usize>,
    pub wahl: Vec<Wahl>,
    /// Vorgeschlagener Name (Speichern)
    pub name: String,
    /// Wo der Dialog beginnt; leer: wo dieses Programm zuletzt war
    pub ordner: String,
    /// Die Datei, die gerade gespeichert wird (Speichern unter …): Ordner und Name kommen daher
    pub datei: String,
    /// Namen der Dateien (Mehrere)
    pub dateien: Vec<String>,
    /// Kennung des Programms, das fragt (für den zuletzt benutzten Ordner)
    pub programm: String,
}

/// Was der Dialog zurückgibt, wenn gewählt wurde
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ergebnis {
    /// Gewählte Pfade (lokal, absolut)
    pub pfade: Vec<String>,
    /// Kennung → gewählter Wert, je Wahl des Auftrags
    pub wahl: Vec<(String, String)>,
    /// Der Filter, der zuletzt galt
    pub filter: Option<usize>,
    /// Beim Speichern: welche Schlagworte die Datei bekommt, sobald sie geschrieben ist (nachtragen.rs). Leer: nur die
    /// behalten, die eine ersetzte Datei hatte; `None`: es wird nichts gespeichert.
    pub schlagworte: Option<Vec<String>>,
}

impl Ergebnis {
    /// Die gewählten Pfade als `file://`-Adressen
    pub fn uris(&self) -> Vec<String> {
        self.pfade.iter().map(|p| crate::adresse::zu_uri(&aus_kennung(p))).collect()
    }
}

/// So lange darf ein Netzlaufwerk brauchen, bis der Dialog ohne es beginnt
const NETZ_GEDULD: std::time::Duration = std::time::Duration::from_secs(1);

/// Gibt es diesen Ordner? Ein Server, der nicht antwortet, hält den Dialog nicht auf.
pub fn ordner_da(pfad: &Path) -> bool {
    if !pfad.is_absolute() {
        return false;
    }
    if !crate::netz::ist_netz(pfad) {
        return pfad.is_dir();
    }
    let (melden, hoeren) = std::sync::mpsc::channel();
    let pfad = pfad.to_path_buf();
    std::thread::spawn(move || melden.send(pfad.is_dir()));
    hoeren.recv_timeout(NETZ_GEDULD).unwrap_or(false)
}

impl Auftrag {
    /// Mnemonics (`_Speichern`) haben im Dialog keinen Platz; doppelte Unterstriche bleiben als einer
    pub fn ohne_mnemonic(text: &str) -> String {
        let mut aus = String::new();
        let mut zeichen = text.chars().peekable();
        while let Some(c) = zeichen.next() {
            if c == '_' {
                if zeichen.peek() == Some(&'_') {
                    zeichen.next();
                    aus.push('_');
                }
                continue;
            }
            aus.push(c);
        }
        aus
    }

    /// Der Ordner, in dem der Dialog beginnt: der vorgeschlagene, sonst der der aktuellen Datei, sonst `zuletzt`, sonst
    /// der Persönliche Ordner. Nur, was es als Ordner gibt.
    ///
    /// `fest` ist der Ordner, den man für dieses Programm festgelegt hat (dialogordner.rs), leer: keiner. Er geht vor,
    /// außer das Programm speichert eine bestimmte Datei (`datei`): dann gehört der Dialog neben sie. Ein bloßer
    /// Vorschlag (`ordner`) zählt weniger als der feste: Die meisten Programme schicken immer einen mit, oft nur den vom
    /// letzten Mal, und der feste käme sonst nie zum Zug.
    pub fn startordner(&self, fest: &str, zuletzt: &str, heim: &Path) -> PathBuf {
        let datei_ordner = Path::new(&self.datei).parent().map(Path::to_path_buf).unwrap_or_default();
        let fest = if ordner_da(&datei_ordner) { PathBuf::new() } else { PathBuf::from(fest) };
        [fest, PathBuf::from(&self.ordner), datei_ordner, PathBuf::from(zuletzt)]
            .into_iter()
            .find(|p| ordner_da(p))
            .unwrap_or_else(|| heim.to_path_buf())
    }

    /// Der Name, mit dem Speichern beginnt: der vorgeschlagene, sonst der der aktuellen Datei. Der Vorschlag kommt vom
    /// anderen Programm; von `../.config/autostart/x.desktop` bleibt nur `x.desktop`, damit niemand mit Enter woanders
    /// speichert, als der Dialog zeigt. Wer selbst einen Weg tippt, darf das weiter.
    pub fn startname(&self) -> String {
        let name = if self.name.is_empty() { &self.datei } else { &self.name };
        let name = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // Zeilenumbrüche und Ähnliches verstellten im Feld den Blick auf den Rest
        let name: String = name.chars().filter(|c| !c.is_control()).collect();
        // „~“ allein hieße im Feld: der Persönliche Ordner
        if name == "~" { String::new() } else { name }
    }

    /// Liest `nexplorer --dialog <art> …` (alles nach `--dialog`). Unbekanntes ist ein Fehler mit Erklärung.
    ///
    /// `--mehrfach`, `--titel T`, `--knopf K`, `--name N`, `--ordner O`, `--datei D`, `--dateien "a;b"`,
    /// `--programm P`, `--filter "Name|*.png;image/jpeg"` (mehrmals), `--filter-aktiv N`,
    /// `--wahl "id|Beschriftung|wert=Name,wert=Name|vorgabe"` (ohne Werte: ein Kästchen, Vorgabe true/false).
    pub fn aus_argumenten(args: &[String]) -> Result<Auftrag, String> {
        let mut a = Auftrag::default();
        let mut rest = args.iter();
        a.art = match rest.next().map(String::as_str) {
            Some("oeffnen") => Art::Oeffnen,
            Some("ordner") => Art::Ordner,
            Some("speichern") => Art::Speichern,
            Some("mehrere") => Art::Mehrere,
            Some(andere) => {
                return Err(tf!("--dialog braucht oeffnen, ordner, speichern oder mehrere, nicht „{andere}“.", andere));
            }
            None => return Err(t!("--dialog braucht oeffnen, ordner, speichern oder mehrere.").into()),
        };
        while let Some(schalter) = rest.next() {
            if schalter == "--mehrfach" {
                a.mehrfach = true;
                continue;
            }
            let wert = rest.next().ok_or_else(|| tf!("{schalter} braucht einen Wert", schalter))?;
            match schalter.as_str() {
                "--titel" => a.titel = wert.clone(),
                "--knopf" => a.knopf = wert.clone(),
                "--name" => a.name = wert.clone(),
                "--ordner" => a.ordner = wert.clone(),
                "--datei" => a.datei = wert.clone(),
                "--programm" => a.programm = wert.clone(),
                "--dateien" => a.dateien = wert.split(';').filter(|s| !s.is_empty()).map(String::from).collect(),
                "--filter" => a.filter.push(Typfilter::aus_text(wert)),
                "--filter-aktiv" => {
                    let zahl = wert.parse().map_err(|_| tf!("--filter-aktiv braucht eine Zahl, nicht {wert}", wert))?;
                    a.filter_aktiv = Some(zahl)
                }
                "--wahl" => a.wahl.push(Wahl::aus_text(wert)?),
                _ => return Err(tf!("unbekannter Schalter {schalter}", schalter)),
            }
        }
        if a.filter_aktiv.is_some_and(|i| i >= a.filter.len()) {
            a.filter_aktiv = None;
        }
        Ok(a)
    }
}

impl Typfilter {
    /// `Name|*.png;image/jpeg`: Muster mit `/` und ohne `*` am Anfang sind MIME-Typen
    pub fn aus_text(text: &str) -> Typfilter {
        let (name, muster) = text.split_once('|').unwrap_or((text, text));
        let muster = muster
            .split(';')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(|m| if m.contains('/') && !m.starts_with('*') { Muster::Mime(m.into()) } else { Muster::Glob(m.into()) })
            .collect();
        Typfilter { name: name.trim().to_string(), muster }
    }

    /// Ob eine Datei mit diesem Namen und MIME-Typ durchkommt. `erbt(typ, eltern)` sagt, ob ein MIME-Typ von einem
    /// anderen abgeleitet ist (text/x-csrc von text/plain), wie es die Dialoge von GTK und KDE auch nehmen.
    /// Globs achten nicht auf Groß- und Kleinschreibung: `*.jpg` zeigt auch `FOTO.JPG`.
    pub fn passt(&self, name: &str, mime: &str, erbt: &dyn Fn(&str, &str) -> bool) -> bool {
        self.muster.iter().any(|m| match m {
            // „Alle Dateien“ kommt aus Chrome und Electron als `*.*`; gemeint sind auch LIZENZ und Makefile
            Muster::Glob(g) if g == "*.*" => true,
            Muster::Glob(g) => Namensfilter::neu(g, FilterArt::Globbing, false).is_ok_and(|f| f.passt(name)),
            Muster::Mime(t) => mime_passt(mime, t, erbt),
        })
    }

    /// Die Endung, die eine Datei dieses Typs bekommt: aus dem ersten Glob der Form `*.endung` (auch `*.[jJ][pP][gG]`)
    pub fn endung(&self) -> Option<String> {
        self.muster.iter().find_map(|m| match m {
            Muster::Glob(g) => einfache_endung(g),
            Muster::Mime(_) => None,
        })
    }
}

impl Wahl {
    /// `id|Beschriftung|wert=Name,wert=Name|vorgabe`; ohne Werte ein Kästchen mit Vorgabe `true`/`false`
    pub fn aus_text(text: &str) -> Result<Wahl, String> {
        let teile: Vec<&str> = text.split('|').collect();
        let (id, name) = match teile.as_slice() {
            [id, name, ..] if !id.is_empty() => (id.to_string(), name.to_string()),
            _ => {
                let form = format!("id|{}", t!("Beschriftung"));
                return Err(tf!("--wahl braucht wenigstens „{form}“, nicht „{text}“", form, text));
            }
        };
        let werte: Vec<(String, String)> = teile
            .get(2)
            .map(|w| {
                w.split(',')
                    .filter(|x| !x.is_empty())
                    .map(|x| {
                        let (k, n) = x.split_once('=').unwrap_or((x, x));
                        (k.to_string(), n.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let vorgabe = teile.get(3).map(|v| v.to_string()).unwrap_or_default();
        let wert = if werte.is_empty() {
            if vorgabe == "true" { "true".into() } else { "false".into() }
        } else if werte.iter().any(|(k, _)| *k == vorgabe) {
            vorgabe
        } else {
            werte[0].0.clone()
        };
        Ok(Wahl { id, name, werte, wert })
    }
}

fn mime_passt(mime: &str, muster: &str, erbt: &dyn Fn(&str, &str) -> bool) -> bool {
    if muster == "*" || muster == "*/*" || mime.eq_ignore_ascii_case(muster) {
        return true;
    }
    if let Some(gruppe) = muster.strip_suffix("/*") {
        return mime.split('/').next().is_some_and(|g| g.eq_ignore_ascii_case(gruppe));
    }
    !mime.is_empty() && erbt(mime, muster)
}

/// `*.png` → `png`, `*.[jJ][pP][gG]` → `jpg`, `*.tar.gz` → `tar.gz`; alles andere (`*`, `Makefile`, `*.?pp`) → nichts
fn einfache_endung(glob: &str) -> Option<String> {
    let rest = glob.strip_prefix("*.")?;
    let mut aus = String::new();
    let mut zeichen = rest.chars();
    while let Some(c) = zeichen.next() {
        match c {
            // Eine Klasse wie [jJ]: nimmt ihr erstes Zeichen, klein
            '[' => {
                let innen: String = zeichen.by_ref().take_while(|&c| c != ']').collect();
                let erstes = innen.chars().next()?;
                if !erstes.is_alphanumeric() {
                    return None;
                }
                aus.extend(erstes.to_lowercase());
            }
            c if c.is_alphanumeric() || c == '.' || c == '_' || c == '-' => aus.push(c),
            _ => return None,
        }
    }
    (!aus.is_empty() && !aus.ends_with('.')).then_some(aus)
}

/// Der Name zum neuen Filter (Speichern): Passt er schon, bleibt er. Sonst weicht eine Endung, die zum alten Filter
/// gehörte (oder irgendeine kurze), der Endung des neuen. Hat der neue keine einfache Endung, bleibt der Name.
pub fn endung_tauschen(name: &str, alt: Option<&Typfilter>, neu: &Typfilter, erbt: &dyn Fn(&str, &str) -> bool) -> String {
    let Some(endung) = neu.endung() else { return name.to_string() };
    if name.is_empty() || neu.passt(name, "", erbt) {
        return name.to_string();
    }
    // Erst die Endung des alten Filters abnehmen (auch eine zweiteilige wie tar.gz), sonst die letzte kurze
    let alte = alt.and_then(Typfilter::endung).filter(|e| {
        name.len() > e.len() + 1 && name.to_lowercase().ends_with(&format!(".{}", e.to_lowercase()))
    });
    let stamm = match alte {
        Some(e) => &name[..name.len() - e.len() - 1],
        None => stamm_ohne_kurze_endung(name),
    };
    format!("{stamm}.{endung}")
}

/// Der Name, unter dem gespeichert wird: Fehlt die Endung des gewählten Typs, kommt sie dazu („Brief“ → „Brief.odt“).
/// Wer eine andere bekannte Endung tippt („Brief.txt“, `bekannt` sagt es), bekommt sie; „15.01.2021“ endet auf keine.
/// Namen wie „.bashrc“ bleiben, ebenso alles, wenn der Typ keine einfache Endung hat („Alle Dateien“).
pub fn endung_ergaenzen(name: &str, typ: &Typfilter, erbt: &dyn Fn(&str, &str) -> bool, bekannt: &dyn Fn(&str) -> bool) -> String {
    let Some(endung) = typ.endung() else { return name.to_string() };
    let stamm = name.trim_end_matches('.');
    let versteckt = stamm.starts_with('.') && !stamm[1..].contains('.');
    if stamm.is_empty() || versteckt || typ.passt(name, "", erbt) || bekannt(name) {
        return name.to_string();
    }
    format!("{stamm}.{endung}")
}

/// „Brief.odt“ → „Brief“; „.bashrc“ und „Version 2.0 final“ bleiben (keine Endung, Leerzeichen dahinter)
fn stamm_ohne_kurze_endung(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => {
            let e = &name[i + 1..];
            if !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()) {
                &name[..i]
            } else {
                name
            }
        }
        _ => name,
    }
}

/// Wie viele Zeichen am Anfang des Namens beim Speichern markiert werden: alles ohne die Endung
pub fn stamm_laenge(name: &str) -> usize {
    stamm_ohne_kurze_endung(name).chars().count()
}

/// Was das Namensfeld beim Speichern meint
#[derive(Debug, PartialEq, Eq)]
pub enum Eingabe {
    /// In diesen Ordner wechseln (ein getippter Pfad, der ein Ordner ist)
    Ordner(PathBuf),
    /// Hier speichern
    Datei(PathBuf),
    /// Den Ordner gibt es noch nicht, er ließe sich anlegen
    Fehlt(PathBuf),
    /// Geht nicht, mit Grund
    Fehler(String),
}

/// Das Namensfeld lesen: ein Name im `ordner`, ein Pfad (`/…`, `~/…`, `../…`), der zu einem Ordner führt, oder ein
/// Pfad zu einer neuen Datei in einem Ordner, den es gibt.
pub fn eingabe_lesen(text: &str, ordner: &Path, heim: &Path) -> Eingabe {
    let text = text.trim();
    if text.is_empty() {
        return Eingabe::Fehler(t!("Bitte einen Namen eingeben.").into());
    }
    let ziel = if let Some(rest) = text.strip_prefix("~/") {
        heim.join(aus_kennung(rest))
    } else if text == "~" {
        heim.to_path_buf()
    } else {
        ordner.join(aus_kennung(text))
    };
    let ziel = normalisieren(&ziel);
    if ziel.is_dir() {
        return Eingabe::Ordner(ziel);
    }
    if text.ends_with('/') {
        return ordner_fehlt(&ziel);
    }
    let Some(name) = ziel.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Eingabe::Fehler(t!("Bitte einen Namen eingeben.").into());
    };
    if let Err(e) = crate::dateiop::name_pruefen(&name) {
        return Eingabe::Fehler(e);
    }
    match ziel.parent() {
        Some(p) if p.is_dir() => Eingabe::Datei(ziel),
        Some(p) => ordner_fehlt(p),
        None => Eingabe::Fehler(t!("Bitte einen Namen eingeben.").into()),
    }
}

/// Wie [`eingabe_lesen`], samt der Endung des Typs (`mit_endung`). Ein bloßer Name, der erst durch sie frei wird, ist eine
/// Datei, auch wenn ein Ordner so heißt („Garten“ neben dem Ordner „Garten“ → „Garten.odt“).
pub fn eingabe_mit_endung(text: &str, ordner: &Path, heim: &Path, mit_endung: impl Fn(&str) -> String) -> Eingabe {
    let mut antwort = eingabe_lesen(text, ordner, heim);
    let name = text.trim();
    if matches!(antwort, Eingabe::Ordner(_)) && !name.contains('/') && !matches!(name, "~" | "." | "..") {
        let voll = mit_endung(name);
        if voll != name && !ordner.join(aus_kennung(&voll)).is_dir() {
            antwort = Eingabe::Datei(ordner.join(aus_kennung(name)));
        }
    }
    let Eingabe::Datei(p) = antwort else { return antwort };
    let name = mit_endung(&kennung(Path::new(p.file_name().unwrap_or_default())));
    // Mit der Endung kann er zu lang geworden sein
    let p = p.with_file_name(aus_kennung(&name));
    if let Err(e) = crate::dateiop::name_pruefen(&p.file_name().unwrap_or_default().to_string_lossy()) {
        return Eingabe::Fehler(e);
    }
    if p.is_dir() { Eingabe::Fehler(tf!("„{name}“ ist schon ein Ordner.", name)) } else { Eingabe::Datei(p) }
}

/// Anlegen geht nur, wo der nächste Ordner darüber es zulässt (und nicht unter einer Datei)
fn ordner_fehlt(ordner: &Path) -> Eingabe {
    let darueber = ordner.ancestors().skip(1).find(|p| p.symlink_metadata().is_ok());
    let namen_gehen = ordner
        .strip_prefix(darueber.unwrap_or(Path::new("/")))
        .is_ok_and(|rest| rest.iter().all(|n| crate::dateiop::name_pruefen(&n.to_string_lossy()).is_ok()));
    if ordner.symlink_metadata().is_err() && namen_gehen && darueber.is_some_and(schreibbar) {
        Eingabe::Fehlt(ordner.to_path_buf())
    } else {
        Eingabe::Fehler(tf!("Den Ordner „{}“ gibt es nicht, und dort lässt sich keiner anlegen.", ordner.display()))
    }
}

/// `a/./b/../c` → `a/c`, ohne aufs Laufwerk zu schauen
fn normalisieren(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut aus = PathBuf::new();
    for teil in p.components() {
        match teil {
            Component::CurDir => {}
            Component::ParentDir => {
                aus.pop();
            }
            andere => aus.push(andere),
        }
    }
    aus
}

/// Mehrere speichern: wohin jede Datei kommt. Gibt es einen Namen schon, bekommt er `ersetzen` ? denselben Pfad :
/// einen freien („Name (2).txt“). Zwei gleiche Namen im Auftrag kommen nicht übereinander.
pub fn ziele_fuer(ordner: &Path, namen: &[String], ersetzen: bool) -> Vec<PathBuf> {
    let mut vergeben: Vec<PathBuf> = Vec::new();
    for name in namen {
        let name = aus_kennung(name);
        let einfach = ordner.join(&name);
        let ziel = if (ersetzen && !vergeben.contains(&einfach)) || (!einfach.exists() && !vergeben.contains(&einfach)) {
            einfach
        } else {
            // Freier Name, auch gegenüber den schon vergebenen
            crate::dateiop::freier_name_ohne(ordner, name.as_os_str(), |k| {
                k.symlink_metadata().is_ok() || vergeben.iter().any(|v| v == k)
            })
        };
        vergeben.push(ziel);
    }
    vergeben
}

/// Darf man in diesen Ordner schreiben? (Nur lokale, absolute Pfade.)
pub fn schreibbar(ordner: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    if !ordner.is_absolute() || !ordner.is_dir() {
        return false;
    }
    let Ok(c) = std::ffi::CString::new(ordner.as_os_str().as_bytes()) else { return false };
    // SAFETY: gültige, nullterminierte Zeichenkette
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

/// Welche der Namen es im Ordner schon gibt (für die Rückfrage beim Speichern mehrerer)
pub fn schon_da(ordner: &Path, namen: &[String]) -> Vec<String> {
    namen.iter().filter(|n| ordner.join(aus_kennung(n)).exists()).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordner_ohne_gueltiges_utf8() {
        use std::os::unix::ffi::OsStrExt;
        let t = tempfile::tempdir().unwrap();
        let alt = t.path().join(std::ffi::OsStr::from_bytes(b"Alt\xe4r"));
        std::fs::create_dir(&alt).unwrap();
        let ordner = aus_kennung(&kennung(&alt));
        let e = eingabe_mit_endung("Brief", &ordner, t.path(), |n| format!("{n}.odt"));
        assert_eq!(e, Eingabe::Datei(alt.join("Brief.odt")));
        // Auch als getippter ganzer Pfad
        assert_eq!(eingabe_lesen(&kennung(&alt), t.path(), t.path()), Eingabe::Ordner(alt.clone()));
        let uris = Ergebnis { pfade: vec![kennung(&alt.join("Brief.odt"))], ..Default::default() }.uris();
        assert!(uris[0].ends_with("/Alt%E4r/Brief.odt"), "{uris:?}");
    }

    #[test]
    fn mit_der_endung_zu_lang() {
        let t = tempfile::tempdir().unwrap();
        let e = |n: usize| eingabe_mit_endung(&"ä".repeat(n), t.path(), t.path(), |n| format!("{n}.odt"));
        assert!(matches!(e(125), Eingabe::Datei(_)));
        assert!(matches!(e(126), Eingabe::Fehler(_)));
        std::fs::write(t.path().join(format!("{}.odt", "ä".repeat(125))), "").unwrap();
        let z = ziele_fuer(t.path(), &[format!("{}.odt", "ä".repeat(125))], false);
        assert_eq!(z, [t.path().join(format!("{} (2).odt", "ä".repeat(123)))]);
    }

    fn nie(_: &str, _: &str) -> bool {
        false
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn liest_die_befehlszeile() {
        let a = Auftrag::aus_argumenten(&s(&[
            "speichern", "--name", "Brief.odt", "--filter", "Text|*.odt;*.txt", "--filter", "Bilder|image/*",
            "--filter-aktiv", "1", "--wahl", "kodierung|Kodierung|utf8=UTF-8,latin1=Latin-1|utf8", "--wahl",
            "ro|Nur lesen||true", "--mehrfach",
        ]))
        .unwrap();
        assert_eq!(a.art, Art::Speichern);
        assert_eq!(a.name, "Brief.odt");
        assert!(a.mehrfach);
        assert_eq!(a.filter[0].muster, vec![Muster::Glob("*.odt".into()), Muster::Glob("*.txt".into())]);
        assert_eq!(a.filter[1].muster, vec![Muster::Mime("image/*".into())]);
        assert_eq!(a.filter_aktiv, Some(1));
        assert_eq!(a.wahl[0].werte, vec![("utf8".into(), "UTF-8".into()), ("latin1".into(), "Latin-1".into())]);
        assert_eq!(a.wahl[0].wert, "utf8");
        assert!(a.wahl[1].werte.is_empty());
        assert_eq!(a.wahl[1].wert, "true");
        let a = Auftrag::aus_argumenten(&s(&[
            "mehrere", "--titel", "Anhänge sichern", "--knopf", "_Sichern", "--ordner", "/tmp", "--datei", "/tmp/x",
            "--dateien", "a.txt;b.txt;", "--programm", "org.kde.kmail",
        ]))
        .unwrap();
        assert_eq!(a.art, Art::Mehrere);
        assert_eq!((a.titel.as_str(), a.knopf.as_str()), ("Anhänge sichern", "_Sichern"));
        assert_eq!((a.ordner.as_str(), a.datei.as_str()), ("/tmp", "/tmp/x"));
        assert_eq!(a.dateien, s(&["a.txt", "b.txt"]));
        assert_eq!(a.programm, "org.kde.kmail");
        assert!(!a.mehrfach);
        // Fehler sagen, was fehlt
        assert!(Auftrag::aus_argumenten(&s(&["drucken"])).is_err());
        assert!(Auftrag::aus_argumenten(&s(&["oeffnen", "--titel"])).is_err());
        assert!(Auftrag::aus_argumenten(&s(&["oeffnen", "--quatsch", "x"])).is_err());
        // Ein Filter, den es nicht gibt, gilt nicht
        let a = Auftrag::aus_argumenten(&s(&["oeffnen", "--filter", "A|*.a", "--filter-aktiv", "3"])).unwrap();
        assert_eq!(a.filter_aktiv, None);
    }

    #[test]
    fn filter_nach_name_und_typ() {
        let bilder = Typfilter::aus_text("Bilder|*.png;*.[jJ][pP][gG];image/webp");
        assert!(bilder.passt("a.png", "image/png", &nie));
        assert!(bilder.passt("FOTO.JPG", "image/jpeg", &nie));
        assert!(bilder.passt("Foto.PNG", "image/png", &nie));
        assert!(bilder.passt("x.webp", "image/webp", &nie));
        assert!(!bilder.passt("a.txt", "text/plain", &nie));
        // Gruppen und Ableitung
        let alles_bild = Typfilter::aus_text("Bilder|image/*");
        assert!(alles_bild.passt("a.gif", "image/gif", &nie));
        assert!(!alles_bild.passt("a.mp4", "video/mp4", &nie));
        let text = Typfilter::aus_text("Text|text/plain");
        let erbt = |t: &str, e: &str| t == "text/x-csrc" && e == "text/plain";
        assert!(text.passt("main.c", "text/x-csrc", &erbt));
        assert!(!text.passt("main.c", "text/x-csrc", &nie));
        // Ohne MIME-Typ hilft auch keine Ableitung
        assert!(!text.passt("x", "", &|_: &str, _: &str| true));
    }

    #[test]
    fn endung_aus_dem_glob() {
        assert_eq!(Typfilter::aus_text("PNG|*.png").endung().as_deref(), Some("png"));
        assert_eq!(Typfilter::aus_text("JPEG|*.[jJ][pP][gG];*.jpeg").endung().as_deref(), Some("jpg"));
        assert_eq!(Typfilter::aus_text("Archiv|*.tar.gz").endung().as_deref(), Some("tar.gz"));
        assert_eq!(Typfilter::aus_text("Alles|*").endung(), None);
        assert_eq!(Typfilter::aus_text("C++|*.?pp").endung(), None);
        assert_eq!(Typfilter::aus_text("Bilder|image/png").endung(), None);
        assert_eq!(Typfilter::aus_text("Make|Makefile;*.mk").endung().as_deref(), Some("mk"));
    }

    #[test]
    fn endung_folgt_dem_filter() {
        let odt = Typfilter::aus_text("ODT|*.odt");
        let txt = Typfilter::aus_text("Text|*.txt");
        let tgz = Typfilter::aus_text("tar.gz|*.tar.gz");
        let alles = Typfilter::aus_text("Alles|*");
        assert_eq!(endung_tauschen("Brief.odt", Some(&odt), &txt, &nie), "Brief.txt");
        assert_eq!(endung_tauschen("Brief", Some(&odt), &txt, &nie), "Brief.txt");
        assert_eq!(endung_tauschen("Brief.txt", Some(&odt), &txt, &nie), "Brief.txt");
        // Groß geschrieben passt es schon
        assert_eq!(endung_tauschen("Brief.TXT", None, &txt, &nie), "Brief.TXT");
        // Zweiteilige Endungen gehen ganz
        assert_eq!(endung_tauschen("Sicherung.tar.gz", Some(&tgz), &odt, &nie), "Sicherung.odt");
        // Punkte im Namen, die keine Endung sind, bleiben
        assert_eq!(endung_tauschen("Version 2.0 final", None, &txt, &nie), "Version 2.0 final.txt");
        assert_eq!(endung_tauschen(".bashrc", None, &txt, &nie), ".bashrc.txt");
        // Ein Filter ohne Endung lässt den Namen
        assert_eq!(endung_tauschen("Brief.odt", Some(&odt), &alles, &nie), "Brief.odt");
        assert_eq!(endung_tauschen("", Some(&odt), &txt, &nie), "");
    }

    #[test]
    fn endung_kommt_dazu() {
        let odt = Typfilter::aus_text("ODT|*.odt;*.ott");
        let tgz = Typfilter::aus_text("tar.gz|*.tar.gz");
        let bekannt = |n: &str| n.to_lowercase().ends_with(".txt") || n.ends_with(".gz");
        let mit = |n: &str, t: &Typfilter| endung_ergaenzen(n, t, &nie, &bekannt);
        assert_eq!(mit("Brief", &odt), "Brief.odt");
        assert_eq!(mit("Brief.", &odt), "Brief.odt");
        // Schon da, auch groß oder als zweite Endung des Typs: nichts doppelt
        for n in ["Brief.odt", "Brief.ODT", "Brief.ott"] {
            assert_eq!(mit(n, &odt), n);
        }
        // Punkte, die keine Endung sind
        assert_eq!(mit("15.01.2021", &odt), "15.01.2021.odt");
        assert_eq!(mit("Version 2.0", &odt), "Version 2.0.odt");
        // Eine andere Endung, die es gibt, ist gewollt
        assert_eq!(mit("Brief.txt", &odt), "Brief.txt");
        assert_eq!(mit(".bashrc", &odt), ".bashrc");
        assert_eq!(mit("", &odt), "");
        assert_eq!(mit("Sicherung", &tgz), "Sicherung.tar.gz");
        // „Alle Dateien“ lässt jeden Namen
        assert_eq!(mit("LIZENZ", &Typfilter::aus_text("Alle|*")), "LIZENZ");
        assert_eq!(mit("LIZENZ", &Typfilter::aus_text("Alle|*.*")), "LIZENZ");
    }

    #[test]
    fn alle_dateien_aus_chrome() {
        let alle = Typfilter::aus_text("Alle Dateien|*.*");
        for n in ["LIZENZ", "Makefile", ".bashrc", "a.txt"] {
            assert!(alle.passt(n, "", &nie), "{n}");
        }
        assert!(!Typfilter::aus_text("Text|*.txt").passt("LIZENZ", "", &nie));
    }

    #[test]
    fn markiert_den_stamm() {
        assert_eq!(stamm_laenge("Brief.odt"), 5);
        assert_eq!(stamm_laenge("Bericht"), 7);
        assert_eq!(stamm_laenge(".bashrc"), 7);
        assert_eq!(stamm_laenge("Grüße.txt"), 5);
        // Was nach dem Punkt lang ist oder Leerzeichen hat, ist keine Endung
        assert_eq!(stamm_laenge("Protokoll.Besprechung"), 21);
        assert_eq!(stamm_laenge("Version 1.2 neu"), 15);
    }

    #[test]
    fn mnemonics_fallen_weg() {
        assert_eq!(Auftrag::ohne_mnemonic("_Speichern"), "Speichern");
        assert_eq!(Auftrag::ohne_mnemonic("a__b"), "a_b");
        assert_eq!(Auftrag::ohne_mnemonic("Öffnen"), "Öffnen");
    }

    #[test]
    fn startordner_und_name() {
        let t = tempfile::tempdir().unwrap();
        let heim = t.path().join("heim");
        let da = t.path().join("da");
        std::fs::create_dir_all(&heim).unwrap();
        std::fs::create_dir_all(&da).unwrap();
        let mut a = Auftrag::default();
        assert_eq!(a.startordner("", "", &heim), heim);
        assert_eq!(a.startordner("", da.to_str().unwrap(), &heim), da);
        a.datei = da.join("x.txt").to_string_lossy().into_owned();
        assert_eq!(a.startordner("", "", &heim), da);
        assert_eq!(a.startname(), "x.txt");
        a.ordner = t.path().join("fehlt").to_string_lossy().into_owned();
        assert_eq!(a.startordner("", "", &heim), da);
        a.name = "neu.txt".into();
        assert_eq!(a.startname(), "neu.txt");
        // Ein fremdes Programm schlägt nur Namen vor, keine Orte
        for (vorschlag, bleibt) in [("../.config/autostart/x.desktop", "x.desktop"), ("~/.bashrc", ".bashrc"),
            ("/etc/passwd", "passwd"), ("..", ""), ("~", ""), ("a/", "a"), ("harmlos.txt\n/../boese", "boese"), ("a\nb", "ab")]
        {
            a.name = vorschlag.into();
            assert_eq!(a.startname(), bleibt, "{vorschlag}");
        }
        // Vorrang: vorgeschlagener Ordner, dann der der Datei, dann wo das Programm zuletzt war
        let dort = t.path().join("dort");
        std::fs::create_dir_all(&dort).unwrap();
        let zuletzt = heim.to_str().unwrap();
        a.ordner = dort.to_string_lossy().into_owned();
        assert_eq!(a.startordner("", zuletzt, t.path()), dort);
        a.ordner.clear();
        assert_eq!(a.startordner("", zuletzt, t.path()), da);
        a.datei.clear();
        assert_eq!(a.startordner("", zuletzt, t.path()), heim);
        // Relative Angaben zählen nicht
        let b = Auftrag { ordner: "da".into(), ..Default::default() };
        assert_eq!(b.startordner("", "", &heim), heim);
    }

    #[test]
    fn fester_ordner_je_programm() {
        let t = tempfile::tempdir().unwrap();
        let o = |n: &str| {
            let p = t.path().join(n);
            std::fs::create_dir_all(&p).unwrap();
            p
        };
        let (fest, vorschlag, offen, zuletzt, heim) = (o("fest"), o("vorschlag"), o("offen"), o("zuletzt"), o("heim"));
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let start = |a: &Auftrag, f: &str| a.startordner(f, &s(&zuletzt), &heim);
        let mut a = Auftrag::default();
        assert_eq!(start(&a, &s(&fest)), fest);
        // Ein bloßer Vorschlag des Programms zählt weniger als die eigene Wahl
        a.ordner = s(&vorschlag);
        assert_eq!(start(&a, &s(&fest)), fest);
        assert_eq!(start(&a, ""), vorschlag);
        // Speichern unter einer offenen Datei: neben ihr, wie ohne festen Ordner
        a.datei = s(&offen.join("Brief.odt"));
        a.ordner = s(&offen);
        assert_eq!(start(&a, &s(&fest)), offen);
        // Ist der Ordner der Datei weg, gilt der feste wieder
        a.datei = "/gibt/es/nicht/Brief.odt".into();
        assert_eq!(start(&a, &s(&fest)), fest);
        // Fehlt der feste, beginnt der Dialog wie bisher; auch wenn es eine Datei ist oder kein ganzer Pfad
        std::fs::write(t.path().join("datei"), "").unwrap();
        a.datei.clear();
        for f in [s(&t.path().join("fehlt")), s(&t.path().join("datei")), "fest".into()] {
            assert_eq!(start(&a, &f), offen, "{f}");
        }
        a.ordner.clear();
        assert_eq!(start(&a, "/fehlt"), zuletzt);
    }

    #[test]
    fn liest_das_namensfeld() {
        let t = tempfile::tempdir().unwrap();
        let o = t.path().join("o");
        std::fs::create_dir_all(o.join("unter")).unwrap();
        let heim = t.path();
        assert_eq!(eingabe_lesen("a.txt", &o, heim), Eingabe::Datei(o.join("a.txt")));
        assert_eq!(eingabe_lesen(" a.txt ", &o, heim), Eingabe::Datei(o.join("a.txt")));
        assert_eq!(eingabe_lesen("unter", &o, heim), Eingabe::Ordner(o.join("unter")));
        assert_eq!(eingabe_lesen("unter/b.txt", &o, heim), Eingabe::Datei(o.join("unter/b.txt")));
        assert_eq!(eingabe_lesen("../o/./c.txt", &o, heim), Eingabe::Datei(o.join("c.txt")));
        assert_eq!(eingabe_lesen("~/o", &o, heim), Eingabe::Ordner(o.clone()));
        assert_eq!(eingabe_lesen("~", &o, heim), Eingabe::Ordner(heim.to_path_buf()));
        // Mit der Endung des Typs: Der Ordner „unter“ steht der Datei „unter.odt“ nicht im Weg
        let odt = |n: &str| if n.contains('.') { n.to_string() } else { format!("{n}.odt") };
        assert_eq!(eingabe_mit_endung(" unter ", &o, heim, odt), Eingabe::Datei(o.join("unter.odt")));
        assert_eq!(eingabe_mit_endung("neu", &o, heim, odt), Eingabe::Datei(o.join("neu.odt")));
        for hinein in ["unter/", "./unter", "~/o/unter"] {
            assert_eq!(eingabe_mit_endung(hinein, &o, heim, odt), Eingabe::Ordner(o.join("unter")), "{hinein}");
        }
        assert_eq!(eingabe_mit_endung("..", &o, heim, odt), Eingabe::Ordner(heim.to_path_buf()));
        assert_eq!(eingabe_mit_endung("unter", &o, heim, str::to_string), Eingabe::Ordner(o.join("unter")));
        std::fs::create_dir(o.join("unter.odt")).unwrap();
        assert_eq!(eingabe_mit_endung("unter", &o, heim, odt), Eingabe::Ordner(o.join("unter")));
        std::fs::remove_dir(o.join("unter.odt")).unwrap();
        let abs = t.path().join("x.txt");
        assert_eq!(eingabe_lesen(abs.to_str().unwrap(), &o, heim), Eingabe::Datei(abs));
        assert!(matches!(eingabe_lesen("", &o, heim), Eingabe::Fehler(_)));
        // Ein Ordner, den es nicht gibt, lässt sich anlegen; unter einer Datei oder ohne Recht nicht
        assert_eq!(eingabe_lesen("fehlt/x.txt", &o, heim), Eingabe::Fehlt(o.join("fehlt")));
        assert_eq!(eingabe_lesen("a/b/c/x.txt", &o, heim), Eingabe::Fehlt(o.join("a/b/c")));
        assert_eq!(eingabe_lesen("neu/", &o, heim), Eingabe::Fehlt(o.join("neu")));
        std::fs::write(o.join("datei"), "").unwrap();
        assert!(matches!(eingabe_lesen("datei/x.txt", &o, heim), Eingabe::Fehler(_)));
        assert!(matches!(eingabe_lesen("datei/", &o, heim), Eingabe::Fehler(_)));
        if unsafe { libc::geteuid() } != 0 {
            assert!(matches!(eingabe_lesen("/proc/fehlt/x.txt", &o, heim), Eingabe::Fehler(_)));
        }
        assert!(matches!(eingabe_lesen("..", &o, heim), Eingabe::Ordner(_)));
    }

    #[test]
    fn mehrere_ohne_ueberschreiben() {
        let t = tempfile::tempdir().unwrap();
        let o = t.path();
        std::fs::write(o.join("a.txt"), "").unwrap();
        let namen = s(&["a.txt", "b.txt", "b.txt"]);
        assert_eq!(schon_da(o, &namen), s(&["a.txt"]));
        assert_eq!(ziele_fuer(o, &namen, false), vec![o.join("a (2).txt"), o.join("b.txt"), o.join("b (2).txt")]);
        let archiv = [String::from("b.tar.gz")];
        std::fs::write(o.join("b.tar.gz"), "").unwrap();
        assert_eq!(ziele_fuer(o, &archiv, false), [o.join("b (2).tar.gz")]);
        assert_eq!(ziele_fuer(o, &namen, true), vec![o.join("a.txt"), o.join("b.txt"), o.join("b (2).txt")]);
        // Dreimal derselbe Name: jeder bekommt seinen eigenen
        assert_eq!(
            ziele_fuer(o, &s(&["c.txt", "c.txt", "c.txt"]), false),
            vec![o.join("c.txt"), o.join("c (2).txt"), o.join("c (3).txt")]
        );
    }

    #[test]
    fn schreibbar_nur_mit_recht() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        assert!(schreibbar(t.path()));
        assert!(!schreibbar(&t.path().join("fehlt")));
        assert!(!schreibbar(Path::new("relativ")));
        let zu = t.path().join("zu");
        std::fs::create_dir(&zu).unwrap();
        std::fs::set_permissions(&zu, std::fs::Permissions::from_mode(0o555)).unwrap();
        // Als root dürfte man trotzdem; dann sagt der Test nichts
        if unsafe { libc::geteuid() } != 0 {
            assert!(!schreibbar(&zu));
        }
        std::fs::set_permissions(&zu, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn ergebnis_als_adressen() {
        let e = Ergebnis { pfade: vec!["/tmp/a b.txt".into()], ..Default::default() };
        assert_eq!(e.uris(), vec!["file:///tmp/a%20b.txt".to_string()]);
    }
}
