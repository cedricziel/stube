import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "release-please.yml"


class ReleasePleaseWorkflowTest(unittest.TestCase):
    def test_the_pr_output_is_parsed_only_where_a_skipped_step_cannot_reach_it(self):
        # The runner evaluates a step's `env` even when its `if` is false, and release-please
        # sets no `pr` output when it changed nothing, so `fromJSON` there fails the run.
        parsed = [
            line.strip()
            for line in WORKFLOW.read_text().splitlines()
            if "fromJSON(steps.release.outputs.pr)" in line
        ]

        self.assertEqual(
            parsed, ["ref: ${{ fromJSON(steps.release.outputs.pr).headBranchName }}"]
        )


if __name__ == "__main__":
    unittest.main()
