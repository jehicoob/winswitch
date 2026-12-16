#!/usr/bin/env bash
# Desinstala winswitch: cierra la app, restaura el Cmd+Tab nativo, quita el
# arranque al iniciar sesión, borra /Applications/winswitch.app y retira sus
# permisos de Accesibilidad y Grabación de pantalla.
set -euo pipefail

BUNDLE_ID="io.github.jehicoob.winswitch"
DEST="/Applications/winswitch.app"
BIN="$DEST/Contents/MacOS/winswitch"

pkill -INT -x winswitch 2>/dev/null || true

if [[ -x "$BIN" ]]; then
  "$BIN" --disable-login-item || true
  "$BIN" --restore-native || true
  rm -rf "$DEST"
  echo "Eliminado $DEST."
else
  echo "No hay ninguna copia en $DEST."
fi

tccutil reset Accessibility "$BUNDLE_ID" >/dev/null 2>&1 \
  && echo "Permiso de Accesibilidad retirado." \
  || echo "Quita winswitch a mano de Ajustes › Privacidad y seguridad › Accesibilidad si sigue en la lista."
defaults delete "$BUNDLE_ID" >/dev/null 2>&1 && echo "Preferencias del sistema para winswitch borradas." || true
tccutil reset ScreenCapture "$BUNDLE_ID" >/dev/null 2>&1 \
  && echo "Permiso de Grabación de pantalla retirado." \
  || echo "Quita winswitch a mano de Ajustes › Privacidad y seguridad › Grabación de pantalla si sigue en la lista."
