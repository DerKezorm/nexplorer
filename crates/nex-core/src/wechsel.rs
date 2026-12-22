//! Datenträger, die man einfach abzieht: USB-Sticks, USB-Platten, Speicherkarten. Linux hält Geschriebenes erst im
//! Arbeitsspeicher und bringt es nach und nach hinaus. Dort heißt „fertig“ deshalb: Es liegt wirklich auf dem Träger.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::dateiop::{fehlertext, Bericht};
use crate::kopieren::Festschreiber;
use crate::tf;

/// Liegt `pfad` auf einem Datenträger, der sich abziehen lässt? Das Systemlaufwerk zählt nie dazu.
pub fn abziehbar(pfad: &Path) -> bool {
    #[cfg(test)]
    if ALLES_ABZIEHBAR.with(|a| a.get()) {
        return true;
    }
    let Ok(info) = fs::read_to_string("/proc/self/mountinfo") else { return false };
    let quelle = |p: &Path| crate::laufwerk::einhaengung(&info, p).map(|(_, _, quelle)| quelle);
    let Some(geraet) = fs::canonicalize(pfad).ok().and_then(|p| quelle(&p)) else { return false };
    if quelle(Path::new("/")).as_ref() == Some(&geraet) {
        return false;
    }
    let Ok(m) = fs::metadata(&geraet) else { return false };
    let nummer = m.rdev();
    nummer != 0 && geraet_abziehbar(Path::new("/sys"), &format!("{}:{}", libc::major(nummer), libc::minor(nummer)))
}

fn geraet_abziehbar(sys: &Path, nummer: &str) -> bool {
    let Ok(hier) = fs::canonicalize(sys.join("dev/block").join(nummer)) else { return false };
    knoten_abziehbar(&hier, 0)
}

fn knoten_abziehbar(hier: &Path, tiefe: u32) -> bool {
    // Verschlüsselt (LUKS) oder zusammengesetzt: Es zählt, was darunter liegt
    if tiefe < 8 {
        for unten in fs::read_dir(hier.join("slaves")).into_iter().flatten().flatten() {
            if fs::canonicalize(unten.path()).is_ok_and(|u| knoten_abziehbar(&u, tiefe + 1)) {
                return true;
            }
        }
    }
    let liest = |p: PathBuf| fs::read_to_string(p).map(|t| t.trim().to_string()).unwrap_or_default();
    hier.ancestors().take_while(|o| o.parent().is_some()).any(|o| {
        let name = o.file_name().unwrap_or_default().to_string_lossy();
        // „usb3“ ist der Anschluss, an dem es hängt; „removable“ steht am Laufwerk (1) oder am Anschluss
        name.strip_prefix("usb").is_some_and(|z| !z.is_empty() && z.bytes().all(|b| b.is_ascii_digit()))
            || matches!(liest(o.join("removable")).as_str(), "1" | "removable")
            // Speicherkarte im Kartenleser; fest eingelöteter Speicher meldet sich als „MMC“
            || (name.starts_with("mmc") && liest(o.join("type")) == "SD")
    })
}

/// Nach einem Auftrag: Was auf Sticks und Karten gelandet ist, fest hinausschreiben. `warten` wird vorher gerufen, wenn
/// es etwas zu tun gibt. Ging es schief, steht das als Fehler im Bericht.
pub fn abschluss(bericht: &mut Bericht, warten: &mut dyn FnMut()) {
    abschluss_mit(bericht, warten, &abziehbar)
}

fn abschluss_mit(bericht: &mut Bericht, warten: &mut dyn FnMut(), abziehbar: &dyn Fn(&Path) -> bool) {
    // Je Laufwerk einmal; der Ordner, weil sich Verknüpfungen und Pipes nicht gefahrlos öffnen lassen
    let mut gesehen: Vec<u64> = Vec::new();
    let mut ordner: Vec<PathBuf> = Vec::new();
    let weg = bericht.weggelegt.iter().chain(&bericht.ersetzt).map(|w| &w.im_papierkorb);
    for pfad in bericht.ziele.iter().chain(&bericht.geblieben).chain(weg) {
        let Some(o) = pfad.parent() else { continue };
        let Ok(m) = fs::metadata(o) else { continue };
        if !gesehen.contains(&m.dev()) {
            gesehen.push(m.dev());
            if abziehbar(o) {
                ordner.push(o.to_path_buf());
            }
        }
    }
    if ordner.is_empty() {
        return;
    }
    warten();
    for o in ordner {
        let fertig: io::Result<()> = Festschreiber::oeffnen(&o).and_then(|f| f.festschreiben());
        if let Err(e) = fertig {
            bericht.fehler.push(tf!(
                "Es ist vielleicht nicht alles auf dem Datenträger angekommen ({}). Bitte dort nachsehen, bevor du etwas löschst.",
                fehlertext(&e)
            ));
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static ALLES_ABZIEHBAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn sys(ort: &str, dateien: &[(&str, &str)], darunter: Option<&str>) -> (tempfile::TempDir, bool) {
        let t = tempfile::tempdir().unwrap();
        let geraet = t.path().join("devices").join(ort);
        fs::create_dir_all(&geraet).unwrap();
        fs::create_dir_all(t.path().join("dev/block")).unwrap();
        for (p, inhalt) in dateien {
            fs::write(t.path().join("devices").join(p), inhalt).unwrap();
        }
        symlink(&geraet, t.path().join("dev/block/8:1")).unwrap();
        if let Some(oben) = darunter {
            let o = t.path().join("devices").join(oben);
            fs::create_dir_all(o.join("slaves")).unwrap();
            symlink(&geraet, o.join("slaves/sdb1")).unwrap();
            symlink(&o, t.path().join("dev/block/254:0")).unwrap();
        }
        let ja = geraet_abziehbar(t.path(), if darunter.is_some() { "254:0" } else { "8:1" });
        (t, ja)
    }

    #[test]
    fn erkennt_sticks_und_karten() {
        let ja = |ort, dateien: &[(&str, &str)], darunter| sys(ort, dateien, darunter).1;
        let stick = "pci0/usb3/3-1/host6/block/sdb/sdb1";
        assert!(ja(stick, &[("pci0/usb3/3-1/host6/block/sdb/removable", "1\n")], None));
        // USB-Platten melden 0
        assert!(ja(stick, &[("pci0/usb3/3-1/host6/block/sdb/removable", "0\n")], None));
        assert!(ja(stick, &[], Some("virtual/block/dm-0")), "verschlüsselter Stick");
        assert!(!ja("pci0/nvme/nvme0/nvme0n1/p1", &[("pci0/nvme/nvme0/nvme0n1/removable", "0\n")], None));
        assert!(!ja("pci0/nvme/nvme0/nvme0n1/p1", &[], Some("virtual/block/dm-0")), "verschlüsselte Systemplatte");
        let karte = "pci0/mmc_host/mmc0/mmc0:1234/block/mmcblk0/p1";
        assert!(ja(karte, &[("pci0/mmc_host/mmc0/mmc0:1234/type", "SD\n")], None));
        assert!(!ja(karte, &[("pci0/mmc_host/mmc0/mmc0:1234/type", "MMC\n")], None), "eingelöteter Speicher");
        assert!(!geraet_abziehbar(Path::new("/gibt/es/nicht"), "8:1"));
        // Das eigene System zählt nie
        assert!(!abziehbar(Path::new("/")) && !abziehbar(Path::new("/gibt/es/nicht")));
    }

    #[test]
    fn wartet_nur_wo_noetig_und_sagt_wenn_es_scheitert() {
        let t = tempfile::tempdir().unwrap();
        let bericht = || Bericht { ziele: vec![t.path().join("a"), t.path().join("b")], ..Default::default() };
        let mut gerufen = 0;
        let mut b = bericht();
        abschluss_mit(&mut b, &mut || gerufen += 1, &|_| false);
        assert!(gerufen == 0 && b.fehler.is_empty());
        abschluss_mit(&mut b, &mut || gerufen += 1, &|_| true);
        assert!(gerufen == 1 && b.fehler.is_empty(), "je Laufwerk einmal");
        crate::kopieren::FESTSCHREIBEN_SCHEITERT.with(|f| f.set(true));
        abschluss_mit(&mut b, &mut || (), &|_| true);
        crate::kopieren::FESTSCHREIBEN_SCHEITERT.with(|f| f.set(false));
        assert!(b.fehler.len() == 1 && b.fehler[0].contains("nicht alles auf dem Datenträger"), "{:?}", b.fehler);
        assert_eq!(b.ziele.len(), 2);
    }
}
