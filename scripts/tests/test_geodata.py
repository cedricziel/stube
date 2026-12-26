from __future__ import annotations

import gzip
import hashlib
import importlib.util
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
_spec = importlib.util.spec_from_file_location("geodata_generate", ROOT / "scripts" / "geodata" / "generate.py")
generate = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(generate)

DATA = ROOT / "server" / "crates" / "stube-geo" / "data"


def city(geoname, name, lat, lon, feature, country, admin1, population):
    columns = [""] * 19
    columns[0], columns[1], columns[2] = str(geoname), name, name
    columns[4], columns[5], columns[6], columns[7] = str(lat), str(lon), "P", feature
    columns[8], columns[10], columns[14] = country, admin1, str(population)
    return "\t".join(columns)


def alternate(geoname, language, name, preferred=""):
    return "\t".join(["1", str(geoname), language, name, preferred, "", "", ""])


def write_zip(path, member, lines):
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr(member, "\n".join(lines) + "\n")


def fixture(directory: Path) -> None:
    write_zip(
        directory / "cities1000.zip",
        "cities1000.txt",
        [
            city(2867714, "Munich", 48.13743, 11.57549, "PPLA", "DE", "02", 1260391),
            city(2886242, "Köln", 50.93333, 6.95, "PPLA2", "DE", "07", 963395),
            # A district and a historical place are not towns.
            city(1, "Altstadt Nord", 50.94, 6.95, "PPLX", "DE", "07", 5000),
            city(2, "Old Town", 48.14, 11.58, "PPLH", "DE", "02", 1000),
            city(2761369, "Vienna", 48.20849, 16.37208, "PPLC", "AT", "09", 1691468),
            # A country the data does not list.
            city(3, "Nowhere", 1.0, 1.0, "PPL", "XX", "01", 2000),
        ],
    )
    (directory / "admin1CodesASCII.txt").write_text(
        "DE.02\tBavaria\tBavaria\t2951839\nDE.07\tNorth Rhine-Westphalia\tNorth Rhine-Westphalia\t2861876\n"
        "AT.09\tVienna\tVienna\t2761367\n"
    )
    info = []
    for iso, name, geoname in (("DE", "Germany", 2921044), ("AT", "Austria", 2782113)):
        columns = [""] * 19
        columns[0], columns[4], columns[16] = iso, name, str(geoname)
        info.append("\t".join(columns))
    (directory / "countryInfo.txt").write_text("# comment\n" + "\n".join(info) + "\n")
    write_zip(
        directory / "alternateNamesV2.zip",
        "alternateNamesV2.txt",
        [
            alternate(2867714, "de", "München", "1"),
            alternate(2886242, "de", "Köln", "1"),
            alternate(2886242, "en", "Cologne", "1"),
            alternate(2761369, "de", "Wien", "1"),
            alternate(2951839, "de", "Bayern", "1"),
            alternate(2921044, "de", "Deutschland", "1"),
            alternate(2782113, "de", "Österreich", "1"),
        ],
    )


def build(directory: Path, out: Path) -> dict:
    return generate.build(directory, "cities1000", out, "2026-12-26")


class GeneratorTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.inputs = Path(self.tmp.name) / "in"
        self.inputs.mkdir()
        fixture(self.inputs)

    def test_districts_and_unlisted_countries_are_left_out_and_names_come_in_both_languages(self) -> None:
        lock = build(self.inputs, Path(self.tmp.name) / "out")

        self.assertEqual(lock["output"]["places"], 3)
        self.assertEqual(lock["output"]["countries"], 2)
        text = gzip.decompress((Path(self.tmp.name) / "out" / "places.bin.gz").read_bytes()).decode("utf-8", "replace")
        self.assertTrue(text.startswith("SGEO2\n"))
        for wanted in ("Cologne", "Köln", "München", "Wien", "Bayern", "Österreich"):
            self.assertIn(wanted, text)
        for left_out in ("Altstadt", "Old Town", "Nowhere"):
            self.assertNotIn(left_out, text)

    def test_the_output_is_the_same_every_time_and_the_lock_matches_it(self) -> None:
        first = build(self.inputs, Path(self.tmp.name) / "a")
        second = build(self.inputs, Path(self.tmp.name) / "b")

        self.assertEqual(first["output"], second["output"])
        written = (Path(self.tmp.name) / "a" / "places.bin.gz").read_bytes()
        self.assertEqual(first["output"]["sha256"], hashlib.sha256(written).hexdigest())
        self.assertEqual(first["output"]["bytes"], len(written))
        for name in ("cities1000.zip", "admin1CodesASCII.txt", "countryInfo.txt", "alternateNamesV2.zip"):
            source = first["sources"][name]
            self.assertTrue(source["url"].startswith("https://download.geonames.org/"), source)
            self.assertEqual(source["sha256"], hashlib.sha256((self.inputs / name).read_bytes()).hexdigest())


class ShippedDataTest(unittest.TestCase):
    def test_the_lock_describes_the_shipped_file(self) -> None:
        lock = json.loads((DATA / "geodata.lock.json").read_text())
        shipped = (DATA / "places.bin.gz").read_bytes()

        self.assertEqual(lock["output"]["sha256"], hashlib.sha256(shipped).hexdigest())
        self.assertEqual(lock["output"]["bytes"], len(shipped))
        self.assertEqual(lock["license"].split(",")[1].strip(), "CC BY 4.0")
        for name, source in lock["sources"].items():
            self.assertRegex(source["sha256"], r"^[0-9a-f]{64}$", name)
            self.assertTrue(source["url"].endswith(name), name)


if __name__ == "__main__":
    unittest.main()
