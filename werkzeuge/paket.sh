#!/usr/bin/env bash
# Baut das pacman-Paket aus diesem Checkout: paket/nexplorer-<version>-x86_64.pkg.tar.zst
# Installieren: sudo pacman -U paket/nexplorer-*.pkg.tar.zst
set -euo pipefail
cd "$(dirname "$0")/../paket"
rm -f nexplorer-*.pkg.tar.zst
makepkg -f --noconfirm "$@"
git checkout -q -- PKGBUILD   # makepkg schreibt die Version hinein; die kommt ohnehin aus git
echo "Paket: paket/$(ls nexplorer-*.pkg.tar.zst)"
