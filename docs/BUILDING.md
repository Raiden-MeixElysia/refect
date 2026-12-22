# Build and install

## Requirements

The current desktop application targets Linux with PipeWire. You need:

- Rust and Cargo
- a C compiler and `pkg-config`
- PipeWire development files (`libpipewire-0.3`)
- a graphical Wayland or X11 desktop supported by Rune/winit

The Omarchy plugin is optional and requires Omarchy with Quickshell. Windows and macOS are future targets; the current audio backend and installer are Linux-specific.

## Build and run

From the repository root:

```sh
cargo build --release
./target/release/refect
./target/release/refect-cli --help
```

For a debug build, use `cargo build` and run `./target/debug/refect`. To test the window without starting the audio engine, use `./target/release/refect --no-audio`.

If `target/` is not writable, select a separate build directory:

```sh
CARGO_TARGET_DIR=/tmp/refect-target cargo build --release
/tmp/refect-target/release/refect
```

Refect allows one live instance. Close the existing window before launching a rebuilt binary; another launch may report `refect: already running` and leave the current window in place.

## Install

```sh
./install.sh
```

The installer builds both binaries and installs `refect` and `refect-cli` under `~/.local/bin` by default. Set `BIN_DIR` to change that location. It installs icons, a desktop launcher and the Refect agent skill. If Omarchy is detected, it also installs the plugin, enables it in the bar, and requests a shell restart.

On Omarchy, the plugin source is copied to `~/.config/omarchy/plugins/othmane.refect/`. Restart the Omarchy shell after changing plugin QML because hot reload may be disabled in the shell session.

## Development map

| Path | Purpose |
| --- | --- |
| `app/src/main.rs` | App state, actions, startup, IPC lifecycle and event loop |
| `app/src/view.rs` | Main window, preset editor, catalog and settings UI |
| `app/src/prefs.rs` | Settings persistence and appearance preferences |
| `app/src/presets.rs` | Preset loading, normalization and saving |
| `crates/refect-dsp/` | EQ model, biquads, response calculations and import/export formats |
| `crates/refect-audio/` | PipeWire sink, audio processing and device/app discovery |
| `crates/refect-cli/` | Live control and offline preset file commands |
| `plugins/othmane.refect/` | Omarchy bar widget and popup |
| `docs/` | This manual and screenshots |

The UI is rendered from Rust state through Rune. The audio engine processes the stream through a PipeWire virtual sink named `Refect`. The window and CLI share the same state through a local Unix socket.

## Current platform scope

Refect currently depends on PipeWire for system audio routing. The preset JSON format and DSP core are portable Rust, but a Windows/macOS audio backend, installers and platform-specific device routing have not been added yet.
