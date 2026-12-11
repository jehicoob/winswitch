# winswitch

Selector de ventanas para macOS al estilo de Alt+Tab de Windows, escrito en Rust.
Sustituye el Cmd+Tab nativo (que cambia entre **apps**) por un selector de **ventanas**.

Objetivo a largo plazo: un nivel de funcionalidad comparable a AltTab.
Estado actual: MVP funcional (v0.1).

## Uso

| Tecla | Acción |
|---|---|
| Cmd+Tab | Abre el selector en la ventana anterior. Con Cmd pulsado, cada Tab avanza |
| Cmd+Shift+Tab | Retrocede (o abre empezando por la última ventana) |
| ← → ↑ ↓ | Mueve la selección |
| Soltar Cmd / Return | Enfoca la ventana seleccionada |
| Esc | Cancela |

Un Cmd+Tab rápido (menos de 120 ms) cambia a la ventana anterior sin mostrar el panel.

## Requisitos

- macOS 14 o posterior, con Apple Silicon o Intel.
- Rust estable (edición 2024).
- Permiso de **Accesibilidad** (obligatorio): interceptar Cmd+Tab, listar y enfocar ventanas.
- Permiso de **Grabación de pantalla** (opcional): previsualizaciones de las ventanas.
  Sin él, cada ventana se muestra con el icono de su app. macOS pide salir y volver a
  abrir winswitch tras concederlo; también se puede activar desde el menú.

## Instalar

```bash
./scripts/install.sh       # compila e instala /Applications/winswitch.app, y la abre
./scripts/uninstall.sh     # la cierra, quita el inicio de sesión, la borra y retira el permiso
./scripts/dmg.sh           # genera target/winswitch-<versión>.dmg (+ .sha256) para otro Mac
```

Con el `.dmg`: ábrelo y arrastra winswitch a Aplicaciones. Como no está firmado
por Apple, en otro Mac la primera vez hay que abrirlo con clic derecho › Abrir (Gatekeeper).

### Desde una release de GitHub

El repositorio es privado, así que la descarga necesita `gh` autenticado:

```bash
gh release download --repo jehicoob/winswitch --pattern 'winswitch-*.dmg*' --dir ~/Downloads
cd ~/Downloads && shasum -a 256 -c winswitch-*.dmg.sha256 && open winswitch-*.dmg
```

Si macOS dice que la app «está dañada» (cuarentena de una descarga sin firma de Apple):
`xattr -dr com.apple.quarantine /Applications/winswitch.app`.

## Publicar una versión

1. Sube `version` en `Cargo.toml` y ejecuta `cargo build` para actualizar `Cargo.lock`.
2. Haz commit, crea la etiqueta y súbela:

   ```bash
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

3. `.github/workflows/release.yml` valida (`ci.yml`), construye el `.dmg` universal
   (Apple Silicon + Intel), comprueba arquitecturas, versión, firma y checksum, y publica la
   release con el `.dmg` y su `.sha256`. Primero crea un borrador y después lo publica.
   Nunca sobrescribe una release existente.

Ejecutar el workflow a mano (`gh workflow run "winswitch Release"`) construye y valida
sin publicar: el `.dmg` queda como artefacto del run.

El `.dmg` universal también se puede construir en local:
`rustup target add aarch64-apple-darwin x86_64-apple-darwin && WINSWITCH_UNIVERSAL=1 ./scripts/dmg.sh`.

La primera vez, macOS pedirá el permiso de Accesibilidad. Concédelo en
Ajustes del Sistema › Privacidad y seguridad › Accesibilidad: winswitch lo detecta
y se activa sin reiniciarlo.

Desde el icono de la barra de menús puedes:

- ver el estado (activo o esperando el permiso);
- activar «Abrir al iniciar sesión» (`SMAppService`);
- salir con «Salir y restaurar Cmd+Tab» (Cmd+Q con el menú abierto).

## Desarrollo

```bash
cargo test                 # tests de la lógica pura (selección y teclado)
./scripts/run.sh           # empaqueta target/winswitch.app, lo abre y muestra el log
pkill -INT -x winswitch    # detiene la app y restaura el Cmd+Tab nativo
```

Ábrelo siempre como `.app` (vía `open`). Si ejecutas el binario directamente
desde la terminal, macOS atribuye el permiso a la terminal.

Opciones de línea de comandos: `--version`, `--restore-native` y `--disable-login-item`.

### Firma estable (recomendado si compilas)

macOS ata los permisos a la firma. Con firma ad-hoc cambian en cada compilación y hay
que concederlos otra vez. Para evitarlo, una sola vez:

```bash
./scripts/create-signing-cert.sh
```

Crea un certificado autofirmado en un llavero propio, fuera del repositorio
(`~/.config/winswitch/signing/`, permisos 0700/0600). `scripts/bundle.sh` lo usa
automáticamente: lo añade a la lista de llaveros solo mientras firma, la restaura y lo
vuelve a bloquear. También admite `WINSWITCH_SIGN_IDENTITY=<identidad>` para firmar con
otra identidad de tus llaveros.

**Seguridad de esa clave.** Quien la tenga puede firmar programas que macOS tratará como
winswitch, con acceso al teclado y a la pantalla. No la compartas ni la subas a ningún
sitio; guarda una copia de la carpeta en un lugar cifrado. Si se filtra o la pierdes,
borra la carpeta, vuelve a crearla y concede los permisos otra vez: un certificado
autofirmado no se puede revocar. La contraseña del llavero está en un archivo 0600 junto a
él: protege frente a copias accidentales, no frente a malware que se ejecute con tu usuario.

## Seguridad

- **Hardened runtime** en todas las firmas (local y releases; la CI lo comprueba): impide
  inyectar código en winswitch, que tiene permisos de teclado y pantalla.
- **Releases**: firma ad-hoc (sin claves en la CI), `.dmg` con `.sha256`, acciones fijadas
  por SHA y el job que publica no hace checkout. Contrapartida: quien instale una release
  vuelve a conceder los permisos en cada versión nueva. Para conservarlos habría que firmar
  en la CI con un certificado fijo (ver «Hoja de ruta»).
- **Atestación de procedencia**: GitHub solo la ofrece en repositorios privados con
  Enterprise Cloud; se activará si el repositorio pasa a ser público.
- El event tap solo actúa con Cmd+Tab y las teclas del selector; no registra ni guarda
  ninguna tecla. Las miniaturas solo viven en memoria.

## Si el Cmd+Tab nativo queda desactivado

winswitch desactiva el Cmd+Tab del sistema mientras se ejecuta y lo restaura al
salir, con SIGINT/SIGTERM o ante un panic. Si el proceso muere con `kill -9`:

```bash
/Applications/winswitch.app/Contents/MacOS/winswitch --restore-native
```

## Arquitectura

| Módulo | Responsabilidad |
|---|---|
| `input.rs` | Decide qué hacer con cada evento de teclado (lógica pura, con tests) |
| `selection.rs` | Selección circular y por filas (lógica pura, con tests) |
| `event_tap.rs` | `CGEventTap` de sesión; reactiva el tap si macOS lo desactiva |
| `switcher.rs` | Controlador: abre, navega, confirma y cancela en el hilo principal |
| `windows.rs` | Lista de ventanas (z-order de CoreGraphics + AX) y enfoque |
| `ui.rs` | `NSPanel` no activable con la rejilla de iconos y títulos |
| `native_hotkey.rs` | Desactiva/restaura el Cmd+Tab nativo (API privada de SkyLight) |
| `permissions.rs` | Permiso de Accesibilidad |
| `thumbnails.rs` | Previsualizaciones con ScreenCaptureKit y su caché |
| `mru.rs` | Historial de foco y clave de orden (lógica pura, con tests) |
| `focus_tracker.rs` | Observa los cambios de foco (`AXObserver`, `NSWorkspace`) |
| `skylight.rs` | Enfoca solo la ventana elegida (API privada de SkyLight vía `dlsym`) |
| `menu_bar.rs` | Icono y menú de la barra de menús |
| `login_item.rs` | Abrir al iniciar sesión (`SMAppService`) |

APIs privadas usadas, habituales en este tipo de utilidades (AltTab, yabai):
`_AXUIElementGetWindow` (de AX a `CGWindowID`), `CGSSetSymbolicHotKeyEnabled`,
`_SLPSSetFrontProcessWithOptions` y `SLPSPostEventRecordTo`. Las dos últimas se cargan
con `dlsym`; si faltaran, el enfoque usa la API pública.

## Limitaciones conocidas del MVP

- Solo lista ventanas del Space actual, más las minimizadas o de apps ocultas.
- El historial de uso empieza cuando arranca winswitch: las ventanas que aún no has enfocado
  van detrás, por su posición en pantalla.
- Las ventanas minimizadas no tienen previsualización (se ve el icono).
- Panel con desbordamiento: con muchísimas ventanas no hace scroll.
- Ignora ventanas de apps que no responden en 250 ms a accesibilidad.
- Las teclas no llegan al event tap mientras hay un campo de contraseña activo (*secure input*).

## Hoja de ruta hacia AltTab

1. ~~**MRU real**~~ (hecho: `AXObserver` de foco por app + notificaciones de `NSWorkspace`).
2. ~~**Miniaturas** con ScreenCaptureKit~~ (hecho: caché por ventana y refresco al abrir).
3. **Todos los Spaces y pantalla completa** vía SkyLight (`CGSCopySpacesForWindows`, etc.).
4. ~~**Enfoque de una sola ventana**~~ (hecho: `_SLPSSetFrontProcessWithOptions`); falta entre Spaces.
5. **Ratón**: hover y clic para seleccionar.
6. **Acciones** sobre la ventana seleccionada: cerrar (W), minimizar (M), salir de la app (Q).
7. **Cmd+`**: ventanas de la app actual.
8. **Multi-monitor**: mostrar solo las ventanas de la pantalla activa (opcional).
9. **Ventana de ajustes**: apps excluidas y atajos configurables.
10. **Actualizaciones desde la app**: aviso de nueva versión (requiere releases públicas, como `reins-releases`).
11. Icono propio de la app (`.icns`).
12. **Firma estable de releases**: Developer ID de Apple + notarización (recomendado) o un
    certificado fijo en un *environment* de GitHub con aprobación manual.
