from __future__ import annotations

import os
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "search-latency.yml"
RUNNER = ROOT / "scripts" / "search-latency-run.sh"


SETTINGS = (
    "SEARCH_LATENCY_MIN_FREE_KIB", "SEARCH_LATENCY_CHILD_TIMEOUT_SECS",
    "SEARCH_LATENCY_BUILD_BUDGET_SECS", "SEARCH_LATENCY_JOB_TIMEOUT_MINUTES",
)


def array(name: str) -> list[str]:
    """The words of a bash array the runner declares, e.g. SCENARIOS=(lexical hybrid-exact)."""
    match = re.search(rf"^{name}=\(([^)]*)\)$", RUNNER.read_text(), re.MULTILINE)
    assert match, f"{name} is not declared by the runner"
    return match.group(1).split()


def timing_children() -> int:
    """One child per scenario and block."""
    return len(array("SCENARIOS")) * len(array("BLOCK_ORDER"))


def proof_children() -> int:
    """One child per scenario and distinct build."""
    return len(array("SCENARIOS")) * len(set(array("BLOCK_ORDER")))


def workflow() -> str:
    return WORKFLOW.read_text()


def constants() -> dict[str, str]:
    """The four settings exactly as the workflow commits them (a quoted string or a number)."""
    found = {}
    for name in SETTINGS:
        match = re.search(rf"^      {name}: (?:\"([^\"]*)\"|(\d+))$", workflow(), re.MULTILINE)
        assert match, f"{name} is not a committed constant"
        found[name] = match.group(1) if match.group(1) is not None else match.group(2)
    return found


class WorkflowPolicyTest(unittest.TestCase):
    def test_it_runs_on_manual_dispatch_and_on_nothing_else(self) -> None:
        text = workflow()
        triggers = re.search(r"^on:\n((?:[ \t].*\n|\n)+)", text, re.MULTILINE)
        self.assertIsNotNone(triggers)
        names = re.findall(r"^  ([a-z_]+):", triggers.group(1), re.MULTILINE)
        self.assertEqual(names, ["workflow_dispatch"])

    def test_the_token_can_only_read_contents(self) -> None:
        text = workflow()
        self.assertEqual(re.findall(r"^permissions:\n((?:  .*\n)+)", text, re.MULTILINE), ["  contents: read\n"])
        self.assertNotIn("write", text.split("jobs:")[0].replace("workflow_dispatch", ""))
        self.assertNotIn("secrets.", text)

    def test_every_action_is_pinned_to_a_full_commit_with_a_version_comment(self) -> None:
        uses = re.findall(r"^\s*-?\s*uses:\s*(\S+)(.*)$", workflow(), re.MULTILINE)
        self.assertTrue(uses)
        for action, rest in uses:
            with self.subTest(action=action):
                self.assertRegex(action, r"@[0-9a-f]{40}$")
                self.assertRegex(rest, r"#\s*\S+")

    def test_every_pin_is_one_the_repository_already_uses_elsewhere(self) -> None:
        others = "".join(
            path.read_text() for path in WORKFLOW.parent.glob("*.yml") if not path.name.startswith("search-latency")
        )
        for action, _ in re.findall(r"^\s*-?\s*uses:\s*(\S+)(.*)$", workflow(), re.MULTILINE):
            with self.subTest(action=action):
                self.assertIn(action, others)

    def test_the_host_is_the_pinned_standard_runner_and_nothing_larger_or_self_hosted(self) -> None:
        self.assertEqual(re.findall(r"^\s+runs-on: (.*)$", workflow(), re.MULTILINE), ["ubuntu-24.04"])

    def test_credentials_are_not_persisted_and_no_pr_head_is_checked_out(self) -> None:
        text = workflow()
        self.assertEqual(text.count("persist-credentials: false"), text.count("actions/checkout@"))
        self.assertNotIn("pull_request", text)
        self.assertNotIn("github.event.pull_request", text)

    def test_inputs_are_validated_first_and_never_interpolated_into_a_shell(self) -> None:
        text = workflow()
        steps = text.split("    steps:\n")[1]
        self.assertLess(steps.index("Validate the candidate manifest inputs"), steps.index("actions/checkout@"))
        self.assertIn("^[0-9a-f]{40}$", text)
        allowed = (
            r"\s+(MAIN_SHA|STACK_TIP_SHA): \$\{\{ inputs\.(main_sha|stack_tip_sha) \}\}",
            r"\s+ref: \$\{\{ inputs\.main_sha \}\}",
        )
        for line in text.splitlines():
            if "${{" in line and ("inputs." in line or "github.event" in line):
                self.assertTrue(any(re.fullmatch(pattern, line) for pattern in allowed), f"an input outside env or ref: {line.strip()}")

    def test_the_run_follows_validation_checkout_preflight_then_the_gate(self) -> None:
        text = workflow()
        order = ["Validate the candidate manifest inputs", "actions/checkout@", "Disk preflight", "Run the gate"]
        positions = [text.index(name) for name in order]
        self.assertEqual(positions, sorted(positions))
        self.assertIn("search-latency-run.sh preflight", text)

    def test_only_this_runs_own_finished_evidence_is_uploaded_from_a_run_specific_path(self) -> None:
        text = workflow()
        self.assertIn("search-latency-out-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}", text)
        self.assertIn("search-latency-run.sh evidence-found", text)
        self.assertIn("steps.evidence.outputs.found == 'true'", text)
        upload = text[text.index("actions/upload-artifact@"):]
        self.assertNotIn("if: ${{ always() }}\n", upload.split("with:")[0], "an unconditional always() upload would publish stale evidence")
        self.assertNotIn("github.workspace }}/out", text)

    def test_the_limits_are_reviewed_constants_not_repository_variables(self) -> None:
        text = workflow()
        self.assertNotIn("vars.", re.sub(r"^\s*#.*$", "", text, flags=re.MULTILINE))
        self.assertNotIn("17000000", text + RUNNER.read_text())
        for name in SETTINGS:
            with self.subTest(name=name):
                self.assertEqual(len(re.findall(rf"^      {name}: .*$", text, re.MULTILINE)), 1)

    def test_the_job_timeout_is_stated_and_the_runner_is_told_the_same_number(self) -> None:
        text = workflow()
        timeout = re.findall(r"^    timeout-minutes: (\d+)$", text, re.MULTILINE)
        self.assertEqual(len(timeout), 1)
        self.assertEqual(constants()["SEARCH_LATENCY_JOB_TIMEOUT_MINUTES"], timeout[0])

    def test_the_committed_limits_are_the_reviewed_values_and_fit_the_job_with_margin(self) -> None:
        values = constants()
        for name, value in values.items():
            with self.subTest(name=name):
                self.assertRegex(value, r"^[1-9][0-9]{0,11}$", f"{name} must be a positive whole number of at most twelve digits")
        floor, child, build, job = (int(values[name]) for name in SETTINGS)
        self.assertEqual(floor, 16 * 1024 * 1024, "16 GiB, about 3.4 times the 4.7 GiB the capacity dry run used")
        self.assertEqual(build, 30 * 60, "30 minutes, about 2.1 times the 14.4 minutes the dry run's two builds took")
        self.assertEqual(child, 1000, "proposed, never observed: no child duration was measured")
        self.assertEqual(job, 360)
        children = timing_children() + proof_children()
        self.assertEqual(children, 18)
        worst = child * children + build
        self.assertLess(worst, job * 60)
        self.assertGreaterEqual(job * 60 - worst, 30 * 60, "a margin of at least 30 minutes if every child ran to its limit")

    def test_the_children_are_counted_from_the_runner_not_assumed(self) -> None:
        runner = RUNNER.read_text()
        self.assertEqual(timing_children(), int(re.search(r"^EXPECTED_RECORDS=(\d+)$", runner, re.MULTILINE).group(1)))
        self.assertEqual(proof_children(), int(re.search(r"^EXPECTED_PROOFS=(\d+)$", runner, re.MULTILINE).group(1)))

    def test_the_labels_say_which_numbers_were_derived_and_which_are_only_proposed(self) -> None:
        text = workflow()
        self.assertIn("run 49890046579 (artifact 49890046579-1", text)
        self.assertRegex(text, r"(?is)PROPOSED, never observed.{0,400}SEARCH_LATENCY_CHILD_TIMEOUT_SECS")
        self.assertRegex(text, r"(?is)DERIVED from the capacity dry run.{0,600}SEARCH_LATENCY_MIN_FREE_KIB")
        self.assertRegex(text, r"(?is)DERIVED from the capacity dry run.{0,600}SEARCH_LATENCY_BUILD_BUDGET_SECS")


class RunnerPolicyTest(unittest.TestCase):
    def test_the_runner_fails_on_any_error_and_never_prints_the_database_url(self) -> None:
        text = RUNNER.read_text()
        self.assertIn("set -euo pipefail", text)
        self.assertNotIn("env $(", text, "the bound inputs travel in a quoted array")
        self.assertNotIn("rm -rf \"${", text.replace('rm -rf -- "${RUN_DIR}"', ""), "only the run's own marked directory is removed")
        self.assertNotIn("STUBE_TEST_DATABASE_URL", text)
        self.assertNotIn("set -x", text)

    def test_the_blocks_run_in_the_gates_order(self) -> None:
        self.assertIn("baseline candidate candidate baseline", RUNNER.read_text())

    def test_the_runner_never_prunes_or_sweeps_containers(self) -> None:
        text = RUNNER.read_text() + workflow()
        for forbidden in ("docker rm", "docker system", "docker container prune", "docker volume", "docker image prune"):
            self.assertNotIn(forbidden, text)


if __name__ == "__main__":
    unittest.main()
