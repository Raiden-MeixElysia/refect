# Refect

Refect is a desktop 10-band parametric equalizer for Windows, macOS 14.4+, and Linux (PipeWire, including Omarchy). The UI is built with NSH 0.10.1 (TSX) and ELY NSH UI; the audio engine and state are Rust.

![Refect equalizer](docs/images/eq.png)

## Features

- 10-band parametric EQ with response curve, faders, band controls, preamp, bypass, and auto preamp
- Live output routing and per-app volume/mute on Linux (PipeWire virtual sink `Refect`), Windows (loopback from muted default output to a second output), and macOS 14.4+ (Core Audio process tap)
- Preset library with bundled AutoEQ presets and an optional online OPRA catalog of 12,594 headphone profiles loaded in batches of 100
- Per-preset drafts with revert, save changes, save as copy, delete confirmation, and EasyEffects JSON export
- Collapsible preset sidebar that becomes a floating drawer below 1100 px width, with overflow preset actions and a 480 px minimum width
- Single-page Settings with searchable theme gallery (`Default` and 46 themes, `Vercel` on first run), color scheme, accent, Sans/Mono font, text size, equalizer display toggles, and reduced motion
- Optional Omarchy bar plugin and live Omarchy theme following on Linux
- `refect-cli` for live control and offline preset editing
- Automatic GitHub Releases update checks with SHA-256 verification and tray indicators
- Single window instance with system tray persistence on close

| Response curve | Extra theme picker |
| --- | --- |
| ![Curve and faders](docs/images/eq.png) | ![Appearance and theme picker](docs/images/appearance.png) |

| Preset catalog | Edited preset |
| --- | --- |
| ![Preset library](docs/images/catalog.png) | ![Edited preset draft](docs/images/edited.png) |

| Narrow window | Floating preset drawer |
| --- | --- |
| ![Narrow layout](docs/images/narrow.png) | ![Narrow drawer open](docs/images/narrow-drawer.png) |

Extra themes apply across the window and Omarchy plugin:

![Matrix extra theme](docs/images/themes-matrix.png)

More screenshots are in [docs/images](docs/images/).

## Requirements

- Rust stable 1.97+ and NSH CLI 0.10.1
- Submodule `vendor/ely`: `git submodule update --init --depth 1`
- Linux: PipeWire, `pipewire-pulse`, `pactl` (`pulseaudio-utils` on Debian/Ubuntu, `libpulse` on Arch), `clang`, `libclang-dev`, `libpipewire-0.3-dev`, `pkg-config`, `libgtk-4-dev` (Debian/Ubuntu package names)
- Windows: at least two audio outputs (Refect mutes the system default output and routes to another output; if the default stays muted after a crash, reopen and quit Refect to restore it)
- macOS: macOS 14.4+ and system audio recording permission on first launch

## Build and run

```sh
git submodule update --init --depth 1
nsh run
cargo build --release -p refect-cli
```

Closing the window keeps audio running in the system tray. Launching Refect again focuses the existing window on Windows and Linux; on macOS the second process exits.

## Install

On Linux, `./install.sh` packages the app into `~/.local/share/refect/app`, places `refect` and `refect-cli` in `~/.local/bin`, and installs icons, the desktop launcher, and the agent skill (`BIN_DIR`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME` apply). When Omarchy is detected, it also installs the bar plugin and restarts the shell.

Release archives (Windows x86_64 zip, macOS and Linux x86_64/arm64) do not include `refect-cli`; build it with Cargo.

## Themes and appearance

Settings has a searchable theme gallery with `Default` and 46 named themes, each shown with a color strip. `Vercel` is active on first run. When a named theme is selected, the accent row shows its color and `From <theme>`. On Linux, the `Omarchy` color scheme and corner radius controls are also available. See [docs/THEMES.md](docs/THEMES.md).

## CLI examples

```sh
refect-cli --json status
refect-cli appearance
refect-cli install "Sennheiser HD 600"
refect-cli bypass on
refect-cli preset "Sennheiser HD 600"
refect-cli output next
refect-cli auto-preamp on
refect-cli autoload "Sennheiser HD 600"
```

See [docs/CLI.md](docs/CLI.md) for the full command list and JSON formats.

## Documentation

The full manual is published at **[Refect Documentation](https://wixisse.github.io/refect/)**.

- [Preset guide](docs/PRESETS.md) — browse, install, create, edit and remove presets
- [JSON guide](docs/JSON.md) — preset formats, settings and runtime status data
- [Build guide](docs/BUILDING.md) — build and install Refect
- [App updates](docs/UPDATES.md) — GitHub release checks, update verification and supported platforms
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — app structure, audio engine, IPC, status mirror, presets, layout and motion
- [docs/THEMES.md](docs/THEMES.md) — color schemes, extra themes, picker behavior and shared appearance data
- [docs/CLI.md](docs/CLI.md) — `refect-cli` commands, offline presets, appearance JSON and file locations
- [docs/PLUGIN.md](docs/PLUGIN.md) — Omarchy plugin install, controls, sync and troubleshooting
- [docs/images](docs/images/) — screenshots

Settings and presets live in `$XDG_CONFIG_HOME/refect` (`~/.config/refect`) on Linux and macOS, or `%APPDATA%\refect` on Windows. Status cache lives in `$XDG_CACHE_HOME/refect` (`~/.cache/refect`) or `%LOCALAPPDATA%\refect`.

## Repository layout

- `App.tsx`, `Main.tsx`, `src/` — NSH 0.10.1 desktop UI, tray, updates, and session bridge
- `ext/refect-native/` — Rust native module for TSX (session thread, commands, online catalog)
- `crates/refect-core/` — preset library, settings, state machine, themes, and local control channel
- `crates/refect-dsp/` — parametric filters and preset formats
- `crates/refect-audio/` — audio engine with per-platform backends
- `crates/refect-cli/` — command-line client
- `vendor/ely/` — ELY NSH UI component library submodule
- `plugins/othmane.refect/` — Omarchy bar plugin source
- `skills/refect/` — agent skill for `refect-cli`
- `docs/` — manual and screenshots

## License

MIT
