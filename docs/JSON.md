# JSON and preset files

Refect reads its own preset JSON, EasyEffects equalizer JSON, and AutoEQ `ParametricEQ.txt` files. It exports Refect JSON or EasyEffects-compatible JSON.

## Refect preset JSON

A preset has a name, a preamp in dB, and an array of filters:

```json
{
  "name": "Warm headphones",
  "preamp": -4.5,
  "bands": [
    { "freq": 90.0, "gain": 3.0, "q": 0.7, "kind": "LowShelf" },
    { "freq": 2400.0, "gain": -1.5, "q": 1.2, "kind": "Peaking" },
    { "freq": 10000.0, "gain": 1.0, "q": 0.8, "kind": "HighShelf" }
  ]
}
```

`kind` uses one of these enum names: `Off`, `Peaking`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`, `BandPass`, `Notch`, or `AllPass`. `freq` is in Hz; `gain` is in dB; `q` controls filter width (shelf filters use it as the shelf slope in this DSP implementation).

The editor displays 10 bands. When a preset has more than 10, Refect keeps the 10 strongest non-off filters and sorts them by frequency. Missing bands are filled flat. Values are normalized to frequency 20–20,000 Hz, gain −24–24 dB, and Q 0.1–20.

## EasyEffects JSON

Refect can import an EasyEffects equalizer preset. It reads the input/output equalizer's `left` or `right` channel, filter type, frequency, gain, Q, and mute state. It exports an EasyEffects-compatible output equalizer with matching left and right bands.

```sh
refect-cli import ./easyeffects-preset.json "My imported EQ"
refect-cli export "My imported EQ" ./easyeffects-export.json
```

EasyEffects presets can include plugins and state that Refect does not use. Refect preserves the equalizer settings it understands.

## AutoEQ text

The text importer accepts lines like:

```text
Preamp: -4.5 dB
Filter 1: ON LS Fc 90 Hz Gain 3.0 dB Q 0.70
Filter 2: ON PK Fc 2400 Hz Gain -1.5 dB Q 1.20
```

```sh
refect-cli import ./ParametricEQ.txt "My headphones" --select
```

## Settings and status JSON

Preferences are stored in `$XDG_CONFIG_HOME/refect/settings.json` (normally `~/.config/refect/settings.json`). It includes appearance choices, UI behavior, installed bundled AutoEQ preset names, and per-output autoload links. Saved presets are separate files under `presets/`.

The app writes a live status mirror at `$XDG_CACHE_HOME/refect/status.json` (normally `~/.cache/refect/status.json`). The CLI returns the same envelope with `--json`:

```json
{ "ok": true, "data": { "engine": "running", "preset": {}, "outputs": [], "apps": [], "library": [] } }
```

The `data` object includes the active preset/bands, outputs, playback apps, installed library entries, bypass and auto-preamp state, per-output autoload links, and resolved appearance colors. Treat it as read-only runtime state.

## File locations

| File or directory | Purpose |
| --- | --- |
| `~/.config/refect/settings.json` | User preferences and installed-preset names |
| `~/.config/refect/presets/*.json` | Saved and imported presets (`My presets`) |
| `~/.cache/refect/status.json` | Live status mirror for integrations |
| `$XDG_RUNTIME_DIR/refect.sock` | Local live-control socket |

See [Presets](PRESETS.html) for create, import, edit, install and remove instructions.
