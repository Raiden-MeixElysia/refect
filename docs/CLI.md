# refect-cli

`refect-cli` talks to the running Refect app over a local control channel (a Unix socket on Linux and macOS, or a named pipe on Windows; see [Transport](#transport)) and also works offline for preset files. Add `--json` anywhere for machine-readable output: `{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`.

Run `refect-cli --help` for the built-in summary.

This CLI reference is also available in the [Refect documentation website](index.html). For preset schemas and examples, see [JSON and preset files](JSON.html) and the [preset guide](PRESETS.html).

## Transport

- **Linux**: Unix socket at `$XDG_RUNTIME_DIR/refect.sock`, or `/tmp/refect-<uid>.sock` when `XDG_RUNTIME_DIR` is unset.
- **macOS**: Unix socket at `refect/refect.sock` under the per-user cache directory (`getconf DARWIN_USER_CACHE_DIR`), accessible only to the current user.
- **Windows**: named pipe `\\.\pipe\refect-<user SID>`, accessible only to the current user.
- Protocol: one JSON request per line, one JSON reply per line.
- Live commands fail when Refect is not running. Use `refect-cli open` to launch Refect detached, or bring its window to the front if it is already running (including when minimized to the tray).
- State-changing commands return the full status object.
- The running app mirrors status atomically on change to `$XDG_CACHE_HOME/refect/status.json` (`~/.cache/refect/status.json`) on Linux and macOS, or `%LOCALAPPDATA%\refect\status.json` on Windows.

## Live control

```sh
refect-cli status                         # engine, preset, bands, outputs, apps
refect-cli appearance                     # text summary of appearance (use --json for full fields)
refect-cli presets                        # installed AutoEQ + saved presets
refect-cli catalog                        # bundled AutoEQ catalog + install state
refect-cli install "Sennheiser HD 600"    # install AutoEQ preset into app + plugin
refect-cli remove "Sennheiser HD 600"     # hide/remove AutoEQ preset from app + plugin
refect-cli preset "HD 600"                # select by exact or unique substring
refect-cli rescan                         # reload preset files from disk
refect-cli bypass on                      # compare against unprocessed sound
refect-cli reset                          # discard edits to the selected preset
refect-cli reset "HD 600"                 # discard edits for one preset
refect-cli revert "HD 600"                # alias for reset on that preset
refect-cli preamp -6                      # -24..24 dB
refect-cli auto-preamp on                 # trim preamp to curve peak (20 Hz-20 kHz, min -24 dB)
refect-cli autoload "HD 600"              # autoload for the current output
refect-cli autoload off                   # unlink the current output
refect-cli autoload clear                 # remove every autoload link
refect-cli band 2 --freq 105 --gain 4 --q 0.7 --type lo-shelf
refect-cli outputs                        # hardware outputs (* = current)
refect-cli output "Built-in Speaker"
refect-cli output next                    # cycle hardware outputs
refect-cli output auto on                 # follow system default output
refect-cli output auto off
refect-cli apps                           # app streams with ids
refect-cli app-volume 42 60               # 0..100 percent
refect-cli app-mute 42 on                 # or without on/off to toggle
refect-cli save "My tuning"               # save working copy as a My preset
refect-cli open                           # launch Refect, or open its window if already running
```

Band types: `bell`, `lo-shelf`, `hi-shelf`, `lo-pass`, `hi-pass`, `bandpass`, `notch`, `allpass`, `off` (JSON kinds: `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, `AllPass`, `Off`). Ranges: frequency 20..20000 Hz, gain -24..24 dB, Q 0.1..20, 10 bands total.

## Offline preset commands

These work with the app closed and notify a running app to rescan:

```sh
refect-cli create "Bass lift" --preamp -5 --band 60,4,0.7,lo-shelf --band 250,-1.5
refect-cli import ~/Downloads/AutoEq.txt "My headphones" --select
refect-cli import eq.json "From EasyEffects" --select
refect-cli show "Bass lift"                 # Refect JSON
refect-cli export "Bass lift" out.json      # EasyEffects-compatible JSON
refect-cli export "Bass lift" out.json --raw
refect-cli delete "Bass lift"
```

- `create` accepts repeated `--band freq,gain[,q[,kind]]`; missing bands are filled as 0 dB `Peaking` filters.
- `import` sniffs AutoEQ ParametricEQ text, EasyEffects JSON or Refect JSON and refuses to overwrite AutoEQ presets; only saved "My presets" with the same name are replaced. Imported preset files are capped at 4 MB and must be UTF-8.
- Saved presets are stored as `<slug>.json` under `$XDG_CONFIG_HOME/refect/presets/` (`~/.config/refect/presets/`) on Linux and macOS, or `%APPDATA%\refect\presets\` on Windows.

## Requests without a subcommand

The local control channel accepts these JSON requests directly, even though `refect-cli` has no dedicated subcommand for them:

- `{"cmd":"settings","set":{...}}` — updates appearance and equalizer display fields. Changes are written only if every field in `set` is valid.
- `{"cmd":"preset-list","filter":...,"sort":...,"compact":...}` — updates sidebar preset list options. At least one field must be provided.
- `{"cmd":"autoload","output":"<name>","off":true}` — removes the autoload link for the named output, or for the current output when `output` is omitted.
- `{"cmd":"ping"}` — checks whether Refect is listening and returns `{"ok":true,"data":{"pong":true,"pid":<pid>}}` with the running process ID.
- `{"cmd":"autoload","open":true}` — links the currently open preset to the current output.

## Appearance data

`refect-cli appearance` prints a text summary; `refect-cli --json appearance` (and `status.appearance`) returns:

```json
{
  "dark": true,
  "theme": "system",
  "theme_pack": "vercel",
  "theme_pack_name": "Vercel",
  "accent_choice": "amber",
  "corner": "sharp",
  "corner_factor": 0.4,
  "font": "sans",
  "text_size": "default",
  "text_scale": 1.0,
  "user_scale": 1.0,
  "ui_scale": 1.0,
  "reduced_motion": false,
  "colors": {
    "bg": "#...", "page": "#...", "rail": "#...", "panel": "#...", "panel_hi": "#...",
    "border": "#...", "border_soft": "#...", "text": "#...", "muted": "#...",
    "faint": "#...", "accent": "#...", "accent_text": "#...",
    "accent_soft": "#...", "accent_wash": "#...", "accent_line": "#...", "switch_on": "#...",
    "on_knob": "#...", "hover": "#...", "press": "#...", "track": "#...",
    "knob": "#...", "fill_neutral": "#...",
    "ink": "#...", "ok": "#...", "warn": "#...", "err": "#..."
  }
}
```

Colors are `#aarrggbb` (alpha first) generated by `crates/refect-core/src/appearance.rs`; the Omarchy plugin converts them to QML strings. `theme` is one of `system`, `dark`, `light`, `omarchy`; `theme_pack` is `vercel` on first run, empty for Default, or the id of an extra theme (for example `dracula` or `nightowl`).

## Environment and files

| Platform | Config and presets | Status cache | Control channel |
| --- | --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/refect` (`~/.config/refect`) | `$XDG_CACHE_HOME/refect/status.json` (`~/.cache/refect/status.json`) | `$XDG_RUNTIME_DIR/refect.sock` (fallback `/tmp/refect-<uid>.sock`) |
| macOS | `$XDG_CONFIG_HOME/refect` (`~/.config/refect`) | `$XDG_CACHE_HOME/refect/status.json` (`~/.cache/refect/status.json`) | `refect/refect.sock` under `getconf DARWIN_USER_CACHE_DIR` (user-only) |
| Windows | `%APPDATA%\refect` | `%LOCALAPPDATA%\refect\status.json` | `\\.\pipe\refect-<user SID>` |

Config directories hold `settings.json` and the `presets/` folder. On Linux and macOS, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, and (on Linux) `XDG_RUNTIME_DIR` are respected.
