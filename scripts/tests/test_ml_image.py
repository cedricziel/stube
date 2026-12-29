"""The photo worker's image is built again on main only when something that goes into it changed."""

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
_spec = importlib.util.spec_from_file_location("ml_image", ROOT / "scripts/ml_image.py")
ml_image = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ml_image)

LABEL = "org.opencontainers.image.revision"


def index(*revisions: str | None) -> str:
    """`docker buildx imagetools inspect --format '{{json .Image}}'` of an index."""
    platforms = ["linux/amd64", "linux/arm64"]
    return json.dumps(
        {p: {"config": {"Labels": {LABEL: r} if r else {}}} for p, r in zip(platforms, revisions, strict=True)}
    )


class MlImageTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q")
        self.built = self.commit("server/crates/stube-ml/src/main.rs")

    def git(self, *args: str) -> str:
        identity = ["-c", "user.name=Test", "-c", "user.email=test@example.org"]
        return subprocess.check_output(["git", *identity, *args], cwd=self.root, text=True).strip()

    def commit(self, path: str) -> str:
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(file.read_text() + "x" if file.exists() else "x")
        self.git("add", ".")
        self.git("commit", "-qm", path)
        return self.git("rev-parse", "HEAD")

    def builds(self, inspected: str) -> bool:
        return ml_image.needs_build(inspected, self.git("rev-parse", "HEAD"), self.root)

    def test_unchanged_worker_is_not_built(self):
        self.commit("server/crates/stube-files/src/lib.rs")
        self.commit("server/crates/stube-ml/README.md")

        self.assertFalse(self.builds(index(self.built, self.built)))

    def test_changed_worker_is_built_also_when_a_later_commit_is_not_about_it(self):
        for path in (
            "server/crates/stube-ml/src/main.rs",
            "server/crates/stube-ml/Dockerfile",
            "server/crates/stube-ml-proto/models.lock",
            "Cargo.lock",
            "Cargo.toml",
            "rust-toolchain.toml",
            ".github/workflows/ml-image.yml",
            "deploy/tests/ml_image_test.sh",
        ):
            with self.subTest(path=path):
                before = self.git("rev-parse", "HEAD")
                self.commit(path)
                self.commit("docs/notes.txt")
                self.assertTrue(self.builds(index(before, before)))

    def test_no_image_yet_is_built(self):
        self.assertTrue(self.builds(""))

    def test_an_unreadable_label_is_built(self):
        unknown = "0" * 40
        for inspected in (
            "not json",
            "[]",
            "null",
            index(None, None),
            index(self.built, None),
            index(self.built, unknown),
            index(unknown, unknown),
            index("--output=x", "--output=x"),
        ):
            with self.subTest(inspected=inspected):
                self.assertTrue(self.builds(inspected))

    def test_edge_builds_or_tags(self):
        edge = (ROOT / ".github/workflows/edge.yml").read_text()

        self.assertIn("    if: needs.ml-changes.outputs.build == 'true'\n", edge)
        self.assertIn("      - if: steps.select.outputs.build == 'false'\n", edge)
        self.assertIn('imagetools create --tag "$IMAGE:sha-$REVISION" "$IMAGE:edge"', edge)


if __name__ == "__main__":
    unittest.main()
