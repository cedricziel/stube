#!/usr/bin/env python3
"""Fail when more hand-written API calls are recorded than on the base commit.

usage: python3 scripts/check-api-ratchet.py BASE

ESLint compares the web sources with `eslint-suppressions.json`, but its own flags can raise a
recorded count. This compares the total with BASE, so a moved file changes nothing. Python 3.9+,
stdlib.
"""
from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RECORD = "eslint-suppressions.json"
RULE = "stube/generated-client"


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
    found = problem(at(sys.argv[1], RECORD), path.read_text() if path.exists() else None)
    if found:
        print(found, file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
