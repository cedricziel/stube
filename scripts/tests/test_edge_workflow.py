"""The image of a commit that passed CI is built, whatever happens to other runs."""

import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"


class EdgeWorkflowTest(unittest.TestCase):
    def test_a_run_that_builds_nothing_stays_out_of_the_queue(self):
        # A group holds one waiting run. Every cancelled CI run on main starts this workflow
        # too, and in the same group it would replace the waiting run of a commit that passed.
        text = (WORKFLOWS / "edge.yml").read_text()
        builds = (
            "github.event.workflow_run.conclusion == 'success' "
            "&& github.event.workflow_run.event == 'push'"
        )

        self.assertIn(f"    if: {builds}\n", text)
        self.assertIn(
            f"  group: ${{{{ {builds} && 'edge' || format('edge-{{0}}', github.run_id) }}}}\n",
            text,
        )

    def test_a_build_that_hangs_ends(self):
        build = (WORKFLOWS / "images.yml").read_text().split("\n  build:\n")[1]

        self.assertIn("    timeout-minutes: 45\n", build.split("    steps:\n")[0])


if __name__ == "__main__":
    unittest.main()
