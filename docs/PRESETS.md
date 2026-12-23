# Presets

Presets are parametric equalizer settings: one preamp value and up to 10 editable filter bands in the current desktop editor. A preset can correct measured headphone response, tune a particular output, or apply a subjective tonal preference. Keep those purposes clear in the name and description so listeners know what the values mean.

## Browse and install

The **Preset library** lists bundled AutoEQ presets. Choose **Install** to add a preset to the sidebar (and the Omarchy plugin on Linux). **Remove** removes a bundled preset from the installed list while keeping it available in the library. `My presets` holds saved and imported presets.

The app also includes a downloadable OPRA community catalog containing **12,594 headphone and in-ear EQ profiles across 6,230 products**. Opening the library fetches the searchable index; choosing **Install** downloads that profile and saves it under `My presets` with a `catalog_id` linking it to the catalog record.

The library shows how many bundled presets are installed. Community results load in batches of 100; choose **Show 100 more** at the bottom of the list to load the next batch, or search by product, brand, creator, or measurement details. Installed community presets can be removed from the same row.

OPRA data is licensed under CC BY-SA 4.0. The catalog source and generator are in [`catalog/opra/`](https://github.com/wixisse/refect/tree/main/catalog/opra) and [`scripts/import_opra.py`](https://github.com/wixisse/refect/blob/main/scripts/import_opra.py).

## Create a preset

Open **New preset** from the sidebar. The form provides a name field and three starting points:

1. Choose **Start flat**, **Copy current**, or **Import file**.
2. Enter a clear name, such as `HD 600 · soft bass lift` or `Jazz · warm and relaxed`.
3. Toggle **Advanced** to edit the response curve, faders, and filter knobs.
4. Save the preset. It is written to the `presets/` folder in your config directory and becomes active.

Keep measured headphone corrections distinct from subjective listening presets by naming the model and source when known.

### Advanced editing

Each band has a filter type, center frequency, gain, and Q. Drag band points on the response curve to adjust frequency and gain, use the faders for band gains and the preamp knob for preamp, or set exact values with the band controls.

Descriptions, authorship, and categories are not separate fields in saved Refect JSON. Community downloads retain creator attribution in the preset name and display creator and measurement details in the library.

## Edit and revert

Selecting a preset opens a working copy. Edits apply to the live audio immediately and are tracked per preset while you switch between presets. **Save changes** overwrites only the currently open saved preset; choose **Revert** to discard unsaved edits for the active preset.

To save a modified preset under a new name, choose **Save as copy** or **New preset → Copy current**. Using a name that already exists in `My presets` overwrites that file without prompting. Saved presets can be deleted from their sidebar row (the delete button appears on hover or focus) after confirmation; installed community presets can also be removed from their row in **Library**. Exports write EasyEffects JSON.

In the sidebar, search filters presets by name or group. The options menu next to **Presets** has `Show`, `Sort`, and `Rows` (`Compact` and `Detailed`) submenus.

## CLI workflow

```sh
refect-cli create "Desk speakers · gentle" --preamp -2 \
  --band 80,2.0,0.7,lo-shelf \
  --band 250,-1.0,1.0,bell \
  --band 8000,1.0,0.8,hi-shelf

refect-cli show "Desk speakers · gentle"
refect-cli preset "Desk speakers · gentle"
refect-cli export "Desk speakers · gentle" ./desk-speakers.json
```

Create commands accept repeated `--band freq,gain[,q[,kind]]`. A missing Q uses the default, and omitted bands are filled flat. See [CLI](CLI.html) for all commands.

## Import and export

Supported imports are Refect preset JSON, EasyEffects equalizer JSON, and AutoEQ `ParametricEQ.txt`. Use **Import file** in the New preset page or `refect-cli import`. Exports can target Refect JSON or EasyEffects-compatible JSON. See [JSON and file formats](JSON.html) for examples and conversion limits.

## Online sources and attribution

OPRA is a community-maintained headphone EQ database. Its generated database has product and EQ records, and its maintainers ask clients to use/cache their published data endpoint rather than repeatedly fetch individual GitHub records. Refect's mirror contains the exported profile files and a compact index; keep creator and source metadata with each profile. The UI shows creator and measurement/details next to the profile name.

If the online list does not load, choose **Retry**. Refect caches the catalog index at `$XDG_CACHE_HOME/refect/catalog-index.json` (`~/.cache/refect/catalog-index.json`) on Linux and macOS, or `%LOCALAPPDATA%\refect\catalog-index.json` on Windows, so previously cached names remain browsable offline. Installing any community profile requires a network connection, even if it was previously installed and removed.

Measured headphone correction is model-specific. The current OPRA data covers headphones and earphones; it is not a laptop speaker database. Laptop and room/speaker correction requires measurements for actual hardware and placement. Generic EQs should be labelled as listening-style preferences, not corrections. Jazz, vocal, bass and similar presets are subjective starting points, so Refect keeps them editable and easy to reset. A separate style pack can add those taste-based presets without mixing them with measured product corrections.
