# Presets

Presets are parametric equalizer settings: one preamp value and up to 10 editable filter bands in the current desktop editor. A preset can correct measured headphone response, tune a particular output, or apply a subjective tonal preference. Keep those purposes clear in the name and description so listeners know what the values mean.

## Browse and install

The **Preset library** lists bundled AutoEQ presets. Choose **Install** to add a preset to the app and Omarchy plugin. Installed presets appear in the sidebar. **Remove** removes a bundled preset from the installed list; it remains in the catalog and can be installed again. `My presets` contains saved and imported presets and is not removed by catalog actions.

The app includes a small built-in starter set and a downloadable community catalog hosted in this GitHub repository. The catalog currently contains **12,594 headphone and in-ear EQ profiles across 6,230 products**. The app fetches the searchable name/attribution index when you open Preset library; choosing **Install** downloads only that profile file. The downloaded preset is saved under `My presets`, where it can be selected, edited, copied or removed. The full catalog is not compiled into the desktop app.

The library shows how many built-in presets you have installed, without counting the presets you have not chosen. Community results appear in batches of 100 to keep the interface responsive. Scroll to the end of the current batch and choose **Load 100 more** to keep browsing; use search to narrow the full online index by product, brand, creator or measurement details. Installing a community preset adds it to `My presets` and the installed copy can be removed from the same row.

The catalog is generated from OPRA's product and EQ database. Each profile carries its creator, measurement/details text, source record and license metadata. OPRA data is CC BY-SA 4.0; the catalog export and its repository documentation retain those attribution terms. The catalog source and generator are in [`catalog/opra/`](../catalog/opra/README.md) and [`scripts/import_opra.py`](../scripts/import_opra.py).

## Create a preset

Open **New preset** from the dock. The simple view gives you a name field and common starting actions:

1. Choose **Start flat**, **Copy current**, or **Import JSON**.
2. Enter a clear name, such as `HD 600 · soft bass lift` or `Jazz · warm and relaxed`.
3. Select **Advanced** to open the response graph and detailed filter controls.
4. Save the preset. It is written to `~/.config/refect/presets/` and becomes active.

Keep headphone corrections separate from listening-style presets. A correction should name the headphone model, measurement/source and target when known. A style preset should say that it is a personal listening preference rather than a measured correction.

### Advanced editing

Each band has a filter type, center frequency, gain and Q. Use the graph to move a band point for frequency and gain. The band inspector exposes exact values and filter type. Faders provide a quick gain view across preamp and the 10 nominal frequency positions. You can switch to the **Bands** tab for a table view and select a row to inspect/edit that band.

The creator supports a starting point, name, JSON import and the EQ values above. Descriptions, authorship and categories are not yet fields in saved Refect JSON. Community downloads keep the creator in the preset name and show creator plus measurement details in the online library.

## Edit and revert

Selecting an installed or saved preset creates a working copy. Changes affect the live EQ immediately and are marked edited; they do not overwrite the saved file until you choose **Save changes** for a saved preset. Use **Reset** to discard the current preset's draft and return to its original values. Drafts for other presets remain available while you switch between them.

To make a new version while keeping the source, choose **Save copy** or start **New preset → Copy current**, give it a new name and save it under `My presets`.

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

Supported imports are Refect preset JSON, EasyEffects equalizer JSON, and AutoEQ `ParametricEQ.txt`. Use **Import JSON** in the New preset page or `refect-cli import`. Exports can target Refect JSON or EasyEffects-compatible JSON. See [JSON and file formats](JSON.html) for examples and conversion limits.

## Online sources and attribution

OPRA is a community-maintained headphone EQ database. Its generated database has product and EQ records, and its maintainers ask clients to use/cache their published data endpoint rather than repeatedly fetch individual GitHub records. Refect's mirror contains the exported profile files and a compact index; keep creator and source metadata with each profile. The UI shows creator and measurement/details next to the profile name.

If the online list does not load, choose **Retry**. Refect caches the catalog index under `$XDG_CACHE_HOME/refect/catalog-index.json` (normally `~/.cache/refect/catalog-index.json`) so the names can remain available when GitHub is temporarily unreachable. Installing a profile still needs a network connection unless the app has already downloaded that profile.

Measured headphone correction is model-specific. The current OPRA data covers headphones and earphones; it is not a laptop speaker database. Laptop and room/speaker correction requires measurements for actual hardware and placement. Generic EQs should be labelled as listening-style preferences, not corrections. Jazz, vocal, bass and similar presets are subjective starting points, so Refect keeps them editable and easy to reset. A separate style pack can add those taste-based presets without mixing them with measured product corrections.
