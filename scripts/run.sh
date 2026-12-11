#!/usr/bin/env bash
# Empaqueta, abre la app con `open` (para que el permiso sea de winswitch y no
# de la terminal) y muestra su log. Ctrl+C aquí solo deja de seguir el log;
# para parar la app: `pkill -INT -x winswitch`.
set -euo pipefail

cd "$(dirname "$0")/.."

LOG="target/winswitch.log"
pkill -INT -x winswitch 2>/dev/null || true

./scripts/bundle.sh
: > "$LOG"
open --stderr "$PWD/$LOG" --stdout "$PWD/$LOG" target/winswitch.app
tail -f "$LOG"
