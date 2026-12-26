use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    // Farbschemata wie in Dolphin über KColorScheme (KDE Frameworks); fehlt es, baut nexplorer ohne das Menü
    let kcs = std::path::Path::new("/usr/include/KF6/KColorScheme");
    let mit_farbschema = kcs.join("kcolorschememanager.h").exists();
    if mit_farbschema {
        println!("cargo:rustc-link-lib=KF6ColorScheme");
    }
    // Der Dialog fürs Portal legt sich über KWindowSystem vor das Programm, das fragt; fehlt es, steht er für sich
    let kws = std::path::Path::new("/usr/include/KF6/KWindowSystem");
    let mit_fenstersystem = kws.join("kwindowsystem.h").exists();
    if mit_fenstersystem {
        println!("cargo:rustc-link-lib=KF6WindowSystem");
    }
    // Farbiger Quelltext in der Schnellansicht über KSyntaxHighlighting (wie Kate); fehlt es, bleibt er einfarbig
    let ksh = std::path::Path::new("/usr/include/KF6/KSyntaxHighlighting");
    let mit_farbtext = ksh.join("KSyntaxHighlighting/Repository").exists();
    if mit_farbtext {
        println!("cargo:rustc-link-lib=KF6SyntaxHighlighting");
    }
    // Was KDE beisteuert (OK, Abbrechen …) in der Sprache der Oberfläche; fehlt es, bleibt es bei der des Systems
    let ki18n = std::path::Path::new("/usr/include/KF6/KI18n");
    let mit_ki18n = ki18n.join("KLocalizedString").exists();
    if mit_ki18n {
        println!("cargo:rustc-link-lib=KF6I18n");
    }
    let builder = CxxQtBuilder::new_qml_module(
        QmlModule::new("dev.nexapps.nexplorer").qml_files(["qml/Hauptfenster.qml", "qml/Fenster.qml", "qml/Fensterzug.qml", "qml/Fensterknoepfe.qml", "qml/Fensterrand.qml", "qml/Einstellungen.qml", "qml/Dateiliste.qml", "qml/Pfadleiste.qml", "qml/Auswahlmaus.qml", "qml/Umbenennfeld.qml", "qml/Auftragsanzeige.qml",
            "qml/Konfliktfenster.qml", "qml/Schnellansicht.qml", "qml/Seite.qml", "qml/Suchregeln.qml", "qml/Sterne.qml", "qml/Teilendialog.qml", "qml/Mittelleiste.qml", "qml/Symbolknopf.qml", "qml/Symbol.qml", "qml/Gruppenkopf.qml", "qml/Netzwerkansicht.qml", "qml/Nextransdialog.qml", "qml/Befehlspalette.qml", "qml/Netzlaufwerkdialog.qml", "qml/Anmeldedialog.qml", "qml/Schlagwortpunkte.qml", "qml/Schlagwortdialog.qml", "qml/Favoritdialog.qml", "qml/Arbeitsbereichdialog.qml", "qml/Dialogfenster.qml", "qml/Gruppe.qml", "qml/Angabe.qml", "qml/Segmente.qml", "qml/Einstellungsfenster.qml",
            "qml/Ordnerspalte.qml", "qml/Spaltengriff.qml", "qml/Ziehzeiger.qml", "qml/Maustasten.qml", "qml/Vorschauspalte.qml", "qml/Vorschauspieler.qml", "qml/Menuepunkt.qml", "qml/Menue.qml", "qml/Menuetrenner.qml", "qml/Packdialog.qml", "qml/Seriendialog.qml", "qml/Bilddialog.qml", "qml/Verlaufsfenster.qml", "qml/Belegtdialog.qml", "qml/Gitzeichen.qml", "qml/Fotozeichen.qml", "qml/Infoleiste.qml", "qml/Vergleichsfenster.qml", "qml/Fassungenfenster.qml", "qml/PdfFenster.qml", "qml/Pdfblatt.qml", "qml/PdfAnsicht.qml", "qml/Zoomflaeche.qml", "qml/Zoomrad.qml", "qml/Statistikfenster.qml", "qml/Aufraeumenfenster.qml", "qml/Werkzeugleiste.qml", "qml/Suchfeld.qml", "qml/Werkzeugleistendialog.qml",
            "qml/Anordnung.qml", "qml/Andockziel.qml", "qml/Bereich.qml", "qml/Tableiste.qml", "qml/Ordnersymboldialog.qml", "qml/Symbolwahl.qml", "qml/Farbreihe.qml", "qml/Eingabeknopf.qml", "qml/Suchdialog.qml", "qml/Programmwahl.qml", "qml/Eigenschaftsdialog.qml", "qml/Seitenleiste.qml", "qml/Dateidialog.qml", "qml/Frage.qml", "qml/Passwortfrage.qml", "qml/Archivfrage.qml", "qml/Laufwerkfrage.qml", "qml/Musterauswahl.qml", "qml/Startordnerknopf.qml", "qml/Startordnerliste.qml", "qml/Schlagwortwahl.qml", "qml/Bedingungen.qml", "qml/Regelbalken.qml", "qml/Regelfenster.qml", "qml/Vorschlagsfenster.qml", "qml/Ordnerregelliste.qml", "qml/Namenssuche.qml", "qml/Importfenster.qml", "qml/Apfelfrage.qml", "qml/Ueberfenster.qml"]),
    )
    .qt_module("Gui")
    .qt_module("Widgets")
    .qt_module("Quick")
    .qt_module("Svg")
    .qt_module("Network")
    .qrc("symbole/symbole.qrc")
    .files(["src/anordnung.rs", "src/ordnermodell.rs", "src/orte.rs", "src/dienst.rs", "src/eigenschaften.rs", "src/auftraege.rs", "src/schnellansicht.rs", "src/netzwerk.rs", "src/schlagwortliste.rs", "src/lucide.rs", "src/suchliste.rs", "src/programme.rs", "src/ansichten.rs", "src/geraete.rs", "src/vergleich.rs", "src/fassungen.rs", "src/statistik.rs", "src/pruefsummen.rs", "src/metadaten.rs", "src/dienstmenues.rs", "src/darstellung.rs", "src/nextrans.rs", "src/nexpaper.rs", "src/bild.rs", "src/pdf.rs", "src/ablage.rs", "src/aufraeumen.rs", "src/dateiwahl.rs", "src/portal.rs", "src/archivpasswort.rs", "src/ordnerregeln.rs", "src/namen.rs", "src/fotoimport.rs", "src/apfel.rs", "src/ueber.rs", "src/sprache.rs"])
    .include_dir("cpp")
    .cpp_file("cpp/system.cpp")
    .cpp_file("cpp/vorschau.cpp")
    .cpp_file("cpp/bild.cpp")
    .cpp_file("cpp/farben.cpp")
    .cpp_file("cpp/sprache.cpp");
    // SAFETY: nur Suchpfade und Schalter für den C++-Teil
    let builder = unsafe {
        builder.cc_builder(|cc| {
            if mit_farbschema {
                cc.include(kcs);
                cc.define("NEX_KCOLORSCHEME", None);
            }
            if mit_fenstersystem {
                cc.include(kws);
                cc.define("NEX_KWINDOWSYSTEM", None);
            }
            if mit_ki18n {
                cc.include(ki18n);
                cc.define("NEX_KI18N", None);
            }
            if mit_farbtext {
                cc.include(ksh);
                cc.define("NEX_KSYNTAXHIGHLIGHTING", None);
            }
        })
    };
    builder.build();
}
