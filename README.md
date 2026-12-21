# Refect

A standalone 10-band parametric equalizer for Linux, built with [Rune](https://github.com/anomalyco/rune) and a PipeWire audio engine. Refect aims for an EasyEffects-style workflow in a compact native window with live Omarchy theming, AutoEQ presets, per-output autoload profiles, and a matching Omarchy bar plugin.

## Features

- 10-band parametric EQ with response curve, faders, band inspector, preamp, bypass, and Auto preamp
- PipeWire engine with live output/device switching and auto output follow
- Bundled AutoEQ presets plus saved and imported JSON presets
- Per-output preset autoload and preset filtering/sorting
- Appearance settings: theme, accent, interface font, text size, and corner radius
- Omarchy bar plugin with quick preset, bypass, auto preamp, output, and autoload controls
- `refect-cli` for scripting and IPC control of the running app

## Requirements

- Linux with PipeWire (`libpipewire-0.3` development headers, usually `pipewire` on Arch)
- Rust toolchain and `pkg-config`
- Optional: Omarchy for the bar plugin and live Omarchy theme following

## Build and run

```sh
cargo build --release
./target/release/refect

# In another terminal
./target/release/refect-cli --help
```

## Install

```sh
./install.sh
```

The installer builds the release binaries into `~/.local/bin` (`BIN_DIR` overrides this). On Omarchy it also copies the plugin into `~/.config/omarchy/plugins/othmane.refect`, validates it, places it on the bar, and restarts the shell. Omarchy's shell disables QML hot-reload, so after plugin updates run `omarchy-restart-shell` to load fresh code.

## CLI examples

```sh
refect-cli --json status
refect-cli appearance
refect-cli bypass on
refect-cli preset "Sennheiser HD 600"
refect-cli output next
refect-cli auto-preamp on
refect-cli autoload "Built-in Speaker" "Sennheiser HD 600"
```

See `refect-cli --help` for the full command list. Settings live in `~/.config/refect/settings.json`; saved presets live in `~/.config/refect/presets/`.

## Repository layout

- `app/` — Rune desktop application, UI, IPC server, preferences, and assets
- `crates/refect-dsp/` — parametric band and response math
- `crates/refect-audio/` — PipeWire engine
- `crates/refect-cli/` — command-line client
- `plugins/othmane.refect/` — Omarchy bar plugin source
- `scripts/fetch_autoeq.py` — preset data fetch helper

## License

MIT
