//! Was in der Spalte „Größe“ bei einem Ordner steht: wie viele Einträge er hat oder wie groß alles darin ist.
//! Eingehängte Netzfreigaben und andere Dateisysteme außerhalb der Platte bleiben ungezählt, weil schon ein Blick
//! hinein hängen kann.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::eigenschaften::{messen_mit, AUF_DER_PLATTE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    /// Wie viele Einträge direkt darin liegen; versteckte nur, wenn sie gezeigt werden
    Anzahl { versteckte: bool },
    /// Wie viele Bytes alles darin zusammen hat, samt Unterordnern
    Gesamt,
}

/// Zählt `pfad` nach `art`. `None`: nicht gezählt (Netz, FUSE und Ähnliches, nicht lesbar, abgebrochen).
pub fn zaehlen(pfad: &Path, art: Art, orte: &HashMap<PathBuf, String>, abbruch: &AtomicBool) -> Option<u64> {
    if !auf_der_platte(pfad, orte) {
        return None;
    }
    match art {
        Art::Anzahl { versteckte } => Some(
            fs::read_dir(pfad)
                .ok()?
                .flatten()
                .filter(|e| versteckte || !e.file_name().to_string_lossy().starts_with('.'))
                .count() as u64,
        ),
        Art::Gesamt => {
            let umfang = messen_mit(&[pfad.to_path_buf()], abbruch, orte, |_| {});
            (!abbruch.load(std::sync::atomic::Ordering::Relaxed)).then_some(umfang.bytes)
        }
    }
}

/// Liegt `pfad` auf einem Dateisystem der Platte? Maßgeblich ist die nächste Einhängung über ihm.
pub fn auf_der_platte(pfad: &Path, orte: &HashMap<PathBuf, String>) -> bool {
    pfad.ancestors()
        .find_map(|p| orte.get(p))
        .is_none_or(|art| AUF_DER_PLATTE.contains(&art.as_str()) || art == "tmpfs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zaehlt_eintraege_und_bytes_aber_nicht_im_netz() {
        let tmp = std::env::temp_dir().join(format!("nex-ordnerinhalt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("a/tief")).unwrap();
        fs::write(tmp.join("a/eins.txt"), b"12345").unwrap();
        fs::write(tmp.join("a/.versteckt"), b"123").unwrap();
        fs::write(tmp.join("a/tief/zwei.txt"), b"1234567").unwrap();
        let nie = AtomicBool::new(false);
        let orte = HashMap::from([(PathBuf::from("/"), "ext4".to_string())]);
        let a = tmp.join("a");
        assert_eq!(zaehlen(&a, Art::Anzahl { versteckte: false }, &orte, &nie), Some(2));
        assert_eq!(zaehlen(&a, Art::Anzahl { versteckte: true }, &orte, &nie), Some(3));
        assert_eq!(zaehlen(&a, Art::Gesamt, &orte, &nie), Some(15));
        assert_eq!(zaehlen(&tmp.join("fehlt"), Art::Anzahl { versteckte: false }, &orte, &nie), None);

        // Liegt der Ordner unter einer Netzfreigabe, wird nicht hineingeschaut
        let netz = HashMap::from([(PathBuf::from("/"), "ext4".to_string()), (tmp.clone(), "cifs".to_string())]);
        assert_eq!(zaehlen(&a, Art::Anzahl { versteckte: false }, &netz, &nie), None);
        assert!(auf_der_platte(Path::new("/home/x"), &orte));
        assert!(!auf_der_platte(Path::new("/run/user/1000/kio-fuse-ab/smb/nas"),
            &HashMap::from([(PathBuf::from("/run/user/1000/kio-fuse-ab"), "fuse.kio-fuse".to_string())])));

        // Abgebrochen zählt nicht
        assert_eq!(zaehlen(&a, Art::Gesamt, &orte, &AtomicBool::new(true)), None);
        fs::remove_dir_all(&tmp).unwrap();
    }
}
