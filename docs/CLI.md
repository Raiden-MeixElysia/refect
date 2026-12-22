# refect-cli

`refect-cli` talks to the running Refect window over a Unix socket and also works
offline for preset files. Add `--json` anywhere for machine-readable output:
`{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`.

Run `refect-cli --help` for the built-in summary.

## Transport

- Socket: `$XDG_RUNTIME_DIR/refect.sock`; if `XDG_RUNTIME_DIR` is unset,
  `/tmp/refect-<uid>.sock`.
- Live commands fail with `Refect is not running` when no app is listening. Use
  `refect-cli open` to launch the app detached (the app refuses a second instance).
- Every state-changing command returns the full status object, so one call tells you the
  resulting state.
- The running app also mirrors status to the Omarchy panel at
  `$XDG_CACHE_HOME/refect/status.json` (fallback `~/.cache/refect/status.json`),
  atomically on change.

## Live control

```sh
refect-cli status                         # engine, preset, bands, outputs, apps
refect-cli appearance                     # resolved palette, corners, font, text scale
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
refect-cli auto-preamp on                 # keep preamp trimmed so peaks stay at 0 dB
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
refect-cli open                           # launch Refect detached if closed
```

Band types: `bell`, `lo-shelf`, `hi-shelf`, `lo-pass`, `hi-pass`, `bandpass`,
`notch`, `allpass`, `off` (JSON kinds: `Peaking`, `LowShelf`, `HighShelf`,
`LowPass`, `HighPass`, `BandPass`, `Notch`, `AllPass`, `Off`). Ranges: frequency
20..20000 Hz, gain -24..24 dB, Q ~0.1..10, 10 bands total.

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

- `create` accepts repeated `--band freq,gain[,q[,kind]]`; missing bands are filled as Off.
- `import` sniffs AutoEQ ParametricEQ text, EasyEffects JSON or Refect JSON and refuses
  to overwrite AutoEQ presets; only saved "My presets" with the same name are replaced.
  Imported preset files are capped at 4 MB and must be UTF-8.
- Saved presets are stored as `~/.config/refect/presets/<slug>.json`.

## Appearance data

`refect-cli appearance` (and `status.appearance`) returns:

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
  "text_shadow": true,
  "colors": {
    "bg": "#...", "page": "#...", "rail": "#...", "panel": "#...", "panel_hi": "#...",
    "border": "#...", "border_soft": "#...", "text": "#...", "muted": "#...",
    "faint": "#...", "accent": "#...", "accent_text": "#...", "switch_on": "#...",
    "on_knob": "#...", "hover": "#...", "press": "#...", "track": "#...",
    "knob": "#...", "fill_neutral": "#...", "dither": "#...", "wash": "#...",
    "ink": "#...", "ok": "#...", "warn": "#...", "err": "#..."
  }
}
```

Colours are `#rrggbbaa` in CLI JSON; the Omarchy plugin converts them to QML strings.
`theme` is one of `system`, `dark`, `light`, `omarchy`; `theme_pack` is `vercel`
on first run, empty for Default, or the id of an extra theme (for example `dracula` or
`nightowl`). `dither` and `wash` are the deep and light accent tones used for the
workspace's pixelated cube mosaic. `text_shadow` mirrors the Text shadow setting.

## Environment and files

| Path | Contents |
| --- | --- |
| `$XDG_CONFIG_HOME/refect/settings.json` (fallback `~/.config/refect`) | Saved preferences, installed AutoEQ set, autoload map |
| `$XDG_CONFIG_HOME/refect/presets/` | Saved JSON presets |
| `$XDG_CACHE_HOME/refect/status.json` | Atomically mirrored status envelope for the panel |
| `$XDG_RUNTIME_DIR/refect.sock` | IPC socket |

`XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and `XDG_RUNTIME_DIR` are respected.
