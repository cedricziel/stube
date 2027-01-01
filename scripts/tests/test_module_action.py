"""The action for module authors checks and publishes what a server can install."""

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ACTION = ROOT / "actions" / "module"
PUBLISH = ROOT / "actions" / "module-publish"
EXAMPLE = ROOT / "examples" / "modules" / "inventory"
FETCH = ROOT / "server" / "crates" / "stube" / "src" / "module_packages" / "github.rs"
# Notes every call, and says of a release what IMMUTABLE holds.
GH = """#!/bin/sh
echo "$@" >> "$CALLS"
if [ "$2" = view ]; then [ -n "$IMMUTABLE" ] || exit 1; echo "$IMMUTABLE"; fi
if [ "$2" = delete ]; then exit "${DELETED:-0}"; fi
"""
DOCKER = """#!/bin/sh
echo "$@" >> "$CALLS"
if [ "$1" = run ]; then echo "$SAYS"; exit "$STATUS"; fi
"""


class ModuleActionTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)
        self.package = self.folder / "my package"
        self.package.mkdir()
        shutil.copy(EXAMPLE / "module.toml", self.package)
        # The waits are for GitHub, which is not here.
        for name, text in (("gh", GH), ("docker", DOCKER), ("sleep", "#!/bin/sh\n")):
            path = self.folder / "bin" / name
            path.parent.mkdir(exist_ok=True)
            path.write_text(text)
            path.chmod(0o755)
        self.version = re.search(
            r'^version = "(.*)"$', (EXAMPLE / "module.toml").read_text(), re.M
        )[1]
        self.summary = self.folder / "summary"

    def run_script(self, *args, **more):
        calls = self.folder / "calls"
        done = subprocess.run(
            [*args],
            cwd=self.folder,
            env={
                **os.environ,
                "PATH": f"{self.folder / 'bin'}:{os.environ['PATH']}",
                "CALLS": str(calls),
                "RUNNER_TEMP": str(self.folder),
                "GITHUB_STEP_SUMMARY": str(self.summary),
                "IMAGE": "stube:test",
                **more,
            },
            capture_output=True,
            text=True,
        )
        made = calls.read_text().splitlines() if calls.exists() else []
        return done, made

    def publish(self, tag, immutable="true", **more):
        return self.run_script(PUBLISH / "publish.sh", tag, "my package", IMMUTABLE=immutable, **more)

    def test_it_publishes_the_files_a_server_fetches(self):
        done, calls = self.publish(f"v{self.version}")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn(f"release create v{self.version} ", calls[0])
        names = set(re.findall(r"my package/(\S+)", calls[0]))
        fetched = set(re.findall(r'"(module\.\w+)"', FETCH.read_text().split("#[cfg(test)]")[0]))
        self.assertEqual(names, fetched)
        self.assertFalse([call for call in calls if "delete" in call])

    def test_it_takes_back_a_release_that_can_change(self):
        done, calls = self.publish(f"v{self.version}", immutable="false")
        self.assertEqual(done.returncode, 1)
        self.assertIn("turn on immutable releases", done.stderr)
        self.assertEqual(calls[-1], f"release delete v{self.version} --yes")

    def test_it_says_when_such_a_release_stayed(self):
        done, _ = self.publish(f"v{self.version}", immutable="false", DELETED="1")
        self.assertEqual(done.returncode, 1)
        self.assertIn(f"Delete the release v{self.version} by hand", done.stderr)

    def test_it_keeps_a_release_that_github_says_nothing_about(self):
        done, calls = self.publish(f"v{self.version}", immutable="")
        self.assertEqual(done.returncode, 1)
        self.assertIn("It was kept", done.stderr)
        self.assertFalse([call for call in calls if "delete" in call])

    def test_it_reads_the_version_as_toml_allows_it(self):
        for line in ("version='2.0.0'", 'version  = "2.0.0" # next'):
            (self.package / "module.toml").write_text(f'id = "x"\n{line}\ncontract = "^1.63"\n')
            done, _ = self.publish("v2.0.0")
            self.assertEqual(done.returncode, 0, done.stderr)

    def test_a_tag_of_another_version_publishes_nothing(self):
        done, calls = self.publish("v99.0.0")
        self.assertEqual(done.returncode, 1)
        self.assertEqual(calls, [])

    def test_the_check_shows_what_the_server_says(self):
        done, calls = self.run_script(ACTION / "check.sh", "my package", SAYS="can run", STATUS="0")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(calls[0], "pull --quiet stube:test")
        self.assertIn("--network none", calls[1])
        self.assertIn(f"{self.package.resolve()}:/module:ro stube:test module check /module", calls[1])
        self.assertEqual(self.summary.read_text(), "can run\n")

    def test_a_module_that_cannot_run_ends_the_workflow(self):
        done, _ = self.run_script(ACTION / "check.sh", "my package", SAYS="", STATUS="1")
        self.assertEqual(done.returncode, 1)

    def test_only_the_job_that_runs_no_build_can_publish(self):
        text = (ACTION / "action.yml").read_text()
        self.assertEqual(re.findall(r"- name: (.*)", text), ["Build", "Check", "Keep"])
        self.assertNotIn("github.token", text)
        check, publish = (
            (EXAMPLE / ".github" / "workflows" / "module.yml").read_text().split("\n  publish:\n")
        )
        self.assertIn("\npermissions:\n  contents: read\n", check)
        self.assertNotIn("write", check)
        self.assertIn("if: startsWith(github.ref, 'refs/tags/v')", publish)
        self.assertEqual(
            re.findall(r"uses: (\S+)", publish), ["cedricziel/stube/actions/module-publish@main"]
        )

    def test_the_second_action_gets_what_the_first_one_kept(self):
        keep = (ACTION / "action.yml").read_text().split("- name: Keep")[1]
        publish = (PUBLISH / "action.yml").read_text()
        self.assertEqual(re.findall(r"  name: (.*)", keep), re.findall(r"  name: (stube.*)", publish))
        for name in ("module.toml", "module.wasm"):
            self.assertIn("${{ inputs.package }}/" + name, keep)
        # Without a checkout `gh` does not know the repository.
        self.assertIn("GH_REPO: ${{ github.repository }}", publish)

    def test_no_input_becomes_part_of_a_script(self):
        for folder in (ACTION, PUBLISH):
            text = (folder / "action.yml").read_text()
            scripts = re.findall(r"run: (?:\|\n((?: {8}.*\n)+)|(.*))", text)
            self.assertTrue(scripts)
            for script in scripts:
                self.assertNotIn("${{", "".join(script))

    def test_the_guide_shows_the_workflow_of_the_example(self):
        uses = r"(uses: [^@\n]+)@.*"
        shown = (ROOT / "docs" / "build-a-module.md").read_text()
        shown = shown.split("```yaml\nname: Module\n")[1].split("```")[0]
        real = (EXAMPLE / ".github" / "workflows" / "module.yml").read_text()
        real = real.split("name: Module\n")[1]
        self.assertEqual(re.sub(uses, r"\1", shown), re.sub(uses, r"\1", real))

    def test_actions_of_others_are_pinned(self):
        for path in (ACTION / "action.yml", PUBLISH / "action.yml", EXAMPLE / ".github" / "workflows" / "module.yml"):
            for used in re.findall(r"uses: (.*)", path.read_text()):
                if not used.startswith("cedricziel/stube/"):
                    self.assertRegex(used, r"@[0-9a-f]{40} # v\d")
                else:
                    self.assertTrue((ROOT / used.split("@")[0].removeprefix("cedricziel/stube/")).is_dir())


if __name__ == "__main__":
    unittest.main()
