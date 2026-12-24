---
name: refect
description: Create, edit, import and apply Refect audio EQ presets and control a running Refect app from the command line. Use when asked to make or tweak an EQ preset, fix headphone/speaker sound, import AutoEQ or EasyEffects presets, switch Refect outputs or apps, or automate Refect with refect-cli.
license: MIT
---

# Refect presets and control

Refect is a 10-band parametric equalizer for Windows, macOS 14.4+, and Linux (PipeWire, including Omarchy). On Linux, apps send audio to a virtual `refect` sink and Refect routes equalized audio to the hardware output; on Windows, Refect mutes and captures the system default output and plays to a second output (two outputs required, and the default output cannot be selected); on macOS, Refect captures app audio directly and plays to the chosen output (system audio recording permission is required on first use). Presets are plain JSON. A running app is controlled over a local control channel (a Unix socket on Linux and macOS, or a named pipe on Windows) by `refect-cli`; preset files can also be edited offline.

In the app, **New preset** builds a sound from flat, the current preset, or **Import file** (Refect JSON, EasyEffects JSON, or AutoEQ text), and the options menu next to **Presets** in the sidebar filters the library (**Show**: `All`, `In use`, `My presets`, `AutoEQ`), sorts it (**Sort**), and switches **Rows** between `Compact` and `Detailed`. Saved presets can be updated or copied from the title bar and deleted from their sidebar row (hover or focus); installed community presets can also be removed from their row in **Library**.

## Preset format

`$XDG_CONFIG_HOME/refect/presets/<slug>.json` (`~/.config/refect/presets/<slug>.json` on Linux and macOS, `%APPDATA%\refect\presets\<slug>.json` on Windows):

```json
{
  "name": "Warm headphones",
  "preamp": -4.0,
  "bands": [
    { "freq": 105.0, "gain": 4.0, "q": 0.7, "kind": "LowShelf" },
    { "freq": 3000.0, "gain": -2.0, "q": 1.2, "kind": "Peaking" }
  ]
}
```

- Always 10 bands. Missing bands are filled as 0 dB `Peaking` filters by the CLI and app.
- `preamp`: -24..24 dB. Set it to roughly minus the peak of the combined response curve (not just the single highest band gain), since overlapping boosts add together.
- `freq`: 20..20000 Hz. `gain`: -24..24 dB. `q`: 0.1..20.
- `kind` in JSON: `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, `AllPass`, `Off`. The CLI accepts friendly labels: `bell`, `lo-shelf`, `hi-shelf`, `lo-pass`, `hi-pass`, `bandpass`, `notch`, `allpass`, `off`.
- Bands are processed in series, so overlapping boosts add together; keeping bands sorted by frequency improves readability.

## Live control

`refect-cli` talks to the running app over the local control channel (a Unix socket on Linux and macOS, or a named pipe on Windows; see `docs/CLI.md` Transport):

```sh
refect-cli status                 # engine, preset, preamp, output, bands, apps
refect-cli appearance             # text summary of appearance (use --json for full fields)
refect-cli presets                # installed library grouped by AutoEQ / My presets
refect-cli catalog                # bundled AutoEQ presets and whether each is installed
refect-cli install "Sennheiser HD 600"   # install a bundled AutoEQ preset into app + plugin
refect-cli remove "Sennheiser HD 600"   # remove it from the app + plugin (stays in catalog)
refect-cli preset "HD 600"        # select by exact or unique substring, case-insensitive
refect-cli band 2 --freq 105 --gain 4 --q 0.7 --type lo-shelf
refect-cli preamp -6
refect-cli auto-preamp on         # trim preamp to curve peak (20 Hz-20 kHz, min -24 dB)
refect-cli autoload "HD 600"      # load this preset when the current output becomes active
refect-cli autoload off           # remove the current output's autoload link
refect-cli autoload clear         # remove every autoload link
refect-cli bypass on              # compare against unprocessed sound
refect-cli reset                  # discard edits to one preset (default: selected)
refect-cli save "My tuning"       # save the working copy into My presets
refect-cli outputs                # hardware sinks, * marks the selected one
refect-cli output "Built-in Speaker"
refect-cli output next            # cycle to the next hardware output
refect-cli output auto on         # follow the system default output automatically
refect-cli output auto off        # keep the manually chosen output
refect-cli apps                   # app streams; ids are used by the next two commands
refect-cli app-volume 42 60
refect-cli app-mute 42 on
refect-cli open                   # launch Refect, or open its window if already running
```

Add `--json` anywhere for `{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`. Mutating commands return the full status object, so one call tells you the resulting state. The running app mirrors the same status to `$XDG_CACHE_HOME/refect/status.json` (`~/.cache/refect/status.json`) on Linux and macOS, or `%LOCALAPPDATA%\refect\status.json` on Windows, so integrations such as the Omarchy plugin update instantly.

### Presets, catalog and drafts

- Bundled AutoEQ presets are **not installed by default**. Only installed AutoEQ names (tracked in `$XDG_CONFIG_HOME/refect/settings.json`, default `~/.config/refect/settings.json`, on Linux and macOS, or `%APPDATA%\refect\settings.json` on Windows) show in the app sidebar, `refect-cli presets`, and the plugin; use `refect-cli catalog` and `refect-cli install/remove` to manage them.
- Saved "My presets" JSON files in `$XDG_CONFIG_HOME/refect/presets/` (default `~/.config/refect/presets/`) on Linux and macOS, or `%APPDATA%\refect\presets\` on Windows, always show.
- The app keeps per-preset drafts while it runs: switching presets preserves unsaved edits, edited presets get a pencil marker and a revert action, and `refect-cli reset [preset]` discards only that preset's edits.

### Appearance

`refect-cli appearance` prints a text summary. Use `refect-cli --json appearance` (or `status.appearance`) for the full fields: the resolved `dark` flag, `theme` (`system`, `dark`, `light`, or Linux-only `omarchy`), `theme_pack` (empty for Default or a theme id such as `dracula`), `theme_pack_name`, accent, corner factor, font, text scale, `reduced_motion`, and the full color map. The app and Omarchy plugin share this palette; color scheme and named theme are independent choices (except `Omarchy` on Linux, which follows the live theme).

## Offline preset work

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

`import` sniffs the file: AutoEQ ParametricEQ text, EasyEffects JSON, or Refect JSON. It refuses to overwrite AutoEQ presets; only My presets with the same name are replaced. The app's **Import file** button uses the same parser and loads the file into the New preset draft so you can adjust it before saving.

## Making a preset that sounds good

1. Start from `refect-cli reset` or a fresh `create`, and bypass A/B often.
2. Identify problems in frequency ranges, not genres:
   - 20–60 Hz: sub rumble; cut only if muddy or distorting.
   - 60–250 Hz: warmth/boom; cut 2–4 dB around 100–200 Hz for muddy headphones.
   - 250–800 Hz: boxiness; gentle wide cuts.
   - 1–4 kHz: presence/vocals; boosts here get shouty fast, keep ≤3 dB.
   - 4–8 kHz: sibilance/harshness; narrow cuts at 5–7 kHz.
   - 8–16 kHz: air; shelf boosts ≤3 dB.
3. Use `bell` for narrow fixes, shelves for broad tonal balance, and leave unused bands `off`.
4. Keep total boost modest and set preamp to the negative of the combined response curve's peak (not a single band's gain, since bands run in series and overlapping boosts add). `refect-cli auto-preamp on` sets preamp to the negative of the 20 Hz–20 kHz curve peak, floored at -24 dB, and follows later edits. If overlapping boosts exceed 24 dB, the curve peak stays above 0 dB even at -24 dB, and auto-preamp does not guarantee every signal avoids clipping. A manual `refect-cli preamp` takes over again.
5. Save with a descriptive name and verify with `refect-cli status` plus listening.

AutoEQ presets already include their own preamp; import them rather than retyping curves.

## Troubleshooting

- `Refect is not running`: run `refect-cli open` (launches Refect or brings its window to the front), or start Refect from the launcher.
- No sound: check `refect-cli status` output is the intended device and bypass is off. On Linux, verify `refect-cli apps` shows streams routed to `refect`; on Windows, ensure at least two outputs exist and the selected output is not the system default (which Refect mutes and captures); on macOS, ensure system audio recording permission is granted.
- A preset name is rejected: AutoEQ names are read-only; pick another name for My presets.
- Changes do not appear in the window: `refect-cli rescan` (create/import/delete already do this).
- Too many presets in the sidebar: open the options menu next to **Presets**, choose **Show → In use** or **My presets**, or switch **Rows** to **Compact**.
- A bundled AutoEQ preset is missing: install it from **Library** or with `refect-cli install <name>` (check the exact name with `refect-cli catalog`).
- Window looks unexpectedly light: check `refect-cli appearance` (or `refect-cli --json appearance` for full fields) — `theme` may be `light`, `system` on a light desktop, or the selected extra theme's light variant; pick Dark (or Omarchy on Linux) under Appearance in Settings.
- Output keeps moving unexpectedly: `refect-cli output auto off` holds the selected device until it disappears; `refect-cli output auto on` follows the system default again.
