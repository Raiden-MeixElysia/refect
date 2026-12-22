---
name: refect
description: Create, edit, import and apply Refect audio EQ presets and control a running Refect app from the command line. Use when asked to make or tweak an EQ preset, fix headphone/speaker sound, import AutoEQ or EasyEffects presets, switch Refect outputs or apps, or automate Refect with refect-cli.
license: MIT
---

# Refect presets and control

Refect is a PipeWire equalizer for Omarchy: a 10-band parametric EQ that sits on a virtual `refect` sink, with the system's hardware output behind it. Presets are plain JSON. A running app is controlled over a Unix socket by `refect-cli`; preset files can also be edited offline.

In the app, **New preset** builds a sound from flat or the current preset, **Import JSON** loads a Refect JSON, EasyEffects JSON or AutoEQ file into the draft for review before saving, and the **Presets** menu above the sidebar filters the library (All, Only used, My presets, AutoEQ), sorts it, and switches between compact and detailed rows. Saved presets can be updated, duplicated or deleted from the title bar and Settings › Presets.

## Preset format

`~/.config/refect/presets/<slug>.json`:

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

- Always 10 bands. Missing bands are filled with Off/neutral slots by the CLI and app.
- `preamp`: -24..24 dB. Use it to recover headroom: about minus the largest boost, e.g. +6 dB boost → preamp -6.
- `freq`: 20..20000 Hz. `gain`: -24..24 dB. `q`: 0.1..10 (roughly).
- `kind` in JSON: `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, `AllPass`, `Off`. The CLI accepts friendly labels: `bell`, `lo-shelf`, `hi-shelf`, `lo-pass`, `hi-pass`, `bandpass`, `notch`, `allpass`, `off`.
- Bands are processed in parallel, so frequency order does not matter, but keep them sorted for readability.

## Live control

`refect-cli` talks to the running app at `$XDG_RUNTIME_DIR/refect.sock`:

```sh
refect-cli status                 # engine, preset, preamp, output, bands, apps
refect-cli appearance             # resolved palette, color scheme, theme, font, corners, motion
refect-cli presets                # installed library grouped by AutoEQ / My presets
refect-cli catalog                # bundled AutoEQ presets and whether each is installed
refect-cli install "Sennheiser HD 600"   # install a bundled AutoEQ preset into app + plugin
refect-cli remove "Sennheiser HD 600"   # remove it from the app + plugin (stays in catalog)
refect-cli preset "HD 600"        # select by exact or unique substring, case-insensitive
refect-cli band 2 --freq 105 --gain 4 --q 0.7 --type lo-shelf
refect-cli preamp -6
refect-cli auto-preamp on         # keep the preamp trimmed so peaks stay at 0 dB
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
refect-cli open                   # launch Refect detached if it is not running
```

Add `--json` anywhere for `{"ok":true,"data":...}` or `{"ok":false,"error":"..."}`. Mutating commands return the full status object, so one call tells you the resulting state. The running app mirrors the same status to `$XDG_CACHE_HOME/refect/status.json` (fallback `~/.cache/refect/status.json`) so the Omarchy plugin updates instantly.

### Presets, catalog and drafts

- Bundled AutoEQ presets are **not installed by default**. Only installed AutoEQ names (tracked in `~/.config/refect/settings.json`) show in the app sidebar, `refect-cli presets` and the plugin; use `refect-cli catalog` and `refect-cli install/remove` to manage them.
- Saved "My presets" JSON files in `~/.config/refect/presets/` always show.
- The app keeps per-preset drafts while it runs: switching presets preserves unsaved edits, edited presets get a pencil marker and a revert action, and `refect-cli reset [preset]` discards only that preset's edits.

### Appearance

`refect-cli appearance` (and `status.appearance`) returns the resolved dark flag, `theme` (`system`, `dark`, `light`, `omarchy`), `theme_pack` (empty for Default or an extra theme id such as `dracula`), `theme_pack_name`, accent, corner factor, font, text scale, reduced-motion flag and the full color map. The app and Omarchy plugin share this palette; color scheme (System/Dark/Light/Omarchy) and the optional extra theme are independent choices (except Omarchy, which follows the live theme).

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

`import` sniffs the file: AutoEQ ParametricEQ text, EasyEffects JSON, or Refect JSON. It refuses to overwrite AutoEQ presets; only My presets with the same name are replaced. The app's **Import JSON** button uses the same parser and loads the file into the New preset draft so you can adjust it before saving.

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
4. Keep total boost modest and set preamp to the negative of the largest boost so the chain never clips. refect-cli auto-preamp on does this automatically and follows later edits; a manual refect-cli preamp takes over again.
5. Save with a descriptive name and verify with `refect-cli status` plus listening.

AutoEQ presets already include their own preamp; import them rather than retyping curves.

## Troubleshooting

- `Refect is not running`: run `refect-cli open`, or start Refect from the launcher.
- No sound: check `refect-cli status` output is the intended hardware sink, bypass is off, and `refect-cli apps` shows streams routed to `refect`.
- A preset name is rejected: AutoEQ names are read-only; pick another name for My presets.
- Changes do not appear in the window: `refect-cli rescan` (create/import/delete already do this).
- Too many presets in the sidebar: open the Presets menu under the search box, choose **Only used** or **My presets**, or switch rows to Compact.
- A bundled AutoEQ preset is missing: install it from the app's Preset library or with `refect-cli install <name>` (check the exact name with `refect-cli catalog`).
- Window looks unexpectedly light: check `refect-cli appearance` — `theme` may be `light`, `system` on a light desktop, or the selected extra theme's light variant; pick Dark or Omarchy in Settings › Appearance.
- Output keeps moving unexpectedly: `refect-cli output auto off` holds the selected device until it disappears; `refect-cli output auto on` follows the system default again.
