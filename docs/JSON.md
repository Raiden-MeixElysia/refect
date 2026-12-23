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

An optional `catalog_id` string is written when an online catalog preset is installed so Refect can match the saved file back to its catalog record.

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

Preferences live in `settings.json` inside the config directory (`$XDG_CONFIG_HOME/refect` or `~/.config/refect` on Linux and macOS; `%APPDATA%\refect` on Windows). It stores appearance choices, equalizer display options, installed bundled AutoEQ names, and per-output autoload links. Saved presets are stored under `presets/`.

The running app writes `status.json` atomically on change in the cache directory (`$XDG_CACHE_HOME/refect` or `~/.cache/refect` on Linux and macOS; `%LOCALAPPDATA%\refect` on Windows). `refect-cli --json status` returns the same envelope:

```json
{ "ok": true, "data": { "engine": "running", "preset": {}, "outputs": [], "apps": [], "library": [] } }
```

In addition to `engine`, `preset`, `bypass`, `auto_preamp`, `auto_output`, `output`, `outputs`, `apps`, `library`, `autoload`, and `appearance`, `data` contains:

- `error`: current highest-priority error message, or `null`
- `linked`: whether the current output's autoload link matches the open preset
- `creating`: whether the preset creation view is active
- `look`: saved appearance and equalizer display settings
- `preset_list`: `{ "filter", "sort", "compact", "shown", "counts" }`, where `shown` lists each displayed item's `index` field from `library[]` in display order
- `library[]`: includes `file`, `catalog_id`, and `preamp`
- `library[]` entries include `revision`, an opaque string that changes when a preset's saved contents change (unsaved edits do not affect it).
- `preset.opened`: counter incremented whenever the open preset changes, including saving a copy or saving a new preset; saving changes to the current preset and reverting do not increment it.

Control-channel `ping` requests use the same envelope, returning `{"ok":true,"data":{"pong":true,"pid":<pid>}}` with `pong` and the running Refect process ID (`pid`) inside `data`.

Treat `status.json` as read-only runtime state.

## File locations

| Purpose | Linux / macOS | Windows |
| --- | --- | --- |
| Settings | `$XDG_CONFIG_HOME/refect/settings.json` (`~/.config/refect/settings.json`) | `%APPDATA%\refect\settings.json` |
| Saved presets (`My presets`) | `$XDG_CONFIG_HOME/refect/presets/*.json` | `%APPDATA%\refect\presets\*.json` |
| Live status mirror | `$XDG_CACHE_HOME/refect/status.json` (`~/.cache/refect/status.json`) | `%LOCALAPPDATA%\refect\status.json` |
| Control channel | Linux: `$XDG_RUNTIME_DIR/refect.sock` (fallback `/tmp/refect-<uid>.sock`); macOS: `refect/refect.sock` under `getconf DARWIN_USER_CACHE_DIR` (user-only) | `\\.\pipe\refect-<user SID>` |
| Instance lock | Linux: `$XDG_CACHE_HOME/refect/refect.lock` (`~/.cache/refect/refect.lock`); macOS: `refect/refect.lock` under `getconf DARWIN_USER_CACHE_DIR` | `%LOCALAPPDATA%\refect\refect.lock` |

See [Presets](PRESETS.html) for create, import, edit, install and remove instructions.
