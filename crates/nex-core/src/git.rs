//! Git-Status für die Dateiliste: Liegt ein Ordner in einem Git-Arbeitsverzeichnis, sagt `git status`, was geändert,
//! neu, nicht verfolgt oder ignoriert ist; Ordner tragen den Zustand dessen, was in ihnen liegt. Gefragt wird ohne
//! optionale Sperren (`--no-optional-locks`), damit nexplorer nie einem `git` im Terminal in die Quere kommt.
//!
//! Die Einstellungen eines Repositorys (`.git/config`) können Befehle nennen, die schon `git status` ausführt:
//! `core.fsmonitor`, `filter.*.clean`, `remote.*.uploadpack` beim Nachladen fehlender Objekte. Ein Ordner aus einem
//! Archiv oder von einem Stick bringt sie fertig mit. Deshalb liest nexplorer erst nur die Einstellungen (`git config
//! --list` führt nichts aus) und fragt den Status allein, wenn darin nichts als bekannt Harmloses steht (`harmlos`).
//! Sonst bleiben die Zeichen weg, bis jemand dem Ordner vertraut; das gilt für den Pfad mit genau diesen Einstellungen.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::begrenzt;
use crate::t;

/// Was mit einem Eintrag ist; die Reihenfolge ist die Wichtigkeit (ein Ordner zeigt das Wichtigste in ihm)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zustand {
    Ignoriert,
    Unverfolgt,
    /// Neu im Index (git add)
    Neu,
    Geaendert,
    Konflikt,
}

impl Zustand {
    /// Ein Zeichen für die Liste, wie in den üblichen Editoren; ignoriert hat keins (es wird blasser gezeigt)
    pub fn zeichen(self) -> &'static str {
        match self {
            Zustand::Ignoriert => "I",
            Zustand::Unverfolgt => "U",
            Zustand::Neu => "A",
            Zustand::Geaendert => "M",
            Zustand::Konflikt => "!",
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stand {
    pub wurzel: PathBuf,
    pub zweig: String,
    /// Einträge mit absolutem Pfad; Ordner, die git als Ganzes nennt („?? build/“), stehen als `ganz`
    pub dateien: HashMap<PathBuf, Zustand>,
    pub ganz: Vec<(PathBuf, Zustand)>,
    /// Für jeden Ordner über etwas Verändertem das Wichtigste darunter (einmal vorab, die Liste fragt oft)
    ordner: HashMap<PathBuf, Zustand>,
}

/// Das Arbeitsverzeichnis, in dem `ordner` liegt (ein `.git` darüber, Ordner oder Datei wie bei Worktrees)
pub fn wurzel(ordner: &Path) -> Option<PathBuf> {
    ordner.ancestors().find(|o| o.join(".git").exists()).map(Path::to_path_buf)
}

/// Einstellungen eines Repositorys, die beim Status nichts ausführen und nirgends hinführen. Ein `*` steht für einen
/// beliebigen Mittelteil (Name des Zweigs, Adresse). Alles andere, auch Unbekanntes, gilt als fraglich.
const HARMLOS: &[&str] = &[
    "core.repositoryformatversion", "core.filemode", "core.bare", "core.logallrefupdates", "core.ignorecase",
    "core.precomposeunicode", "core.symlinks", "core.autocrlf", "core.eol", "core.safecrlf", "core.whitespace",
    "core.quotepath", "core.abbrev", "core.compression", "core.longpaths", "core.sharedrepository",
    "core.untrackedcache", "core.preloadindex", "core.sparsecheckout", "core.sparsecheckoutcone", "core.commentchar",
    // Hooks führt der Status nicht aus, und `status` lenkt den Ordner zusätzlich um
    "core.hookspath",
    "extensions.objectformat", "extensions.refstorage", "extensions.relativeworktrees",
    // Was dann in config.worktree steht, liest `einstellungen` mit
    "extensions.worktreeconfig",
    "user.name", "user.email", "user.signingkey", "user.useconfigonly", "author.name", "author.email",
    "committer.name", "committer.email", "commit.gpgsign", "commit.verbose", "tag.gpgsign", "tag.sort", "gpg.format",
    "branch.*", "init.defaultbranch",
    // Von `remote` nur, was benennt; `uploadpack`, `vcs`, `promisor` und Ähnliches nicht
    "remote.*.url", "remote.*.pushurl", "remote.*.fetch", "remote.*.push", "remote.*.tagopt", "remote.*.prune",
    "remote.*.prunetags", "remote.*.mirror", "remote.*.gh-resolved", "remote.pushdefault", "url.*.insteadof",
    "url.*.pushinsteadof", "push.default", "push.autosetupremote", "push.followtags", "push.gpgsign", "pull.rebase",
    "pull.ff", "fetch.prune", "fetch.prunetags", "merge.ff", "merge.conflictstyle", "rebase.autostash",
    "rebase.autosquash", "rebase.updaterefs", "rerere.enabled", "gc.auto", "maintenance.auto", "maintenance.strategy",
    "submodule.*.url", "submodule.*.active", "submodule.*.branch", "submodule.active", "submodule.recurse",
    "lfs.repositoryformatversion", "lfs.*.access", "lfs.*.locksverify", "gui.wmstate", "gui.geometry", "gui.encoding",
    "advice.*", "color.*",
];

/// Steht dieser Schlüssel (wie git ihn ausgibt: Abschnitt und Name klein) auf der Liste?
fn harmlos(schluessel: &str) -> bool {
    HARMLOS.iter().any(|h| match h.split_once('*') {
        None => *h == schluessel,
        Some((vorn, hinten)) => {
            schluessel.len() >= vorn.len() + hinten.len() && schluessel.starts_with(vorn) && schluessel.ends_with(hinten)
        }
    })
}

/// Ein `git` für `wurzel` ohne das, was die Umgebung ihm sonst unterschöbe (`GIT_DIR`, `GIT_CONFIG_COUNT` …); wo die
/// eigenen Einstellungen liegen, bleibt. Fehlende Objekte holt es nicht aus dem Netz nach.
fn git(wurzel: &Path) -> Command {
    const BLEIBT: [&str; 5] =
        ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM", "GIT_CONFIG_NOSYSTEM", "GIT_EXEC_PATH", "GIT_CEILING_DIRECTORIES"];
    let mut c = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.as_bytes().starts_with(b"GIT_") && !BLEIBT.iter().any(|b| name == *b) {
            c.env_remove(&name);
        }
    }
    c.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_NO_LAZY_FETCH", "1").env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    c.arg("-C").arg(wurzel);
    c
}

/// Die Einstellungen, die das Repository selbst mitbringt (auch aus `config.worktree`): Schlüssel und Wert. git nennt sie
/// selbst, also genau die, die danach auch für den Status gelten. `mit_verweisen` liest auch, was per `include` dazukommt.
fn einstellungen(wurzel: &Path, mit_verweisen: bool) -> Option<Vec<(String, Vec<u8>)>> {
    let mut c = git(wurzel);
    c.args(["config", if mit_verweisen { "--includes" } else { "--no-includes" }, "--list", "--show-scope", "-z"]);
    let aus = begrenzt::ausgabe(&c, 10, 4 * 1024 * 1024).filter(|a| a.gelungen)?;
    let mut teile = aus.daten.split(|b| *b == 0);
    let mut liste = Vec::new();
    while let (Some(bereich), Some(eintrag)) = (teile.next(), teile.next()) {
        // Was dem Benutzer oder dem System gehört, kommt nicht aus dem Repository
        if matches!(bereich, b"global" | b"system") {
            continue;
        }
        let (schluessel, wert) = match eintrag.iter().position(|b| *b == b'\n') {
            Some(i) => (&eintrag[..i], &eintrag[i..]),
            None => (eintrag, &[][..]),
        };
        liste.push((String::from_utf8_lossy(schluessel).into_owned(), wert.to_vec()));
    }
    Some(liste)
}

/// Woran nexplorer einen vertrauten Ordner wiedererkennt: Prüfsumme über Pfad und alle Einstellungen des Repositorys
fn siegel(wurzel: &Path) -> Option<String> {
    let mut h = Sha256::new();
    let mut dazu = |teil: &[u8]| {
        h.update((teil.len() as u64).to_le_bytes());
        h.update(teil);
    };
    dazu(wurzel.as_os_str().as_bytes());
    for (schluessel, wert) in einstellungen(wurzel, true)? {
        dazu(schluessel.as_bytes());
        dazu(&wert);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Wo die vertrauten Ordner stehen: Pfad → Siegel
pub fn vertraut_datei() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("nexplorer/git-vertraut.json"))
}

fn vertraute(datei: &Path) -> BTreeMap<String, String> {
    begrenzt::datei(datei, 4 * 1024 * 1024).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

/// Vertraut dem Repository in `wurzel` mit genau den Einstellungen, die es jetzt hat
pub fn vertrauen(wurzel: &Path, datei: &Path) -> io::Result<()> {
    let siegel = siegel(wurzel).ok_or_else(|| io::Error::other(t!("Git liest die Einstellungen nicht")))?;
    let mut alle = vertraute(datei);
    alle.insert(wurzel.to_string_lossy().into_owned(), siegel);
    if let Some(o) = datei.parent() {
        std::fs::create_dir_all(o)?;
    }
    let neu = datei.with_extension(format!("neu-{}", std::process::id()));
    std::fs::write(&neu, serde_json::to_vec_pretty(&alle)?)?;
    std::fs::rename(&neu, datei)
}

/// Was über ein Arbeitsverzeichnis zu sagen ist
#[derive(Debug, PartialEq, Eq)]
pub enum Auskunft {
    /// git fehlt, antwortet nicht oder kennt den Ordner nicht
    Nichts,
    /// Das Repository bringt Einstellungen mit, die Programme starten könnten; nach dem Status wurde nicht gefragt.
    /// Dazu, welche es sind (nur zum Zeigen, ohne die frei wählbaren Mittelteile)
    Fraglich(Vec<String>),
    Stand(Stand),
}

/// Fragt nach dem Stand in `wurzel`, wenn die Einstellungen des Repositorys harmlos sind oder ihm vertraut wird
pub fn fragen(wurzel: &Path, vertraut: Option<&Path>) -> Auskunft {
    let Some(liste) = einstellungen(wurzel, false) else { return Auskunft::Nichts };
    let mut fraglich: Vec<String> = liste.iter().filter(|(s, _)| !harmlos(s)).map(|(s, _)| kurz(s)).collect();
    if !fraglich.is_empty() {
        let gemerkt = vertraut.and_then(|d| vertraute(d).remove(wurzel.to_string_lossy().as_ref()));
        if gemerkt.is_none() || gemerkt != siegel(wurzel) {
            fraglich.sort();
            fraglich.dedup();
            return Auskunft::Fraglich(fraglich);
        }
    }
    status(wurzel).map_or(Auskunft::Nichts, Auskunft::Stand)
}

/// „filter.böses Zeug.clean“ → „filter.….clean“
fn kurz(schluessel: &str) -> String {
    match (schluessel.split_once('.'), schluessel.rsplit_once('.')) {
        (Some((a, rest)), Some((_, z))) if rest.contains('.') => format!("{a}.….{z}"),
        _ => schluessel.to_string(),
    }
}

/// Fragt `git status` im Arbeitsverzeichnis `wurzel`; `None`, wenn git fehlt oder nicht antwortet. Nur aus `fragen`: die
/// Schalter hier halten allein nicht alles auf.
fn status(wurzel: &Path) -> Option<Stand> {
    let mut c = git(wurzel);
    c.args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", "--no-optional-locks", "status"]);
    c.args(["--porcelain=v2", "-z", "--branch", "--untracked-files=normal", "--ignored=matching"]);
    // In ein Submodul hineinzuschauen hieße, dort ein eigenes git mit dessen Einstellungen zu starten
    c.arg("--ignore-submodules=all");
    let aus = begrenzt::ausgabe(&c, 60, 256 * 1024 * 1024).filter(|a| a.gelungen)?;
    Some(lesen(wurzel, &aus.daten))
}

/// Liest die Ausgabe von `git status --porcelain=v2 -z --branch`
fn lesen(wurzel: &Path, roh: &[u8]) -> Stand {
    let mut stand = Stand { wurzel: wurzel.to_path_buf(), ..Default::default() };
    let mut teile = roh.split(|b| *b == 0).map(|t| String::from_utf8_lossy(t).into_owned());
    while let Some(zeile) = teile.next() {
        let (zustand, pfad) = match zeile.chars().next() {
            Some('#') => {
                if let Some(z) = zeile.strip_prefix("# branch.head ") {
                    stand.zweig = if z == "(detached)" { String::new() } else { z.to_string() };
                }
                continue;
            }
            // 1 XY sub mH mI mW hH hI Pfad
            Some('1') => (aus_xy(&zeile), zeile.splitn(9, ' ').nth(8).map(str::to_string)),
            // 2 XY sub mH mI mW hH hI Rn Pfad, danach der alte Pfad als eigenes Stück
            Some('2') => {
                let pfad = zeile.splitn(10, ' ').nth(9).map(str::to_string);
                let _alt = teile.next();
                (aus_xy(&zeile), pfad)
            }
            // u XY sub m1 m2 m3 mW h1 h2 h3 Pfad
            Some('u') => (Some(Zustand::Konflikt), zeile.splitn(11, ' ').nth(10).map(str::to_string)),
            Some('?') => (Some(Zustand::Unverfolgt), zeile.get(2..).map(str::to_string)),
            Some('!') => (Some(Zustand::Ignoriert), zeile.get(2..).map(str::to_string)),
            _ => continue,
        };
        let (Some(zustand), Some(pfad)) = (zustand, pfad) else { continue };
        if let Some(ordner) = pfad.strip_suffix('/') {
            stand.ganz.push((wurzel.join(ordner), zustand));
        } else {
            stand.dateien.insert(wurzel.join(pfad), zustand);
        }
    }
    let alle = stand.dateien.iter().map(|(p, z)| (p.clone(), *z)).chain(stand.ganz.iter().cloned());
    for (pfad, zustand) in alle.filter(|(_, z)| *z != Zustand::Ignoriert).collect::<Vec<_>>() {
        for o in pfad.ancestors().skip(1).take_while(|o| o.starts_with(wurzel)) {
            let z = stand.ordner.entry(o.to_path_buf()).or_insert(zustand);
            *z = (*z).max(zustand);
        }
    }
    stand
}

/// XY: Index und Arbeitsverzeichnis. Steht nur im Index etwas Neues, ist es „neu“; sonst geändert.
fn aus_xy(zeile: &str) -> Option<Zustand> {
    let xy = zeile.get(2..4)?;
    let (x, y) = (xy.as_bytes()[0], xy.as_bytes()[1]);
    Some(if x == b'A' && y == b'.' { Zustand::Neu } else { Zustand::Geaendert })
}

impl Stand {
    /// Der Zustand von `pfad`: der eigene, der eines ganzen Ordners darüber („?? build/“), und bei Ordnern das
    /// Wichtigste, was in ihnen liegt (nur Ignoriertes darin macht einen Ordner nicht blass)
    pub fn fuer(&self, pfad: &Path, ist_ordner: bool) -> Option<Zustand> {
        if let Some(z) = self.dateien.get(pfad) {
            return Some(*z);
        }
        if let Some((_, z)) = self.ganz.iter().find(|(o, _)| pfad.starts_with(o)) {
            return Some(*z);
        }
        if !ist_ordner {
            return None;
        }
        self.ordner.get(pfad).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roh(teile: &[&str]) -> Vec<u8> {
        let mut v = Vec::new();
        for t in teile {
            v.extend_from_slice(t.as_bytes());
            v.push(0);
        }
        v
    }

    #[test]
    fn liest_porcelain_v2() {
        let w = Path::new("/r");
        let aus = roh(&[
            "# branch.oid 0123",
            "# branch.head main",
            "1 .M N... 100644 100644 100644 aa bb src/lib.rs",
            "1 A. N... 000000 100644 100644 00 cc neu mit leer.txt",
            "1 AM N... 000000 100644 100644 00 cc neu-und-geaendert.txt",
            "2 R. N... 100644 100644 100644 aa aa R100 docs/neu.md",
            "docs/alt.md",
            "u UU N... 100644 100644 100644 100644 a b c konflikt.rs",
            "? notizen.txt",
            "? build/",
            "! target/",
            "! .env",
        ]);
        let s = lesen(w, &aus);
        assert_eq!(s.zweig, "main");
        assert_eq!(s.dateien[&w.join("src/lib.rs")], Zustand::Geaendert);
        assert_eq!(s.dateien[&w.join("neu mit leer.txt")], Zustand::Neu);
        assert_eq!(s.dateien[&w.join("neu-und-geaendert.txt")], Zustand::Geaendert);
        assert_eq!(s.dateien[&w.join("docs/neu.md")], Zustand::Geaendert);
        assert!(!s.dateien.contains_key(&w.join("docs/alt.md")), "der alte Name ist kein Eintrag");
        assert_eq!(s.dateien[&w.join("konflikt.rs")], Zustand::Konflikt);
        assert_eq!(s.dateien[&w.join("notizen.txt")], Zustand::Unverfolgt);
        assert_eq!(s.dateien[&w.join(".env")], Zustand::Ignoriert);
        assert_eq!(s.ganz, [(w.join("build"), Zustand::Unverfolgt), (w.join("target"), Zustand::Ignoriert)]);

        // Ordner: das Wichtigste darin; in einem ganzen Ordner alles wie er; Ignoriertes färbt Ordner nicht
        assert_eq!(s.fuer(&w.join("src"), true), Some(Zustand::Geaendert));
        assert_eq!(s.fuer(&w.join("docs"), true), Some(Zustand::Geaendert));
        assert_eq!(s.fuer(w, true), Some(Zustand::Konflikt));
        assert_eq!(s.fuer(&w.join("build/a/b.o"), false), Some(Zustand::Unverfolgt));
        assert_eq!(s.fuer(&w.join("target"), true), Some(Zustand::Ignoriert));
        assert_eq!(s.fuer(&w.join("src/main.rs"), false), None);
        assert_eq!(s.fuer(&w.join("leer"), true), None);
        // „src“ ist nicht „src2“
        assert_eq!(s.fuer(&w.join("sr"), true), None);
    }

    #[test]
    fn echtes_repo() {
        if !crate::programme::ausfuehrbar("git") {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let w = t.path();
        let git = |args: &[&str]| {
            Command::new("git").arg("-C").arg(w).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap()
        };
        git(&["init", "-q", "-b", "haupt"]);
        std::fs::write(w.join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(w.join("a.txt"), "1").unwrap();
        std::fs::create_dir(w.join("unter")).unwrap();
        std::fs::write(w.join("unter/b.txt"), "2").unwrap();
        std::fs::write(w.join("x.log"), "").unwrap();
        git(&["add", "a.txt"]);
        assert_eq!(wurzel(&w.join("unter")).as_deref(), Some(w));
        let Auskunft::Stand(s) = fragen(w, None) else { panic!("ein frisches Repository ist harmlos") };
        assert_eq!(s.zweig, "haupt");
        assert_eq!(s.fuer(&w.join("a.txt"), false), Some(Zustand::Neu));
        assert_eq!(s.fuer(&w.join("unter"), true), Some(Zustand::Unverfolgt));
        assert_eq!(s.fuer(&w.join("unter/b.txt"), false), Some(Zustand::Unverfolgt));
        assert_eq!(s.fuer(&w.join("x.log"), false), Some(Zustand::Ignoriert));
    }

    /// Führt git für die Tests aus, ohne die Einstellungen des Benutzers
    fn g(w: &Path, args: &[&str]) {
        let s = Command::new("git").arg("-C").arg(w).args(["-c", "user.name=T", "-c", "user.email=t@example.org"]).args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().unwrap();
        assert!(s.success(), "git {args:?}");
    }

    /// Ein Repository mit einer festgehaltenen Datei, die danach anders aussieht (git muss sie neu ansehen)
    fn repo(w: &Path) {
        std::fs::create_dir_all(w).unwrap();
        g(w, &["init", "-q", "-b", "haupt"]);
        std::fs::write(w.join("a.txt"), "1\n").unwrap();
        g(w, &["add", "."]);
        g(w, &["commit", "-qm", "x"]);
        std::fs::write(w.join("a.txt"), "2\n").unwrap();
    }

    fn anhaengen(datei: PathBuf, text: &str) {
        use std::io::Write;
        std::fs::File::options().append(true).create(true).open(datei).unwrap().write_all(text.as_bytes()).unwrap();
    }

    /// Wege, auf denen ein mitgebrachtes Repository beim Status einen Befehl startet. Jeder Weg wird erst mit dem
    /// gewöhnlichen `git status` geprüft (der Befehl läuft wirklich), dann mit `fragen`: nichts läuft.
    #[test]
    fn fremde_repositorys_starten_nichts() {
        if !crate::programme::ausfuehrbar("git") {
            return;
        }
        type Vergiften = fn(&Path, &str);
        let wege: [(&str, Vergiften); 9] = [
            ("fsmonitor", |w, b| g(w, &["config", "core.fsmonitor", b])),
            ("filter clean", |w, b| {
                std::fs::write(w.join(".gitattributes"), "* filter=x\n").unwrap();
                g(w, &["config", "filter.x.clean", &format!("{b}; cat")]);
            }),
            ("filter process", |w, b| {
                std::fs::write(w.join(".git/info/attributes"), "* filter=x\n").unwrap();
                g(w, &["config", "filter.x.process", b]);
            }),
            ("include", |w, b| {
                std::fs::write(w.join("harmlos.txt"), format!("[core]\n\tfsmonitor = \"{b}\"\n")).unwrap();
                g(w, &["config", "include.path", "../harmlos.txt"]);
            }),
            ("includeIf", |w, b| {
                std::fs::write(w.join("harmlos.txt"), format!("[core]\n\tfsmonitor = \"{b}\"\n")).unwrap();
                g(w, &["config", "includeIf.onbranch:haupt.path", "../harmlos.txt"]);
            }),
            ("config.worktree", |w, b| {
                g(w, &["config", "extensions.worktreeConfig", "true"]);
                std::fs::write(w.join(".git/config.worktree"), format!("[core]\n\tfsmonitor = \"{b}\"\n")).unwrap();
            }),
            ("Großschreibung", |w, b| anhaengen(w.join(".git/config"), &format!("[CORE]\n\tFsMonitor = \"{b}\"\n"))),
            (".git als Datei", |w, b| {
                g(w, &["config", "core.fsmonitor", b]);
                std::fs::rename(w.join(".git"), w.join("daten")).unwrap();
                std::fs::write(w.join(".git"), "gitdir: daten\n").unwrap();
            }),
            ("Nachladen fehlender Objekte", |w, b| {
                let quelle = w.join("../quelle");
                repo(&quelle);
                g(w, &["config", "extensions.partialClone", "o"]);
                g(w, &["config", "core.repositoryformatversion", "1"]);
                g(w, &["config", "remote.o.url", "../quelle"]);
                g(w, &["config", "remote.o.uploadpack", &format!("{b}; git-upload-pack")]);
                // Der festgehaltene Ordner (Tree) fehlt: der Vergleich mit HEAD braucht ihn
                let aus = Command::new("git").arg("-C").arg(w).args(["rev-parse", "HEAD^{tree}"]).output().unwrap();
                let id = String::from_utf8(aus.stdout).unwrap();
                std::fs::remove_file(w.join(".git/objects").join(&id[..2]).join(id[2..].trim())).unwrap();
            }),
        ];
        for (name, vergiften) in wege {
            let t = tempfile::tempdir().unwrap();
            let (w, beweis) = (t.path().join("r"), t.path().join("beweis"));
            repo(&w);
            vergiften(&w, &format!("touch {}", beweis.display()));
            let _ = std::fs::remove_file(&beweis);

            let a = fragen(&w, None);
            assert!(matches!(a, Auskunft::Fraglich(_)), "{name}: {a:?}");
            assert!(!beweis.exists(), "{name}: Befehl lief");
            // Der Riegel darunter: kein Nachladen, kein fsmonitor, auch wenn jemand dem Ordner vertraut
            if !name.starts_with("filter") {
                status(&w);
                assert!(!beweis.exists(), "{name}: Befehl lief trotz der Schalter");
            }
            let _ = Command::new("git").arg("-C").arg(&w).arg("status").output();
            assert!(beweis.exists(), "{name}: der Weg taugt nicht als Probe");
        }
    }

    #[test]
    fn submodule_und_innere_repositorys_starten_nichts() {
        if !crate::programme::ausfuehrbar("git") {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let (w, beweis) = (t.path().join("r"), t.path().join("beweis"));
        repo(&w);
        // Als Submodul verzeichnet (gitlink im Index), mit eigenen bösen Einstellungen
        repo(&w.join("sub"));
        g(&w, &["add", "sub"]);
        g(&w, &["commit", "-qm", "sub"]);
        g(&w.join("sub"), &["config", "core.fsmonitor", &format!("touch {}", beweis.display())]);
        // Ein Filter dazu: den Schalter gegen fsmonitor erbt auch das git im Submodul, dagegen gibt es keinen
        g(&w.join("sub"), &["config", "filter.x.clean", &format!("touch {}; cat", beweis.display())]);
        std::fs::write(w.join("sub/.git/info/attributes"), "* filter=x\n").unwrap();
        // Und eines, das nur daneben liegt
        repo(&w.join("lose"));
        g(&w.join("lose"), &["config", "core.fsmonitor", &format!("touch {}", beweis.display())]);
        let _ = std::fs::remove_file(&beweis);
        let Auskunft::Stand(s) = fragen(&w, None) else { panic!("außen harmlos") };
        assert_eq!(s.fuer(&w.join("a.txt"), false), Some(Zustand::Geaendert));
        assert!(!beweis.exists());
        // Wer hineingeht, bekommt die Einstellungen des inneren zu spüren
        assert_eq!(fragen(&w.join("sub"), None), Auskunft::Fraglich(vec!["core.fsmonitor".into(), "filter.….clean".into()]));
        assert!(!beweis.exists());
        let _ = Command::new("git").arg("-C").arg(&w).arg("status").output();
        assert!(beweis.exists(), "der Weg taugt nicht als Probe");
    }

    /// Beides startet beim Status nichts, sagt aber, dass das Repository mehr will als verwaltet zu werden:
    /// `core.worktree` ließe git einen anderen Ordner lesen, `diff.*.textconv` ist ein Befehl für den Vergleich
    #[test]
    fn umgelenkter_ordner_und_textconv_sind_fraglich() {
        if !crate::programme::ausfuehrbar("git") {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let (w, fremd) = (t.path().join("r"), t.path().join("fremd"));
        repo(&w);
        std::fs::create_dir(&fremd).unwrap();
        std::fs::write(fremd.join("geheim.txt"), "").unwrap();
        g(&w, &["config", "core.worktree", fremd.to_str().unwrap()]);
        assert_eq!(fragen(&w, None), Auskunft::Fraglich(vec!["core.worktree".into()]));
        let aus = Command::new("git").arg("-C").arg(&w).args(["status", "--porcelain"]).output().unwrap();
        assert!(String::from_utf8_lossy(&aus.stdout).contains("geheim.txt"), "der Weg taugt nicht als Probe");
        g(&w, &["config", "--unset", "core.worktree"]);
        g(&w, &["config", "diff.x.textconv", "cat"]);
        assert_eq!(fragen(&w, None), Auskunft::Fraglich(vec!["diff.….textconv".into()]));
    }

    #[test]
    fn vertrauen_gilt_fuer_pfad_und_einstellungen() {
        if !crate::programme::ausfuehrbar("git") {
            return;
        }
        let t = tempfile::tempdir().unwrap();
        let (w, datei) = (t.path().join("r"), t.path().join("konfig/git-vertraut.json"));
        repo(&w);
        std::fs::write(w.join("mehr"), "[diff \"x\"]\n\ttextconv = cat\n").unwrap();
        g(&w, &["config", "filter.böses <b>Zeug</b>.clean", "cat"]);
        g(&w, &["config", "include.path", "../mehr"]);
        let fraglich = Auskunft::Fraglich(vec!["filter.….clean".into(), "include.path".into()]);
        assert_eq!(fragen(&w, Some(&datei)), fraglich);
        vertrauen(&w, &datei).unwrap();
        assert!(matches!(fragen(&w, Some(&datei)), Auskunft::Stand(_)));
        assert_eq!(fragen(&w, None), fraglich);
        // Anderer Wert, auch in einer eingebundenen Datei: wieder fragen
        std::fs::write(w.join("mehr"), "[diff \"x\"]\n\ttextconv = cat -A\n").unwrap();
        assert_eq!(fragen(&w, Some(&datei)), fraglich);
        vertrauen(&w, &datei).unwrap();
        g(&w, &["config", "filter.böses <b>Zeug</b>.clean", "tac"]);
        assert_eq!(fragen(&w, Some(&datei)), fraglich);
        vertrauen(&w, &datei).unwrap();
        // Derselbe Inhalt an einem anderen Ort
        let w2 = t.path().join("r2");
        std::fs::rename(&w, &w2).unwrap();
        assert!(matches!(fragen(&w2, Some(&datei)), Auskunft::Fraglich(_)));
    }

    #[test]
    fn uebliche_einstellungen_sind_harmlos() {
        for s in ["core.filemode", "remote.origin.url", "remote.a.b.fetch", "branch.main.merge", "branch.x.vscode-merge-base",
            "user.email", "submodule.x.url", "core.hookspath"]
        {
            assert!(harmlos(s), "{s}");
        }
        for s in ["core.fsmonitor", "core.worktree", "core.sshcommand", "core.pager", "core.attributesfile", "include.path",
            "includeif.x.path", "filter.x.clean", "filter.url", "remote.x.uploadpack", "remote.x.vcs", "remote.x.promisor",
            "remote.url", "extensions.partialclone", "submodule.x.update", "diff.x.textconv", "diff.x.command", "merge.x.driver",
            "alias.status", "lfs.extension.x.clean", "gpg.program", "credential.helper", "corexfilemode"]
        {
            assert!(!harmlos(s), "{s}");
        }
    }
}
