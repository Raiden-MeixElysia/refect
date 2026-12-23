# Refect

Refect is a desktop equalizer for shaping system audio with a 10-band parametric editor, live output routing, and a searchable library of downloadable presets. It includes a command-line interface and works with Omarchy through optional panel and live-theme integration.

![Refect equalizer](docs/images/eq.png)

## Features

- 10-band parametric EQ with response curve, faders, band inspector, preamp, bypass, and auto preamp
- PipeWire engine with live output/device switching and automatic output follow; a background worker polls hardware so the window never blocks
- Preset library: bundled AutoEQ corrections stay hidden until you install them; a downloadable OPRA catalog adds 12,594 headphone EQ profiles without placing them in the app binary
- Per-preset drafts: switching presets keeps unsaved edits; edited presets show a pencil and a revert action only when they differ from the saved copy
- Sidebar can be hidden and kept hidden; narrow or tiled windows collapse it into a floating drawer and move title actions into an overflow menu
- Appearance: color scheme (System, Dark, Light, Omarchy), 46 extra named themes with a searchable dropdown picker and color preview strips, accent, interface font, text size, corner radius, animated sidebar, graph toggles, and reduced motion; Vercel is the first-run theme
- Live Omarchy theme following; the app and plugin share the same resolved palette, corners, font and text scale
- Soft theme-accent glow behind the main workspace, with a plain sidebar, flat plugin surfaces and crisp text
- Preset library view to install/remove bundled AutoEQ presets from the app and plugin
- Omarchy bar plugin with quick preset switching, bypass, auto preamp, output selection, auto output, and autoload controls
- `refect-cli` for scripting and IPC control of the running app, plus offline preset editing
- Simple preset creation with an Advanced section for the graph and exact filter controls
- GitHub release checks with an integrity-verified Linux in-app update flow and tray indicator
- Single running instance and one tray icon

| Response curve | Extra theme picker |
| --- | --- |
| ![Curve and faders](docs/images/eq.png) | ![Appearance and theme picker](docs/images/appearance.png) |

| Preset catalog | Edited preset |
| --- | --- |
| ![Preset library](docs/images/catalog.png) | ![Edited preset draft](docs/images/edited.png) |

| Narrow window | Floating preset drawer |
| --- | --- |
| ![Narrow layout](docs/images/narrow.png) | ![Narrow drawer open](docs/images/narrow-drawer.png) |

Extra themes apply everywhere in the window and plugin:

![Matrix extra theme](docs/images/themes-matrix.png)

More screenshots are in [docs/images](docs/images/).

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

Running `refect` again while an instance is running exits with
`refect: already running`; use the existing window or `refect-cli open`.

## Install

```sh
./install.sh
```

The installer builds the release binaries and installs them into `~/.local/bin`
(`BIN_DIR` overrides this), installs the app icon, a `.desktop` launcher pointing at the
installed binary, and the Refect agent skill (`skills/refect/SKILL.md` →
`~/.config/opencode/skills/refect/SKILL.md`), and:

- **On Omarchy** (`/usr/share/omarchy`, `OMARCHY_PATH`, or an `omarchy` command): also copies the plugin into `~/.config/omarchy/plugins/othmane.refect`, validates it with `omarchy plugin validate`, places it on the right of the bar, and restarts the shell.
- **Without Omarchy**: installs the standalone app, CLI, icons, launcher and preset skill only and skips the plugin step.

Omarchy's shell disables QML hot-reload, so after plugin updates run `omarchy-restart-shell` to load fresh code.

## Themes and appearance

The Appearance tab has a **Color scheme** row (System, Dark, Light, Omarchy) and, when not in Omarchy, a **Theme** row with a compact dropdown. It shows a preview strip, the active theme name and a chevron; the menu is searchable and lists **Default** plus 46 extra themes with preview strips. **Vercel** is selected on first run; **Default** uses the built-in palette and your accent, while an extra theme supplies its own palette and accent. An **Animated sidebar** toggle sits alongside the font, size and corner controls. See [docs/THEMES.md](docs/THEMES.md).

## CLI examples

```sh
refect-cli --json status
refect-cli appearance
refect-cli install "Sennheiser HD 600"
refect-cli bypass on
refect-cli preset "Sennheiser HD 600"
refect-cli output next
refect-cli auto-preamp on
refect-cli autoload "Built-in Speaker" "Sennheiser HD 600"
```

See [docs/CLI.md](docs/CLI.md) for the full command list and JSON formats.

## Documentation

The full manual is a GitHub Pages site built from `docs/`: **[Refect Documentation](https://wixisse.github.io/refect/)**. The docs workflow deploys updates from `main`.

- [Preset guide](docs/PRESETS.md) — browse, install, create, edit and remove presets
- [JSON guide](docs/JSON.md) — preset formats, settings and runtime status data
- [Build guide](docs/BUILDING.md) — build and install Refect
- [App updates](docs/UPDATES.md) — GitHub release checks, update verification and supported platforms
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — app structure, audio engine, IPC, status mirror, presets, layout and motion
- [docs/THEMES.md](docs/THEMES.md) — color schemes, extra themes, picker behavior and shared appearance data
- [docs/CLI.md](docs/CLI.md) — `refect-cli` commands, offline presets, appearance JSON and file locations
- [docs/PLUGIN.md](docs/PLUGIN.md) — Omarchy plugin install, controls, sync and troubleshooting
- [docs/images](docs/images/) — screenshots

Settings live in `~/.config/refect/settings.json`; saved presets live in `~/.config/refect/presets/`; the running app mirrors status to `~/.cache/refect/status.json` for the plugin.

## Repository layout

- `app/` — Rune desktop application, UI, IPC server, preferences, theme data, and assets
- `crates/refect-dsp/` — parametric band and response math
- `crates/refect-audio/` — PipeWire engine and system snapshot helpers
- `crates/refect-cli/` — command-line client
- `plugins/othmane.refect/` — Omarchy bar plugin source
- `skills/refect/` — agent skill for operating Refect with `refect-cli`
- `docs/` — architecture, theme, CLI and plugin docs with screenshots
- `scripts/fetch_autoeq.py` — preset data fetch helper

## License

MIT
