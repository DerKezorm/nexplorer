//! Die Geräte der Seitenleiste wie in Dolphin: USB-Sticks, Speicherkarten, weitere Platten und Partitionen, die
//! nicht zum System gehören. Gelesen mit `lsblk` (util-linux, auf jedem Linux da), eingehängt und ausgeworfen mit
//! `udisksctl` wie unter KDE, ohne Root: was der Benutzer darf, regelt polkit.
//!
//! Vom System erscheint nur das Laufwerk mit / (als „Systemlaufwerk“, mit Füllstand); was sonst zum System gehört
//! (/boot, /home …), EFI- und Wiederherstellungspartitionen (auch die EFI-Partition eines Live-Sticks) und Swap bleiben
//! weg. Verschlüsselte Partitionen (LUKS, BitLocker) erscheinen nur auf Wechselmedien: gesperrt mit Schloss, entsperrt an
//! ihrer Stelle das, was darin ist. Das Passwort bekommt `udisksctl` über die Standardeingabe, nie als Argument.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::archivpasswort::Geheim;
use crate::{merk, sprache, t};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geraet {
    /// Gerätedatei, etwa „/dev/sdb1“
    pub geraet: String,
    /// Bezeichnung des Dateisystems, leer: keine
    pub name: String,
    pub groesse: u64,
    pub dateisystem: String,
    /// Wo es eingehängt ist (der erste Ort, falls mehrere)
    pub eingehaengt: Option<PathBuf>,
    /// Belegt und frei (für den Balken), nur eingehängt
    pub gesamt: u64,
    pub frei: u64,
    /// USB-Stick, Karte, externe Platte: lässt sich auswerfen
    pub wechselbar: bool,
    /// Die ganze Platte (zum Ausschalten nach dem Auswerfen), etwa „/dev/sdb“
    pub platte: String,
    /// CD, DVD
    pub optisch: bool,
    /// Das Laufwerk, auf dem das System läuft (eingehängt unter /)
    pub system: bool,
    /// Bleibt dieselbe, wenn man es wieder einsteckt: die UUID des Dateisystems, ohne sie die Gerätedatei
    pub kennung: String,
    /// Verschlüsselt und noch gesperrt: erst `entsperren`
    pub verschlossen: bool,
    /// Die verschlüsselte Partition, in der es liegt (gesperrt: es selbst); leer: nicht verschlüsselt
    pub container: String,
    /// Es gibt einen Ordner DCIM: eine Karte oder Kamera mit Fotos
    pub fotos: bool,
}

/// Verschlüsseltes, das udisks öffnen kann
const VERSCHLUESSELT: [&str; 2] = ["crypto_LUKS", "BitLocker"];

/// Die Felder, die `aus_lsblk` braucht
pub const LSBLK_SPALTEN: &str = "NAME,PATH,LABEL,SIZE,FSTYPE,MOUNTPOINTS,RM,HOTPLUG,TYPE,FSAVAIL,FSSIZE,PKNAME,PARTTYPE,UUID";

/// Partitionsarten, die niemand öffnen will: EFI, Microsoft reserviert, Windows-Wiederherstellung, BIOS-Start (GPT),
/// dazu EFI und Wiederherstellung in alten MBR-Tabellen (so trägt ein Live-Stick seine EFI-Partition)
const SYSTEMPARTITIONEN: [&str; 6] = [
    "c12a7328-f81f-11d2-ba4b-00a0c93ec93b",
    "e3c9e316-0b5c-4db8-817d-f92df00215ae",
    "de94bba4-06d1-4d40-a16a-bfd50179d6ac",
    "21686148-6449-6e6f-744e-656564454649",
    "0xef",
    "0x27",
];

/// Dateisysteme, die man nicht einhängt
const KEINE_ORDNER: [&str; 8] =
    ["swap", "crypto_LUKS", "BitLocker", "LVM2_member", "linux_raid_member", "zfs_member", "bcache", "squashfs"];

/// Wo Wechseldatenträger und selbst Eingehängtes liegen; alles andere gilt als System
fn fuer_benutzer(ort: &str) -> bool {
    ["/run/media/", "/media/", "/mnt/"].iter().any(|p| ort.starts_with(p)) || ort == "/mnt"
}

/// Die Geräte aus der JSON-Ausgabe von `lsblk -J -b -o LSBLK_SPALTEN`
pub fn aus_lsblk(json: &str) -> Vec<Geraet> {
    let Ok(wert) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let mut aus = Vec::new();
    if let Some(liste) = wert.get("blockdevices").and_then(Value::as_array) {
        for g in liste {
            sammeln(g, &Oben { systemplatte: traegt_system(g), ..Oben::default() }, &mut aus);
        }
    }
    aus
}

/// Was von der Platte und der Partition darüber gilt
#[derive(Default, Clone)]
struct Oben {
    wechselbar: bool,
    platte: String,
    /// Auf der Platte liegt etwas vom System
    systemplatte: bool,
    /// Die verschlüsselte Partition darüber (nur auf Wechselmedien) und ihre UUID
    container: String,
    uuid: String,
}

fn orte_lesen(g: &Value) -> Vec<String> {
    g.get("mountpoints")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).filter(|o| o.starts_with('/')).map(String::from).collect())
        .unwrap_or_default()
}

fn traegt_system(g: &Value) -> bool {
    orte_lesen(g).iter().any(|o| !fuer_benutzer(o))
        || g.get("children").and_then(Value::as_array).is_some_and(|k| k.iter().any(traegt_system))
}

fn sammeln(g: &Value, oben: &Oben, aus: &mut Vec<Geraet>) {
    let text = |k: &str| g.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let zahl = |k: &str| g.get(k).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
    let wahr = |k: &str| g.get(k).and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "1"))).unwrap_or(false);
    let art = text("type");
    let wechselbar = oben.wechselbar || wahr("rm") || wahr("hotplug");
    let platte = if art == "disk" || art == "rom" || art == "loop" { text("path") } else { oben.platte.clone() };
    let kinder = g.get("children").and_then(Value::as_array);
    let dateisystem = text("fstype");
    let geheim = VERSCHLUESSELT.contains(&dateisystem.as_str()) && wechselbar && !oben.systemplatte;
    if let Some(kinder) = kinder {
        let mut hier = Oben { wechselbar, platte: platte.clone(), ..oben.clone() };
        if geheim {
            (hier.container, hier.uuid) = (text("path"), text("uuid"));
        }
        for k in kinder {
            sammeln(k, &hier, aus);
        }
    }
    let orte = orte_lesen(g);
    let system = orte.iter().any(|o| o == "/");
    // Eine Platte mit Partitionen zeigt sich über die Partitionen
    let tauglich = kinder.is_none_or(|k| k.is_empty())
        && matches!(art.as_str(), "part" | "disk" | "crypt" | "loop" | "rom")
        && !dateisystem.is_empty()
        && (!KEINE_ORDNER.contains(&dateisystem.as_str()) || (geheim && matches!(art.as_str(), "part" | "disk")))
        && !SYSTEMPARTITIONEN.contains(&text("parttype").to_lowercase().as_str())
        && zahl("size") > 0
        && (system || orte.iter().all(|o| fuer_benutzer(o)))
        // Schleifen nur, wenn jemand sie eingehängt hat (ein Abbild); sonst sind es Snaps und Ähnliches
        && (art != "loop" || !orte.is_empty());
    if !tauglich {
        return;
    }
    let container = if geheim { text("path") } else { oben.container.clone() };
    // Entsperrt dieselbe Kennung wie gesperrt: Es ist derselbe Stick
    let kennung = [&oben.uuid, &text("uuid"), &text("path")].into_iter().find(|k| !k.is_empty()).cloned().unwrap_or_default();
    let eingehaengt = if system { Some(PathBuf::from("/")) } else { orte.first().map(PathBuf::from) };
    aus.push(Geraet {
        geraet: text("path"),
        name: text("label"),
        groesse: zahl("size"),
        dateisystem,
        gesamt: if eingehaengt.is_some() { zahl("fssize") } else { 0 },
        frei: if eingehaengt.is_some() { zahl("fsavail") } else { 0 },
        eingehaengt,
        wechselbar: !system && (wechselbar || art == "loop"),
        platte: if platte.is_empty() { text("pkname") } else { platte },
        optisch: art == "rom",
        system,
        kennung,
        verschlossen: geheim,
        container,
        fotos: false,
    });
}

/// Liest die Geräte jetzt; leer, wenn `lsblk` fehlt
pub fn lesen() -> Vec<Geraet> {
    let Ok(aus) = Command::new("lsblk")
        .args(["-J", "-b", "-o", LSBLK_SPALTEN])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let mut geraete = aus_lsblk(&String::from_utf8_lossy(&aus.stdout));
    for g in geraete.iter_mut().filter(|g| !g.system) {
        g.fotos = g.eingehaengt.as_deref().is_some_and(|o| crate::fotoimport::dcim(o).is_some());
    }
    geraete
}

/// Ein Fingerabdruck dessen, was sich an Geräten ändern kann: Blockgeräte und Einhängungen. Billig genug für jede
/// Sekunde, ohne ein Programm zu starten; erst wenn er sich ändert, lohnt `lesen`.
pub fn fingerabdruck() -> String {
    let mut geraete: Vec<String> = std::fs::read_dir("/sys/class/block")
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    geraete.sort();
    // Größen dazu: eine Karte im Leser ändert nur die Größe
    let groessen: Vec<String> = geraete
        .iter()
        .map(|g| std::fs::read_to_string(format!("/sys/class/block/{g}/size")).unwrap_or_default().trim().to_string())
        .collect();
    format!("{}|{}|{}", geraete.join(","), groessen.join(","), std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
}

/// Freier Platz eines eingehängten Geräts jetzt (für den Balken, ohne lsblk)
pub fn platz(ort: &Path) -> Option<(u64, u64)> {
    crate::laufwerk::von(ort).map(|l| (l.gesamt, l.frei))
}

fn udisksctl() -> Command {
    // In Tests nie das echte: dort steht ein nachgemachtes bereit
    #[cfg(test)]
    return Command::new(tests::ersatz());
    // Die Meldungen auf Englisch, daran erkennt `fehlersatz` sie; UTF-8 für Umlaute im Ort
    #[cfg(not(test))]
    {
        let mut c = Command::new("udisksctl");
        c.env("LC_ALL", "C.UTF-8");
        c
    }
}

/// Was `udisksctl` meldet, als Satz; bei Erfolg der Ort, an dem es eingehängt wurde (beim Einhängen)
fn udisks(args: &[&str]) -> Result<String, String> {
    let aus = udisksctl()
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| t!("udisksctl fehlt (Paket udisks2).").to_string())?;
    if aus.status.success() {
        return Ok(String::from_utf8_lossy(&aus.stdout).trim().to_string());
    }
    Err(fehlersatz(&String::from_utf8_lossy(&aus.stderr)))
}

/// Die Meldung, wenn ein Programm das Gerät noch festhält (danach fragt nexplorer, welches: `nutzer`)
pub const BELEGT: &str =
    merk!("Das Gerät wird noch benutzt. Schließ, was darauf geöffnet ist, und versuch es noch einmal.");

/// Wo das Gerät eingehängt ist, beim Auswerfen samt den anderen Partitionen derselben Platte
pub fn orte_von(geraet: &str, alle: &[Geraet]) -> Vec<PathBuf> {
    let Some(g) = alle.iter().find(|g| g.geraet == geraet) else { return Vec::new() };
    alle.iter()
        .filter(|x| x.geraet == g.geraet || (!g.platte.is_empty() && x.platte == g.platte))
        .filter_map(|x| x.eingehaengt.clone())
        .collect()
}

/// Übersetzt die gängigen Fehler von udisks; Unbekanntes bleibt, wie es ist (ohne den D-Bus-Vorspann)
pub fn fehlersatz(text: &str) -> String {
    let t = text.trim();
    if t.contains("DeviceBusy") || t.contains("target is busy") {
        sprache::t(BELEGT).into()
    } else if t.contains("NotAuthorized") || t.contains("Not authorized") {
        t!("Das ist nicht erlaubt (abgelehnt oder abgebrochen).").into()
    } else if t.contains("AlreadyMounted") {
        t!("Das Gerät ist schon eingehängt.").into()
    } else if t.contains("NotMounted") {
        t!("Das Gerät ist nicht eingehängt.").into()
    } else if t.contains("wrong fs type") || t.contains("unknown filesystem") {
        t!("Das Dateisystem auf dem Gerät kann dieses System nicht lesen.").into()
    } else {
        let rest = t.rsplit(": ").next().unwrap_or(t);
        if rest.is_empty() { t!("Das Gerät antwortet nicht.").into() } else { rest.to_string() }
    }
}

/// Das Programm, mit dem man Platten partitioniert und formatiert: KDEs Partitionsverwaltung, sonst GNOMEs Laufwerke
pub fn partitionsprogramm() -> Option<&'static str> {
    ["partitionmanager", "gnome-disks"].into_iter().find(|p| crate::programme::ausfuehrbar(p))
}

/// Öffnet die Platte im Partitionsprogramm
pub fn partitionen_bearbeiten(platte: &str) -> std::io::Result<()> {
    let programm = partitionsprogramm()
        .ok_or_else(|| std::io::Error::other(t!("Keine Partitionsverwaltung installiert")))?;
    let schalter = if programm == "partitionmanager" { "--device" } else { "--block-device" };
    let mut befehl = vec![programm.to_string()];
    if !platte.is_empty() {
        befehl.extend([schalter.to_string(), platte.to_string()]);
    }
    crate::programme::ausfuehren(befehl, &dirs::home_dir().unwrap_or_else(|| "/".into()))
}

/// Hängt ein und gibt den Ort zurück
pub fn einhaengen(geraet: &str) -> Result<PathBuf, String> {
    let aus = udisks(&["mount", "-b", geraet])?;
    // „Mounted /dev/sdb1 at /run/media/name/STICK“ (der Ort kann Leerzeichen haben)
    if let Some((_, ort)) = aus.split_once(" at ") {
        return Ok(PathBuf::from(ort.trim().trim_end_matches('.')));
    }
    // Sonst nachsehen, wo es jetzt hängt
    lesen()
        .into_iter()
        .find(|g| g.geraet == geraet)
        .and_then(|g| g.eingehaengt)
        .ok_or_else(|| t!("Eingehängt, aber der Ort ist unbekannt.").to_string())
}

/// Warum ein Laufwerk zu bleibt
#[derive(Debug, PartialEq, Eq)]
pub enum Zu {
    /// Das Passwort passt nicht: noch einmal fragen
    Falsch,
    Fehler(String),
}

/// Entsperrt eine verschlüsselte Partition und hängt ein, was darin ist; gibt den Ort zurück
pub fn entsperren(container: &str, passwort: &Geheim) -> Result<PathBuf, Zu> {
    let mut befehl = udisksctl();
    // Die Fehler werden gelesen: englisch. Der Schlüssel ohne Zeilenumbruch, der zählte sonst mit.
    befehl.env("LC_ALL", "C.UTF-8").args(["unlock", "-b", container, "--key-file", "/dev/stdin"]);
    let mut kind = befehl
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| Zu::Fehler(t!("udisksctl fehlt (Paket udisks2).").into()))?;
    if let Some(mut ein) = kind.stdin.take() {
        let _ = ein.write_all(passwort.text().as_bytes());
    }
    let aus = kind.wait_with_output().map_err(|e| Zu::Fehler(crate::dateiop::fehlertext(&e)))?;
    let text = String::from_utf8_lossy(if aus.status.success() { &aus.stdout } else { &aus.stderr }).into_owned();
    if !aus.status.success() {
        let falsch = ["Incorrect passphrase", "No key available", "Operation not permitted", "Wrong passphrase"];
        if falsch.iter().any(|f| text.contains(f)) && !text.contains("NotAuthorized") {
            return Err(Zu::Falsch);
        }
        return Err(Zu::Fehler(fehlersatz(&text)));
    }
    // „Unlocked /dev/sdb1 as /dev/dm-3.“
    let innen = text.rsplit_once(" as ").map(|(_, g)| g.trim().trim_end_matches('.').to_string());
    let innen = innen.filter(|g| g.starts_with("/dev/"));
    let innen = innen.ok_or_else(|| Zu::Fehler(t!("Das Gerät antwortet nicht.").into()))?;
    einhaengen(&innen).map_err(|e| {
        // Sonst bliebe es entsperrt, ohne dass man es sieht
        let _ = sperren(container);
        Zu::Fehler(e)
    })
}

fn sperren(container: &str) -> Result<(), String> {
    udisks(&["lock", "-b", container]).map(|_| ())
}

/// Hängt aus; ist es verschlüsselt, wird es wieder gesperrt
pub fn aushaengen(geraet: &Geraet) -> Result<(), String> {
    if geraet.eingehaengt.is_some() {
        udisks(&["unmount", "-b", &geraet.geraet])?;
    }
    if !geraet.container.is_empty() && !geraet.verschlossen {
        sperren(&geraet.container)?;
    }
    Ok(())
}

/// Aushängen und, bei einem Wechseldatenträger, die Platte ausschalten, damit man sie abziehen kann. Andere
/// eingehängte Partitionen derselben Platte gehen mit.
pub fn auswerfen(geraet: &Geraet, alle: &[Geraet]) -> Result<(), String> {
    for g in alle.iter().filter(|g| g.platte == geraet.platte && !geraet.platte.is_empty()) {
        aushaengen(g)?;
    }
    if geraet.platte.is_empty() {
        aushaengen(geraet)?;
    }
    if geraet.wechselbar && !geraet.platte.is_empty() && !geraet.platte.starts_with("/dev/loop") {
        // Nicht jedes Gerät lässt sich ausschalten (Kartenleser); ausgehängt ist es dann trotzdem sicher
        let _ = udisks(&["power-off", "-b", &geraet.platte]);
    } else if geraet.platte.starts_with("/dev/loop") {
        let _ = udisks(&["loop-delete", "-b", &geraet.platte]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wie auf einem Laptop mit Windows daneben, verschlüsseltem Linux, einem USB-Stick und einer Karte
    const BEISPIEL: &str = r#"{"blockdevices":[
      {"name":"zram0","path":"/dev/zram0","label":"zram0","size":33081524224,"fstype":"swap","mountpoints":["[SWAP]"],"rm":false,"hotplug":false,"type":"disk"},
      {"name":"nvme0n1","path":"/dev/nvme0n1","size":1024209543168,"fstype":null,"mountpoints":[null],"rm":false,"hotplug":false,"type":"disk","children":[
        {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","label":"SYSTEM","size":471859200,"fstype":"vfat","mountpoints":[null],"rm":false,"hotplug":false,"type":"part","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b"},
        {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","label":"Windows","size":512055647744,"fstype":"BitLocker","mountpoints":[null],"rm":false,"hotplug":false,"type":"part","parttype":"ebd0a0a2-b9e5-4433-87c0-68b6b72699c7"},
        {"name":"nvme0n1p4","path":"/dev/nvme0n1p4","label":"RECOVERY","size":1363148800,"fstype":"ntfs","mountpoints":[null],"rm":false,"hotplug":false,"type":"part","parttype":"DE94BBA4-06D1-4D40-A16A-BFD50179D6AC"},
        {"name":"nvme0n1p5","path":"/dev/nvme0n1p5","label":"Daten","size":200000000000,"fstype":"ext4","mountpoints":[null],"rm":false,"hotplug":false,"type":"part","parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4"},
        {"name":"nvme0n1p6","path":"/dev/nvme0n1p6","size":4295680512,"fstype":"vfat","mountpoints":["/boot"],"rm":false,"hotplug":false,"type":"part","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b"},
        {"name":"nvme0n1p7","path":"/dev/nvme0n1p7","size":505732399104,"fstype":"crypto_LUKS","mountpoints":[null],"rm":false,"hotplug":false,"type":"part","children":[
          {"name":"luks-x","path":"/dev/mapper/luks-x","size":505715621888,"fstype":"btrfs","mountpoints":["/home","/"],"rm":false,"hotplug":false,"type":"crypt"}]}]},
      {"name":"sda","path":"/dev/sda","size":31000000000,"rm":true,"hotplug":true,"type":"disk","children":[
        {"name":"sda1","path":"/dev/sda1","label":"STICK","size":31000000000,"fstype":"exfat","mountpoints":["/run/media/m/STICK"],"rm":true,"hotplug":true,"type":"part","fssize":30990000000,"fsavail":10000000000,"pkname":"sda","uuid":"1234-ABCD"}]},
      {"name":"sdb","path":"/dev/sdb","label":"LIVE_2026","size":8000000000,"fstype":"iso9660","rm":true,"hotplug":true,"type":"disk","children":[
        {"name":"sdb1","path":"/dev/sdb1","label":"LIVE_2026","size":3000000000,"fstype":"iso9660","mountpoints":[null],"rm":true,"hotplug":true,"type":"part","parttype":"0x0","pkname":"sdb"},
        {"name":"sdb2","path":"/dev/sdb2","label":"ARCHISO_EFI","size":200000000,"fstype":"vfat","mountpoints":[null],"rm":true,"hotplug":true,"type":"part","parttype":"0xef","pkname":"sdb"}]},
      {"name":"mmcblk0","path":"/dev/mmcblk0","size":64000000000,"rm":false,"hotplug":true,"type":"disk","fstype":"vfat","label":null,"mountpoints":[null]},
      {"name":"loop0","path":"/dev/loop0","size":100000,"fstype":"squashfs","mountpoints":["/snap/x"],"rm":false,"hotplug":false,"type":"loop"},
      {"name":"sr0","path":"/dev/sr0","size":0,"rm":true,"hotplug":true,"type":"rom"}
    ]}"#;

    #[test]
    fn nur_was_der_benutzer_oeffnen_will() {
        let g = aus_lsblk(BEISPIEL);
        let namen: Vec<&str> = g.iter().map(|g| g.geraet.as_str()).collect();
        assert_eq!(namen, ["/dev/nvme0n1p5", "/dev/mapper/luks-x", "/dev/sda1", "/dev/sdb1", "/dev/mmcblk0"]);

        // Das System nur mit /, nie zum Auswerfen
        let system = &g[1];
        assert!(system.system && !system.wechselbar);
        assert_eq!(system.eingehaengt.as_deref(), Some(Path::new("/")));
        // Zum Partitionieren die ganze Platte, auch unter der Verschlüsselung
        assert_eq!(system.platte, "/dev/nvme0n1");

        let daten = &g[0];
        assert!(!daten.wechselbar && daten.eingehaengt.is_none() && daten.name == "Daten");
        assert_eq!(daten.platte, "/dev/nvme0n1");

        let stick = &g[2];
        assert!(stick.wechselbar);
        assert_eq!(stick.eingehaengt.as_deref(), Some(Path::new("/run/media/m/STICK")));
        assert_eq!((stick.gesamt, stick.frei, stick.platte.as_str()), (30990000000, 10000000000, "/dev/sda"));
        // Wiedererkannt an der UUID, ohne sie an der Gerätedatei
        assert_eq!((stick.kennung.as_str(), daten.kennung.as_str()), ("1234-ABCD", "/dev/nvme0n1p5"));

        // Eine Karte ohne Partitionen: die Platte selbst, wechselbar über hotplug
        // Ein Live-Stick ohne seine EFI-Partition
        assert!(g[3].wechselbar && g[3].name == "LIVE_2026" && g[3].platte == "/dev/sdb");

        let karte = &g[4];
        assert!(karte.wechselbar && karte.name.is_empty());
        assert_eq!(karte.platte, "/dev/mmcblk0");
        assert!(aus_lsblk("kaputt").is_empty());
    }

    /// Ein LUKS-Stick, gesperrt oder mit geöffnetem Inhalt, daneben eine BitLocker-Platte am USB, eine zweite interne
    /// Platte mit LUKS und eine eingebaute Karte (hotplug), auf der das System läuft
    fn verschluesselt(offen: bool, ort: &str) -> String {
        let innen = if offen {
            format!(r#","children":[{{"path":"/dev/mapper/luks-1","label":"Tresor","size":30000,"fstype":"ext4","mountpoints":[{ort}],"type":"crypt","uuid":"innen","fssize":29000,"fsavail":9000}}]"#)
        } else {
            String::new()
        };
        format!(
            r#"{{"blockdevices":[
          {{"path":"/dev/sda","size":31000,"rm":true,"hotplug":true,"type":"disk","children":[
            {{"path":"/dev/sda1","size":30000,"fstype":"crypto_LUKS","mountpoints":[null],"rm":true,"hotplug":true,"type":"part","uuid":"aussen"{innen}}},
            {{"path":"/dev/sda2","label":"OFFEN","size":1000,"fstype":"vfat","mountpoints":["/run/media/m/OFFEN"],"rm":true,"hotplug":true,"type":"part","uuid":"o"}}]}},
          {{"path":"/dev/sdb","size":5000,"rm":false,"hotplug":true,"type":"disk","fstype":"BitLocker","mountpoints":[null],"uuid":"bitl"}},
          {{"path":"/dev/sdc","size":5000,"rm":false,"hotplug":false,"type":"disk","children":[
            {{"path":"/dev/sdc1","size":5000,"fstype":"crypto_LUKS","mountpoints":[null],"type":"part","uuid":"intern"}}]}},
          {{"path":"/dev/mmcblk0","size":5000,"rm":false,"hotplug":true,"type":"disk","children":[
            {{"path":"/dev/mmcblk0p1","size":100,"fstype":"ext4","mountpoints":["/boot"],"type":"part"}},
            {{"path":"/dev/mmcblk0p2","size":4000,"fstype":"crypto_LUKS","mountpoints":[null],"type":"part","uuid":"home"}}]}}]}}"#
        )
    }

    #[test]
    fn verschluesseltes_auf_wechselmedien() {
        let kurz = |g: &[Geraet]| g.iter().map(|g| format!("{} {} {} {}", g.geraet, g.container, g.verschlossen, g.kennung)).collect::<Vec<_>>();
        let zu = aus_lsblk(&verschluesselt(false, "null"));
        assert_eq!(kurz(&zu), ["/dev/sda1 /dev/sda1 true aussen", "/dev/sda2  false o", "/dev/sdb /dev/sdb true bitl"]);
        assert!(zu[0].wechselbar && zu[0].eingehaengt.is_none() && zu[0].platte == "/dev/sda");
        // Entsperrt steht nur noch der Inhalt da, unter derselben Kennung
        let offen = aus_lsblk(&verschluesselt(true, "\"/run/media/m/Tresor\""));
        assert_eq!(kurz(&offen), ["/dev/mapper/luks-1 /dev/sda1 false aussen", "/dev/sda2  false o", "/dev/sdb /dev/sdb true bitl"]);
        assert_eq!((offen[0].name.as_str(), offen[0].platte.as_str(), offen[0].frei), ("Tresor", "/dev/sda", 9000));
        // Das verschlüsselte System selbst gilt nicht als Container zum Sperren
        assert!(aus_lsblk(BEISPIEL).iter().all(|g| g.container.is_empty() && !g.verschlossen));
    }

    thread_local! {
        static ERSATZ: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn ersatz() -> PathBuf {
        ERSATZ.with(|e| e.borrow().clone()).expect("Tests fassen das echte udisksctl nie an")
    }

    /// Ein `udisksctl`, das nur mitschreibt und wie das echte antwortet
    fn nachgemacht(t: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = t.join("udisksctl");
        let text = r#"#!/bin/sh
ordner=$(dirname "$0")
echo "$*" >> "$ordner/aufrufe"
case "$1" in
unlock)
  schluessel=$(cat "$5"; echo x)
  [ -e "$ordner/ohne-recht" ] && { echo "Error unlocking $3: GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedDismissed: Not authorized: Operation not permitted" >&2; exit 1; }
  [ "$schluessel" = "ge heim ü'x" ] || { echo "Error unlocking $3: GDBus.Error:org.freedesktop.UDisks2.Error.Failed: Error unlocking $3: Failed to activate device: Incorrect passphrase" >&2; exit 1; }
  echo "Unlocked $3 as /dev/dm-3." ;;
mount)
  [ -e "$ordner/unlesbar" ] && { echo "Error mounting: wrong fs type, bad option" >&2; exit 1; }
  echo "Mounted $3 at /run/media/m/Mein Tresor" ;;
esac
"#;
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        ERSATZ.with(|e| *e.borrow_mut() = Some(p.clone()));
        p
    }

    #[test]
    fn entsperren_sperren_auswerfen() {
        let t = tempfile::tempdir().unwrap();
        nachgemacht(t.path());
        let aufrufe = || {
            let d = t.path().join("aufrufe");
            let a = std::fs::read_to_string(&d).unwrap_or_default();
            let _ = std::fs::remove_file(d);
            a.lines().map(String::from).collect::<Vec<_>>()
        };
        let pw = |p: &str| Geheim::neu(p.into()).unwrap();
        let auf = "unlock -b /dev/sda1 --key-file /dev/stdin";

        assert_eq!(entsperren("/dev/sda1", &pw("falsch")), Err(Zu::Falsch));
        assert_eq!(aufrufe(), [auf]);
        // Der Schlüssel kommt genau so an, ohne Zeilenumbruch, und steht in keinem Aufruf
        assert_eq!(entsperren("/dev/sda1", &pw("ge heim ü'")), Ok(PathBuf::from("/run/media/m/Mein Tresor")));
        assert_eq!(aufrufe(), [auf, "mount -b /dev/dm-3"]);

        // Lässt sich nichts einhängen, bleibt es nicht heimlich offen
        std::fs::write(t.path().join("unlesbar"), "").unwrap();
        assert!(matches!(entsperren("/dev/sda1", &pw("ge heim ü'")), Err(Zu::Fehler(f)) if f.contains("Dateisystem")));
        assert_eq!(aufrufe(), [auf, "mount -b /dev/dm-3", "lock -b /dev/sda1"]);
        // Wer bei der Frage des Systems ablehnt, hat kein falsches Passwort eingegeben
        std::fs::write(t.path().join("ohne-recht"), "").unwrap();
        assert!(matches!(entsperren("/dev/sda1", &pw("x")), Err(Zu::Fehler(f)) if f.contains("nicht erlaubt")));
        aufrufe();

        let offen = aus_lsblk(&verschluesselt(true, "\"/run/media/m/Tresor\""));
        aushaengen(&offen[0]).unwrap();
        assert_eq!(aufrufe(), ["unmount -b /dev/mapper/luks-1", "lock -b /dev/sda1"]);
        // Auswerfen nimmt die andere Partition desselben Sticks mit, die andere Platte nicht
        auswerfen(&offen[1], &offen).unwrap();
        assert_eq!(aufrufe(), ["unmount -b /dev/mapper/luks-1", "lock -b /dev/sda1", "unmount -b /dev/sda2", "power-off -b /dev/sda"]);
        // Entsperrt, aber nicht eingehängt: nur sperren. Gesperrt: gleich ausschalten.
        auswerfen(&offen[2], &offen).unwrap();
        assert_eq!(aufrufe(), ["power-off -b /dev/sdb"]);
        let halb = aus_lsblk(&verschluesselt(true, "null"));
        auswerfen(&halb[0], &halb[..1]).unwrap();
        assert_eq!(aufrufe(), ["lock -b /dev/sda1", "power-off -b /dev/sda"]);
    }

    #[test]
    fn fehler_auf_deutsch() {
        assert!(fehlersatz("Error unmounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: target is busy")
            .starts_with("Das Gerät wird noch benutzt"));
        assert!(fehlersatz("GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedCanObtain: Not authorized").contains("nicht erlaubt"));
        assert_eq!(fehlersatz("Error: irgendwas: Unbekannt"), "Unbekannt");
    }

    #[test]
    fn dieses_system() {
        // Läuft überall: lsblk gibt es, und das System selbst taucht nie auf
        for g in lesen() {
            assert!(g.system || g.eingehaengt.as_deref().is_none_or(|o| fuer_benutzer(&o.to_string_lossy())), "{g:?}");
        }
        assert!(!fingerabdruck().is_empty());
    }
}
