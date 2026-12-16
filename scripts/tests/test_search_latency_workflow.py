from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "search-latency.yml"
RUNNER = ROOT / "scripts" / "search-latency-run.sh"


def workflow() -> str:
    return WORKFLOW.read_text()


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
            path.read_text() for path in WORKFLOW.parent.glob("*.yml") if path != WORKFLOW
        )
        for action, _ in re.findall(r"^\s*-?\s*uses:\s*(\S+)(.*)$", workflow(), re.MULTILINE):
            with self.subTest(action=action):
                self.assertIn(action, others)

    def test_the_host_is_named_by_a_repository_variable_so_an_unset_host_cannot_run(self) -> None:
        self.assertIn("runs-on: ${{ vars.SEARCH_LATENCY_RUNNER }}", workflow())

    def test_credentials_are_not_persisted_and_no_pr_head_is_checked_out(self) -> None:
        text = workflow()
        self.assertEqual(text.count("persist-credentials: false"), text.count("actions/checkout@"))
        self.assertNotIn("pull_request", text)
        self.assertNotIn("github.event.pull_request", text)

    def test_the_run_starts_with_the_disk_preflight_and_the_manifest_check(self) -> None:
        text = workflow()
        self.assertLess(text.index("search-latency-run.sh preflight"), text.index("search-latency-provenance.py"))
        self.assertIn("SEARCH_LATENCY_MIN_FREE_KIB", RUNNER.read_text())


class RunnerPolicyTest(unittest.TestCase):
    def test_the_runner_fails_on_any_error_and_never_prints_the_database_url(self) -> None:
        text = RUNNER.read_text()
        self.assertIn("set -euo pipefail", text)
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
