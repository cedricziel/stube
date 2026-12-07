#!/usr/bin/env python3
"""Checks that Dart UI code takes its visuals from the design tokens (mobile-apps design D6).

Colours, text sizes and edge insets are built in `stube_ui`'s theme mapping from `stube_tokens`;
everything else names a role. Exits 1 and prints one line per problem.

Usage: scripts/check-dart-visuals.py [root]
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

# Where tokens become Flutter values: the only place that may write them literally.
THEME = "clients/packages/stube_ui/lib/src/theme/"
# Generated and vendored output is not ours to style.
SKIPPED = ("/build/", "/.dart_tool/", "/ios/", "/android/")

LINE_COMMENT = re.compile(r"//[^\n]*")
STRING = re.compile(r"'(?:[^'\\]|\\.)*'|\"(?:[^\"\\]|\\.)*\"")

LITERAL_COLOR = re.compile(
    r"\bColor(?:\.from[A-Za-z]+)?\(\s*(?:0[xX][0-9a-fA-F]+|\d)"
)
PALETTE = re.compile(r"\bColors\.")
LITERAL_TEXT_SIZE = re.compile(r"\bTextStyle\([^)]*?fontSize:\s*[0-9]", re.S)
# The only digit a spacing role may sit next to is a `?? 0` fallback, which is blanked first;
# every other number, signed or not, is a literal inset.
FALLBACK_ZERO = re.compile(r"\?\?\s*0(?:\.0+)?")
LITERAL_EDGES = re.compile(
    r"\bEdgeInsets\.(?:all|symmetric|only|fromLTRB)\([^)]*?(?<![A-Za-z_0-9])[-+]?[0-9]",
    re.S,
)

RULES: tuple[tuple[re.Pattern[str], str], ...] = (
    (LITERAL_COLOR, "a literal colour; name a token role"),
    (PALETTE, "`Colors.`; name a token role"),
    (LITERAL_TEXT_SIZE, "a literal `fontSize`; use a type role"),
    (LITERAL_EDGES, "literal `EdgeInsets`; use a spacing role"),
)


def code_of(text: str) -> str:
    """The file with comments and string contents blanked, so their newlines survive."""
    def blank(match: re.Match[str]) -> str:
        return re.sub(r"[^\n]", " ", match.group(0))

    return FALLBACK_ZERO.sub(
        blank, STRING.sub(blank, LINE_COMMENT.sub(blank, text))
    )


def findings(path: str, text: str) -> list[str]:
    """Problems in one Dart file, as `<path>:<line>: <reason>`."""
    if THEME in path or any(skip in path for skip in SKIPPED):
        return []
    code = code_of(text)
    problems: list[str] = []
    for pattern, reason in RULES:
        for match in pattern.finditer(code):
            line = code.count("\n", 0, match.start()) + 1
            problems.append(f"{path}:{line}: {reason}")
    return problems


def check(root: Path) -> list[str]:
    """Problems in every Dart file of the client workspace under `root`."""
    problems: list[str] = []
    for path in sorted((root / "clients").rglob("*.dart")):
        relative = path.relative_to(root).as_posix()
        problems.extend(findings(relative, path.read_text(encoding="utf-8")))
    return problems


def main(argv: list[str]) -> int:
    root = Path(argv[1]) if len(argv) > 1 else Path(__file__).resolve().parent.parent
    problems = check(root)
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
