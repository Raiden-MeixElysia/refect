# Downloadable catalog data

`opra/` contains the community headphone and earphone EQ catalog. The app fetches `opra/index.json` from GitHub when the Preset library page opens and downloads only the chosen `opra/profiles/*.json` file when the user installs it. Presets are saved in the user's `My presets` library and can be edited or removed there.

The index lists 12,594 profiles across 6,230 headphone/earphone products in the current OPRA snapshot. Each profile is a small Refect JSON file with an attribution/provenance object. `scripts/import_opra.py` regenerates the catalog from OPRA's published JSONL database. See [`opra/LICENSE.md`](opra/LICENSE.md) before changing or redistributing catalog data.

Future generic music-style presets should live in a separately labelled collection. They are subjective listening starting points, not measured device corrections.
