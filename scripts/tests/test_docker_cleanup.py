"""Removing a database container must also remove its anonymous data volume."""

import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REMOVAL = re.compile(r'docker rm +-|"rm", *"-')
WITH_VOLUMES = re.compile(r'--volumes\b|\brm +-[a-z]*v|"rm", *"-[a-z]*v')


class DockerCleanupTest(unittest.TestCase):
    def test_every_container_removal_also_removes_its_volumes(self) -> None:
        files = subprocess.run(
            ["git", "ls-files", "-z", "server/*.rs", "scripts/*.sh", ".claude/*.md", ".github/*.yml"],
            cwd=ROOT, check=True, capture_output=True, text=True,
        ).stdout.split("\0")
        removals = [
            (f"{name}:{number}", line.strip())
            for name in files if name
            for number, line in enumerate((ROOT / name).read_text().splitlines(), 1)
            if REMOVAL.search(line)
        ]

        self.assertTrue(removals, "the scan found no container removal")
        self.assertEqual([r for r in removals if not WITH_VOLUMES.search(r[1])], [])


if __name__ == "__main__":
    unittest.main()
