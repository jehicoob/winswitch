# Seguridad

winswitch tiene permisos sensibles: **Accesibilidad** (ve el teclado y controla ventanas) y,
si lo concedes, **Grabación de pantalla** (miniaturas). Por eso cuidamos especialmente:

- **Teclado.** El event tap solo decide sobre Cmd+Tab y las teclas del selector mientras
  está abierto. No registra, guarda ni envía ninguna tecla.
- **Pantalla.** Las miniaturas viven solo en memoria, nunca se escriben en disco y se
  descartan si retiras Grabación de pantalla. Las ventanas que piden no ser capturadas
  (por ejemplo, de gestores de contraseñas) nunca tienen miniatura, y el propio panel no
  aparece al compartir pantalla ni en grabaciones.
- **Permisos.** Si retiras Accesibilidad con winswitch abierto, se aparta y devuelve el
  Cmd+Tab de macOS hasta que lo vuelvas a conceder.
- **Red.** La app no hace ninguna conexión de red.
- **Firma.** Hardened runtime en todas las firmas (la CI lo comprueba). Las releases van con
  firma ad-hoc, sin notarizar: macOS pedirá confirmación la primera vez.
- **Cadena de suministro.** Acciones de GitHub fijadas por SHA, `cargo audit` en cada
  cambio, el job que publica no ejecuta código del proyecto y cada `.dmg` lleva `.sha256` y
  certificado de procedencia.

## Verificar una descarga

```bash
shasum -a 256 -c winswitch-<versión>.dmg.sha256
gh attestation verify winswitch-<versión>.dmg --repo jehicoob/winswitch \
  --signer-workflow jehicoob/winswitch/.github/workflows/release.yml \
  --source-ref refs/tags/v<versión>
```

El `.sha256` solo detecta un archivo dañado; la atestación es la que prueba el origen: que
lo construyó el workflow de publicación de este repositorio desde esa etiqueta. Si alguna
falla, no abras el archivo. Si macOS dice que la app «está dañada», tampoco: no quites la
cuarentena; vuelve a descargarla y verifícala.

## Versiones con soporte

Solo la última release publicada recibe correcciones de seguridad.

## Informar de una vulnerabilidad

No abras un issue público. Usa **[Report a vulnerability](https://github.com/jehicoob/winswitch/security/advisories/new)**
(aviso privado de GitHub) con los pasos para reproducirla y la versión de macOS. Respondemos
en cuanto podamos y publicamos el aviso junto con la corrección.
