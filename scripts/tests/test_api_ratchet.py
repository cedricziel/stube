import importlib.util
import json
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "check_api_ratchet", Path(__file__).parents[1] / "check-api-ratchet.py"
)
ratchet = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ratchet)


def record(**counts):
    return json.dumps({name: {ratchet.RULE: {"count": count}} for name, count in counts.items()})


class ApiRatchetTest(unittest.TestCase):
    def test_more_calls_than_on_the_base_fail(self):
        self.assertIn("1 more", ratchet.problem(record(a=2), record(a=2, b=1)))

    def test_fewer_or_moved_calls_pass(self):
        self.assertIsNone(ratchet.problem(record(a=2), record(b=2)))
        self.assertIsNone(ratchet.problem(record(a=2), record(a=1)))

    def test_a_finished_migration_needs_no_record(self):
        self.assertIsNone(ratchet.problem(record(a=2), None))

    def test_the_first_record_passes(self):
        self.assertIsNone(ratchet.problem(None, record(a=2)))

    def test_other_rules_do_not_count(self):
        now = json.dumps({"a": {"stube/other": {"count": 9}}})
        self.assertIsNone(ratchet.problem(record(a=1), now))


if __name__ == "__main__":
    unittest.main()
