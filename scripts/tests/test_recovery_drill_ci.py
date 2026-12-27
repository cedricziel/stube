"""The restore drill is the only proof that a backup set comes back, so CI has to run it."""

import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).parents[2]


class RecoveryDrillTest(unittest.TestCase):
    def test_the_job_runs_the_drill_as_a_user_that_can_own_a_cluster(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        jobs = dict(re.findall(r"^  ([\w-]+):\n((?:    .*\n|\n(?=    ))+)", workflow, re.MULTILINE))

        self.assertIn("-p stube -p stube-photos-sandbox", jobs["restore-drill"])
        self.assertIn("deploy/tests/recovery_ci.sh", jobs["restore-drill"])
        self.assertIn("restore-drill", jobs["ci"])
        script = (ROOT / "deploy/tests/recovery_ci.sh").read_text()
        self.assertIn("runuser -u postgres -- ", script)
        self.assertIn("bash deploy/tests/recovery.sh", script)
        # Debian's /usr/bin/pg_restore is a wrapper that picks its program by the name it is
        # called by, and the drill calls it through a link of another name.
        self.assertIn('PATH="/usr/lib/postgresql/$PG_MAJOR/bin:$PATH"', script)


if __name__ == "__main__":
    unittest.main()
