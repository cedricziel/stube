#!/usr/bin/env python3
"""Fail when there are more hand-written API calls than on the base commit.

usage: python3 scripts/check-api-ratchet.py BASE

Web: ESLint compares the sources with `eslint-suppressions.json`, but its own flags can raise a
recorded count, so this compares the total of the record. Dart: this counts API paths, and uses
of constants that hold one, in the `lib` folders of both commits. Totals, so a moved file changes
nothing. A Dart request that stays hand-written (bytes, uploads, links) says why in a comment on
its line or the one above: `// api-path: <reason>`. Swift: the apps have no such paths, and any
new one fails unless it has that comment. Python 3.9+, stdlib.
"""
from __future__ import annotations

import io
import json
import re
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RECORD = "eslint-suppressions.json"
RULE = "stube/generated-client"
DART = re.compile(r"clients/(?:packages|apps)/[^/]+/lib/.+\.dart")
GENERATED = "clients/packages/stube_api/"
PATH = r"""["'](?:\$\w+|\$\{[^}]*\})?/api/(?:[a-z][a-z0-9-]*/)?v\d+\b"""
SWIFT_PATH = re.compile(r'"[^"\n]*(?:\bapi/|\b[a-z][a-z-]*/v\d+/)[^"\n]*"')
CONSTANT = re.compile(rf"\bconst\s+(?:String\s+)?(\w+)\s*=\s*{PATH}")
EXCEPTION = re.compile(r"//\s*api-path:\s*\S")


def dart_calls(source: str) -> int:
    """The hand-written API paths in a Dart file, and the uses of its constants that hold one."""
    names = "|".join(CONSTANT.findall(source))
    path = re.compile(PATH + (rf"|\b(?:{names})\b(?!\s*=[^=])" if names else ""))
    found, before = 0, ""
    for line in source.splitlines():
        if not (line.lstrip().startswith("//") or EXCEPTION.search(line) or EXCEPTION.search(before)):
            found += len(path.findall(line))
        before = line
    return found


def dart_problem(before: dict[str, str], now: dict[str, str]) -> str | None:
    """What is wrong with the Dart sources `now` (path to text), given those on the base commit."""
    old = {path: dart_calls(source) for path, source in before.items()}
    new = {path: dart_calls(source) for path, source in now.items()}
    more = sum(new.values()) - sum(old.values())
    if more <= 0:
        return None
    grown = [f"  {path}: {old.get(path, 0)} -> {count}" for path, count in sorted(new.items()) if count > old.get(path, 0)]
    return "\n".join(
        [f"{more} more hand-written API paths in Dart than on the base. Call them through `stube_api`.", *grown]
    )


def swift_problem(sources: dict[str, str]) -> str | None:
    """The hand-written API paths in the Swift sources (path to text)."""
    found = []
    for path, source in sorted(sources.items()):
        before = ""
        for number, line in enumerate(source.splitlines(), 1):
            excused = line.lstrip().startswith("//") or EXCEPTION.search(line) or EXCEPTION.search(before)
            if SWIFT_PATH.search(line) and not excused:
                found.append(f"  {path}:{number}")
            before = line
    if not found:
        return None
    return "\n".join(["Hand-written API paths in Swift. Call them through `StubeAPI`.", *found])


def swift_here() -> dict[str, str]:
    paths = (path.relative_to(ROOT) for path in (ROOT / "clients/apps").rglob("*.swift"))
    kept = (path for path in paths if not any(part.endswith("Tests") or part in {".build", "Pods"} for part in path.parts))
    return {path.as_posix(): (ROOT / path).read_text() for path in kept}


def is_dart(path: str) -> bool:
    return bool(DART.fullmatch(path)) and not path.startswith(GENERATED)


def dart_at(commit: str) -> dict[str, str]:
    archive = subprocess.run(["git", "-C", str(ROOT), "archive", commit, "clients"], check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        return {m.name: tar.extractfile(m).read().decode() for m in tar if m.isfile() and is_dart(m.name)}


def dart_here() -> dict[str, str]:
    paths = (path.relative_to(ROOT).as_posix() for path in (ROOT / "clients").glob("*/*/lib/**/*.dart"))
    return {path: (ROOT / path).read_text() for path in paths if is_dart(path)}


def total(record: str) -> int:
    return sum(rules.get(RULE, {}).get("count", 0) for rules in json.loads(record).values())


def problem(before: str | None, now: str | None) -> str | None:
    """What is wrong with the record `now`, given the one on the base commit (None: no file)."""
    if before is None:
        return None
    allowed, found = total(before), total(now or "{}")
    if found <= allowed:
        return None
    return (
        f"{RECORD} records {found} hand-written API paths, {found - allowed} more than the base. "
        "Call new ones through `createApiClient` of `@stube/sdk/client`."
    )


def at(commit: str, path: str) -> str | None:
    git = ["git", "-C", str(ROOT)]
    subprocess.run([*git, "rev-parse", "--verify", "--quiet", f"{commit}^{{commit}}"], check=True, stdout=subprocess.DEVNULL)
    if not subprocess.run([*git, "ls-tree", commit, "--", path], check=True, capture_output=True).stdout:
        return None
    return subprocess.run([*git, "show", f"{commit}:{path}"], check=True, capture_output=True, text=True).stdout


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    path = ROOT / RECORD
    base = sys.argv[1]
    problems = [
        problem(at(base, RECORD), path.read_text() if path.exists() else None),
        dart_problem(dart_at(base), dart_here()),
        swift_problem(swift_here()),
    ]
    for found in filter(None, problems):
        print(found, file=sys.stderr)
    return 1 if any(problems) else 0


if __name__ == "__main__":
    sys.exit(main())
