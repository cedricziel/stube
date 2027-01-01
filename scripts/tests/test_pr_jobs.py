import json
import os
import re
import runpy
import shlex
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/pr_jobs.py"
ALL = {"rust", "architecture", "deny", "dart", "api", "web", "specs", "machete", "semver", "image", "restore-drill", "swift"}


class PullRequestJobs(unittest.TestCase):
    def test_full_validation(self):
        self.assertEqual(runpy.run_path(SCRIPT)["selected_jobs"](False), ALL)

    def test_what_web_tests_load_selects_the_web_job(self):
        affected = runpy.run_path(SCRIPT)["affected"]
        tracked = subprocess.check_output(
            ["git", "ls-files", "web/**.ts", "server/crates/*/web/**.ts", "clients/packages/stube_module/web/**.ts"],
            cwd=ROOT, text=True,
        ).split()
        loaded = {
            os.path.normpath(os.path.join(os.path.dirname(source), path))
            for source in tracked
            for path in re.findall(r'"(\.\./[^"\n]*)\?raw"', (ROOT / source).read_text())
        }
        self.assertIn("server/crates/stube-identity/static/pages.css", loaded)
        for path in sorted(loaded):
            with self.subTest(path=path):
                self.assertIn("web", affected(path))

    def test_inputs(self):
        affected = runpy.run_path(SCRIPT)["affected"]
        for path, jobs in {
            "README.md": "",
            "examples/modules/inventory/src/lib.rs": "architecture rust",
            "actions/module/check.sh": "architecture",
            "website/index.html": "",
            "web/shell/test/pwa.test.ts": "web",
            "docs/design/stube-mark.svg": "web image",
            "docs/operations/photo-worker.md": "architecture ml-image",
            "docs/sign-in-providers.md": "architecture",
            "docs/design/stube-mark-candidate.svg": "web image",
            "clients/apps/general/test/app_test.dart": "dart",
            "server/crates/stube-files/tests/upload.rs": "rust machete",
            "clients/tools/stube_api_gen/test/fixtures/utoipa.json": "dart api rust",
            "web/packages/sdk/src/contract.ts": "web architecture image dart",
            "clients/packages/stube_module/assets/host/host.js": "web dart architecture",
            "clients/packages/stube_module/web/test/host.test.ts": "web dart architecture",
            "clients/packages/stube_module/test/fixtures/uploads_take_reply.json": "web dart architecture",
            "server/crates/stube-identity/static/pages.css": "rust architecture api machete image web",
            "server/crates/stube-identity/templates/device_setup.html": "rust architecture api machete image web",
            "server/crates/stube-identity/testdata/device-setup.de.html": "rust architecture api machete image web",
            "server/crates/stube-web/src/serve.rs": "rust architecture api machete image dart",
            "web/packages/sdk/src/index.ts": "rust architecture api image web dart",
            "server/crates/stube-sdk/src/web_contract.rs": "rust architecture api machete image semver dart",
            "web/packages/sdk/shared-specifiers.json": "rust architecture api image web",
            "openspec/changes/example/tasks.md": "specs",
            "clients/swift/StubeAPI/Sources/StubeAPI/StubeClient.swift": "swift architecture",
            "clients/swift/StubeAPI/Sources/StubeAPI/Generated/Models.swift": "swift api",
            "clients/apps/photos/lib/main.dart": "dart architecture",
            "clients/tools/stube_api_gen/lib/main.dart": "dart architecture api",
            "clients/packages/stube_tokens/lib/src/icons.g.dart": "dart architecture web",
            "server/openapi.json": "api",
            "web/packages/sdk/src/generated/openapi.d.ts": "web architecture image api",
            "web/packages/sdk/package.json": "web architecture image api",
            "pnpm-workspace.yaml": "web architecture image api",
            "pnpm-lock.yaml": "web architecture image",
            "server/crates/stube-files/src/lib.rs": "rust architecture api machete image",
            "server/crates/stube-sdk/src/icons.rs": "rust architecture api machete image semver web",
            "Cargo.lock": "rust architecture api deny semver image ml-models ml-image",
            "web/shell/src/page.svelte": "web architecture image",
            "server/crates/stube-files/web/src/App.svelte": "web architecture image",
            "design/icons/icons.json": "web dart",
            "deploy/compose/init.sh": "image architecture restore-drill",
            "deploy/tests/recovery.sh": "image architecture restore-drill",
            "server/crates/stube-ops/src/lib.rs": "rust architecture api machete image restore-drill",
            "server/crates/stube-db/tests/backups.rs": "rust machete restore-drill",
            "server/crates/stube-db/Cargo.toml": "rust architecture api deny semver image machete restore-drill",
            "server/crates/stube-files/migrations/0001_init.sql": "rust architecture api machete image restore-drill",
            "deploy/compose/README.md": "",
            "scripts/check-requires.py": "specs",
            "server/crates/stube-sandbox/src/lib.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-photos-sandbox/src/main.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-photos/src/derive/sandbox.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-photos/src/extract.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-image-size/src/webp.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-thumbnails/src/job/tests.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-thumbnails/testdata/gps.jpg": "rust architecture api machete image decoder-tests",
            "server/crates/stube-files/src/pdf_text.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-files/tests/pdf_text.rs": "rust machete decoder-tests",
            "server/crates/stube-files/testdata/pdf/make.py": "rust architecture api machete image decoder-tests",
            "server/crates/stube-files/src/page_reader.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-files/tests/scan_text.rs": "rust machete decoder-tests",
            "server/crates/stube-document-text/src/docx.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube-files/src/document_text.rs": "rust architecture api machete image decoder-tests",
            "server/crates/stube/tests/files_document_text.rs": "rust machete decoder-tests",
            "server/crates/stube/tests/files_office_search.rs": "rust machete decoder-tests",
            "deploy/image/runtime-packages.txt": "image architecture restore-drill decoder-tests",
            "deploy/tests/decoder_tests.sh": "image architecture restore-drill decoder-tests",
            ".github/workflows/decoder-tests.yml": "architecture decoder-tests",
            "server/crates/stube-ml/src/inference.rs": "rust architecture api machete image ml-models ml-image",
            "server/crates/stube-ml-proto/models.lock": "rust architecture api machete image ml-models ml-image",
            "server/crates/stube-ml/tests/golden.rs": "rust machete ml-models ml-image",
            ".github/workflows/ml-models.yml": "architecture ml-models ml-image",
            ".github/workflows/ml-image.yml": "architecture ml-models ml-image",
            "rust-toolchain.toml": "rust architecture api image deny semver ml-models ml-image",
            "Cargo.toml": "rust architecture api image deny semver machete ml-models ml-image",
            "deploy/tests/ml_image_test.sh": "image architecture restore-drill ml-models ml-image",
            "server/crates/stube-ml/Dockerfile": "rust architecture api machete image ml-models ml-image",
            "server/crates/stube-photos/src/albums.rs": "rust architecture api machete image",
            "server/crates/stube-files/src/search.rs": "rust architecture api machete image",
        }.items():
            with self.subTest(path=path):
                self.assertEqual(affected(path), set(jobs.split()))
        for path in ["Makefile", ".github/workflows/ci.yml", "unknown/build.input"]:
            self.assertEqual(affected(path), ALL)

    def test_move_and_mixed_changes(self):
        with tempfile.TemporaryDirectory() as directory:

            def git(*args):
                return subprocess.check_output(["git", *args], cwd=directory)

            git("init", "-q")
            root = Path(directory)
            (root / "openspec").mkdir()
            (root / "openspec/old.md").touch()
            git("add", ".")
            git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", "base")
            (root / "clients").mkdir()
            (root / "openspec/old.md").rename(root / "clients/new\nname.dart")
            git("add", ".")
            git("-c", "user.name=Test", "-c", "user.email=test@example.org", "commit", "-qm", "move")
            output = subprocess.check_output(
                [sys.executable, SCRIPT], cwd=directory, env={**os.environ, "FILTER_PR": "true"}
            )
            jobs = output.decode().removeprefix("jobs=")
            self.assertEqual(set(json.loads(jobs)), {"specs", "architecture", "dart"})

    def test_architecture_owns_the_script_suite_and_spec_check_runs_only_its_own_tests(self):
        def test_modules(target):
            dry_run = subprocess.check_output(["make", "-n", "-C", ROOT, target], text=True)
            modules = set()
            for line in dry_run.splitlines():
                words = shlex.split(line)
                if "unittest" not in words or words[words.index("discover") + 1 : words.index("discover") + 3] != ["-s", "scripts/tests"]:
                    continue
                pattern = words[words.index("-p") + 1] if "-p" in words else "test*.py"
                modules |= {path.name for path in (ROOT / "scripts/tests").glob(pattern)}
            return modules

        everything = {path.name for path in (ROOT / "scripts/tests").glob("test_*.py")}
        self.assertEqual(test_modules("architecture"), everything)
        self.assertEqual(test_modules("spec-check"), {"test_check_requires.py"})
        self.assertEqual(runpy.run_path(SCRIPT)["affected"]("scripts/check-requires.py"), {"specs"})

    def test_required_check(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        jobs = dict(re.findall(r"^  ([\w-]+):\n((?:    .*\n)+)", workflow, re.MULTILINE))
        self.assertIn("if: always()", jobs["ci"])
        self.assertIn("changes", jobs["ci"])
        self.assertIn("decoder-tests", jobs["ci"])
        self.assertIn("ml-models", jobs["ci"])
        # Without a status function GitHub adds `success()`, which is false once a run is
        # cancelled: the steps would be skipped and the required check would pass.
        for condition in re.findall(r"- if: (?:>-\n\s+)?(.*)", jobs["ci"]):
            self.assertTrue(condition.startswith("always() && "), condition)
        self.assertNotIn("decoder-tests", ALL, "a push to main does not run it; the schedule does")
        self.assertNotIn("ml-models", ALL, "a push to main does not run it; the schedule does")
        for job in ALL | {"decoder-tests", "ml-models"}:
            self.assertIn("needs: changes", jobs[job])
            self.assertIn(f"contains(fromJSON(needs.changes.outputs.jobs), '{job}')", jobs[job])
