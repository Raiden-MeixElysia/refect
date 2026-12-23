# Refect architecture

Refect is a cross-platform 10-band parametric equalizer for Windows, macOS 14.4+, and Linux (PipeWire, including Omarchy). The UI is written in TSX with NSH 0.10.1 and the ELY NSH UI component library (`vendor/ely`). Audio processing, state, persistence, and local IPC are written in Rust.

## Repository map

| Path | Role |
| --- | --- |
| `App.tsx`, `Main.tsx` | Session startup and main window entry |
| `src/` | UI modules: `curve.tsx`, `equalizer.tsx`, `presets.tsx`, `menu.tsx`, `session.ts`, `tray.ts`, `updates.ts`, `copy.ts` |
| `ext/refect-native/` | Rust native module exported to TSX: session thread, commands, online catalog |
| `crates/refect-core/` | Preset library, settings, state machine, themes, and local control channel |
| `crates/refect-dsp/` | Filter math, response curve calculation, and preset formats |
| `crates/refect-audio/` | Audio engine with one backend directory per platform |
| `crates/refect-cli/` | Command-line client |
| `assets/`, `themes/refect.json` | App/tray icons and pre-session fallback theme |
| `plugins/othmane.refect/` | Omarchy bar plugin (Linux) |
| `test/` | Fixed-data fixtures for UI tests and screenshots |

## Process, startup, and threads

- On startup, Refect acquires a lock on `refect.lock` (released automatically by the OS when the process exits). While the lock is held, a second launch exits on all three platforms; on Windows and Linux it also brings the existing window to the front. Closing the window keeps the equalizer running in the tray; on desktops without a tray, launching again reopens the window.
- A dedicated session thread in `ext/refect-native` owns the state machine and audio engine and answers both UI commands and local control channel requests.
- The UI awaits command replies off the main thread and reads spectrum data directly from the engine.
- A background worker polls outputs and active apps on a timer and wakes early on system changes.
- Network catalog downloads run on background threads.

## Audio backends

- **Linux**: PipeWire virtual output `Refect` captures system audio, equalizes it, and sends it to the selected output.
- **Windows**: mutes the system default output, captures it, and sends equalized audio to another output. At least two outputs are required, and the default output cannot be selected as the target. Normal exit restores mute state. After a crash or forced termination, the default output stays muted; Refect records muted outputs in `%LOCALAPPDATA%\refect\silenced.txt`. On the next launch, it clears leftover mutes first and then mutes the default output again while running (audio plays through the other output), so quitting Refect normally restores sound on the default output. An output unplugged while muted is restored after reconnecting when Refect next launches, the system default output changes, or you select it as Refect's output. You can also unmute it manually in Windows volume settings.
- **macOS**: Core Audio process tap captures audio on macOS 14.4+ using a single output. First launch requires system audio recording permission; packages are not notarized and require manual approval. App volume resets to 100% after restart.

## Status mirror

The session thread writes `status.json` atomically only when state changes, under `$XDG_CACHE_HOME/refect/` (`~/.cache/refect/`) on Linux and macOS or `%LOCALAPPDATA%\refect\` on Windows.

Beyond core fields (`engine`, `preset`, `bypass`, `auto_preamp`, `auto_output`, `output`, `outputs`, `apps`, `library`, `autoload`, `appearance`), the status payload includes:

- `error`: current highest-priority error or `null`
- `linked`: whether the current output is linked to the open preset
- `creating`: whether preset creation is open
- `look`: saved appearance and equalizer display settings
- `preset_list`: `{ filter, sort, compact, shown, counts }` (`shown` holds each displayed item's `index` field from `library[]` in display order)
- `library[]`: includes `file`, `catalog_id`, and `preamp`
- `preset.opened`: counter incremented when another preset is opened (saving the current preset as a copy does not increment it)

## IPC and CLI

- **Linux**: `$XDG_RUNTIME_DIR/refect.sock`, fallback `/tmp/refect-<uid>.sock`
- **macOS**: `refect/refect.sock` under `getconf DARWIN_USER_CACHE_DIR`, restricted to the current user
- **Windows**: named pipe `\\.\pipe\refect-<user SID>` restricted to the current user
- **Protocol**: one JSON request per line, one JSON reply per line. In addition to `refect-cli` subcommands, the channel accepts direct `settings`, `preset-list`, and `autoload` JSON requests. See [CLI.md](CLI.md).

## Presets

- Saved presets live in `$XDG_CONFIG_HOME/refect/presets/` (`~/.config/refect/presets/`) on Linux and macOS or `%APPDATA%\refect\presets\` on Windows.
- The sidebar searches by name or group and includes an options menu with `Show`, `Sort`, and `Rows` (`Compact` and `Detailed`).
- **New preset** offers a name field, starting points (`Start flat`, `Copy current`, `Import file`), and an **Advanced** toggle for the curve, faders, and filter controls. There is no separate Bands table tab.
- Online OPRA results load in batches of 100 via **Show 100 more**. Installed online presets store an optional `catalog_id` field to identify their catalog record.
- Deleting a saved preset requires confirmation. Exports default to EasyEffects JSON.

## Appearance and themes

- Settings is a single page with Appearance, Equalizer, Presets, and About sections.
- A searchable ribbon gallery lists `Default` and 46 named themes (`Vercel` on first run). When a named theme is active, the accent row shows its color and `From <theme>`.
- Interface fonts are `Sans` and `Mono`. `Omarchy` color scheme and corner radius controls appear only on Linux, where corner radius affects only the Omarchy panel.
- Window surfaces use flat theme colors without glow or gradients. See [THEMES.md](THEMES.md).

## Responsive layout and motion

- Wide windows show the collapsible preset sidebar; the title row includes a show/hide button. Secondary controls appear on hover or focus. There is no left dock and no settings tab bar.
- Below 1100 px width, the sidebar becomes a floating drawer and preset actions (revert, save as copy, export) move into an overflow menu. Minimum window width is 480 px.
- Switching presets morphs the curve continuously; hovering a preset splits a preview curve from the active curve and folds it back on leave; a halo around each band point grows and shrinks with its band level; bypass flattens the curve. All animations respect system reduced motion.

## Omarchy plugin and install

On Linux, `./install.sh` packages the app to `~/.local/share/refect/app`, links `refect` and copies `refect-cli` into `~/.local/bin`, and installs icons, launcher, and agent skill. On Omarchy, it also installs `plugins/othmane.refect` and restarts the shell. See [PLUGIN.md](PLUGIN.md).

## Tests and screenshots

- Type check: `nsh check`
- UI tests: `nsh test App.test.tsx`
- Rust tests: `cargo test -p refect-core -p refect-dsp -p refect-audio -p refect-cli -p refect-native`
- Screenshots: `nsh test shots.test.tsx --target windows` (uses fixed data in `test/` for main, settings, narrow, and theme shots; the preset library shot fetches the live online catalog and fails offline)
