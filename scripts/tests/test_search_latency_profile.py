"""Tests for scripts/search-latency-profile.py: the canonical form of the profile tables."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "search-latency-profile.py"
spec = importlib.util.spec_from_file_location("search_latency_profile", SCRIPT)
profile = importlib.util.module_from_spec(spec)
spec.loader.exec_module(profile)


@unittest.skipIf(profile.tomllib is None, "needs Python 3.11 or newer (tomllib)")
class NormalizeTest(unittest.TestCase):
    def test_spelling_order_comments_and_empty_tables_do_not_matter(self) -> None:
        a = '[profile.release]\nlto = "fat"\nopt-level = 3\n[profile.release.package.x]\nopt-level = 1\n'
        b = '# c\n[profile.release.package.x]\nopt-level=1\n\n[profile.release] # c\nopt-level = 3\nlto="fat"\n[profile.dev]\n'

        self.assertEqual(profile.normalize(a), profile.normalize(b))

    def test_every_setting_is_a_line_and_types_are_kept(self) -> None:
        text = '[profile.release]\nlto = true\n[profile.release.build-override]\nopt-level = 2\n[profile.release.package."a.b"]\ndebug = 0\n'

        self.assertEqual(
            profile.normalize(text).splitlines(),
            ["profile.release.build-override.opt-level = 2", "profile.release.lto = true", 'profile.release.package."a.b".debug = 0'],
        )
        self.assertNotEqual(profile.normalize('[profile.release]\nlto = true\n'), profile.normalize('[profile.release]\nlto = "fat"\n'))

    def test_no_profile_tables_is_one_explicit_line(self) -> None:
        self.assertEqual(profile.normalize("[workspace]\nmembers = []\n"), profile.EMPTY)
        self.assertEqual(profile.normalize("[profile.dev]\n"), profile.EMPTY)

    def test_a_setting_anywhere_is_a_difference(self) -> None:
        base = "[profile.release]\nlto = true\n"
        for extra in ("[profile.dev]\ndebug = 0\n", "[profile.release.package.p]\nopt-level = 0\n", "[profile.bench]\ninherits = \"release\"\n"):
            self.assertNotEqual(profile.normalize(base), profile.normalize(base + extra), extra)


if __name__ == "__main__":
    unittest.main()
