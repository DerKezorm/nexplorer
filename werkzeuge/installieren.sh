#!/usr/bin/env bash
# Baut nexplorer und installiert ihn für den eigenen Benutzer (ohne sudo):
#   ~/.local/bin/nexplorer                                   das Programm
#   ~/.local/share/applications/dev.nexapps.nexplorer.desktop Startmenü-Eintrag
#   ~/.local/share/icons/hicolor/scalable/apps/dev.nexapps.nexplorer.svg
#       das Zeichen auf weißer Kachel
#   ~/.local/share/xdg-desktop-portal/portals/nexplorer.portal
#   ~/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.nexplorer.service
#       der Öffnen- und Speichern-Dialog für andere Programme; gilt erst nach dem Schalter in den Einstellungen
#       (oder: nexplorer --portal-an)
# Zum Standard-Dateimanager wird nexplorer dadurch nicht; das macht der Schalter in den Einstellungen
# (oder: nexplorer --standard-an), samt dem D-Bus-Dienst für „Im Ordner anzeigen“.
# Rückgängig: werkzeuge/entfernen.sh
set -euo pipefail

cd "$(dirname "$0")/.."
cargo build --release -p nexplorer

daten="${XDG_DATA_HOME:-$HOME/.local/share}"
programm="$HOME/.local/bin/nexplorer"

install -Dm755 target/release/nexplorer "$programm"

# Immer die weiße Kachel, auch bei dunklem Farbschema
install -Dm644 "crates/nexplorer/symbol/nexplorer-hell.svg" \
    "$daten/icons/hicolor/scalable/apps/dev.nexapps.nexplorer.svg"
touch "$daten/icons/hicolor" 2>/dev/null || true

install -d "$daten/applications"
cat > "$daten/applications/dev.nexapps.nexplorer.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=nexplorer
GenericName=Dateiverwaltung
Comment=Dateien und Ordner verwalten
Exec=$programm %u
Icon=dev.nexapps.nexplorer
Terminal=false
Categories=Qt;KDE;System;FileTools;FileManager;
MimeType=inode/directory;x-scheme-handler/nextrans;x-scheme-handler/nexpaper;
StartupNotify=true
StartupWMClass=nexplorer
X-GNOME-UsesNotifications=true
Keywords=Dateien;Ordner;Explorer;Dateimanager;
DESKTOP

install -d "$daten/dbus-1/services"
install -Dm644 paket/nexplorer.portal "$daten/xdg-desktop-portal/portals/nexplorer.portal"
cat > "$daten/dbus-1/services/org.freedesktop.impl.portal.desktop.nexplorer.service" <<SERVICE
[D-BUS Service]
Name=org.freedesktop.impl.portal.desktop.nexplorer
Exec=$programm --portal
SERVICE

# Menü und D-Bus sollen die neuen Dateien gleich kennen
command -v update-desktop-database >/dev/null && update-desktop-database -q "$daten/applications" || true
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true

echo "nexplorer installiert: $programm"
