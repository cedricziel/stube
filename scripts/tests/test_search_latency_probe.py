from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
SOURCES = [
    "server/crates/stube/tests/search_latency*/**/*.rs",
    "server/crates/stube/tests/search_latency*.rs",
    "scripts/search-latency*.sh",
    ".github/workflows/search-latency*.yml",
]
HOST = re.compile(r"""pg_isready["']?[,\s]+["']?-h["']?[,\s]+["']?127\.0\.0\.1\b""")


def probes() -> list[tuple[str, int, str]]:
    """Every `pg_isready` invocation in the benchmark's own sources (comments excluded)."""
    found = []
    for pattern in SOURCES:
        for path in sorted(ROOT.glob(pattern)):
            text = path.read_text()
            for match in re.finditer("pg_isready", text):
                line = text.count("\n", 0, match.start()) + 1
                start = text.rfind("\n", 0, match.start()) + 1
                if text[start : match.start()].lstrip().startswith(("//", "#")):
                    continue
                found.append((str(path.relative_to(ROOT)), line, text[match.start() : match.start() + 160]))
    return found


class ReadinessProbeTest(unittest.TestCase):
    def test_every_probe_asks_the_tcp_loopback_not_the_unix_socket(self) -> None:
        found = probes()

        # PostgreSQL's init-time server listens on the unix socket only, so a probe without
        # `-h 127.0.0.1` can pass before the server that will serve TCP exists.
        self.assertGreaterEqual(len(found), 2, "the scan found the container and capacity probes")
        for path, line, rest in found:
            with self.subTest(probe=f"{path}:{line}"):
                self.assertRegex(rest, HOST, "pg_isready lacks -h 127.0.0.1")


if __name__ == "__main__":
    unittest.main()
