# winswitch

[Español](README.md)

A window switcher for macOS, written in Rust. It replaces the built-in Cmd+Tab, which switches
between **apps**, with one that switches between **windows**, in the order you used them and with a
thumbnail of each one. In English and Spanish.

![winswitch panel with thumbnails of five windows, the second one selected](docs/img/winswitch.png)

*The app’s own panel, with sample windows.*

## What winswitch does on your Mac

- **Keyboard (Accessibility permission, required).** To replace Cmd+Tab it installs a macOS
  *event tap*, which technically receives every key press. winswitch only looks at the key code
  and modifiers to recognize Cmd+Tab and the switcher keys. It does not store, log or send any key.
- **Windows (same permission).** It reads the titles of your apps’ windows to list them, and
  brings the one you choose to the front.
- **Screen (Screen Recording permission, optional).** Only for thumbnails, kept in memory. Without
  it you see each app’s icon.
- **It turns off the macOS Cmd+Tab while it is open** and restores it when you quit. If the
  process is killed abruptly, run
  `/Applications/winswitch.app/Contents/MacOS/winswitch --restore-native`.
- **No network**, no telemetry, no automatic updates. It only writes your settings to disk.
- **It uses private Apple APIs**, listed in the [Spanish README](README.md#apis-privadas-de-apple).
  A macOS update could break them.

Releases carry an ad-hoc signature: they are not signed or notarized by Apple, so macOS blocks the
app the first time and asks for its permissions again after each update. Allow it in System
Settings › Privacy & Security › “Open Anyway”. You never need to disable Gatekeeper. Verify the
download first:

```bash
shasum -a 256 -c winswitch-<version>.dmg.sha256
gh attestation verify winswitch-<version>.dmg --repo jehicoob/winswitch \
  --signer-workflow jehicoob/winswitch/.github/workflows/release.yml
```

## Keys

| Key | Action |
|---|---|
| Cmd+Tab | Open on the previous window; with Cmd held, each Tab moves on |
| Cmd+Shift+Tab | Go back |
| ← → ↑ ↓ | Move the selection |
| Release Cmd / Return | Switch to the selected window |
| Esc | Cancel |

## Requirements

macOS 14 or later, Apple Silicon or Intel. To build it: `./scripts/install.sh`, with the Rust
version pinned in `rust-toolchain.toml`.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
