"""Tests of the capacity dry run (task 2.7): it records capacity and nothing else.

`scripts/search-latency-capacity.sh` runs against real throwaway git repositories and the real
provenance script with fake `cargo` and `docker`. The fake `cargo` fails any call that would
run a test, so a dry run that reached the harness or a timing command cannot pass.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_search_latency_run import Case, write  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent.parent
SCRIPT = ROOT / "scripts" / "search-latency-capacity.sh"
WORKFLOW = ROOT / ".github" / "workflows" / "search-latency-capacity.yml"
REAL_WORKFLOW = ROOT / ".github" / "workflows" / "search-latency.yml"
LABEL = "DRY-RUN-NOT-EVIDENCE"

FAKE_CARGO = '''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
with open(os.environ["FAKE_LOG"], "a") as handle:
    handle.write(json.dumps({"tool": "cargo", "args": args, "cwd": os.getcwd()}) + "\\n")
if args[:1] != ["test"] or "--no-run" not in args or "--exact" in args or "--ignored" in args:
    sys.stderr.write("fake cargo: only a compile-only build is allowed\\n")
    sys.exit(99)
if os.environ.get("FAKE_MODE") == "build-fails":
    sys.exit(1)
os.makedirs("target", exist_ok=True)
open("target/artifact", "w").write("x" * 4096)
print("Finished release in 1s")
'''

FAKE_DOCKER = '''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
with open(os.environ["FAKE_LOG"], "a") as handle:
    handle.write(json.dumps({"tool": "docker", "args": args}) + "\\n")
if args[:1] == ["pull"]:
    sys.exit(0)
if args[:2] == ["image", "inspect"]:
    print("123456789")
elif args[:2] == ["system", "df"]:
    print("TYPE TOTAL ACTIVE SIZE\\nImages 1 1 123MB")
elif args[:1] == ["run"]:
    print("c0ffee" * 10)
elif args[:1] == ["exec"]:
    sys.exit(1 if os.environ.get("FAKE_NOT_READY") else 0)
sys.exit(0)
'''


class CapacityCase(Case):
    def setUp(self) -> None:
        super().setUp()
        write(self.bin / "cargo", FAKE_CARGO, executable=True)
        write(self.bin / "docker", FAKE_DOCKER, executable=True)
        self.out = self.root / "capacity-out"

    def capacity(self, *args: str, extra: dict | None = None, out: Path | None = None) -> subprocess.CompletedProcess:
        env = self.environment(extra)
        return subprocess.run(["bash", str(SCRIPT), *args], cwd=self.base, env=env, capture_output=True, text=True, timeout=120)

    def dry_run(self, extra: dict | None = None, tip: str | None = None) -> subprocess.CompletedProcess:
        return self.capacity("run", self.main, tip or self.tip, str(self.out), extra=extra)

    def tools(self, tool: str) -> list:
        return self.calls(tool)

    def produced(self) -> list[Path]:
        return sorted(path for path in self.out.rglob("*") if path.is_file())


class InputTest(CapacityCase):
    def test_only_exactly_true_starts_a_dry_run(self) -> None:
        self.assertEqual(self.capacity("validate-input", "true").returncode, 0)
        for value in ("", "false", "1", "yes", "TRUE", "True", "true ", " true", "truee", "on"):
            with self.subTest(value=value):
                result = self.capacity("validate-input", value)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("dry_run must be exactly true", result.stderr)
        self.assertNotEqual(self.capacity("validate-input").returncode, 0)

    def test_a_refused_run_touches_no_tool_and_writes_nothing(self) -> None:
        for args in (("run",), ("run", self.main), ("run", "x" * 40, self.tip, str(self.out)),
                     ("run", self.main, self.main, str(self.out)), ("run", self.main, self.tip, "relative")):
            with self.subTest(args=args):
                self.assertNotEqual(self.capacity(*args).returncode, 0)
        self.assertEqual(self.tools("cargo") + self.tools("docker"), [])
        self.assertFalse(self.out.exists())


class RunTest(CapacityCase):
    def test_a_run_records_capacity_and_calls_only_compile_and_the_one_container(self) -> None:
        result = self.dry_run()

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        builds = self.tools("cargo")
        self.assertEqual(len(builds), 2)
        for call in builds:
            self.assertEqual(call["args"], ["test", "--locked", "--release", "-p", "stube", "--test", "search_latency", "--no-run"])
        docker = [call["args"] for call in self.tools("docker")]
        kinds = [args[0] if args[0] != "image" and args[0] != "system" else " ".join(args[:2]) for args in docker]
        self.assertEqual(kinds, ["pull", "image inspect", "run", "exec", "system df", "rm"])
        container = "c0ffee" * 10
        self.assertEqual(docker[-1], ["rm", "--force", "--volumes", container])
        text = (self.out / f"{LABEL}.capacity.txt").read_text()
        for key in ("start free_kib_root=", "step=build-baseline seconds=", "step=build-candidate seconds=", "step=image-pull seconds=",
                    "step=container-start seconds=", "size_kib name=checkout-baseline", "size_kib name=target-candidate value=",
                    "size_kib name=cargo-registry", "image tag=pgvector/pgvector:0.8.7-pg19-trixie size_bytes=123456789",
                    "docker_system_df: Images", "end free_kib_root="):
            self.assertIn(key, text)
        self.assertRegex(text, r"size_kib name=target-baseline value=[1-9]")
        self.assertIn("state=complete", (self.out / f"{LABEL}.txt").read_text())

    def test_every_file_is_labelled_and_none_is_a_file_the_real_path_would_accept(self) -> None:
        self.assertEqual(self.dry_run().returncode, 0)

        files = self.produced()
        self.assertTrue(files)
        for path in files:
            relative = path.relative_to(self.out)
            self.assertTrue(any(part.startswith(LABEL) for part in relative.parts), relative)
            if path.suffix in (".txt",):
                self.assertTrue(path.read_text().splitlines()[0].startswith(LABEL) or path.read_text().startswith(LABEL), relative)
        names = {path.name for path in files}
        self.assertFalse(names & {"result.json", "p95.md", "samples.csv", "STATUS", "candidate.txt", "run.txt"})
        self.assertFalse((self.out / "records").exists())
        self.assertFalse((self.out / "report").exists())
        self.assertIn("no query latency was measured", (self.out / f"{LABEL}.txt").read_text())

    def test_nothing_the_dry_run_writes_is_a_latency(self) -> None:
        self.assertEqual(self.dry_run().returncode, 0)

        everything = "".join(path.read_text() for path in self.produced())
        for word in ("p95", "latency_us", "samples", "warmup", "micros"):
            self.assertNotIn(word, everything.replace("no query latency was measured", ""))
        self.assertEqual([call for call in self.tools("cargo") if "--exact" in call["args"] or "--ignored" in call["args"]], [])

    def test_a_failed_build_is_labelled_failed_and_the_container_still_is_not_left_behind(self) -> None:
        result = self.dry_run(extra={"FAKE_MODE": "build-fails"})

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("state=failed", (self.out / f"{LABEL}.txt").read_text())
        self.assertEqual([call for call in self.tools("docker") if call["args"][:1] == ["rm"]], [])

    def test_a_container_that_never_gets_ready_is_removed_by_its_own_id_only(self) -> None:
        result = self.dry_run(extra={"FAKE_NOT_READY": "1", "CAPACITY_READY_TRIES": "1"})

        self.assertNotEqual(result.returncode, 0)
        removals = [call["args"] for call in self.tools("docker") if call["args"][:1] == ["rm"]]
        self.assertEqual(removals, [["rm", "--force", "--volumes", "c0ffee" * 10]])

    def test_an_existing_output_directory_is_not_reused(self) -> None:
        write(self.out / "old.txt", "stale")

        result = self.dry_run()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("is not empty", result.stderr)
        self.assertEqual(self.tools("cargo"), [])


class RealPathRefusesTest(CapacityCase):
    def test_the_real_script_reports_no_evidence_in_a_dry_run_directory(self) -> None:
        self.assertEqual(self.dry_run().returncode, 0)

        result = self.run_script("evidence-found", str(self.out))

        self.assertEqual(result.stdout.strip(), "found=false")
        write(self.out / "STATUS", f"run={self.environment()['GITHUB_RUN_ID']}-1\nstate=complete\n")
        self.assertEqual(self.run_script("evidence-found", str(self.out)).stdout.strip(), "found=false")

    def test_the_real_gate_refuses_to_run_into_a_dry_run_directory_before_any_measurement(self) -> None:
        self.assertEqual(self.dry_run().returncode, 0)
        self.log.unlink()

        result = self.gate(out=self.out)

        self.refused(result, "DRY-RUN-NOT-EVIDENCE")

    def test_the_dry_run_neither_sets_nor_reads_the_real_limits(self) -> None:
        text = SCRIPT.read_text() + WORKFLOW.read_text()
        code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))

        self.assertNotIn("SEARCH_LATENCY_", code)
        self.assertNotIn("STUBE_LATENCY_", code)
        self.assertNotIn("search-latency-run.sh", code)


class ScriptPolicyTest(unittest.TestCase):
    def test_no_step_can_reach_the_harness_a_test_run_or_a_sweep(self) -> None:
        text = SCRIPT.read_text() + WORKFLOW.read_text()
        code = "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))

        self.assertIn("--no-run", code)
        for forbidden in ("--exact", "--ignored", "search_latency_timing", "search_latency_gate", "search_latency_proof",
                          "--test-threads", "cargo bench", "docker system prune", "docker container prune", "docker volume",
                          "docker image prune", "docker rmi", "docker stop", "docker kill"):
            self.assertNotIn(forbidden, code)
        for line in code.splitlines():
            if "docker rm" in line:
                self.assertIn('docker rm --force --volumes "${CONTAINER}"', line)
            if re.search(r"\bcargo\b", line) and "test" in line and "run" not in line.split("cargo", 1)[0]:
                self.assertIn("BUILD_ARGS", line + "\n" + code)


class WorkflowPolicyTest(unittest.TestCase):
    def setUp(self) -> None:
        self.text = WORKFLOW.read_text()

    def code(self) -> str:
        return "\n".join(line for line in self.text.splitlines() if not line.lstrip().startswith("#"))

    def test_it_is_manual_dispatch_with_an_opt_in_input_that_defaults_off(self) -> None:
        triggers = re.search(r"^on:\n((?:[ \t].*\n|\n)+)", self.text, re.MULTILINE)
        self.assertEqual(re.findall(r"^  ([a-z_]+):", triggers.group(1), re.MULTILINE), ["workflow_dispatch"])
        self.assertRegex(self.text, r'dry_run:\n(?:        .*\n)*?        default: "false"\n')
        self.assertIn('[ "${DRY_RUN}" = "true" ]', self.text)

    def test_the_inputs_are_checked_before_anything_is_checked_out_or_run(self) -> None:
        steps = self.text.split("    steps:\n")[1]
        self.assertLess(steps.index("Validate the inputs"), steps.index("actions/checkout@"))
        self.assertLess(steps.index("Validate the inputs"), steps.index("search-latency-capacity.sh run"))
        for line in self.text.splitlines():
            if "${{" in line and ("inputs." in line or "github.event" in line):
                self.assertTrue(
                    re.fullmatch(r"\s+(DRY_RUN|MAIN_SHA|STACK_TIP_SHA): \$\{\{ inputs\.(dry_run|main_sha|stack_tip_sha) \}\}|\s+ref: \$\{\{ inputs\.main_sha \}\}", line),
                    f"an input outside env or ref: {line.strip()}",
                )

    def test_the_host_is_the_pinned_standard_runner_with_a_read_only_token_and_no_secrets(self) -> None:
        self.assertEqual(re.findall(r"^\s+runs-on: (.*)$", self.text, re.MULTILINE), ["ubuntu-24.04"])
        self.assertEqual(re.findall(r"^permissions:\n((?:  .*\n)+)", self.text, re.MULTILINE), ["  contents: read\n"])
        self.assertEqual(len(re.findall(r"^    timeout-minutes: \d+$", self.text, re.MULTILINE)), 1)
        for forbidden in ("secrets.", "vars.", "self-hosted", "ubuntu-latest", "pull_request"):
            self.assertNotIn(forbidden, self.code())

    def test_every_action_is_pinned_to_a_full_commit_the_real_workflow_already_uses(self) -> None:
        real = REAL_WORKFLOW.read_text()
        uses = re.findall(r"^\s*-?\s*uses:\s*(\S+)(.*)$", self.text, re.MULTILINE)
        self.assertTrue(uses)
        for action, rest in uses:
            with self.subTest(action=action):
                self.assertRegex(action, r"@[0-9a-f]{40}$")
                self.assertRegex(rest, r"#\s*\S+")
                self.assertIn(action, real)
        self.assertEqual(self.text.count("persist-credentials: false"), self.text.count("actions/checkout@"))

    def test_the_artifact_and_its_selection_are_labelled_and_only_this_runs(self) -> None:
        self.assertIn(f"name: {LABEL}-capacity-${{{{ github.run_id }}}}-${{{{ github.run_attempt }}}}", self.text)
        self.assertIn("steps.files.outputs.found == 'true'", self.text)
        self.assertIn("search-latency-capacity-out-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}", self.text)

    def test_it_shares_the_real_jobs_concurrency_group_so_the_two_never_overlap(self) -> None:
        group = re.search(r"concurrency:\n  group: (\S+)", self.text).group(1)
        self.assertEqual(group, re.search(r"concurrency:\n  group: (\S+)", REAL_WORKFLOW.read_text()).group(1))


if __name__ == "__main__":
    unittest.main()
