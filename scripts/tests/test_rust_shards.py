"""The CI Rust shards together run exactly what `make rust-check` runs."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class RustShards(unittest.TestCase):
    def setUp(self):
        self.make = (ROOT / "Makefile").read_text()
        self.ci = (ROOT / ".github/workflows/ci.yml").read_text()

    def test_every_part_of_rust_check_has_a_shard(self):
        parts = re.search(r"^rust-check: (.+)$", self.make, re.M).group(1).split()
        shards = re.findall(r"^\s+targets: (.+)$", self.ci, re.M)
        whole = [shard for shard in shards if "PART=" not in shard]
        split = [shard for shard in shards if "PART=" in shard]

        self.assertEqual(
            sorted([*" ".join(whole).split(), "rust-test-server"]), sorted(parts)
        )
        count = len(split)
        self.assertGreater(count, 0)
        self.assertEqual(
            split,
            [
                f"rust-test-server PART={part} PARTS={count}"
                for part in range(1, count + 1)
            ],
        )

    def test_the_latency_harness_runs_although_plain_cargo_test_skips_it(self):
        manifest = (ROOT / "server/crates/stube/Cargo.toml").read_text()

        self.assertIn('name = "search_latency"\ntest = false', manifest)
        self.assertIn("--test search_latency", self.make)
        self.assertIn("cargo clippy -p stube --test search_latency", self.make)


if __name__ == "__main__":
    unittest.main()
