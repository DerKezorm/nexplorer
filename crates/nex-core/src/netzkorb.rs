//! Der Papierkorb eines NAS (Synology): Ist er eingeschaltet, legt der Server Gelöschtes je Freigabe in den Ordner
//! `#recycle`, mit demselben Weg wie vorher (`Fotos/2024/a.jpg` → `Fotos/#recycle/2024/a.jpg`). nexplorer kann ihn
//! nicht einschalten und nicht versprechen, dass etwas dort landet; es zeigt ihn nur, wo es ihn gibt.
//!
//! [`suchen`] und [`tiefster`] fassen das Laufwerk an und können bei einem hängenden Server lange dauern: nur im
//! eigenen Thread.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::dateiop::{self, Bericht, Stand, Steuerung};

const NAME: &str = "#recycle";

/// Der Papierkorb der Freigabe, in der `ordner` liegt; `oben`: ihr Einhängepunkt, weiter hinauf wird nicht gesucht.
/// Nur einer, den man auch lesen darf (manche sind allein für Verwalter).
pub fn suchen(ordner: &Path, oben: &Path) -> Option<PathBuf> {
    ordner.ancestors().take_while(|o| o.starts_with(oben)).map(|o| o.join(NAME)).find(|k| fs::read_dir(k).is_ok())
}

/// (Freigabe, Weg im Papierkorb), wenn `pfad` der Papierkorb eines NAS ist oder darin liegt
fn zerlegen(pfad: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut teile = pfad.components();
    let mut freigabe = PathBuf::new();
    loop {
        match teile.next()? {
            Component::Normal(n) if n == NAME => return Some((freigabe, teile.as_path().to_path_buf())),
            t => freigabe.push(t),
        }
    }
}

/// Der Name der Freigabe, wenn `pfad` in ihrem Papierkorb liegt (oder er selbst ist)
pub fn freigabe(pfad: &Path) -> Option<String> {
    zerlegen(pfad).map(|(f, _)| f.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

/// Wo in `korb` das Gelöschte aus `ordner` liegt, sonst der nächste Ordner darüber, den es dort gibt
pub fn tiefster(korb: &Path, ordner: &Path) -> PathBuf {
    let weg = korb.parent().and_then(|f| ordner.strip_prefix(f).ok()).unwrap_or(Path::new(""));
    weg.ancestors().map(|w| korb.join(w)).find(|p| p.is_dir()).unwrap_or_else(|| korb.to_path_buf())
}

/// Je Eintrag (jetzt, vorher). Einen Ordner, den es am alten Platz noch gibt, vertreten die Einträge darin: Im
/// Papierkorb steht der ganze Weg, auch wenn nur eine Datei daraus gelöscht wurde.
fn paare(pfade: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let mut aus = Vec::new();
    let mut offen: Vec<PathBuf> = pfade.iter().rev().cloned().collect();
    let echter_ordner = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    while let Some(p) = offen.pop() {
        let Some((freigabe, weg)) = zerlegen(&p) else { continue };
        let ziel = if weg.as_os_str().is_empty() { freigabe } else { freigabe.join(weg) };
        if echter_ordner(&p) && ziel.is_dir() {
            let mut kinder: Vec<PathBuf> = fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).collect();
            kinder.sort_by(|a, b| b.cmp(a));
            offen.extend(kinder);
        } else {
            aus.push((p, ziel));
        }
    }
    aus
}

/// Legt Einträge an ihren alten Platz zurück; was es dort wieder gibt, bleibt, wie es ist (steht als Fehler da)
pub fn zuruecklegen(pfade: &[PathBuf], steuerung: &Steuerung, melden: &mut dyn FnMut(&Stand)) -> Bericht {
    dateiop::verschieben_genau(&paare(pfade), steuerung, melden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finden_und_zuruecklegen() {
        let t = tempfile::tempdir().unwrap();
        let (oben, f) = (t.path().join("mnt"), t.path().join("mnt/Fotos"));
        let korb = f.join(NAME);
        fs::create_dir_all(f.join("2024/Rom")).unwrap();
        assert_eq!(suchen(&f.join("2024/Rom"), &oben), None);
        fs::create_dir_all(korb.join("2024/weg/tief")).unwrap();
        assert_eq!(suchen(&f.join("2024/Rom"), &oben), Some(korb.clone()));
        assert_eq!(suchen(&f, &oben), Some(korb.clone()));
        assert_eq!(suchen(&f.join("2024"), &f.join("2024")), None, "nicht über den Einhängepunkt hinaus");
        assert_eq!(tiefster(&korb, &f.join("2024/Rom")), korb.join("2024"));
        assert_eq!(tiefster(&korb, &f), korb.join(""));
        assert_eq!(freigabe(&korb.join("2024")).as_deref(), Some("Fotos"));
        assert_eq!(freigabe(&korb).as_deref(), Some("Fotos"));
        assert_eq!(freigabe(&f.join("a#recycle")), None);

        fs::write(korb.join("2024/a.jpg"), "a").unwrap();
        fs::write(korb.join("2024/b.jpg"), "alt").unwrap();
        fs::write(f.join("2024/b.jpg"), "neu").unwrap();
        fs::write(korb.join("2024/weg/tief/c.jpg"), "c").unwrap();
        fs::write(korb.join("oben.txt"), "o").unwrap();
        // „2024“ gibt es noch: nur das Gelöschte darin; „weg“ kommt als ganzer Ordner zurück
        let b = zuruecklegen(&[korb.join("2024")], &Steuerung::default(), &mut |_| {});
        assert_eq!((b.erledigt, b.fehler.len()), (2, 1), "{:?}", b.fehler);
        let lies = |p: PathBuf| fs::read_to_string(p).unwrap();
        assert_eq!(lies(f.join("2024/a.jpg")), "a");
        assert_eq!(lies(f.join("2024/weg/tief/c.jpg")), "c");
        assert_eq!(lies(f.join("2024/b.jpg")), "neu");
        assert_eq!(lies(korb.join("2024/b.jpg")), "alt");
        // Der Papierkorb selbst: alles darin
        fs::remove_file(f.join("2024/b.jpg")).unwrap();
        let b = zuruecklegen(std::slice::from_ref(&korb), &Steuerung::default(), &mut |_| {});
        assert_eq!((b.erledigt, b.fehler.len()), (2, 0), "{:?}", b.fehler);
        assert_eq!([lies(f.join("oben.txt")), lies(f.join("2024/b.jpg"))], ["o", "alt"]);
        assert!(zuruecklegen(&[f.join("oben.txt")], &Steuerung::default(), &mut |_| {}).ziele.is_empty());
    }
}
