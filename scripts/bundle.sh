#!/usr/bin/env bash
# Compila en release y empaqueta target/winswitch.app firmado con hardened runtime.
#
# Firma, por orden de preferencia:
#   1. WINSWITCH_SIGN_IDENTITY: una identidad de tu lista de llaveros.
#   2. El certificado propio de scripts/create-signing-cert.sh (si existe).
#   3. Ad-hoc. macOS ata los permisos a la firma y la ad-hoc cambia en cada
#      compilación: habrá que volver a conceder Accesibilidad y Grabación de pantalla.
set -euo pipefail

cd "$(dirname "$0")/.."

BUNDLE_ID="io.github.jehicoob.winswitch"
APP="target/winswitch.app"
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)"
SIGN_DIR="${WINSWITCH_SIGNING_DIR:-$HOME/.config/winswitch/signing}"
SIGN_KEYCHAIN="$SIGN_DIR/winswitch-signing.keychain-db"
SIGN_NAME="winswitch-signing"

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
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp assets/icon/winswitch.icns "$APP/Contents/Resources/winswitch.icns"
cp assets/Info.plist "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" "$APP/Contents/Info.plist"
cp "$BIN" "$APP/Contents/MacOS/winswitch"

# Hardened runtime: impide inyectar código (DYLD_*, librerías sin firmar) en un
# proceso que tiene permisos de teclado y pantalla. Sin sello de tiempo: no hace falta
# fuera del Developer ID de Apple y evita una llamada de red.
SIGN_FLAGS=(--force --options runtime --timestamp=none --identifier "$BUNDLE_ID")

ORIGINAL_KEYCHAINS=()

restore_keychains() {
  security list-keychains -d user -s "${ORIGINAL_KEYCHAINS[@]}"
  security lock-keychain "$SIGN_KEYCHAIN" || true
}

sign_with_own_keychain() {
  local line
  while IFS= read -r line; do
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line#\"}"
    ORIGINAL_KEYCHAINS+=("${line%\"}")
  done < <(security list-keychains -d user)

  # codesign solo busca identidades en la lista de llaveros: se añade el nuestro
  # mientras firma; la lista se restaura y el llavero se bloquea aunque algo falle.
  trap restore_keychains EXIT
  security unlock-keychain -p "$(cat "$SIGN_DIR/keychain.password")" "$SIGN_KEYCHAIN"
  security list-keychains -d user -s "${ORIGINAL_KEYCHAINS[@]}" "$SIGN_KEYCHAIN"
  codesign "${SIGN_FLAGS[@]}" --sign "$SIGN_NAME" "$APP"
  restore_keychains
  trap - EXIT
}

if [[ -n "${WINSWITCH_SIGN_IDENTITY:-}" ]]; then
  codesign "${SIGN_FLAGS[@]}" --sign "$WINSWITCH_SIGN_IDENTITY" "$APP"
  SIGNED_WITH="$WINSWITCH_SIGN_IDENTITY"
elif [[ -f "$SIGN_KEYCHAIN" ]]; then
  sign_with_own_keychain
  SIGNED_WITH="$SIGN_NAME"
else
  codesign "${SIGN_FLAGS[@]}" --sign - "$APP"
  SIGNED_WITH="ad-hoc"
  echo "Aviso: firma ad-hoc. Tras reinstalar habrá que volver a conceder los permisos."
  echo "Para evitarlo: ./scripts/create-signing-cert.sh (una sola vez)."
fi

codesign --verify --strict "$APP"
echo "Listo: $APP ($VERSION, firma: $SIGNED_WITH, hardened runtime)"
