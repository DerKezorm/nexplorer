//! „Öffnen mit“: welche Programme eine Dateiart öffnen, in welcher Reihenfolge, und wie man sie startet.
//!
//! Alles nach den freedesktop-Regeln, wie KDE es auch macht: Programme sind `.desktop`-Dateien unter
//! `applications/`, die Zuordnungen stehen in `mimeapps.list` (Standard, hinzugefügt, entfernt), und eine Dateiart
//! erbt die Programme ihrer Eltern (`text/x-rust` → `text/plain` → `application/octet-stream`).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::t;

/// Ein Programm aus einer `.desktop`-Datei
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Programm {
    /// Name der `.desktop`-Datei, etwa „org.kde.kate.desktop“ (Unterordner werden zu „-“)
    pub kennung: String,
    pub name: String,
    /// Symbolname aus dem Thema oder ein Pfad
    pub symbol: String,
    pub exec: String,
    /// Arbeitsordner (`Path=`)
    pub ordner: String,
    pub terminal: bool,
    pub mime: Vec<String>,
    /// `NoDisplay`: steht nicht in Menüs, öffnet aber, was ihm zugeordnet ist
    pub versteckt: bool,
    pub datei: PathBuf,
}

/// Wo gesucht wird; für Tests austauschbar
#[derive(Debug, Clone, Default)]
pub struct Umgebung {
    /// Ordner mit `.desktop`-Dateien, wichtigster zuerst
    pub anwendungen: Vec<PathBuf>,
    /// `mimeapps.list`-Dateien, wichtigste zuerst; in die erste wird geschrieben
    pub zuordnungen: Vec<PathBuf>,
    /// Ordner der shared-mime-info-Datenbank (`…/share/mime`)
    pub mime: Vec<PathBuf>,
    /// Desktop laut `XDG_CURRENT_DESKTOP`, etwa ["KDE"]
    pub desktop: Vec<String>,
    /// Sprache für die Namen, etwa „de_DE.UTF-8“
    pub sprache: String,
}

impl Umgebung {
    pub fn system() -> Self {
        let heim = dirs::home_dir().unwrap_or_default();
        let liste = |var: &str, vorgabe: &str| -> Vec<PathBuf> {
            std::env::var(var)
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| vorgabe.to_string())
                .split(':')
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .collect()
        };
        let daten_heim = dirs::data_dir().unwrap_or_else(|| heim.join(".local/share"));
        let konfig_heim = dirs::config_dir().unwrap_or_else(|| heim.join(".config"));
        let mut daten = vec![daten_heim.clone()];
        daten.extend(liste("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
        let mut konfig = vec![konfig_heim];
        konfig.extend(liste("XDG_CONFIG_DIRS", "/etc/xdg"));
        let desktop: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();

        // Reihenfolge nach der Spezifikation: je Ort erst die des Desktops, dann die allgemeine
        let mut zuordnungen = Vec::new();
        let mut dazu = |ordner: &Path| {
            for d in &desktop {
                zuordnungen.push(ordner.join(format!("{}-mimeapps.list", d.to_lowercase())));
            }
            zuordnungen.push(ordner.join("mimeapps.list"));
        };
        for k in &konfig {
            dazu(k);
        }
        for d in &daten {
            dazu(&d.join("applications"));
        }
        // Geschrieben wird in ~/.config/mimeapps.list, nicht in die des Desktops
        if let Some(pos) = zuordnungen.iter().position(|p| p.file_name().is_some_and(|n| n == "mimeapps.list")) {
            let allgemein = zuordnungen.remove(pos);
            zuordnungen.insert(0, allgemein);
        }

        Umgebung {
            anwendungen: daten.iter().map(|d| d.join("applications")).collect(),
            zuordnungen,
            mime: daten.iter().map(|d| d.join("mime")).collect(),
            desktop,
            sprache: crate::sprache::locale(),
        }
    }
}

// ---- .desktop-Dateien lesen ----

/// Werte eines Abschnitts einer Schlüsseldatei; Schlüssel mit Sprache bleiben so stehen („Name[de]“)
pub(crate) fn abschnitt(text: &str, name: &str) -> HashMap<String, String> {
    let mut werte = HashMap::new();
    let mut drin = false;
    for zeile in text.lines() {
        let zeile = zeile.trim();
        if zeile.starts_with('[') {
            drin = zeile == format!("[{name}]");
            continue;
        }
        if !drin || zeile.starts_with('#') {
            continue;
        }
        if let Some((s, w)) = zeile.split_once('=') {
            werte.entry(s.trim().to_string()).or_insert_with(|| w.trim().to_string());
        }
    }
    werte
}

/// Wert in der passenden Sprache: „de_DE.UTF-8“ → Name[de_DE], Name[de], Name
pub(crate) fn uebersetzt(werte: &HashMap<String, String>, schluessel: &str, sprache: &str) -> Option<String> {
    let sprache = sprache.split(['.', '@']).next().unwrap_or("");
    let kurz = sprache.split('_').next().unwrap_or("");
    [format!("{schluessel}[{sprache}]"), format!("{schluessel}[{kurz}]"), schluessel.to_string()]
        .iter()
        .find_map(|s| werte.get(s).filter(|w| !w.is_empty()).cloned())
}

/// Liest eine `.desktop`-Datei; `None`, wenn sie kein startbares Programm für diesen Desktop ist
pub fn lesen(datei: &Path, kennung: &str, u: &Umgebung) -> Option<Programm> {
    let text = fs::read_to_string(datei).ok()?;
    let w = abschnitt(&text, "Desktop Entry");
    let ja = |s: &str| w.get(s).is_some_and(|v| v == "true");
    if w.get("Type").map(String::as_str) != Some("Application") || ja("Hidden") {
        return None;
    }
    let exec = w.get("Exec").filter(|e| !e.is_empty())?.clone();
    let liste = |s: &str| -> Vec<String> {
        w.get(s).map(|v| v.split(';').filter(|t| !t.is_empty()).map(String::from).collect()).unwrap_or_default()
    };
    let nur = liste("OnlyShowIn");
    if !nur.is_empty() && !nur.iter().any(|d| u.desktop.contains(d)) {
        return None;
    }
    if liste("NotShowIn").iter().any(|d| u.desktop.contains(d)) {
        return None;
    }
    if let Some(probe) = w.get("TryExec").filter(|t| !t.is_empty()) {
        if !ausfuehrbar(probe) {
            return None;
        }
    }
    Some(Programm {
        kennung: kennung.to_string(),
        name: uebersetzt(&w, "Name", &u.sprache).unwrap_or_else(|| kennung.trim_end_matches(".desktop").to_string()),
        symbol: w.get("Icon").cloned().unwrap_or_default(),
        exec,
        ordner: w.get("Path").cloned().unwrap_or_default(),
        terminal: ja("Terminal"),
        mime: liste("MimeType"),
        versteckt: ja("NoDisplay"),
        datei: datei.to_path_buf(),
    })
}

/// Der lesbare Name zu einer Programmkennung, wie das Portal sie nennt („org.kde.kate“ → „Kate“). Auch für Programme, die
/// in keinem Menü stehen; `None`, wenn es keine `.desktop`-Datei dazu gibt.
pub fn name_von(kennung: &str, u: &Umgebung) -> Option<String> {
    // Die Kennung kommt vom anderen Programm und wird hier ein Dateiname
    if kennung.is_empty() || kennung.contains(['/', '\0']) {
        return None;
    }
    u.anwendungen.iter().find_map(|o| {
        let daten = crate::begrenzt::datei(&o.join(format!("{kennung}.desktop")), 1024 * 1024).ok()?;
        uebersetzt(&abschnitt(&String::from_utf8_lossy(&daten), "Desktop Entry"), "Name", &u.sprache)
    })
}

/// Gibt es das Programm (absoluter Pfad oder im PATH)?
pub fn ausfuehrbar(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let ist = |p: &Path| fs::metadata(p).is_ok_and(|d| d.is_file() && d.permissions().mode() & 0o111 != 0);
    if name.contains('/') {
        return ist(Path::new(name));
    }
    std::env::var_os("PATH").is_some_and(|pfad| std::env::split_paths(&pfad).any(|o| ist(&o.join(name))))
}

/// Alle Programme, je Kennung das aus dem wichtigsten Ordner (eigene vor denen des Systems)
pub fn alle(u: &Umgebung) -> Vec<Programm> {
    let mut gesehen = HashSet::new();
    let mut programme = Vec::new();
    for wurzel in &u.anwendungen {
        let mut stapel = vec![wurzel.clone()];
        while let Some(ordner) = stapel.pop() {
            let Ok(eintraege) = fs::read_dir(&ordner) else { continue };
            for e in eintraege.flatten() {
                let pfad = e.path();
                if pfad.is_dir() {
                    stapel.push(pfad);
                    continue;
                }
                if pfad.extension().is_none_or(|x| x != "desktop") {
                    continue;
                }
                // Unterordner gehören zur Kennung: kde/kate.desktop → kde-kate.desktop
                let Ok(rel) = pfad.strip_prefix(wurzel) else { continue };
                let kennung = rel.to_string_lossy().replace('/', "-");
                // Auch eine versteckte oder unpassende Fassung verdeckt die des Systems
                if !gesehen.insert(kennung.clone()) {
                    continue;
                }
                if let Some(p) = lesen(&pfad, &kennung, u) {
                    programme.push(p);
                }
            }
        }
    }
    programme
}

// ---- Dateiarten und Zuordnungen ----

/// Die Dateiart und alle, von denen sie erbt, nächste zuerst
pub fn verwandte(mime: &str, u: &Umgebung) -> Vec<String> {
    let mut aliase = HashMap::new();
    let mut eltern: HashMap<String, Vec<String>> = HashMap::new();
    for ordner in &u.mime {
        for zeile in fs::read_to_string(ordner.join("aliases")).unwrap_or_default().lines() {
            if let Some((a, b)) = zeile.split_once(' ') {
                aliase.entry(a.to_string()).or_insert_with(|| b.to_string());
            }
        }
        for zeile in fs::read_to_string(ordner.join("subclasses")).unwrap_or_default().lines() {
            if let Some((kind, elter)) = zeile.split_once(' ') {
                let liste = eltern.entry(kind.to_string()).or_default();
                if !liste.iter().any(|e| e == elter) {
                    liste.push(elter.to_string());
                }
            }
        }
    }
    let anfang = aliase.get(mime).cloned().unwrap_or_else(|| mime.to_string());
    let mut ergebnis = vec![anfang.clone()];
    let mut i = 0;
    while i < ergebnis.len() {
        let m = ergebnis[i].clone();
        let mut naechste = eltern.get(&m).cloned().unwrap_or_default();
        // Implizit nach der Spezifikation: jedes text/* ist auch text/plain
        if m.starts_with("text/") && m != "text/plain" {
            naechste.push("text/plain".into());
        }
        for n in naechste {
            if !ergebnis.contains(&n) {
                ergebnis.push(n);
            }
        }
        i += 1;
    }
    // Alles, was ein Datenstrom ist, öffnet notfalls ein Programm für beliebige Dateien
    if !anfang.starts_with("inode/") && !ergebnis.iter().any(|m| m == "application/octet-stream") {
        ergebnis.push("application/octet-stream".into());
    }
    ergebnis
}

#[derive(Default)]
struct Zuordnungen {
    standard: HashMap<String, Vec<String>>,
    dazu: HashMap<String, Vec<String>>,
    weg: HashMap<String, HashSet<String>>,
}

fn zuordnungen(u: &Umgebung) -> Zuordnungen {
    let mut z = Zuordnungen::default();
    for datei in &u.zuordnungen {
        let Ok(text) = fs::read_to_string(datei) else { continue };
        let lesen_in = |abschnitt_name: &str, ziel: &mut dyn FnMut(String, Vec<String>)| {
            for (mime, werte) in abschnitt(&text, abschnitt_name) {
                ziel(mime, werte.split(';').filter(|t| !t.is_empty()).map(String::from).collect());
            }
        };
        // Der erste Ort, der einen Standard nennt, gilt; hinzugefügte und entfernte sammeln sich
        lesen_in("Default Applications", &mut |m, w| {
            z.standard.entry(m).or_insert(w);
        });
        lesen_in("Added Associations", &mut |m, w| {
            let liste = z.dazu.entry(m).or_default();
            for k in w {
                if !liste.contains(&k) {
                    liste.push(k);
                }
            }
        });
        lesen_in("Removed Associations", &mut |m, w| {
            z.weg.entry(m).or_default().extend(w);
        });
    }
    z
}

/// Die Programme für eine Dateiart, das übliche zuerst. `bool`: ist es das Standardprogramm?
pub fn fuer(mime: &str, u: &Umgebung) -> Vec<(Programm, bool)> {
    let programme = alle(u);
    let nach_kennung: HashMap<&str, &Programm> = programme.iter().map(|p| (p.kennung.as_str(), p)).collect();
    let z = zuordnungen(u);
    let mut ergebnis: Vec<(Programm, bool)> = Vec::new();
    let mut gesehen = HashSet::new();
    // Manche Programme liegen zweimal da (com.google.Chrome und google-chrome): gleicher Name, gleicher Befehl
    let mut doppelt = HashSet::new();
    let mut nehmen = |p: &Programm, standard: bool, ergebnis: &mut Vec<(Programm, bool)>| {
        if gesehen.insert(p.kennung.clone()) && doppelt.insert((p.name.clone(), p.exec.clone())) {
            ergebnis.push((p.clone(), standard));
        }
    };
    for (stufe, m) in verwandte(mime, u).iter().enumerate() {
        let weg = z.weg.get(m).cloned().unwrap_or_default();
        // Der Standard der Dateiart selbst ist „der“ Standard; der einer Elternart nur, wenn noch keiner da ist
        if let Some(liste) = z.standard.get(m) {
            if let Some(p) = liste.iter().find_map(|k| nach_kennung.get(k.as_str())) {
                let erster = ergebnis.is_empty() || stufe == 0;
                nehmen(p, erster && !ergebnis.iter().any(|(_, s)| *s), &mut ergebnis);
            }
        }
        for k in z.dazu.get(m).into_iter().flatten() {
            if let Some(p) = nach_kennung.get(k.as_str()).filter(|_| !weg.contains(k)) {
                nehmen(p, false, &mut ergebnis);
            }
        }
        let mut passend: Vec<&Programm> =
            programme.iter().filter(|p| p.mime.iter().any(|x| x == m) && !weg.contains(&p.kennung)).collect();
        passend.sort_by_key(|p| p.name.to_lowercase());
        for p in passend {
            nehmen(p, false, &mut ergebnis);
        }
    }
    // Ohne festgelegten Standard öffnet das erste
    if !ergebnis.is_empty() && !ergebnis.iter().any(|(_, s)| *s) {
        ergebnis[0].1 = true;
    }
    ergebnis
}

/// Programme, die alle diese Dateiarten öffnen, in der Reihenfolge der ersten
pub fn fuer_alle(mimes: &[String], u: &Umgebung) -> Vec<(Programm, bool)> {
    let mut arten: Vec<&String> = Vec::new();
    for m in mimes {
        if !arten.contains(&m) {
            arten.push(m);
        }
    }
    let Some((erste, rest)) = arten.split_first() else { return Vec::new() };
    let mut liste = fuer(erste, u);
    for m in rest {
        let andere: HashSet<String> = fuer(m, u).into_iter().map(|(p, _)| p.kennung).collect();
        liste.retain(|(p, _)| andere.contains(&p.kennung));
    }
    // Bei verschiedenen Arten ist keines „das“ Standardprogramm
    if arten.len() > 1 {
        for e in &mut liste {
            e.1 = false;
        }
    }
    liste
}

/// Macht `kennung` zum Standard für `mime` in der ersten `mimeapps.list` (~/.config), ohne den Rest anzufassen
pub fn als_standard(mime: &str, kennung: &str, u: &Umgebung) -> io::Result<()> {
    let datei = u.zuordnungen.first().ok_or_else(|| io::Error::other(t!("kein Ort für mimeapps.list")))?;
    let alt = crate::konfigdatei::text_lesen(datei)?.unwrap_or_default();
    let neu = setzen(&setzen(&alt, "Default Applications", mime, kennung, false), "Added Associations", mime, kennung, true);
    crate::konfigdatei::text_schreiben(datei, &neu)
}

/// Setzt in `abschnitt_name` den Eintrag `mime=`: nur `kennung` oder (`vorn`) `kennung` vor den bisherigen
fn setzen(text: &str, abschnitt_name: &str, mime: &str, kennung: &str, vorn: bool) -> String {
    let kopf = format!("[{abschnitt_name}]");
    let mut zeilen: Vec<String> = text.lines().map(String::from).collect();
    let Some(anfang) = zeilen.iter().position(|z| z.trim() == kopf) else {
        let mut t = text.to_string();
        if !t.is_empty() && !t.ends_with('\n') {
            t.push('\n');
        }
        if !t.is_empty() {
            t.push('\n');
        }
        return format!("{t}{kopf}\n{mime}={kennung};\n");
    };
    let ende = zeilen[anfang + 1..].iter().position(|z| z.trim().starts_with('[')).map_or(zeilen.len(), |i| anfang + 1 + i);
    let wert = |alt: &str| -> String {
        if !vorn {
            return format!("{kennung};");
        }
        let mut liste = vec![kennung.to_string()];
        liste.extend(alt.split(';').filter(|t| !t.is_empty() && *t != kennung).map(String::from));
        format!("{};", liste.join(";"))
    };
    match (anfang + 1..ende).find(|&i| zeilen[i].split_once('=').is_some_and(|(s, _)| s.trim() == mime)) {
        Some(i) => {
            let alt = zeilen[i].split_once('=').map(|(_, w)| w.trim().to_string()).unwrap_or_default();
            zeilen[i] = format!("{mime}={}", wert(&alt));
        }
        None => {
            // Vor die Leerzeilen am Ende des Abschnitts
            let mut stelle = ende;
            while stelle > anfang + 1 && zeilen[stelle - 1].trim().is_empty() {
                stelle -= 1;
            }
            zeilen.insert(stelle, format!("{mime}={}", wert("")));
        }
    }
    let mut t = zeilen.join("\n");
    t.push('\n');
    t
}

// ---- Starten ----

/// Hebt die Maskierung einer Schlüsseldatei auf (\s \n \t \r \\)
fn entmaskieren(wert: &str) -> String {
    let mut aus = String::new();
    let mut zeichen = wert.chars();
    while let Some(c) = zeichen.next() {
        if c != '\\' {
            aus.push(c);
            continue;
        }
        match zeichen.next() {
            Some('s') => aus.push(' '),
            Some('n') => aus.push('\n'),
            Some('t') => aus.push('\t'),
            Some('r') => aus.push('\r'),
            Some('\\') => aus.push('\\'),
            Some(x) => {
                aus.push('\\');
                aus.push(x);
            }
            None => aus.push('\\'),
        }
    }
    aus
}

/// Zerlegt eine Exec-Zeile in Wörter: Leerzeichen trennen, "…" hält zusammen (darin \" \` \$ \\)
fn woerter(exec: &str) -> Vec<String> {
    let mut liste = Vec::new();
    let mut wort = String::new();
    let mut hat_wort = false;
    let mut in_zitat = false;
    let mut zeichen = exec.chars().peekable();
    while let Some(c) = zeichen.next() {
        match c {
            '"' => {
                in_zitat = !in_zitat;
                hat_wort = true;
            }
            // Einfache Anführungszeichen (`sh -c 'convert "$1" …'`): bis zum nächsten gilt alles wörtlich. Eines allein
            // („don't“) ist nur ein Zeichen.
            '\'' if !in_zitat && zeichen.clone().any(|z| z == '\'') => {
                wort.extend(zeichen.by_ref().take_while(|z| *z != '\''));
                hat_wort = true;
            }
            '\\' if in_zitat => {
                if let Some(n) = zeichen.next() {
                    wort.push(n);
                }
            }
            ' ' | '\t' if !in_zitat => {
                if hat_wort {
                    liste.push(std::mem::take(&mut wort));
                    hat_wort = false;
                }
            }
            _ => {
                wort.push(c);
                hat_wort = true;
            }
        }
    }
    if hat_wort {
        liste.push(wort);
    }
    liste
}

/// Ist das nächste Wort ein ganzer Befehl für eine Shell (`sh -c "…"`)?
fn fuer_shell(programm: &str, schalter: &str) -> bool {
    let programm = programm.rsplit('/').next().unwrap_or(programm);
    programm.ends_with("sh") && schalter.starts_with('-') && !schalter.starts_with("--") && schalter.ends_with('c')
}

/// Ein Dateiname für den Shell-Befehl, von dem `davor` schon dasteht: Was im Namen steht („$(…)“), darf nie als Befehl
/// laufen, ob er dort in Anführungszeichen steht oder nicht.
fn shell_wort(davor: &str, name: &str) -> String {
    let mut offen = None;
    let mut zeichen = davor.chars();
    while let Some(c) = zeichen.next() {
        match (offen, c) {
            (None | Some('"'), '\\') => {
                zeichen.next();
            }
            (None, '"' | '\'') => offen = Some(c),
            (Some(o), c) if o == c => offen = None,
            _ => {}
        }
    }
    match offen {
        Some('"') => name.chars().flat_map(|c| matches!(c, '"' | '\\' | '$' | '`').then_some('\\').into_iter().chain([c])).collect(),
        Some(_) => name.replace('\'', r"'\''"),
        None => format!("'{}'", name.replace('\'', r"'\''")),
    }
}

/// Die Befehle, die `p` mit diesen Dateien starten: einer, oder bei %f/%u einer je Datei
pub fn befehle(p: &Programm, pfade: &[PathBuf]) -> Vec<Vec<String>> {
    let vorlage = woerter(&entmaskieren(&p.exec));
    let text = |x: &PathBuf| x.to_string_lossy().into_owned();
    let einzeln = vorlage.iter().any(|w| w.contains("%f") || w.contains("%u"));
    let liste = vorlage.iter().any(|w| w == "%F" || w == "%U");
    let laeufe: Vec<Vec<PathBuf>> = if einzeln && !liste && pfade.len() > 1 {
        pfade.iter().map(|x| vec![x.clone()]).collect()
    } else {
        vec![pfade.to_vec()]
    };
    laeufe
        .into_iter()
        .map(|dateien| {
            let mut befehl = Vec::new();
            for (i, w) in vorlage.iter().enumerate() {
                let in_shell = i >= 2 && fuer_shell(&vorlage[i - 2], &vorlage[i - 1]);
                match w.as_str() {
                    "%F" | "%U" => befehl.extend(dateien.iter().map(text)),
                    "%i" => {
                        if !p.symbol.is_empty() {
                            befehl.push("--icon".into());
                            befehl.push(p.symbol.clone());
                        }
                    }
                    _ => {
                        let mut aus = String::new();
                        let mut zeichen = w.chars();
                        while let Some(c) = zeichen.next() {
                            if c != '%' {
                                aus.push(c);
                                continue;
                            }
                            match zeichen.next() {
                                Some('f' | 'u') => {
                                    let datei = dateien.first().map(text).unwrap_or_default();
                                    aus.push_str(&if in_shell { shell_wort(&aus, &datei) } else { datei });
                                }
                                Some('c') => aus.push_str(&p.name),
                                Some('k') => aus.push_str(&p.datei.to_string_lossy()),
                                Some('%') => aus.push('%'),
                                // Veraltete Platzhalter (%d %D %n %N %v %m) fallen weg
                                _ => {}
                            }
                        }
                        // Ein Wort, das nur aus einem leeren Platzhalter bestand, fällt ganz weg
                        if !(aus.is_empty() && w.starts_with('%')) {
                            befehl.push(aus);
                        }
                    }
                }
            }
            // Ohne Platzhalter für Dateien hängen wir sie an, sonst öffnete „Öffnen mit“ nichts
            if !einzeln && !liste {
                befehl.extend(dateien.iter().map(text));
            }
            befehl
        })
        .filter(|b| !b.is_empty())
        .collect()
}

/// Das Terminal, in dem Programme mit `Terminal=true` laufen: aus KDEs Einstellung, sonst das erste vorhandene
fn terminal() -> Option<Vec<String>> {
    let kde = dirs::config_dir()
        .and_then(|k| fs::read_to_string(k.join("kdeglobals")).ok())
        .and_then(|t| abschnitt(&t, "General").get("TerminalApplication").cloned())
        .filter(|t| !t.is_empty());
    if let Some(t) = kde {
        let mut w = woerter(&t);
        w.push("-e".into());
        return Some(w);
    }
    for (name, schalter) in [("konsole", "-e"), ("kitty", "--"), ("alacritty", "-e"), ("foot", "--"), ("gnome-terminal", "--"), ("xterm", "-e")] {
        if ausfuehrbar(name) {
            return Some(vec![name.into(), schalter.into()]);
        }
    }
    None
}

/// Öffnet das Terminal (wie für Programme mit `Terminal=true`) mit `ordner` als Arbeitsordner
pub fn terminal_oeffnen(ordner: &Path) -> io::Result<()> {
    let mut t = terminal().ok_or_else(|| io::Error::other(t!("Kein Terminal gefunden")))?;
    // Ohne den Schalter fürs Ausführen (-e, --): nur die Shell
    t.pop();
    let mut befehl = t.clone();
    befehl.extend(im_ordner(&t[0], ordner));
    ausfuehren(befehl, ordner)
}

/// Wie ein Terminal erfährt, in welchem Ordner es beginnen soll. Die meisten nehmen den Arbeitsordner des Prozesses,
/// manche (Konsole mit einem eigenen Startordner im Profil) nur einen Schalter.
fn im_ordner(programm: &str, ordner: &Path) -> Vec<String> {
    let o = ordner.to_string_lossy().into_owned();
    match Path::new(programm).file_name().and_then(|n| n.to_str()).unwrap_or_default() {
        "konsole" => vec!["--workdir".into(), o],
        "kitty" => vec!["--directory".into(), o],
        "alacritty" => vec!["--working-directory".into(), o],
        "foot" | "gnome-terminal" | "kgx" | "ptyxis" | "xfce4-terminal" | "tilix" => vec![format!("--working-directory={o}")],
        _ => Vec::new(),
    }
}

/// Startet `p` mit den Dateien. Jedes Programm läuft in einem eigenen Bereich des Systems (wie unter KDE), damit es
/// weiterläuft, wenn nexplorer endet.
pub fn starten(p: &Programm, pfade: &[PathBuf]) -> io::Result<()> {
    for mut befehl in befehle(p, pfade) {
        if p.terminal {
            let mut t = terminal().ok_or_else(|| io::Error::other(t!("Kein Terminal gefunden")))?;
            t.append(&mut befehl);
            befehl = t;
        }
        let ordner = if !p.ordner.is_empty() { PathBuf::from(&p.ordner) } else { dirs::home_dir().unwrap_or_else(|| "/".into()) };
        ausfuehren(befehl, &ordner)?;
    }
    Ok(())
}

/// Startet einen Befehl losgelöst von nexplorer, in einem eigenen Bereich des Systems, wenn es `systemd-run` gibt
pub fn ausfuehren(mut befehl: Vec<String>, ordner: &Path) -> io::Result<()> {
    if befehl.is_empty() {
        return Err(io::Error::other(t!("Kein Befehl")));
    }
    if ausfuehrbar("systemd-run") {
        let mut b = vec!["systemd-run".into(), "--user".into(), "--scope".into(), "--slice=app.slice".into(), "--collect".into(), "--quiet".into(), "--".into()];
        b.append(&mut befehl);
        befehl = b;
    }
    let mut c = Command::new(&befehl[0]);
    c.args(&befehl[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c.current_dir(ordner);
    {
        use std::os::unix::process::CommandExt;
        // Eigene Prozessgruppe: Strg+C im Terminal, aus dem nexplorer kam, trifft es nicht
        c.process_group(0);
    }
    let mut kind = c.spawn()?;
    // Aufräumen, wenn es endet (systemd-run endet sofort, das Programm läuft weiter)
    std::thread::spawn(move || kind.wait());
    Ok(())
}

/// Beendet dieses Programm nach `frist` auf der Stelle, wenn es bis dahin nicht von selbst fertig ist
pub fn spaetestens_beenden(frist: std::time::Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(frist);
        // SAFETY: beendet nur diesen Prozess, ohne noch etwas anzufassen
        unsafe { libc::_exit(0) }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dienstmenues_mit_shell() {
        assert_eq!(woerter(r#"sh -c 'convert "$1" -x' -- %f"#), ["sh", "-c", r#"convert "$1" -x"#, "--", "%f"]);
        assert_eq!(woerter("echo don't 'a b'c"), ["echo", "dont a", "b'c"]);
        assert_eq!(woerter("echo don't"), ["echo", "don't"]);
        // Der Name steht im Befehl für eine Shell: nichts darin darf laufen, und ankommen muss er unverändert
        let t = tempfile::tempdir().unwrap();
        let datei = t.path().join("a'b \"$(touch weg)\" `touch weg` \\ c");
        for exec in [r#"sh -c "printf %%s %f""#, r#"sh -c "printf %%s \"%f\"""#, "sh -c \"printf %%s '%f'\""] {
            let p = Programm {
                kennung: String::new(),
                name: String::new(),
                symbol: String::new(),
                exec: exec.replace(r#"\""#, r#"\\""#),
                ordner: String::new(),
                terminal: false,
                mime: vec![],
                versteckt: false,
                datei: PathBuf::new(),
            };
            let b = befehle(&p, std::slice::from_ref(&datei)).remove(0);
            let aus = Command::new(&b[0]).args(&b[1..]).current_dir(t.path()).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&aus.stdout), datei.to_string_lossy(), "{b:?}");
            assert!(!t.path().join("weg").exists());
        }
    }

    #[test]
    fn terminals_beginnen_im_ordner() {
        let o = Path::new("/home/a/Mein Ordner");
        assert_eq!(im_ordner("/usr/bin/konsole", o), vec!["--workdir", "/home/a/Mein Ordner"]);
        assert_eq!(im_ordner("foot", o), vec!["--working-directory=/home/a/Mein Ordner"]);
        assert!(im_ordner("xterm", o).is_empty());
    }

    fn desktop(ordner: &Path, name: &str, text: &str) {
        fs::create_dir_all(ordner.join(name).parent().unwrap()).unwrap();
        fs::write(ordner.join(name), format!("[Desktop Entry]\nType=Application\n{text}")).unwrap();
    }

    fn umgebung(d: &Path) -> Umgebung {
        Umgebung {
            anwendungen: vec![d.join("heim/applications"), d.join("sys/applications")],
            zuordnungen: vec![d.join("konfig/mimeapps.list")],
            mime: vec![d.join("sys/mime")],
            desktop: vec!["KDE".into()],
            sprache: "de_DE.UTF-8".into(),
        }
    }

    #[test]
    fn reihenfolge_standard_erbe_und_eigenes() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let sys = d.join("sys/applications");
        let heim = d.join("heim/applications");
        fs::create_dir_all(d.join("sys/mime")).unwrap();
        fs::write(d.join("sys/mime/subclasses"), "text/x-rust text/plain\n").unwrap();
        fs::write(d.join("sys/mime/aliases"), "text/x-rs text/x-rust\n").unwrap();
        desktop(&sys, "kate.desktop", "Name=Kate\nExec=kate %U\nMimeType=text/plain;\n");
        desktop(&sys, "zed.desktop", "Name=Zed\nName[de]=Zett\nExec=zed %F\nMimeType=text/x-rust;\n");
        desktop(&sys, "hex.desktop", "Name=Hex\nExec=hex %f\nMimeType=application/octet-stream;\n");
        desktop(&sys, "gnome.desktop", "Name=Gnome\nExec=g %f\nMimeType=text/plain;\nOnlyShowIn=GNOME;\n");
        desktop(&sys, "weg.desktop", "Name=Weg\nExec=w %f\nMimeType=text/plain;\n");
        // Eigene Fassung verdeckt die des Systems, auch versteckt
        desktop(&heim, "weg.desktop", "Name=Weg\nExec=w %f\nHidden=true\n");
        desktop(&sys, "kde/okular.desktop", "Name=Okular\nExec=okular %U\nMimeType=text/plain;\n");
        desktop(&sys, "zz-okular.desktop", "Name=Okular\nExec=okular %U\nMimeType=text/plain;\nNoDisplay=true\n");

        let u = umgebung(d);
        let namen = |m: &str| fuer(m, &u).into_iter().map(|(p, s)| format!("{}{}", p.name, if s { "*" } else { "" })).collect::<Vec<_>>();
        // Ohne Standard: erst die Art selbst, dann die Eltern, zuletzt „alles“; das erste gilt als Standard
        assert_eq!(namen("text/x-rs"), ["Zett*", "Kate", "Okular", "Hex"]);

        fs::create_dir_all(d.join("konfig")).unwrap();
        fs::write(d.join("konfig/mimeapps.list"), "[Default Applications]\ntext/x-rust=fehlt.desktop;kde-okular.desktop;\n\n[Removed Associations]\ntext/plain=kate.desktop;\n").unwrap();
        assert_eq!(namen("text/x-rust"), ["Okular*", "Zett", "Hex"]);

        // Als Standard setzen schreibt nur diesen einen Eintrag um und lässt den Rest stehen
        // Ein Byte, das kein Text ist: Die Datei bleibt, wie sie ist, statt bis auf den neuen Eintrag leer zu werden
        let datei = u.zuordnungen.first().unwrap().clone();
        let vorher = fs::read(&datei).ok();
        fs::create_dir_all(datei.parent().unwrap()).unwrap();
        fs::write(&datei, b"[Default Applications]\ntext/plain=\xe4.desktop\n").unwrap();
        assert!(als_standard("text/x-rust", "hex.desktop", &u).is_err());
        assert!(fs::read(&datei).unwrap().ends_with(b"\xe4.desktop\n"));
        fs::write(&datei, vorher.unwrap_or_default()).unwrap();
        als_standard("text/x-rust", "hex.desktop", &u).unwrap();
        assert_eq!(namen("text/x-rust")[0], "Hex*");
        let text = fs::read_to_string(d.join("konfig/mimeapps.list")).unwrap();
        assert!(text.contains("text/x-rust=hex.desktop;\n"), "{text}");
        assert!(text.contains("[Removed Associations]\ntext/plain=kate.desktop;"), "{text}");
        assert!(text.contains("[Added Associations]\ntext/x-rust=hex.desktop;"), "{text}");

        // Mehrere Arten: nur was alle öffnet, und keines als Standard
        let gemeinsam: Vec<String> = fuer_alle(&["text/x-rust".into(), "image/png".into()], &u).into_iter().map(|(p, s)| format!("{}{s}", p.name)).collect();
        assert_eq!(gemeinsam, ["Hexfalse"]);
    }

    #[test]
    fn exec_zeilen() {
        let p = |exec: &str| Programm {
            kennung: "x.desktop".into(),
            name: "X".into(),
            symbol: "x-icon".into(),
            exec: exec.into(),
            ordner: String::new(),
            terminal: false,
            mime: vec![],
            versteckt: false,
            datei: "/a/x.desktop".into(),
        };
        let zwei = [PathBuf::from("/h/a b.txt"), PathBuf::from("/h/c.txt")];
        assert_eq!(befehle(&p("kate -b %U"), &zwei), [vec!["kate", "-b", "/h/a b.txt", "/h/c.txt"]]);
        assert_eq!(befehle(&p("gimp %f"), &zwei), [vec!["gimp", "/h/a b.txt"], vec!["gimp", "/h/c.txt"]]);
        assert_eq!(
            befehle(&p(r#""/opt/mein prog/bin" --name=%c %i --datei=%f %%"#), &zwei[..1]),
            [vec!["/opt/mein prog/bin", "--name=X", "--icon", "x-icon", "--datei=/h/a b.txt", "%"]]
        );
        assert_eq!(befehle(&p(r#"sh -c "echo \"hi\" \\$HOME""#), &[]), [vec!["sh", "-c", r#"echo "hi" $HOME"#]]);
        // Ohne Platzhalter werden die Dateien angehängt, veraltete verschwinden
        assert_eq!(befehle(&p("prog %m"), &zwei[..1]), [vec!["prog", "/h/a b.txt"]]);
        assert_eq!(befehle(&p(r"a\sb %F"), &[]), [vec!["a", "b"]]);
    }

    #[test]
    fn name_zur_kennung() {
        let t = tempfile::tempdir().unwrap();
        let (eigene, system) = (t.path().join("eigene"), t.path().join("system"));
        for (o, n, text) in [
            (&system, "org.kde.kate", "[Desktop Entry]\nName=Kate\nName[de]=Kate auf Deutsch\nNoDisplay=true\n"),
            (&system, "firefox", "[Desktop Entry]\nName=Firefox\n"),
            (&eigene, "firefox", "[Desktop Entry]\nName=Mein Firefox\n"),
            (&system, "leer", "[Desktop Entry]\nExec=x\n"),
        ] {
            fs::create_dir_all(o).unwrap();
            fs::write(o.join(format!("{n}.desktop")), text).unwrap();
        }
        let u = Umgebung { anwendungen: vec![eigene, system], sprache: "de_DE.UTF-8".into(), ..Default::default() };
        assert_eq!(name_von("org.kde.kate", &u).as_deref(), Some("Kate auf Deutsch"));
        assert_eq!(name_von("firefox", &u).as_deref(), Some("Mein Firefox"));
        for weg in ["", "leer", "fehlt", "../system/firefox"] {
            assert_eq!(name_von(weg, &u), None, "{weg}");
        }
    }
}
