#!/usr/bin/env bash
# Dibuja el panel y los ajustes con ventanas inventadas. No pide permisos, no toca el
# Cmd+Tab y usa otro identificador, así que no cambia tu winswitch ni sus ajustes.
# Las capturas quedan en target/selftest/. Idioma: ./scripts/selftest.sh en
set -euo pipefail

cd "$(dirname "$0")/.."

ID="io.github.jehicoob.winswitch.selftest"
APP="target/selftest/winswitch.app"
cargo build --release --locked --features selftest --target-dir target/selftest-build
rm -rf target/selftest
mkdir -p "$APP/Contents/MacOS"
cp assets/Info.plist "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleIdentifier $ID" "$APP/Contents/Info.plist"
cp target/selftest-build/release/winswitch "$APP/Contents/MacOS/winswitch"
codesign --force --options runtime --timestamp=none --identifier "$ID" --sign - "$APP" 2>/dev/null

defaults delete "$ID" >/dev/null 2>&1 || true
defaults write "$ID" AppleLanguages -array "${1:-es}"
out="$(WINSWITCH_SELFTEST="$PWD/target/selftest" perl -e 'alarm 50; exec @ARGV' \
  "$APP/Contents/MacOS/winswitch" 2>&1)" || { echo "$out"; exit 1; }
defaults delete "$ID" >/dev/null 2>&1 || true
echo "$out"
! grep -q '^FALLA' <<<"$out"
