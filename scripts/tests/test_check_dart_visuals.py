from __future__ import annotations

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "check-dart-visuals.py"
_spec = importlib.util.spec_from_file_location("check_dart_visuals", SCRIPT)
assert _spec is not None and _spec.loader is not None
check_dart_visuals = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(check_dart_visuals)

VISUALS = """\
final accent = Color(0xFF102030);
final danger = Colors.red;
final title = TextStyle(fontSize: 16);
final body = TextStyle(fontFamily: 'Inter', fontSize: 14.5);
final padding = EdgeInsets.all(8);
final sides = EdgeInsets.symmetric(horizontal: 4);
final negated = EdgeInsets.only(left: -4);
final falsy = EdgeInsets.all(tokens.space.xs ?? 8);
"""

TOKENS = """\
final accent = tokens.color.accent;
final wrapped = Color(StubeColors.light.accent);
final title = TextStyle(fontSize: tokens.type.title.size);
final padding = EdgeInsets.all(tokens.space.xs);
final fallback = EdgeInsets.all(tokens.space.xs ?? 0);
"""


class AppVisualsTest(unittest.TestCase):
    def test_flags_literal_color_in_app(self) -> None:
        problems = check_dart_visuals.findings(
            "clients/apps/photos/lib/page.dart", VISUALS
        )

        self.assertEqual(
            [problem.split(": ", 1)[1] for problem in problems],
            [
                "a literal colour; name a token role",
                "`Colors.`; name a token role",
                "a literal `fontSize`; use a type role",
                "a literal `fontSize`; use a type role",
                "literal `EdgeInsets`; use a spacing role",
                "literal `EdgeInsets`; use a spacing role",
                "literal `EdgeInsets`; use a spacing role",
                "literal `EdgeInsets`; use a spacing role",
            ],
        )
        self.assertTrue(problems[0].startswith("clients/apps/photos/lib/page.dart:1: "))

    def test_allows_theme_mapping(self) -> None:
        problems = check_dart_visuals.findings(
            "clients/packages/stube_ui/lib/src/theme/mapping.dart", VISUALS
        )

        self.assertEqual(problems, [])

    def test_allows_named_roles_anywhere(self) -> None:
        problems = check_dart_visuals.findings(
            "clients/packages/stube_photos/lib/tile.dart", TOKENS
        )

        self.assertEqual(problems, [])

    def test_ignores_comments_and_strings(self) -> None:
        text = "// Colors.red is a token role\nconst note = 'Color(0xFF102030)';\n"

        problems = check_dart_visuals.findings(
            "clients/apps/general/lib/page.dart", text
        )

        self.assertEqual(problems, [])

    def test_check_walks_the_workspace(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "clients" / "apps" / "photos" / "lib" / "page.dart"
            app.parent.mkdir(parents=True)
            app.write_text(VISUALS, encoding="utf-8")
            theme = (
                root
                / "clients"
                / "packages"
                / "stube_ui"
                / "lib"
                / "src"
                / "theme"
                / "mapping.dart"
            )
            theme.parent.mkdir(parents=True)
            theme.write_text(VISUALS, encoding="utf-8")

            problems = check_dart_visuals.check(root)

        self.assertEqual(len(problems), 8)
        self.assertTrue(
            all(problem.startswith("clients/apps/photos/lib/page.dart") for problem in problems)
        )


if __name__ == "__main__":
    unittest.main()
