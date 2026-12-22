# Refect architecture

Refect is a standalone 10-band parametric equalizer for Linux. It is not a fork of
EasyEffects: the audio path is a small PipeWire engine (Rust), and the window is a
[Rune](https://github.com/anomalyco/rune) app written in Rust with immediate-style
`view(state, cx) -> El` rendering. An optional Omarchy bar plugin (Quickshell/QML)
talks to the same running app through `refect-cli`.

## Repository map

| Path | Role |
| --- | --- |
| `app/src/main.rs` | `Refect` state, actions, background audio sync, poll loop, status publishing, tray, scenes, tests |
| `app/src/view.rs` | All UI: palette resolution, pixelated cube backdrop, dock, sidebar, EQ workspace, catalog, settings, theme picker |
| `app/src/ctl.rs` | Unix-socket IPC server (`serve`), `status_data`, command handling |
| `app/src/prefs.rs` | `settings.json` persistence, `ThemeMode` / `Accent` / font / text size / corner enums, Omarchy theme loader |
| `app/src/presets.rs` | Bundled AutoEQ + saved JSON preset loading and saving |
| `app/src/theme_data.rs` | Generated table of 46 extra named themes (light and dark palettes + preview tints) |
| `app/src/icons.rs`, `app/assets/` | Icons, fonts, bundled AutoEQ text presets |
| `crates/refect-dsp` | Band and preset math, biquad filters, response curve math, EasyEffects/AutoEQ conversion |
| `crates/refect-audio` | PipeWire virtual sink, monitor capture, EQ, playback, `system.rs` hardware/app inventory |
| `crates/refect-cli` | Offline and live command-line client, installed-preset helper |
| `plugins/othmane.refect` | Omarchy bar widget and popup panel |

## Process and startup

1. `main()` guards against a second instance: if a live socket already accepts a
   connection (and this is not a headless `--snap` run), it prints
   `refect: already running` and exits, so there is only ever one window and one tray icon.
2. `Refect::new` builds the in-memory preset library, starts the PipeWire engine (when
   audio is enabled), and starts the background snapshot thread.
3. In live runs `init()` loads `~/.config/refect/settings.json`, applies autoload for
   the current output, and starts the rune app loop.
4. The first frame resolves the palette, loads the Omarchy theme if the saved color scheme
   is **Omarchy**, and renders the window at the minimum size 1000×640 (default 1120×740).

## Audio engine and non-blocking UI

`crates/refect-audio` creates a PipeWire virtual sink named `Refect` (`SINK_NAME`),
captures its monitor, runs the biquad EQ, and plays the result to the selected hardware
sink. The UI thread only exchanges atomics with the engine.

Slow work is never done in Rune's `poll`:

- **Background sync worker** (`refect-audio-sync`): calls `system::sync_snapshot()` to
  enumerate outputs, the default sink, playback streams and per-app volume/mute every 5 s,
  or sooner when woken by a state-change signal, then sends a snapshot over a channel.
  `poll` drains only the newest snapshot.
- **`poll`** applies output/autoload/app changes, pulls the engine's spectrum and status,
  serves IPC commands, refreshes the tray, and publishes status when needed. It wakes at
  33 ms while audio is active (250 ms otherwise), checks the Omarchy theme stamp every
  750 ms and reparses the theme file only when the stamp changes. No blocking
  `pactl`/`wpctl` call runs per frame.
- **Status mirror**: `publish_status` serializes the same JSON envelope the CLI returns and
  writes it atomically to `$XDG_CACHE_HOME/refect/status.json` (fallback
  `~/.cache/refect/status.json`) only when the payload changed. The Omarchy plugin watches
  this file for instant updates.

## Status cache format

`status.json` and `refect-cli --json status` return:

```json
{
  "ok": true,
  "data": {
    "engine": "running",
    "preset": { "name": "Sennheiser HD 600", "preamp": -6.3, "bands": [], "group": "AutoEQ", "modified": false },
    "bypass": false,
    "auto_preamp": true,
    "auto_output": true,
    "output": "alsa_output...",
    "output_label": "Built-in Speaker",
    "outputs": [],
    "apps": [],
    "library": [],
    "autoload": {},
    "appearance": { "dark": true, "theme": "omarchy", "theme_pack": "", "theme_pack_name": "Default", "colors": {} }
  }
}
```

`appearance` is resolved by the same `view::resolve_palette` code that paints the window
and is described in [THEMES.md](THEMES.md).

## IPC and CLI

- Socket: `$XDG_RUNTIME_DIR/refect.sock`, fallback `/tmp/refect-<uid>.sock`.
- Protocol: one JSON request per line, one JSON response per line. The app answers inside
  `poll` via `ctl::serve`.
- Envelope: `{"ok":true,"data":...}` or `{"ok":false,"error":"..."}` with `--json`.
- The CLI falls back to offline preset commands when the socket is unreachable; live
  commands report that Refect is not running. `refect-cli open` launches the app detached.

See [CLI.md](CLI.md) for the full command list.

## Presets

- **Bundled AutoEQ**: `app/assets/autoeq/*.txt` are baked into `autoeq_data.rs`. They are
  **not installed by default**. Installed AutoEQ names live in `settings.json`
  (`installed_presets`) and are the only AutoEQ entries shown in the app sidebar and the
  plugin. The **Preset library** view lists the complete catalog with install/remove
  actions; removed presets stay in the catalog.
- **Saved presets**: JSON files in `~/.config/refect/presets/<slug>.json` (under
  `$XDG_CONFIG_HOME/refect/presets`), always visible under "My presets".
- **Catalog groups**: the sidebar has exactly two groups, AutoEQ and My presets.
- **Drafts**: editing a preset keeps a per-preset draft keyed by (group, name), so
  switching presets preserves unsaved edits. A modified preset shows an "edited" pencil
  and a revert action only while it differs from the saved copy; reverting discards only
  that preset's draft. `Reset appearance` and `refect-cli reset` follow the same rule.
- Saved preset JSON is plain Refect JSON (10 bands, preamp, frequency/gain/Q/kind).
  Import accepts Refect JSON, EasyEffects JSON and AutoEQ ParametricEQ text; exports
  default to EasyEffects-compatible JSON.

## Appearance and themes

- **Color scheme**: `System` (follow the desktop light/dark preference), `Dark`, `Light`,
  or `Omarchy` (follow the theme Omarchy has selected, read live every second).
- **Extra Theme**: shown whenever the color scheme is not Omarchy. A compact dropdown
  trigger shows a 5-band preview strip, the active theme name and a chevron. It opens an
  anchored, searchable, scrollable menu (at the window root so it escapes the settings
  scroll clip). `Default` means no extra theme and uses the app palette with the chosen
  accent; picking an extra theme supplies its own accent and surfaces. Vercel is selected
  on first run and restored by `Reset appearance`. 46 extra themes each have a light and
  dark variant and automatically follow the resolved light/dark state.
- **Accent swatches**: shown only when no extra theme is active. With an extra theme the
  row displays `From <theme>` with the theme's accent swatch. Omarchy derives the accent
  from the theme.
- **Shared appearance**: `appearance_data` emits resolved colors, corner factor, font,
  text scale, reduced-motion flag, text-shadow toggle and theme pack id/name. The plugin
  receives the same appearance through status, so both windows always match.
- **Painting**: the workspace paints a cached pixelated cube mosaic derived from page,
  accent and light/dark tone — a regular grid of small beveled cubes fading down the
  height, even across the width and subordinate to foreground content. The sidebar is a
  clean translucent surface with a vertical edge shade and soft shadow; the texture never
  shows through preset rows, and the dock stays plain. The palette and mosaic are memoized
  in `view.rs` and derived purely from state.
- **Text shadow**: a weak, blurred, centered glyph shadow is applied only to the main
  workspace text over the cube backdrop. Settings, chrome, sidebar rows and dock stay
  crisp; the `text_shadow` preference controls it and is mirrored to the plugin.

Implementation details and the theme list are in [THEMES.md](THEMES.md).

## Responsive layout and motion

- Fixed dock `DOCK_W = 52` on the left. Wide windows (`>= 1100 px`) show the preset
  sidebar (`SIDEBAR_W = 232`) when pinned. The sidebar can be hidden and kept hidden;
  `sidebar_pinned` persists.
- Narrow windows (`< 1100 px`, or tiled narrow) collapse the sidebar into an overlay
  drawer with a scrim and a close button, and move title-bar actions into an overflow
  menu. The equalizer workspace and settings reflow to the available width.
- Window resizing smooths width changes with a critically damped spring (`omega = 16`)
  measured from final layout width, and the sidebar glides open/closed with the same
  spring; both snap under reduced motion or when `sidebar_animation` is off. All major
  surfaces also use Rune's motion presets and transitions (tile-dependent scale, press
  feedback, cross-fades, anchored menu entrance), with reduced motion propagated to the
  plugin.
- Text scales with the text-size setting; long names truncate or wrap rather than
  colliding, and the settings card scrolls when it exceeds the window height.
- Selected preset rows deliberately avoid a filled panel: a slim accent bar marks the
  active preset, and rows/labels/controls are vertically centered.

## Omarchy plugin

`plugins/othmane.refect` is a Quickshell bar widget (`Panel`) plus a popup drawn in
`Body.qml`. It reads status via `refect-cli --json` on open and mirrors the app's
atomic status file while open; settings and Omarchy theme files are watched to trigger
refreshes. It shares the app's palette, corner softness, font, text scale, cube-mosaic
tones, text-shadow toggle and reduced motion. See [PLUGIN.md](PLUGIN.md).

## Install layout

`./install.sh` builds release binaries, installs `refect` and `refect-cli` to
`~/.local/bin` (override with `BIN_DIR`), installs the app icon into the hicolor icon
theme, a `.desktop` launcher pointing at the installed binary, and the agent skill
(`skills/refect/SKILL.md` → `~/.config/opencode/skills/refect/SKILL.md`). Only when
Omarchy is detected does it also copy and validate the bar plugin, enable it on the
right side of the bar, and restart the Omarchy shell. Without Omarchy the app, CLI,
icons, launcher and preset skill work standalone.

## Tests and snapshots

`cargo test` covers DSP, audio helpers, persistence/preset helpers, CLI parsing and the
Rune UI state machine (layout regions, responsive drawer, animated sidebar, resize
spring, settings, theme picker, preset catalog, drafts, imports). Headless renders use:

```sh
target/debug/refect --snap out.png --scene catalog --at 1 --scale 1 --size 1120x740
```

Scenes include `hd600`, `edited`, `bands`, `catalog`, `settings`,
`appearance-themes`, `themes-matrix`, `narrow` and `narrow-drawer`; they are also
used to produce the screenshots in [docs/images](images/).
