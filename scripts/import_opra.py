#!/usr/bin/env python3
"""Generate Refect's downloadable OPRA catalog from OPRA's public JSONL dump.

    python3 scripts/import_opra.py --download
    python3 scripts/import_opra.py --index /tmp/database_v1.jsonl

One small JSON file is written per EQ profile so the app can download a selected
preset without bundling the catalog in the desktop binary.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT = ROOT / "catalog" / "opra"
DATABASE_URL = "https://opra.roonlabs.net/database_v1.jsonl"
OPRA_URL = "https://github.com/opra-project/OPRA"
LICENSE = "CC-BY-SA-4.0"


def read_database(path: Path):
    vendors: dict[str, dict] = {}
    products: dict[str, dict] = {}
    eqs: list[dict] = []
    with path.open(encoding="utf-8") as stream:
        for line_no, line in enumerate(stream, 1):
            try:
                record = json.loads(line)
            except json.JSONDecodeError as error:
                raise SystemExit(f"invalid JSONL at line {line_no}: {error}") from error
            kind = record.get("type")
            rid = record.get("id")
            data = record.get("data")
            if not isinstance(rid, str) or not isinstance(data, dict):
                continue
            if kind == "vendor":
                vendors[rid] = data
            elif kind == "product":
                products[rid] = data
            elif kind == "eq" and data.get("type") == "parametric_eq":
                eqs.append(record)
    return vendors, products, eqs


def slug_id(record_id: str) -> str:
    return hashlib.sha256(record_id.encode("utf-8")).hexdigest()


def to_refect_bands(parameters: dict) -> list[dict]:
    kinds = {
        "peak_dip": "Peaking",
        "low_shelf": "LowShelf",
        "high_shelf": "HighShelf",
        "low_pass": "LowPass",
        "high_pass": "HighPass",
        "band_pass": "BandPass",
        "band_stop": "Notch",
    }
    bands = []
    for source in parameters.get("bands", []):
        kind = kinds.get(source.get("type"))
        if kind is None:
            continue
        bands.append({
            "freq": source.get("frequency", 1000),
            "gain": source.get("gain_db", 0),
            "q": source.get("q", 0.707),
            "kind": kind,
        })
    if not bands:
        raise ValueError("profile contains no supported parametric bands")
    return bands


def build(index_path: Path, out_dir: Path) -> int:
    vendors, products, eqs = read_database(index_path)
    profiles_dir = out_dir / "profiles"
    profiles_dir.mkdir(parents=True, exist_ok=True)
    entries = []
    installed_product_ids: set[str] = set()
    skipped = 0
    for record in eqs:
        data = record["data"]
        product_id = data.get("product_id")
        product = products.get(product_id)
        if not product:
            skipped += 1
            continue
        vendor_id = product.get("vendor_id", "")
        vendor = vendors.get(vendor_id, {}).get("name", vendor_id)
        product_name = product.get("name", product_id)
        author = str(data.get("author", "Unknown creator"))
        details = str(data.get("details", "Parametric EQ"))
        name = f"{vendor} {product_name} · {author} · {details}"
        profile_id = record["id"]
        file_name = slug_id(profile_id) + ".json"
        path = Path("profiles") / file_name
        parameters = data.get("parameters", {})
        preset = {
            "name": name,
            "preamp": parameters.get("gain_db", 0),
            "bands": to_refect_bands(parameters),
            "provenance": {
                "dataset": "OPRA",
                "record_id": profile_id,
                "creator": author,
                "details": details,
                "license": LICENSE,
                "source": OPRA_URL,
            },
        }
        dest = out_dir / path
        dest.write_text(json.dumps(preset, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
        entries.append({
            "id": profile_id,
            "name": name,
            "vendor": vendor,
            "product": product_name,
            "product_type": product.get("type", "headphones"),
            "subtype": product.get("subtype", ""),
            "creator": author,
            "details": details,
            "license": LICENSE,
            "path": path.as_posix(),
        })
        installed_product_ids.add(product_id)
    entries.sort(key=lambda e: (e["vendor"].casefold(), e["product"].casefold(), e["creator"].casefold(), e["details"].casefold()))
    index = {
        "schema_version": 1,
        "dataset": "OPRA",
        "dataset_url": OPRA_URL,
        "license": LICENSE,
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "entry_count": len(entries),
        "product_count": len(installed_product_ids),
        "entries": entries,
    }
    (out_dir / "index.json").write_text(json.dumps(index, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
    (out_dir / "README.md").write_text(
        "# OPRA downloadable headphone presets\n\n"
        f"Generated from the [OPRA dataset]({OPRA_URL}). It currently contains {len(entries):,} supported parametric EQ profiles.\n\n"
        "OPRA describes this dataset as CC BY-SA 4.0. Each profile file keeps its creator, details, source record and license in a `provenance` object.\n\n"
        "This is a data-only catalog: the desktop app downloads one profile file when a user installs a preset. The catalog index contains names and attribution metadata.\n",
        encoding="utf-8",
    )
    print(f"wrote {len(entries):,} profiles; skipped {skipped}; index: {out_dir / 'index.json'}")
    return len(entries)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--download", action="store_true", help="download the latest OPRA JSONL database")
    parser.add_argument("--index", type=Path, help="existing OPRA JSONL file")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT, help=f"output directory (default: {DEFAULT_OUT})")
    args = parser.parse_args()
    if args.download == bool(args.index):
        parser.error("choose exactly one of --download or --index")
    if args.download:
        args.out.mkdir(parents=True, exist_ok=True)
        index_path = args.out / ".database_v1.jsonl"
        request = urllib.request.Request(DATABASE_URL, headers={"User-Agent": "Refect-OPRA-catalog-import/1"})
        with urllib.request.urlopen(request, timeout=120) as response, index_path.open("wb") as dest:
            while chunk := response.read(1024 * 1024):
                dest.write(chunk)
    else:
        index_path = args.index
    build(index_path, args.out)


if __name__ == "__main__":
    main()
