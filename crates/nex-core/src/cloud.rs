//! Die Ordner der Cloud-Dienste für die Seitenleiste (wie im Explorer unter Windows): was die Programme dieses Kontos
//! selbst als Abgleichsordner eingetragen haben, dazu eingehängte Cloud-Laufwerke (rclone, pCloud, Google Drive über
//! FUSE). Nichts ist fest eingetragen; gelesen wird nur, was es auf diesem System gibt, und nur Ordner, die da sind.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wolke {
    /// Wie es in der Seitenleiste heißt: der Dienst, bei mehreren desselben Dienstes mit dem Ordnernamen
    pub name: String,
    pub dienst: &'static str,
    pub pfad: PathBuf,
}

/// Alle gefundenen Ordner, jeder nur einmal, in der Reihenfolge der Dienste
pub fn ordner(heim: &Path) -> Vec<Wolke> {
    let konfig = dirs::config_dir().unwrap_or_else(|| heim.join(".config"));
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let laufwerke = eingehaengt(&mounts);
    let mut roh: Vec<(&'static str, PathBuf)> = Vec::new();
    roh.extend(qt_clients(&konfig));
    roh.extend(synology(heim).into_iter().map(|p| ("Synology Drive", p)));
    roh.extend(dropbox(heim).into_iter().map(|p| ("Dropbox", p)));
    roh.extend(onedrive(&konfig, heim).into_iter().map(|p| ("OneDrive", p)));
    roh.extend(insync(heim).into_iter().map(|p| ("Insync", p)));
    if heim.join(".local/share/data/Mega Limited/MEGAsync").is_dir() {
        roh.push(("MEGA", heim.join("MEGA")));
    }
    if heim.join(".ccnet").is_dir() {
        roh.push(("Seafile", heim.join("Seafile")));
    }
    // Was eingehängt ist, ist ein Ordner. Nachsehen hielte die Seitenleiste an, wenn der Dienst gerade nicht antwortet.
    let da = |p: &Path| laufwerke.iter().any(|(_, l)| p.starts_with(l)) || p.is_dir();
    roh.extend(laufwerke.iter().cloned());
    zusammenstellen(roh, da)
}

/// Nur vorhandene Ordner, jeder einmal; gibt es einen Dienst mehrmals, kommt der Ordnername dazu
fn zusammenstellen(roh: Vec<(&'static str, PathBuf)>, da: impl Fn(&Path) -> bool) -> Vec<Wolke> {
    let mut gesehen: Vec<PathBuf> = Vec::new();
    let mut liste: Vec<(&'static str, PathBuf)> = Vec::new();
    for (dienst, pfad) in roh {
        let pfad = PathBuf::from(pfad.to_string_lossy().trim_end_matches('/'));
        if pfad.as_os_str().is_empty() || !pfad.is_absolute() || !da(&pfad) || gesehen.contains(&pfad) {
            continue;
        }
        gesehen.push(pfad.clone());
        liste.push((dienst, pfad));
    }
    liste
        .iter()
        .map(|(dienst, pfad)| {
            let mehrere = liste.iter().filter(|(d, _)| d == dienst).count() > 1;
            let ordnername = pfad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let name = if *dienst == "rclone" || *dienst == "Insync" {
                // Hier sagt der Ordner, welche Cloud es ist („gdrive“, „anna@example.com“)
                ordnername
            } else if mehrere && ordnername != *dienst {
                format!("{dienst} ({ordnername})")
            } else {
                dienst.to_string()
            };
            Wolke { name, dienst, pfad: pfad.clone() }
        })
        .collect()
}

/// Nextcloud, ownCloud und OpenCloud schreiben ihre Ordner gleich: `0\Folders\1\localPath=/home/…/Nextcloud/`
fn qt_clients(konfig: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut aus = Vec::new();
    for (dienst, datei) in [
        ("Nextcloud", "Nextcloud/nextcloud.cfg"),
        ("ownCloud", "ownCloud/owncloud.cfg"),
        ("OpenCloud", "OpenCloud/opencloud.cfg"),
    ] {
        let Ok(text) = std::fs::read_to_string(konfig.join(datei)) else { continue };
        aus.extend(lokale_pfade(&text).into_iter().map(|p| (dienst, p)));
    }
    aus
}

fn lokale_pfade(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|z| {
            let (schluessel, wert) = z.split_once('=')?;
            (schluessel.trim().ends_with("\\localPath") || schluessel.trim().ends_with("/localPath"))
                .then(|| PathBuf::from(wert.trim()))
        })
        .collect()
}

/// Synology Drive Client: die Abgleichsordner stehen in seiner Datenbank (über `sqlite3`, nur lesend)
fn synology(heim: &Path) -> Vec<PathBuf> {
    let db = heim.join(".SynologyDrive/data/db/sys.sqlite");
    if !db.is_file() {
        return Vec::new();
    }
    let Ok(aus) = Command::new("sqlite3")
        .args(["-readonly", "-noheader", "-batch"])
        .arg(&db)
        .arg("select sync_folder from session_table")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&aus.stdout).lines().map(|z| PathBuf::from(z.trim())).collect()
}

/// Dropbox: `~/.dropbox/info.json` nennt den Ordner je Konto (privat, geschäftlich)
fn dropbox(heim: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(heim.join(".dropbox/info.json")) else { return Vec::new() };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let mut aus = Vec::new();
    for konto in ["personal", "business"] {
        if let Some(p) = json.get(konto).and_then(|k| k.get("path")).and_then(|p| p.as_str()) {
            aus.push(PathBuf::from(p));
        }
    }
    aus
}

/// OneDrive (Programm „onedrive“): `sync_dir` in `~/.config/onedrive*/config`, ab Werk `~/OneDrive`
fn onedrive(konfig: &Path, heim: &Path) -> Vec<PathBuf> {
    let Ok(eintraege) = std::fs::read_dir(konfig) else { return Vec::new() };
    let mut aus = Vec::new();
    for e in eintraege.flatten() {
        if !e.file_name().to_string_lossy().starts_with("onedrive") || !e.path().is_dir() {
            continue;
        }
        let text = std::fs::read_to_string(e.path().join("config")).unwrap_or_default();
        let ordner = text
            .lines()
            .filter(|z| !z.trim_start().starts_with('#'))
            .find_map(|z| {
                let (k, v) = z.split_once('=')?;
                (k.trim() == "sync_dir").then(|| v.trim().trim_matches('"').to_string())
            })
            .unwrap_or_else(|| "~/OneDrive".into());
        aus.push(match ordner.strip_prefix("~/") {
            Some(rest) => heim.join(rest),
            None => PathBuf::from(ordner),
        });
    }
    aus
}

/// Insync legt je Konto einen Ordner unter `~/Insync` an
fn insync(heim: &Path) -> Vec<PathBuf> {
    let Ok(eintraege) = std::fs::read_dir(heim.join("Insync")) else { return Vec::new() };
    let mut aus: Vec<PathBuf> =
        eintraege.flatten().map(|e| e.path()).filter(|p| p.is_dir() && !versteckt(p)).collect();
    aus.sort();
    aus
}

fn versteckt(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Eingehängte Cloud-Laufwerke aus `/proc/self/mounts` (Felder durch Leerzeichen, darin `\040` für ein Leerzeichen)
fn eingehaengt(mounts: &str) -> Vec<(&'static str, PathBuf)> {
    mounts
        .lines()
        .filter_map(|z| {
            let mut felder = z.split(' ');
            let _geraet = felder.next()?;
            let ort = felder.next()?;
            let art = felder.next()?;
            let dienst = match art {
                "fuse.rclone" => "rclone",
                "fuse.pCloud" | "fuse.pcloud" => "pCloud",
                "fuse.google-drive-ocamlfuse" => "Google Drive",
                "fuse.onedriver" => "OneDrive",
                _ => return None,
            };
            Some((dienst, PathBuf::from(ort.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\"))))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn pfade_aus_den_einstellungen_der_dienste() {
        let cfg = "[Accounts]\n0\\url=https://cloud.example.org\n0\\Folders\\1\\localPath=/home/a/Nextcloud/\n\
                   0\\Folders\\1\\targetPath=/\n1\\FoldersWithPlaceholders\\3\\localPath=/home/a/Arbeit/\n";
        assert_eq!(lokale_pfade(cfg), [PathBuf::from("/home/a/Nextcloud/"), PathBuf::from("/home/a/Arbeit/")]);
        let mounts = "sysfs /sys sysfs rw 0 0\ngdrive: /home/a/Google\\040Drive fuse.rclone rw 0 0\n\
                      pcloud /home/a/pCloudDrive fuse.pCloud rw 0 0\n/dev/x /mnt ext4 rw 0 0\n";
        assert_eq!(
            eingehaengt(mounts),
            [("rclone", PathBuf::from("/home/a/Google Drive")), ("pCloud", PathBuf::from("/home/a/pCloudDrive"))]
        );
    }

    #[test]
    fn nur_vorhandene_jeder_einmal_und_mehrere_mit_namen() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        for d in ["Nextcloud", "Arbeit", "Dropbox", "Insync/ich@example.org", "Insync/.cache", "gdrive"] {
            fs::create_dir_all(h.join(d)).unwrap();
        }
        // Dropbox mit eigener Datei, OneDrive ohne Ordner (zählt nicht), zweimal derselbe Ordner
        fs::create_dir_all(h.join(".dropbox")).unwrap();
        fs::write(h.join(".dropbox/info.json"), format!(r#"{{"personal":{{"path":"{}"}}}}"#, h.join("Dropbox").display()))
            .unwrap();
        let roh = vec![
            ("Nextcloud", h.join("Nextcloud/")),
            ("Nextcloud", h.join("Arbeit")),
            ("Nextcloud", h.join("Nextcloud")),
            ("OneDrive", h.join("OneDrive")),
            ("rclone", h.join("gdrive")),
        ];
        let mut roh = roh;
        roh.extend(dropbox(h).into_iter().map(|p| ("Dropbox", p)));
        roh.extend(insync(h).into_iter().map(|p| ("Insync", p)));
        let namen: Vec<String> = zusammenstellen(roh, Path::is_dir).into_iter().map(|w| w.name).collect();
        assert_eq!(namen, ["Nextcloud", "Nextcloud (Arbeit)", "gdrive", "Dropbox", "ich@example.org"]);
    }

    #[test]
    fn onedrive_mit_und_ohne_eigenen_ordner() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let k = h.join(".config");
        fs::create_dir_all(k.join("onedrive")).unwrap();
        fs::create_dir_all(k.join("onedrive-firma")).unwrap();
        fs::write(k.join("onedrive-firma/config"), "# sync_dir = \"~/alt\"\nsync_dir = \"~/Firma OneDrive\"\n").unwrap();
        let mut pfade = onedrive(&k, h);
        pfade.sort();
        assert_eq!(pfade, [h.join("Firma OneDrive"), h.join("OneDrive")]);
    }
}
