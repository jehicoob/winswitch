#!/usr/bin/env bash
# Compila, instala en /Applications/winswitch.app y la abre.
# Si ya había una copia en ejecución, la cierra antes (restaura el Cmd+Tab nativo).
set -euo pipefail

cd "$(dirname "$0")/.."

DEST="/Applications/winswitch.app"

./scripts/bundle.sh

if pgrep -x winswitch >/dev/null; then
  pkill -INT -x winswitch
  for _ in {1..20}; do pgrep -x winswitch >/dev/null || break; sleep 0.1; done
fi

rm -rf "$DEST"
ditto target/winswitch.app "$DEST"
open "$DEST"

echo "Instalado en $DEST."
echo "Si es la primera vez (o la firma cambió), concede Accesibilidad a winswitch en"
echo "Ajustes del Sistema › Privacidad y seguridad › Accesibilidad. Se activa sola."
echo "«Abrir al iniciar sesión» está en su icono de la barra de menús."
