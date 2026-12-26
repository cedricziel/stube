#!/usr/bin/env python3
"""Builds the place data `stube-geo` ships (server/crates/stube-geo/data/places.bin.gz).

Run by a maintainer when GeoNames data should be refreshed, never at build or run time:

    scripts/geodata/generate.py <input-dir> [--out server/crates/stube-geo/data] [--source cities1000]

`<input-dir>` holds cities1000.zip (or cities5000.zip), admin1CodesASCII.txt, countryInfo.txt and
alternateNamesV2.zip, downloaded from https://download.geonames.org/export/dump/. The output is a
gzip of columnar streams (format below) and `geodata.lock.json`, which records each input's URL,
retrieval date (--retrieved) and SHA-256, so the file can be reproduced. GeoNames data is CC BY 4.0.

Format (all integers are LEB128 varints, signed ones zigzag; strings are UTF-8, newline-ended):
    magic "SGEO2\\n"
    countries: n, then per country: iso2 string, English name, German name ("" if equal)
    regions:   n, then per region: country index, code string, English name, German name
    places:    n, then these columns each in full, in this order, places sorted by (lat, lon, id):
               lat delta from the previous place, the first from -90 degrees (units of 0.001 degree), lon, geoname id, country index, region index (n_regions = none),
               population, English name, German name ("" if equal)
"""
import argparse
import datetime
import gzip
import hashlib
import io
import json
import sys
import zipfile
from pathlib import Path

BASE_URL = "https://download.geonames.org/export/dump/"
UNIT = 1000  # per degree
# Parts of a town (`Altstadt Nord`), and places that no longer exist, are not what a person
# means by "where": they would name a district of Cologne instead of Cologne.
SKIPPED_FEATURES = {"PPLX", "PPLH", "PPLQ", "PPLW", "PPLCH"}


def varint(value, out):
    while True:
        byte = value & 0x7F
        value >>= 7
        if value:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return


def zigzag(value):
    return value * 2 if value >= 0 else -value * 2 - 1


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def rows(path, member=None):
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            with archive.open(member or path.stem + ".txt") as handle:
                for line in io.TextIOWrapper(handle, encoding="utf-8"):
                    yield line.rstrip("\n").split("\t")
    else:
        with open(path, encoding="utf-8") as handle:
            for line in handle:
                if not line.startswith("#"):
                    yield line.rstrip("\n").split("\t")


def lines(handle, block=1 << 24):
    """Lines of a binary stream, read in large blocks (iterating a ZipExtFile is slow)."""
    rest = b""
    while True:
        chunk = handle.read(block)
        if not chunk:
            break
        parts = (rest + chunk).split(b"\n")
        rest = parts.pop()
        yield from parts
    if rest:
        yield rest


def alternate_names(path, wanted):
    """The best German and English name per wanted geoname id, from alternateNamesV2."""
    best = {"de": {}, "en": {}}
    with zipfile.ZipFile(path) as archive, archive.open("alternateNamesV2.txt") as handle:
        for raw in lines(handle):
            # Cheap test first: most of the 15 million lines are other languages.
            if b"\tde\t" not in raw and b"\ten\t" not in raw:
                continue
            row = raw.decode("utf-8").rstrip("\n").split("\t")
            if len(row) < 8 or row[2] not in best:
                continue
            geoname = int(row[1])
            if geoname not in wanted:
                continue
            preferred, short, colloquial, historic = (row[4] == "1", row[5] == "1", row[6] == "1", row[7] == "1")
            if colloquial or historic:
                continue
            rank = (preferred and short, preferred, short)
            found = best[row[2]]
            if geoname not in found or rank > found[geoname][0]:
                found[geoname] = (rank, row[3])
    return {lang: {geoname: name for geoname, (_, name) in found.items()} for lang, found in best.items()}


def build(inputs, source, out_dir, retrieved):
    cities_zip = inputs / f"{source}.zip"
    admin1 = inputs / "admin1CodesASCII.txt"
    countries_txt = inputs / "countryInfo.txt"
    alternate = inputs / "alternateNamesV2.zip"

    country_rows = []
    for row in rows(countries_txt):
        if len(row) > 16 and row[16]:
            country_rows.append((row[0], row[4], int(row[16])))
    country_rows.sort()
    country_index = {iso: i for i, (iso, _, _) in enumerate(country_rows)}

    region_rows = []
    for row in rows(admin1):
        iso, _, code = row[0].partition(".")
        if iso in country_index and code:
            region_rows.append((country_index[iso], code, row[1], int(row[3])))
    region_rows.sort()
    region_index = {(c, code): i for i, (c, code, _, _) in enumerate(region_rows)}

    places = []
    for row in rows(cities_zip):
        iso, code = row[8], row[10]
        if iso not in country_index or row[7] in SKIPPED_FEATURES:
            continue
        lat, lon = round(float(row[4]) * UNIT), round(float(row[5]) * UNIT)
        region = region_index.get((country_index[iso], code), len(region_rows))
        places.append([lat, lon, int(row[0]), country_index[iso], region, row[1], None, int(row[14] or 0)])
    places.sort(key=lambda p: (p[0], p[1], p[2]))

    wanted = {p[2] for p in places} | {r[3] for r in region_rows} | {c[2] for c in country_rows}
    names = alternate_names(alternate, wanted)
    german, english = names["de"], names["en"]
    for place in places:
        # English: GeoNames' English name where it has one (Cologne), else the primary name.
        place[5] = english.get(place[2]) or place[5]
        name = german.get(place[2])
        place[6] = name if name and name != place[5] else ""

    out = bytearray(b"SGEO2\n")

    def string(value):
        assert "\n" not in value and "\t" not in value, value
        out.extend(value.encode("utf-8"))
        out.append(10)

    varint(len(country_rows), out)
    for iso, name, geoname in country_rows:
        name = english.get(geoname) or name
        de = german.get(geoname, "")
        string(iso)
        string(name)
        string(de if de != name else "")
    varint(len(region_rows), out)
    for country, code, name, geoname in region_rows:
        name = english.get(geoname) or name
        de = german.get(geoname, "")
        varint(country, out)
        string(code)
        string(name)
        string(de if de != name else "")
    varint(len(places), out)
    previous = -90 * UNIT
    for place in places:
        varint(place[0] - previous, out)  # sorted ascending: non-negative
        previous = place[0]
    for place in places:
        varint(zigzag(place[1]), out)
    for place in places:
        varint(place[2], out)
    for place in places:
        varint(place[3], out)
    for place in places:
        varint(place[4], out)
    for place in places:
        varint(place[7], out)
    for place in places:
        string(place[5])
    for place in places:
        string(place[6])

    out_dir.mkdir(parents=True, exist_ok=True)
    target = out_dir / "places.bin.gz"
    with open(target, "wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, compresslevel=9, mtime=0) as handle:
            handle.write(out)
    lock = {
        "generator": "scripts/geodata/generate.py",
        "license": "GeoNames, CC BY 4.0, https://www.geonames.org/",
        "retrieved": retrieved,
        "sources": {
            path.name: {"url": BASE_URL + path.name, "sha256": sha256(path), "bytes": path.stat().st_size}
            for path in (cities_zip, admin1, countries_txt, alternate)
        },
        "output": {
            "file": target.name,
            "sha256": sha256(target),
            "bytes": target.stat().st_size,
            "uncompressed_bytes": len(out),
            "countries": len(country_rows),
            "regions": len(region_rows),
            "places": len(places),
        },
    }
    (out_dir / "geodata.lock.json").write_text(json.dumps(lock, indent=2) + "\n")
    return lock


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("--out", type=Path, default=Path("server/crates/stube-geo/data"))
    parser.add_argument("--source", default="cities1000", choices=["cities1000", "cities5000"])
    parser.add_argument("--retrieved", default=datetime.date.today().isoformat())
    args = parser.parse_args()
    lock = build(args.inputs, args.source, args.out, args.retrieved)
    json.dump(lock["output"], sys.stdout, indent=2)
    print()


if __name__ == "__main__":
    main()
