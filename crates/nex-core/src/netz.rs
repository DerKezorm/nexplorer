//! Netzlaufwerke (Stufe 3). nexplorer spricht SMB, SFTP und WebDAV nicht selbst, sondern lässt sie von kio-fuse als
//! gewöhnliche Ordner einhängen (wie Dolphin, wenn es Dateien an andere Programme gibt). Dadurch gilt alles, was mit
//! Pfaden geht (Kopieren, Rückgängig, Schnellansicht), auch dort.
//!
//! Was hier steht, berührt das Netz nie selbst: Adressen bauen und lesen, vorhersagen, wo kio-fuse eine Adresse
//! einhängt, erkennen, ob ein Pfad im Netz liegt (nur nach dem Text und `/proc/self/mounts`), Funde aus Avahi lesen.
//! Ein Pfad im Netz kann bei einem hängenden Server minutenlang blockieren; anfassen darf ihn nur ein eigener Thread.

use std::path::{Path, PathBuf};

use url::Url;

use crate::{t, tf};

/// Die Protokolle, die nexplorer einhängen kann
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    Smb,
    Sftp,
    Webdav,
    Webdavs,
}

impl Art {
    pub const ALLE: [Art; 4] = [Art::Smb, Art::Sftp, Art::Webdav, Art::Webdavs];

    /// Schema der Adresse, so wie KIO es versteht
    pub fn schema(self) -> &'static str {
        match self {
            Art::Smb => "smb",
            Art::Sftp => "sftp",
            Art::Webdav => "webdav",
            Art::Webdavs => "webdavs",
        }
    }

    pub fn aus_schema(schema: &str) -> Option<Art> {
        match schema.to_ascii_lowercase().as_str() {
            "smb" | "cifs" => Some(Art::Smb),
            "sftp" | "ssh" => Some(Art::Sftp),
            "webdav" | "dav" | "http" => Some(Art::Webdav),
            "webdavs" | "davs" | "https" => Some(Art::Webdavs),
            _ => None,
        }
    }

    pub fn standardport(self) -> u16 {
        match self {
            Art::Smb => 445,
            Art::Sftp => 22,
            Art::Webdav => 80,
            Art::Webdavs => 443,
        }
    }
}

/// Eine eingerichtete Verbindung. Das Passwort steht nie hier, sondern im Schlüsselbund.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verbindung {
    pub id: String,
    pub name: String,
    pub art: Art,
    pub server: String,
    /// Nur wenn abweichend vom Standard des Protokolls
    pub port: Option<u16>,
    /// Freigabe und Ordner darin (SMB: `Freigabe/Unterordner`), ohne führenden Schrägstrich
    pub ordner: String,
    pub benutzer: String,
    /// Hardware-Adresse zum Aufwecken (`wecken`), beim Verbinden gemerkt; leer: unbekannt
    pub mac: String,
}

impl Verbindung {
    /// Prüft die Angaben und räumt sie auf. Fehlertext für die Oberfläche, wenn etwas nicht passt.
    pub fn bereinigt(mut self) -> Result<Verbindung, String> {
        self.server = self.server.trim().trim_end_matches('/').to_string();
        self.ordner = self.ordner.trim().trim_matches('/').to_string();
        self.benutzer = self.benutzer.trim().to_string();
        self.name = self.name.trim().to_string();
        if self.server.is_empty() {
            return Err(t!("Bitte einen Server angeben.").into());
        }
        if self.server.contains(['/', '@', ' ']) || self.server.contains("://") {
            return Err(t!("Der Server ist nur der Name oder die IP-Adresse, ohne / und @.").into());
        }
        if self.art == Art::Smb && self.ordner.is_empty() {
            return Err(t!("Bei SMB gehört der Name der Freigabe dazu.").into());
        }
        if self.port == Some(self.art.standardport()) {
            self.port = None;
        }
        if self.name.is_empty() {
            self.name = self.vorschlag_name();
        }
        self.adresse().ok_or_else(|| t!("Diese Angaben ergeben keine gültige Adresse.").to_string())?;
        Ok(self)
    }

    /// Ein Name, wenn keiner angegeben ist: letzter Ordner, sonst der Server
    pub fn vorschlag_name(&self) -> String {
        let letzter = self.ordner.trim_matches('/').rsplit('/').next().unwrap_or("");
        if letzter.is_empty() {
            self.server.clone()
        } else {
            tf!("{letzter} auf {}", self.server, letzter)
        }
    }

    /// Die Adresse ohne Passwort, z. B. `smb://anna@nas/Fotos`
    pub fn adresse(&self) -> Option<Url> {
        let mut url = Url::parse(&format!("{}://{}/", self.art.schema(), self.server)).ok()?;
        if !self.benutzer.is_empty() {
            url.set_username(&self.benutzer).ok()?;
        }
        url.set_port(self.port).ok()?;
        if !self.ordner.is_empty() {
            // Jeder Teil einzeln, damit Leerzeichen und Umlaute richtig kodiert werden
            url.path_segments_mut().ok()?.pop_if_empty().extend(self.ordner.split('/').filter(|t| !t.is_empty()));
        }
        Some(url)
    }

    /// Die Adresse für kio-fuse, auf Wunsch mit Passwort. Geht nur an kio-fuse, nie in Protokolle oder Meldungen.
    pub fn adresse_zum_einhaengen(&self, passwort: Option<&str>) -> Option<String> {
        let mut url = self.adresse()?;
        if let Some(pw) = passwort.filter(|p| !p.is_empty()) {
            url.set_password(Some(pw)).ok()?;
        }
        Some(url.to_string())
    }

    /// Wo kio-fuse diese Verbindung einhängt, wenn es unter `wurzel` läuft:
    /// `<wurzel>/<schema>/<benutzer@server:port>/<ordner>`
    pub fn lokal(&self, wurzel: &Path) -> PathBuf {
        let mut herkunft = String::new();
        if !self.benutzer.is_empty() {
            herkunft.push_str(&self.benutzer);
            herkunft.push('@');
        }
        herkunft.push_str(&self.server.to_lowercase());
        if let Some(p) = self.port {
            herkunft.push_str(&format!(":{p}"));
        }
        let mut pfad = wurzel.join(self.art.schema()).join(herkunft);
        for teil in self.ordner.split('/').filter(|t| !t.is_empty()) {
            pfad.push(teil);
        }
        pfad
    }

    /// Liest eine eingefügte Adresse wie `smb://anna@nas/Fotos` oder `sftp://server:2222/home`
    pub fn aus_adresse(text: &str) -> Option<Verbindung> {
        let url = Url::parse(text.trim()).ok()?;
        let art = Art::aus_schema(url.scheme())?;
        let server = url.host_str()?.to_string();
        let ordner = url
            .path_segments()
            .map(|s| {
                s.filter(|t| !t.is_empty())
                    .map(|t| percent_encoding::percent_decode_str(t).decode_utf8_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default();
        let benutzer = percent_encoding::percent_decode_str(url.username()).decode_utf8_lossy().into_owned();
        let v = Verbindung {
            id: String::new(),
            name: String::new(),
            art,
            server,
            port: url.port().filter(|&p| p != art.standardport()),
            ordner,
            benutzer,
            mac: String::new(),
        };
        Some(Verbindung { name: v.vorschlag_name(), ..v })
    }
}

/// Eine Zeile aus `/proc/self/mounts`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Einhaengung {
    pub quelle: String,
    pub ziel: PathBuf,
    pub typ: String,
}

/// Netzlaufwerke, die jemand eingehängt hat (fstab, systemd, sshfs, rclone …)
fn netztyp(typ: &str) -> bool {
    matches!(
        typ,
        "cifs" | "smb3" | "smbfs" | "nfs" | "nfs4" | "davfs" | "9p" | "afs" | "ceph" | "glusterfs"
            | "fuse.sshfs" | "fuse.rclone" | "fuse.s3fs" | "fuse.curlftpfs" | "fuse.davfs2"
            | "fuse.pCloud" | "fuse.pcloud" | "fuse.google-drive-ocamlfuse" | "fuse.onedriver"
    )
}

/// Dazu die Sammelstellen von kio-fuse und GVfs: Netz, aber kein einzelnes Laufwerk
fn kann_haengen(typ: &str) -> bool {
    netztyp(typ) || matches!(typ, "fuse.kio-fuse" | "fuse.kio-fuse-verweis" | "fuse.gvfsd-fuse")
}

/// `/proc/self/mounts` lesen; Leerzeichen und Sonderzeichen stehen dort als `\040` usw.
pub fn einhaengungen_lesen(text: &str) -> Vec<Einhaengung> {
    text.lines()
        .filter_map(|z| {
            let mut t = z.split(' ');
            let quelle = entschluesseln(t.next()?);
            let ziel = PathBuf::from(entschluesseln(t.next()?));
            let typ = t.next()?.to_string();
            Some(Einhaengung { quelle, ziel, typ })
        })
        .collect()
}

fn entschluesseln(s: &str) -> String {
    let b = s.as_bytes();
    let mut aus = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            aus.push(((b[i + 1] - b'0') << 6) | ((b[i + 2] - b'0') << 3) | (b[i + 3] - b'0'));
            i += 4;
        } else {
            aus.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&aus).into_owned()
}

pub(crate) fn einhaengungen() -> Vec<Einhaengung> {
    let mut liste = std::fs::read_to_string("/proc/self/mounts").map(|t| einhaengungen_lesen(&t)).unwrap_or_default();
    // Verweise auf iPhones und iPads führen zu kio-fuse, stehen hier aber nicht
    if let Some(ziel) = crate::apfel::ablage() {
        liste.push(Einhaengung { quelle: "apfel".into(), ziel, typ: "fuse.kio-fuse-verweis".into() });
    }
    // Zum Ausprobieren ohne Server: Dieser Ordner gilt als Netzlaufwerk
    if let Some(ziel) = std::env::var_os("NEXPLORER_ALS_NETZ") {
        liste.push(Einhaengung { quelle: "probe".into(), ziel: ziel.into(), typ: "fuse.sshfs".into() });
    }
    liste
}

/// Der Einhängepunkt des Netzlaufwerks, in dem `pfad` liegt (bei kio-fuse die Sammelstelle)
pub fn einhaengepunkt(pfad: &Path) -> Option<PathBuf> {
    let passt = |e: &Einhaengung| kann_haengen(&e.typ) && pfad.starts_with(&e.ziel);
    einhaengungen().into_iter().filter(passt).map(|e| e.ziel).max_by_key(|z| z.components().count())
}

/// Wo kio-fuse seine Einhängungen ablegt, wenn es läuft
pub fn kio_fuse_wurzel_in(liste: &[Einhaengung]) -> Option<PathBuf> {
    liste.iter().find(|e| e.typ == "fuse.kio-fuse").map(|e| e.ziel.clone())
}

pub fn kio_fuse_wurzel() -> Option<PathBuf> {
    kio_fuse_wurzel_in(&einhaengungen())
}

/// Das kio-fuse, unter dem `pfad` liegt. Es können mehrere laufen (nach einem Absturz, in einer zweiten Sitzung).
fn kio_fuse_ueber_in(pfad: &Path, liste: &[Einhaengung]) -> Option<PathBuf> {
    liste.iter().find(|e| e.typ == "fuse.kio-fuse" && pfad.starts_with(&e.ziel)).map(|e| e.ziel.clone())
}

pub fn kio_fuse_ueber(pfad: &Path) -> Option<PathBuf> {
    kio_fuse_ueber_in(pfad, &einhaengungen())
}

/// Netzlaufwerke, die das System selbst eingehängt hat (fstab, systemd, sshfs, rclone …)
pub fn system_laufwerke_in(liste: &[Einhaengung]) -> Vec<Einhaengung> {
    liste.iter().filter(|e| netztyp(&e.typ)).cloned().collect()
}

pub fn system_laufwerke() -> Vec<Einhaengung> {
    system_laufwerke_in(&einhaengungen())
}

/// Liegt `pfad` im Netz? Nur nach dem Text des Pfads; fasst ihn selbst nicht an.
pub fn ist_netz_in(pfad: &Path, liste: &[Einhaengung]) -> bool {
    liste.iter().any(|e| kann_haengen(&e.typ) && pfad.starts_with(&e.ziel))
}

pub fn ist_netz(pfad: &Path) -> bool {
    ist_netz_in(pfad, &einhaengungen())
}

/// Lässt sich dort ein Stück einer Datei lesen, ohne dass die ganze über die Leitung geht? kio-fuse holt bei WebDAV
/// immer die ganze Datei, Cloud-Laufwerke laden sie oft erst herunter.
fn stueckweise_in(pfad: &Path, liste: &[Einhaengung]) -> bool {
    let passt = |e: &&Einhaengung| kann_haengen(&e.typ) && pfad.starts_with(&e.ziel);
    let Some(e) = liste.iter().filter(passt).max_by_key(|e| e.ziel.components().count()) else { return false };
    let darunter = pfad.strip_prefix(&e.ziel).ok().and_then(|p| p.iter().next()).and_then(|t| t.to_str()).unwrap_or("");
    match e.typ.as_str() {
        "fuse.kio-fuse" => matches!(darunter, "smb" | "sftp"),
        "fuse.gvfsd-fuse" => darunter.starts_with("smb-share:") || darunter.starts_with("sftp:"),
        typ => matches!(
            typ,
            "cifs" | "smb3" | "smbfs" | "nfs" | "nfs4" | "9p" | "afs" | "ceph" | "glusterfs" | "fuse.sshfs" | "fuse.rclone"
        ),
    }
}

pub fn stueckweise(pfad: &Path) -> bool {
    stueckweise_in(pfad, &einhaengungen())
}

/// Schema, Herkunft (`anna@nas:445`) und Pfad einer Datei unter kio-fuse. Der Einhängepunkt heißt nach jeder Anmeldung
/// anders, die Adresse bleibt; unter ihr merken sich auch andere KDE-Programme ihre Vorschaubilder.
fn herkunft_in(pfad: &Path, liste: &[Einhaengung]) -> Option<(String, String, String)> {
    let rest = pfad.strip_prefix(kio_fuse_wurzel_in(liste)?).ok()?.to_str()?;
    let (schema, rest) = rest.split_once('/')?;
    let (herkunft, ort) = rest.split_once('/')?;
    Some((schema.into(), herkunft.into(), format!("/{ort}")))
}

pub fn herkunft(pfad: &Path) -> Option<(String, String, String)> {
    herkunft_in(pfad, &einhaengungen())
}

/// Die eingerichtete Verbindung, zu der ein Pfad unter kio-fuse gehört (bei verschachtelten die genauere). Fasst ihn
/// nicht an.
pub fn verbindung_zu<'a>(pfad: &Path, wurzel: &Path, verbindungen: &'a [Verbindung]) -> Option<&'a Verbindung> {
    let passend = verbindungen.iter().map(|v| (v.lokal(wurzel), v)).filter(|(ort, _)| pfad.starts_with(ort));
    passend.max_by_key(|(ort, _)| ort.components().count()).map(|(_, v)| v)
}

/// Ein Gerät, das sich im Netz meldet (mDNS über Avahi)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fund {
    pub name: String,
    pub art: Art,
    pub server: String,
    pub port: Option<u16>,
    pub ordner: String,
}

/// Die Dienstarten, nach denen gesucht wird
pub const DIENSTE: [&str; 4] = ["_smb._tcp", "_sftp-ssh._tcp", "_webdav._tcp", "_webdavs._tcp"];

/// Liest die Ausgabe von `avahi-browse -ptr <dienst>` (aufgelöste Zeilen beginnen mit `=`). Doppelte (IPv4 und
/// IPv6, mehrere Netzwerkkarten) fallen weg.
pub fn funde_lesen(text: &str) -> Vec<Fund> {
    let mut funde: Vec<Fund> = Vec::new();
    for zeile in text.lines() {
        let t: Vec<&str> = zeile.split(';').collect();
        if t.len() < 9 || t[0] != "=" {
            continue;
        }
        let art = match t[4] {
            "_smb._tcp" => Art::Smb,
            "_sftp-ssh._tcp" => Art::Sftp,
            "_webdav._tcp" => Art::Webdav,
            "_webdavs._tcp" => Art::Webdavs,
            _ => continue,
        };
        let server = t[6].trim_end_matches('.').to_string();
        let port = t[8].parse::<u16>().ok().filter(|&p| p != art.standardport());
        // TXT-Einträge stehen in Anführungszeichen; bei WebDAV kann `path=` den Ordner nennen
        let ordner = t
            .get(9)
            .map(|txt| {
                txt.split("\" \"")
                    .map(|e| e.trim_matches('"'))
                    .find_map(|e| e.strip_prefix("path="))
                    .unwrap_or("")
                    .trim_matches('/')
                    .to_string()
            })
            .unwrap_or_default();
        let fund = Fund { name: avahi_name(t[3]), art, server, port, ordner };
        if !funde.iter().any(|f| f.art == fund.art && f.server == fund.server && f.port == fund.port) {
            funde.push(fund);
        }
    }
    funde.sort_by_key(|f| f.name.to_lowercase());
    funde
}

/// Avahi schreibt Sonderzeichen als `\DDD` (Byte dezimal) und Punkte als `\.`
fn avahi_name(s: &str) -> String {
    let b = s.as_bytes();
    let mut aus = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(u8::is_ascii_digit) {
            let wert: u32 = std::str::from_utf8(&b[i + 1..i + 4]).unwrap().parse().unwrap_or(63);
            aus.push(wert.min(255) as u8);
            i += 4;
        } else if b[i] == b'\\' && i + 1 < b.len() {
            aus.push(b[i + 1]);
            i += 2;
        } else {
            aus.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&aus).into_owned()
}

/// Wo die eingerichteten Verbindungen gespeichert werden
pub fn speicherort() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("nexplorer").join("netzlaufwerke.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stueckweise_und_herkunft() {
        let e = |ziel: &str, typ: &str| Einhaengung { quelle: "q".into(), ziel: ziel.into(), typ: typ.into() };
        let kio = "/run/user/1000/kio-fuse-kENAzd";
        let liste = [
            e(kio, "fuse.kio-fuse"),
            e("/run/user/1000/gvfs", "fuse.gvfsd-fuse"),
            e("/mnt/nas", "cifs"),
            e("/mnt/nas/cloud", "fuse.google-drive-ocamlfuse"),
            e("/mnt/dav", "davfs"),
            e("/", "ext4"),
        ];
        let p = |t: &str| PathBuf::from(t.replace("KIO", kio));
        for ja in ["KIO/smb/nas/a.jpg", "KIO/sftp/anna@nas/a.jpg", "/mnt/nas/a.jpg", "/run/user/1000/gvfs/smb-share:server=nas/a"] {
            assert!(stueckweise_in(&p(ja), &liste), "{ja}");
        }
        // Dort ginge jede Datei ganz über die Leitung, oder es ist gar kein Netz
        for nein in ["KIO/webdavs/nas/a.jpg", "KIO/afc/x/a.jpg", "/mnt/nas/cloud/a.jpg", "/mnt/dav/a.jpg", "/home/a.jpg",
                     "/run/user/1000/gvfs/dav:host=nas/a", "nextrans:/3/a.jpg"] {
            assert!(!stueckweise_in(&p(nein), &liste), "{nein}");
        }
        let soll = ("smb".to_string(), "anna@nas:4445".to_string(), "/Fotos/50% #1.jpg".to_string());
        assert_eq!(herkunft_in(&p("KIO/smb/anna@nas:4445/Fotos/50% #1.jpg"), &liste), Some(soll));
        assert_eq!(herkunft_in(&p("KIO/smb/nas"), &liste), None);
        assert_eq!(herkunft_in(&p("/mnt/nas/a.jpg"), &liste), None);
    }

    fn nas() -> Verbindung {
        Verbindung {
            id: "1".into(),
            name: String::new(),
            art: Art::Smb,
            server: "nas.local".into(),
            port: None,
            ordner: "Fotos/Urlaub 2026".into(),
            benutzer: "anna".into(),
            mac: String::new(),
        }
    }

    #[test]
    fn adresse_kodiert_leerzeichen_und_traegt_kein_passwort() {
        let v = nas().bereinigt().unwrap();
        assert_eq!(v.adresse().unwrap().as_str(), "smb://anna@nas.local/Fotos/Urlaub%202026");
        assert_eq!(v.name, "Urlaub 2026 auf nas.local");
        let mit = v.adresse_zum_einhaengen(Some("p@ss:wort/1")).unwrap();
        assert_eq!(mit, "smb://anna:p%40ss%3Awort%2F1@nas.local/Fotos/Urlaub%202026");
        assert_eq!(Url::parse(&mit).unwrap().password(), Some("p%40ss%3Awort%2F1"));
        assert_eq!(v.adresse_zum_einhaengen(Some("")).unwrap(), v.adresse().unwrap().as_str());
    }

    #[test]
    fn das_kio_fuse_ueber_einem_pfad() {
        let e = |ziel: &str| Einhaengung { quelle: "kio-fuse".into(), ziel: ziel.into(), typ: "fuse.kio-fuse".into() };
        let liste = [e("/run/user/1000/kio-fuse-alt"), e("/run/user/1000/kio-fuse-neu")];
        let ueber = |p: &str| kio_fuse_ueber_in(Path::new(p), &liste);
        assert_eq!(ueber("/run/user/1000/kio-fuse-neu/smb/nas/a"), Some("/run/user/1000/kio-fuse-neu".into()));
        assert_eq!(ueber("/home/anna/a"), None);
    }

    #[test]
    fn verbindung_zu_einem_pfad() {
        let fotos = Verbindung { ordner: "Fotos".into(), id: "1".into(), ..nas() };
        let urlaub = Verbindung { id: "2".into(), ..nas() };
        let andere = Verbindung { benutzer: String::new(), ordner: String::new(), id: "3".into(), ..nas() };
        let alle = [fotos, urlaub, andere];
        let wurzel = Path::new("/run/user/1000/kio-fuse-abc");
        let zu = |p: &str| verbindung_zu(&wurzel.join(p), wurzel, &alle).map(|v| v.id.as_str());
        assert_eq!(zu("smb/anna@nas.local/Fotos/a.png"), Some("1"));
        assert_eq!(zu("smb/anna@nas.local/Fotos/Urlaub 2026/a.png"), Some("2"));
        assert_eq!(zu("smb/nas.local/Fotos/a.png"), Some("3"));
        assert_eq!(zu("smb/anna@nas.local/Fotos alt/a.png"), None);
        assert_eq!(verbindung_zu(Path::new("/home/anna/a.png"), wurzel, &alle), None);
    }

    #[test]
    fn bereinigen_prueft_und_raeumt_auf() {
        assert!(Verbindung { server: " ".into(), ..nas() }.bereinigt().is_err());
        assert!(Verbindung { server: "anna@nas".into(), ..nas() }.bereinigt().is_err());
        assert!(Verbindung { ordner: "/".into(), ..nas() }.bereinigt().is_err());
        let v = Verbindung { art: Art::Sftp, ordner: "/home/".into(), port: Some(22), ..nas() }.bereinigt().unwrap();
        assert_eq!(v.port, None);
        assert_eq!(v.ordner, "home");
        let ohne = Verbindung { art: Art::Sftp, ordner: String::new(), ..nas() }.bereinigt().unwrap();
        assert_eq!(ohne.name, "nas.local");
        assert_eq!(ohne.adresse().unwrap().as_str(), "sftp://anna@nas.local/");
    }

    #[test]
    fn eingefuegte_adresse_lesen() {
        let v = Verbindung::aus_adresse("sftp://bob@server.example:2222/srv/daten%20alt").unwrap();
        assert_eq!((v.art, v.server.as_str(), v.port), (Art::Sftp, "server.example", Some(2222)));
        assert_eq!((v.ordner.as_str(), v.benutzer.as_str()), ("srv/daten alt", "bob"));
        let w = Verbindung::aus_adresse("https://cloud.example/remote.php/dav").unwrap();
        assert_eq!((w.art, w.port), (Art::Webdavs, None));
        assert!(Verbindung::aus_adresse("ftp://x/").is_none());
        assert!(Verbindung::aus_adresse("Unsinn").is_none());
    }

    #[test]
    fn ort_unter_kio_fuse_wie_kio_fuse_selbst() {
        let wurzel = Path::new("/run/user/1000/kio-fuse-kENAzd");
        let v = Verbindung { art: Art::Webdav, server: "127.0.0.1".into(), port: Some(8088), ordner: "Fotos".into(), benutzer: "probe".into(), ..nas() };
        assert_eq!(v.lokal(wurzel), Path::new("/run/user/1000/kio-fuse-kENAzd/webdav/probe@127.0.0.1:8088/Fotos"));
        let ohne = Verbindung { benutzer: String::new(), ordner: String::new(), ..nas() };
        assert_eq!(ohne.lokal(wurzel), Path::new("/run/user/1000/kio-fuse-kENAzd/smb/nas.local"));
    }

    const MOUNTS: &str = "/dev/nvme0n1p2 / btrfs rw,relatime 0 0\n\
        portal /run/user/1000/doc fuse.portal rw 0 0\n\
        gvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw 0 0\n\
        kio-fuse /run/user/1000/kio-fuse-kENAzd fuse.kio-fuse rw 0 0\n\
        //nas/Fotos\\040alt /mnt/fotos\\040alt cifs rw 0 0\n\
        nas:/volume1/daten /mnt/daten nfs4 rw 0 0\n\
        anna@srv: /home/anna/srv fuse.sshfs rw 0 0\n";

    #[test]
    fn einhaengungen_und_netzpfade() {
        let liste = einhaengungen_lesen(MOUNTS);
        assert_eq!(kio_fuse_wurzel_in(&liste).unwrap(), Path::new("/run/user/1000/kio-fuse-kENAzd"));
        let system: Vec<_> = system_laufwerke_in(&liste).into_iter().map(|e| e.ziel).collect();
        assert_eq!(system, [PathBuf::from("/mnt/fotos alt"), "/mnt/daten".into(), "/home/anna/srv".into()]);
        assert_eq!(system_laufwerke_in(&liste)[0].quelle, "//nas/Fotos alt");
        assert!(ist_netz_in(Path::new("/run/user/1000/kio-fuse-kENAzd/smb/nas/x"), &liste));
        assert!(ist_netz_in(Path::new("/mnt/fotos alt/2026"), &liste));
        assert!(ist_netz_in(Path::new("/home/anna/srv"), &liste));
        assert!(!ist_netz_in(Path::new("/home/anna/srvx"), &liste));
        assert!(!ist_netz_in(Path::new("/home/anna"), &liste));
        assert!(!ist_netz_in(Path::new("/run/user/1000/doc/1"), &liste));
        assert!(ist_netz_in(Path::new("/run/user/1000/gvfs/smb-share:server=nas"), &liste));
    }

    #[test]
    fn avahi_funde() {
        let text = "+;eth0;IPv4;NAS;_smb._tcp;local\n\
            =;eth0;IPv4;Synology\\032im\\032B\\195\\188ro;_smb._tcp;local;nas.local;10.0.0.5;445;\"model=Xserve\"\n\
            =;eth0;IPv6;Synology\\032im\\032B\\195\\188ro;_smb._tcp;local;nas.local;fe80::1;445;\"model=Xserve\"\n\
            =;eth0;IPv4;Pi;_sftp-ssh._tcp;local;pi.local.;10.0.0.7;2222;\n\
            =;eth0;IPv4;Nextcloud;_webdavs._tcp;local;cloud.local;10.0.0.8;443;\"u=x\" \"path=/remote.php/dav/\"\n\
            =;eth0;IPv4;Drucker;_ipp._tcp;local;drucker.local;10.0.0.9;631;\n";
        let f = funde_lesen(text);
        assert_eq!(f.len(), 3);
        assert_eq!(f[0], Fund { name: "Nextcloud".into(), art: Art::Webdavs, server: "cloud.local".into(), port: None, ordner: "remote.php/dav".into() });
        assert_eq!((f[1].name.as_str(), f[1].port, f[1].server.as_str()), ("Pi", Some(2222), "pi.local"));
        assert_eq!(f[2].name, "Synology im Büro");
    }
}
