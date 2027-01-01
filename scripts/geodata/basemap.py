#!/usr/bin/env python3
"""Builds the world map `stube-geo` ships (server/crates/stube-geo/data/world.geojson.gz).

Run by a maintainer, never at build or run time:

    scripts/geodata/basemap.py <input-dir> [--out server/crates/stube-geo/data]

`<input-dir>` holds the files of LAYERS from Natural Earth (public domain), downloaded from
SOURCE. The towns come from the GeoNames data that `generate.py` built, in `--out`.

The output is a gzipped GeoJSON FeatureCollection (RFC 7946) of four features, by `id`: `land` and
`lakes` (MultiPolygon), `borders` (MultiLineString) and `places` (MultiPoint, the biggest first),
whose properties `en`, `de` and `population` are in the order of its points; `de` is empty where
it equals `en`. `world.lock.json` records the sources.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path

VERSION = "v5.1.2"
SOURCE = f"https://raw.githubusercontent.com/nvkelso/natural-earth-vector/{VERSION}/geojson/"
LAYERS = {
    "land": "ne_50m_land.geojson",
    "lakes": "ne_50m_lakes.geojson",
    "borders": "ne_50m_admin_0_boundary_lines_land.geojson",
}
DIGITS = 2  # about a kilometre, as fine as a 1:50m map is right
MIN_POPULATION = 50_000


def rounded(line):
    points = []
    for longitude, latitude in line:
        point = [round(longitude, DIGITS), round(latitude, DIGITS)]
        if not points or points[-1] != point:
            points.append(point)
    return points


def layer(path):
    """The coordinates of all features of a file as those of one Multi geometry."""
    parts = []
    for feature in json.loads(path.read_text(encoding="utf-8"))["features"]:
        kind, coordinates = feature["geometry"]["type"], feature["geometry"]["coordinates"]
        if kind in ("Polygon", "MultiPolygon"):
            for polygon in [coordinates] if kind == "Polygon" else coordinates:
                rings = [ring for ring in map(rounded, polygon) if len(ring) >= 4]
                if rings:
                    parts.append(rings)
        else:
            lines = [coordinates] if kind == "LineString" else coordinates
            parts.extend(line for line in map(rounded, lines) if len(line) >= 2)
    return parts


def towns(path):
    """(population, longitude, latitude, English, German) from the format of generate.py."""
    data, at = gzip.decompress(path.read_bytes()), 0

    def varint():
        nonlocal at
        value = shift = 0
        while True:
            byte = data[at]
            at += 1
            value |= (byte & 0x7F) << shift
            shift += 7
            if byte < 0x80:
                return value

    def string():
        nonlocal at
        end = data.index(b"\n", at)
        text = data[at:end].decode("utf-8")
        at = end + 1
        return text

    assert string() == "SGEO2"
    for _ in range(varint()):
        string(), string(), string()
    for _ in range(varint()):
        varint(), string(), string(), string()
    count = varint()
    latitudes, latitude = [], -90_000
    for _ in range(count):
        latitude += varint()
        latitudes.append(latitude / 1000)
    longitudes = [((z := varint()) >> 1 ^ -(z & 1)) / 1000 for _ in range(count)]
    for _ in range(3 * count):  # id, country and region
        varint()
    populations = [varint() for _ in range(count)]
    english = [string() for _ in range(count)]
    german = [string() for _ in range(count)]
    return zip(populations, longitudes, latitudes, english, german)


def feature(name, kind, coordinates, properties=None):
    geometry = {"type": kind, "coordinates": coordinates}
    return {"type": "Feature", "id": name, "properties": properties or {}, "geometry": geometry}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("--out", type=Path, default=Path("server/crates/stube-geo/data"))
    args = parser.parse_args()

    big = [town for town in towns(args.out / "places.bin.gz") if town[0] >= MIN_POPULATION]
    big.sort(key=lambda town: (-town[0], town[1:]))
    parts = {name: layer(args.inputs / file) for name, file in LAYERS.items()}
    world = {
        "type": "FeatureCollection",
        "features": [
            feature("land", "MultiPolygon", parts["land"]),
            feature("lakes", "MultiPolygon", parts["lakes"]),
            feature("borders", "MultiLineString", parts["borders"]),
            feature(
                "places",
                "MultiPoint",
                [[round(town[1], DIGITS), round(town[2], DIGITS)] for town in big],
                {
                    "en": [town[3] for town in big],
                    "de": [town[4] for town in big],
                    "population": [town[0] for town in big],
                },
            ),
        ],
    }
    text = json.dumps(world, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    target = args.out / "world.geojson.gz"
    target.write_bytes(gzip.compress(text, compresslevel=9, mtime=0))

    def digest(path):
        return {"sha256": hashlib.sha256(path.read_bytes()).hexdigest(), "bytes": path.stat().st_size}

    lock = {
        "generator": "scripts/geodata/basemap.py",
        "license": "Natural Earth, public domain, https://www.naturalearthdata.com/; "
        "places from GeoNames, CC BY 4.0, https://www.geonames.org/",
        "sources": {file: {"url": SOURCE + file, **digest(args.inputs / file)} for file in LAYERS.values()},
        "output": {"file": target.name, **digest(target), "uncompressed_bytes": len(text), "places": len(big)},
    }
    (args.out / "world.lock.json").write_text(json.dumps(lock, indent=2) + "\n")
    print(json.dumps(lock["output"], indent=2))


if __name__ == "__main__":
    main()
