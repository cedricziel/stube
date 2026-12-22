"""CI proves the database harness's container path, which every other Rust job bypasses."""

import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).parents[2]


class ContainerHarnessTest(unittest.TestCase):
    def test_the_rust_job_runs_stube_db_tests_without_the_server_override(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        rust_job = re.search(r"^  rust:\n(.*?)(?=^  [\w-]+:\n)", workflow, re.MULTILINE | re.DOTALL).group(1)
        self.assertIn(
            "env -u STUBE_TEST_DATABASE_URL cargo test --locked -p stube-db --test testing --test pool --test rls",
            rust_job,
        )


if __name__ == "__main__":
    unittest.main()
