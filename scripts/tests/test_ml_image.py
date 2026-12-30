"""The photo worker's image is built again on main only when something that goes into it changed."""

import json
import os
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EDGE = (ROOT / ".github/workflows/edge.yml").read_text()
DIGEST = "sha256:" + "a" * 64
WORKER = "server/crates/stube-ml/src/main.rs"

GH = """#!/bin/sh
[ "$2" = 'repos/o/r/actions/workflows/edge.yml/runs?branch=main&status=success&per_page=1' ] || exit 1
cat "$STUB/runs" 2>/dev/null
"""
DOCKER = """#!/bin/sh
[ "$1 $2 $3 $5 $6" = 'buildx imagetools inspect --format {{json .Manifest}}' ] || exit 1
cat "$STUB/${4##*:}" 2>/dev/null
"""


def decision() -> str:
    """The shell of the step in edge.yml that decides."""
    step = EDGE.split("      - id: select\n", 1)[1].split("      - if:", 1)[0]
    return textwrap.dedent(step.split("        run: |\n", 1)[1])


class MlImageTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "repository"
        self.stub = Path(directory.name) / "stub"
        for folder in (self.root, self.stub):
            folder.mkdir()
        for name, text in (("gh", GH), ("docker", DOCKER)):
            (self.stub / name).write_text(text)
            (self.stub / name).chmod(0o755)
        self.git("init", "-q")
        (self.root / "scripts").symlink_to(ROOT / "scripts")
        (self.root / ".git/info/exclude").write_text("scripts\n")
        self.commit(WORKER, "good")
        self.publish()

    def git(self, *args: str) -> str:
        identity = ["-c", "user.name=Test", "-c", "user.email=test@example.org"]
        return subprocess.check_output(["git", *identity, *args], cwd=self.root, text=True).strip()

    def commit(self, path: str, text: str) -> str:
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        self.git("add", ".")
        self.git("commit", "-qm", path)
        return self.git("rev-parse", "HEAD")

    def answer(self, runs: list) -> None:
        (self.stub / "runs").write_text(json.dumps({"workflow_runs": runs}))

    def publish(self) -> None:
        """A successful run of edge.yml for the newest commit, seen after main moved on."""
        commit = self.git("rev-parse", "HEAD")
        self.answer([{"display_title": f"edge {commit}", "head_sha": "f" * 40}])
        (self.stub / f"sha-{commit}").write_text(json.dumps({"digest": DIGEST}))

    def outputs(self) -> dict[str, str]:
        output = self.stub / "output"
        output.write_text("")
        environment = {
            **os.environ,
            "PATH": f"{self.stub}{os.pathsep}{os.environ['PATH']}",
            "STUB": str(self.stub),
            "GITHUB_OUTPUT": str(output),
            "GITHUB_REPOSITORY": "o/r",
            "IMAGE": "example.org/stube-ml",
            "REVISION": self.git("rev-parse", "HEAD"),
        }
        command = ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", decision()]
        subprocess.run(command, cwd=self.root, env=environment, check=True, capture_output=True)
        return dict(line.split("=", 1) for line in output.read_text().splitlines())

    def assert_builds(self):
        self.assertEqual(self.outputs(), {"build": "true", "digest": ""})

    def assert_reuses(self):
        self.assertEqual(self.outputs(), {"build": "false", "digest": DIGEST})

    def test_an_unrelated_commit_uses_the_published_image(self):
        self.commit("server/crates/stube-files/src/lib.rs", "x")
        self.commit("server/crates/stube-ml/README.md", "x")

        self.assert_reuses()

    def test_a_change_that_was_published_and_reverted_is_built(self):
        self.commit(WORKER, "bad")
        self.assert_builds()
        self.publish()

        self.commit(WORKER, "good")

        self.assert_builds()

    def test_a_revert_after_a_failed_run_uses_the_image_from_before(self):
        self.commit(WORKER, "bad")
        self.commit(WORKER, "good")

        self.assert_reuses()

    def test_changed_worker_is_built_also_when_a_later_commit_is_not_about_it(self):
        for path in (
            WORKER,
            "server/crates/stube-ml/Dockerfile",
            "server/crates/stube-ml-proto/models.lock",
            "Cargo.lock",
            "Cargo.toml",
            "rust-toolchain.toml",
            ".github/workflows/ml-image.yml",
            "deploy/tests/ml_image_test.sh",
        ):
            with self.subTest(path=path):
                self.publish()
                self.commit(path, "changed")
                self.commit("docs/notes.txt", path)
                self.assert_builds()

    def test_an_unknown_published_commit_is_built(self):
        title = f"edge {self.git('rev-parse', 'HEAD')}"
        for runs in (
            [],
            [{}],
            [{"display_title": None}],
            [{"display_title": "edge"}],
            [{"display_title": f"{title}0"}],
            [{"display_title": f"edge {'0' * 40}"}],
        ):
            with self.subTest(runs=runs):
                self.answer(runs)
                self.assert_builds()
        for text in ("", "null", "not json"):
            with self.subTest(text=text):
                (self.stub / "runs").write_text(text)
                self.assert_builds()
        (self.stub / "runs").unlink()
        self.assert_builds()

    def test_a_published_commit_that_is_no_ancestor_is_built(self):
        self.commit("docs/notes.txt", "newer")
        self.publish()
        self.git("checkout", "-q", "HEAD~1")

        self.assert_builds()

    def test_a_missing_image_is_built(self):
        (self.stub / f"sha-{self.git('rev-parse', 'HEAD')}").unlink()

        self.assert_builds()

    def test_edge_names_its_commit_and_tags_the_digest_it_read(self):
        self.assertIn("\nrun-name: edge ${{ github.event.workflow_run.head_sha }}\n", EDGE)
        self.assertIn("    if: needs.ml-changes.outputs.build == 'true'\n", EDGE)
        self.assertIn("      - if: steps.select.outputs.build == 'false'\n", EDGE)
        self.assertIn('--tag "$IMAGE:edge" --tag "$IMAGE:sha-$REVISION" "$IMAGE@$DIGEST"\n', EDGE)
        self.assertNotIn('inspect "$IMAGE:edge"', EDGE)


if __name__ == "__main__":
    unittest.main()
