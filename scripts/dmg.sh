#!/usr/bin/env bash
# Genera target/winswitch-<versión>.dmg con la app y un acceso a /Applications
# para instalar arrastrando, igual que Reins.
set -euo pipefail

cd "$(dirname "$0")/.."

./scripts/bundle.sh

VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
STAGE="target/dmg"
DMG="target/winswitch-$VERSION.dmg"

rm -rf "$STAGE" "$DMG"
mkdir -p "$STAGE"
ditto target/winswitch.app "$STAGE/winswitch.app"
ln -s /Applications "$STAGE/Applications"

hdiutil create -quiet -volname "winswitch $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"

(cd target && shasum -a 256 "$(basename "$DMG")" > "$(basename "$DMG").sha256")
echo "Listo: $DMG"
