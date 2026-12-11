#!/usr/bin/env bash
# Compila en release y empaqueta target/winswitch.app firmado.
#
# Firma: macOS asocia el permiso de Accesibilidad a la firma. Con firma ad-hoc
# (por defecto) cambia en cada compilación y hay que volver a conceder el permiso.
# Para evitarlo, crea un certificado de firma de código autofirmado en Acceso a
# Llaveros y exporta WINSWITCH_SIGN_IDENTITY="<nombre del certificado>".
set -euo pipefail

cd "$(dirname "$0")/.."

BUNDLE_ID="local.personal.winswitch"
APP="target/winswitch.app"
IDENTITY="${WINSWITCH_SIGN_IDENTITY:--}"
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"

if [[ "${WINSWITCH_UNIVERSAL:-0}" == 1 ]]; then
  # Binario universal (Apple Silicon + Intel), como el de las releases.
  # Requiere: rustup target add aarch64-apple-darwin x86_64-apple-darwin
  cargo build --release --locked --target aarch64-apple-darwin
  cargo build --release --locked --target x86_64-apple-darwin
  mkdir -p target/universal
  lipo -create -output target/universal/winswitch \
    target/aarch64-apple-darwin/release/winswitch \
    target/x86_64-apple-darwin/release/winswitch
  BIN="target/universal/winswitch"
else
  cargo build --release --locked
  BIN="target/release/winswitch"
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp assets/Info.plist "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" "$APP/Contents/Info.plist"
cp "$BIN" "$APP/Contents/MacOS/winswitch"

codesign --force --sign "$IDENTITY" --identifier "$BUNDLE_ID" "$APP"

if [[ "$IDENTITY" == "-" ]]; then
  echo "Aviso: firma ad-hoc. Tras cada recompilación tendrás que volver a conceder Accesibilidad."
fi
echo "Listo: $APP ($VERSION)"
