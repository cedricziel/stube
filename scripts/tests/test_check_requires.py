from __future__ import annotations

import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-requires.py"
_spec = importlib.util.spec_from_file_location("check_requires", SCRIPT)
check_requires = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(check_requires)

GROUPS = {
    "alpha": {1: "Disable authentication", 2: "Storage (scope `core`)", 3: "Events"},
    "beta": {1: "Router"},
}


def errors(payload: str) -> list[str]:
    with contextlib.redirect_stderr(io.StringIO()):
        return check_requires.check_payload(payload, GROUPS.get)


class CheckPayloadTest(unittest.TestCase):
    def test_valid_references_pass(self) -> None:
        for payload in (
            'alpha group 1 ("Disable authentication")',
            'alpha group 2 ("Storage (scope `core`)"); beta group 1 ("Router")',
            "alpha groups 1–3",
            "alpha groups 1, 3 and beta group 1.",
            'alpha group 1 ("Disable authentication", adds `Foo`)',
        ):
            with self.subTest(payload=payload):
                self.assertEqual(errors(payload), [])

    def test_every_group_in_a_comma_list_is_checked(self) -> None:
        self.assertEqual(len(errors("alpha groups 1, 99")), 1)
        self.assertIn("no group 99", errors("alpha groups 1, 99")[0])

    def test_trailing_hyphen_fragment_is_an_error(self) -> None:
        self.assertNotEqual(errors("alpha group 1-"), [])

    def test_descending_range_is_an_error(self) -> None:
        self.assertNotEqual(errors("alpha groups 3-1"), [])

    def test_incomplete_trailing_reference_is_an_error(self) -> None:
        self.assertNotEqual(errors("alpha group 1; beta group"), [])

    def test_free_text_after_a_reference_is_an_error(self) -> None:
        self.assertNotEqual(errors('alpha group 1 ("Disable authentication"), adds `Foo`'), [])

    def test_partial_title_is_an_error(self) -> None:
        self.assertNotEqual(errors('alpha group 1 ("authentication")'), [])

    def test_title_compares_after_normalization(self) -> None:
        self.assertEqual(errors('alpha group 1 ("disable  AUTHENTICATION")'), [])

    def test_unknown_change_is_skipped(self) -> None:
        self.assertEqual(errors('gamma group 7 ("Anything")'), [])

    def test_title_with_several_groups_is_an_error_for_an_absent_change(self) -> None:
        self.assertNotEqual(errors('gamma groups 1, 2 ("Anything")'), [])

    def test_empty_payload_is_an_error(self) -> None:
        self.assertNotEqual(errors("  "), [])


class MainTest(unittest.TestCase):
    def test_main_reports_a_bad_requires_line(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            changes = Path(tmp)
            (changes / "alpha").mkdir()
            (changes / "alpha" / "tasks.md").write_text("## 1. Only group\n\nRequires: alpha groups 1, 2\n")
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertEqual(check_requires.main(changes), 1)
            self.assertIn("alpha/tasks.md:3: alpha has no group 2", out.getvalue())
            (changes / "alpha" / "tasks.md").write_text('## 1. Only group\n\nRequires: alpha group 1 ("Only group")\n')
            self.assertEqual(check_requires.main(changes), 0)

    def test_archive_lookup_matches_the_whole_change_name(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            changes = Path(tmp)
            for name, heading in (("2026-01-01-alpha", "Alpha"), ("2026-02-01-beta-alpha", "Beta")):
                (changes / "archive" / name).mkdir(parents=True)
                (changes / "archive" / name / "tasks.md").write_text(f"## 1. {heading}\n")
            self.assertEqual(check_requires.groups_in(changes, "alpha"), {1: "Alpha"})
            self.assertEqual(check_requires.groups_in(changes, "beta-alpha"), {1: "Beta"})


if __name__ == "__main__":
    unittest.main()
