# OPRA dataset attribution and license

The data in this directory is derived from the [OPRA dataset](https://github.com/opra-project/OPRA). OPRA licenses its manufacturer, product and EQ dataset under **Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)**. The source code of OPRA is MIT, but the data has its own license.

Each generated profile JSON includes a `provenance` object with the OPRA record id, EQ creator, details, dataset name, source link and license. The catalog index repeats creator and details so the app can show attribution before a user installs a profile.

When redistributing or adapting this dataset, preserve attribution and make adaptations available under CC BY-SA 4.0. Read the full license at <https://creativecommons.org/licenses/by-sa/4.0/>. The Refect application code remains under the repository's MIT license; this catalog data directory is separately licensed as stated here.

The dataset was downloaded from the OPRA project's published `database_v1.jsonl` endpoint on 2026-12-22 and transformed into Refect JSON by [`scripts/import_opra.py`](../../scripts/import_opra.py).
