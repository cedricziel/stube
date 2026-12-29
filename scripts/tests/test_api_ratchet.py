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


class SwiftPathsTest(unittest.TestCase):
    def test_paths_fail_and_name_their_line(self):
        for line in ['get("/api/v1/me")', 'path = "photos/v1/albums"', 'origin.appending(path: "api/\\(path)")']:
            self.assertIn("a.swift:2", ratchet.swift_problem({"a.swift": f"import Foundation\n{line}"}))

    def test_comments_exceptions_and_other_text_pass(self):
        source = '// "/api/v1/me"\nlet a = "/api/v1/a" // api-path: a link\nlet b = "application/json"'
        self.assertIsNone(ratchet.swift_problem({"a.swift": source}))


class DartCallsTest(unittest.TestCase):
    def count(self, *lines):
        return ratchet.dart_calls("\n".join(lines))

    def test_paths_count(self):
        self.assertEqual(self.count("get('/api/v1/me');", "get('/api/tasks/v1/$path');"), 2)
        self.assertEqual(self.count("Uri.parse('$origin/api/v1/shares');", "Uri.parse('${a.b}/api/v1/me');"), 2)

    def test_every_use_of_a_path_constant_counts(self):
        self.assertEqual(
            self.count("static const _path = '/api/files/v1';", "get('$_path/nodes');", "get(_path);"), 3
        )

    def test_comments_patterns_and_other_addresses_do_not_count(self):
        self.assertEqual(
            self.count("/// Reads '/api/v1/me'.", "RegExp(r'^/api/v1/uploads/');", "get('/bff/session');"), 0
        )

    def test_an_exception_needs_a_reason(self):
        self.assertEqual(self.count("// api-path: bytes, not JSON", "get('/api/v1/a');"), 0)
        self.assertEqual(self.count("get('/api/v1/a'); // api-path: a link"), 0)
        self.assertEqual(self.count("// api-path:", "get('/api/v1/a');"), 1)

    def test_only_a_higher_total_fails(self):
        one, two = "get('/api/v1/a');", "get('/api/v1/a');\nget('/api/v1/b');"
        self.assertIsNone(ratchet.dart_problem({"a": two}, {"b": two}))
        self.assertIsNone(ratchet.dart_problem({"a": two}, {"a": one}))
        self.assertIn("a: 1 -> 2", ratchet.dart_problem({"a": one}, {"a": two}))

    def test_generated_code_and_tests_are_exempt(self):
        self.assertTrue(ratchet.is_dart("clients/packages/stube_core/lib/src/a.dart"))
        self.assertFalse(ratchet.is_dart("clients/packages/stube_api/lib/src/generated/core.dart"))
        self.assertFalse(ratchet.is_dart("clients/packages/stube_core/test/a.dart"))


if __name__ == "__main__":
    unittest.main()
