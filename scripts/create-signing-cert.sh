#!/usr/bin/env bash
# Crea, una sola vez, un certificado de firma de código autofirmado para winswitch.
#
# Para qué: macOS ata los permisos (Accesibilidad, Grabación de pantalla) a la firma.
# Con firma ad-hoc cambian en cada compilación; con este certificado se conservan.
#
# Dónde queda (fuera del repositorio):
#   ~/.config/winswitch/signing/winswitch-signing.keychain-db  llavero propio con la clave privada
#   ~/.config/winswitch/signing/keychain.password               contraseña del llavero (0600)
#   ~/.config/winswitch/signing/certificate.pem                certificado público
# El llavero no se añade a tu lista de llaveros: scripts/bundle.sh lo usa solo mientras firma
# y lo vuelve a bloquear.
#
# Seguridad: quien tenga esta clave puede firmar programas que macOS tratará como
# winswitch, con sus permisos. No la compartas ni la subas a ningún sitio. Si la pierdes
# o se filtra, borra la carpeta, vuelve a ejecutar este script y concede los permisos otra vez.
set -euo pipefail

DIR="${WINSWITCH_SIGNING_DIR:-$HOME/.config/winswitch/signing}"
KEYCHAIN="$DIR/winswitch-signing.keychain-db"
NAME="winswitch-signing"
# LibreSSL del sistema: su PKCS#12 lo importa `security` (el de OpenSSL 3 no, por defecto).
OPENSSL=/usr/bin/openssl

if [[ -e "$KEYCHAIN" ]]; then
  echo "Ya existe un certificado en $DIR. No se toca."
  exit 0
fi

umask 077
mkdir -p "$DIR"
chmod 700 "$DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

WINSWITCH_KEYCHAIN_PASSWORD="$("$OPENSSL" rand -hex 32)"
export WINSWITCH_KEYCHAIN_PASSWORD
printf '%s' "$WINSWITCH_KEYCHAIN_PASSWORD" > "$DIR/keychain.password"

"$OPENSSL" req -x509 -newkey rsa:3072 -sha256 -days 3650 -nodes \
  -keyout "$WORK/key.pem" -out "$DIR/certificate.pem" -subj "/CN=$NAME" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning" 2>/dev/null
"$OPENSSL" pkcs12 -export -name "$NAME" -inkey "$WORK/key.pem" -in "$DIR/certificate.pem" \
  -out "$WORK/identity.p12" -passout env:WINSWITCH_KEYCHAIN_PASSWORD

security create-keychain -p "$WINSWITCH_KEYCHAIN_PASSWORD" "$KEYCHAIN"
security set-keychain-settings -l "$KEYCHAIN"
security unlock-keychain -p "$WINSWITCH_KEYCHAIN_PASSWORD" "$KEYCHAIN"
security import "$WORK/identity.p12" -k "$KEYCHAIN" -P "$WINSWITCH_KEYCHAIN_PASSWORD" \
  -T /usr/bin/codesign >/dev/null
# Permite a codesign usar la clave sin diálogos.
security set-key-partition-list -S apple-tool:,apple:,codesign: -s \
  -k "$WINSWITCH_KEYCHAIN_PASSWORD" "$KEYCHAIN" >/dev/null
security lock-keychain "$KEYCHAIN"

FINGERPRINT="$("$OPENSSL" x509 -in "$DIR/certificate.pem" -noout -fingerprint -sha256 | cut -d= -f2)"
echo "Certificado «${NAME}» creado en ${DIR}"
echo "SHA-256: $FINGERPRINT"
echo "Copia de seguridad: guarda esa carpeta en tu gestor de contraseñas o en un lugar cifrado."
