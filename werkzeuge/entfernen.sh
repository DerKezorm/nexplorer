#!/usr/bin/env bash
# Nimmt zurück, was installieren.sh angelegt hat. Einstellungen und Papierkorb bleiben unberührt.
set -euo pipefail
daten="${XDG_DATA_HOME:-$HOME/.local/share}"
# Andere Programme bekommen wieder den Dialog des Desktops (ändert nichts, wenn er nicht eingeschaltet war)
[ -x "$HOME/.local/bin/nexplorer" ] && "$HOME/.local/bin/nexplorer" --portal-aus >/dev/null || true
# Ordner öffnen sich wieder in der Dateiverwaltung von vorher (nimmt auch den D-Bus-Dienst weg)
[ -x "$HOME/.local/bin/nexplorer" ] && "$HOME/.local/bin/nexplorer" --standard-aus >/dev/null || true
rm -f "$HOME/.local/bin/nexplorer" \
      "$daten/applications/dev.nexapps.nexplorer.desktop" \
      "$daten/icons/hicolor/scalable/apps/dev.nexapps.nexplorer.svg" \
      "$daten/dbus-1/services/dev.nexapps.nexplorer.FileManager1.service" \
      "$daten/xdg-desktop-portal/portals/nexplorer.portal" \
      "$daten/dbus-1/services/org.freedesktop.impl.portal.desktop.nexplorer.service"
command -v update-desktop-database >/dev/null && update-desktop-database -q "$daten/applications" || true
command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1 || true
busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null 2>&1 || true
echo "nexplorer entfernt."
