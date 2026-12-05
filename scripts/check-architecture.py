#!/usr/bin/env python3
"""Enforce the crate layering rules between workspace crates.

Every workspace crate declares `[package.metadata.stube] kind = "<kind>"`.
Normal and build dependencies between workspace crates must follow ALLOWED.
Dev-dependencies are exempt.
"""

from __future__ import annotations

import json
import subprocess
import sys
from typing import Any

# kind -> kinds it may depend on
ALLOWED: dict[str, frozenset[str]] = {
    "sdk": frozenset({"helper"}),
    "helper": frozenset({"helper"}),
    "module": frozenset({"sdk", "helper"}),
    "core": frozenset({"core", "sdk", "helper"}),
    "bin": frozenset({"core", "sdk", "helper", "module", "bin"}),
}


def check(metadata: dict[str, Any]) -> list[str]:
    """Return one error message per violation found in `cargo metadata` output."""
    members = set(metadata["workspace_members"])
    packages = {p["id"]: p for p in metadata["packages"] if p["id"] in members}
    errors: list[str] = []

    kinds: dict[str, str] = {}
    for pkg in packages.values():
        kind = ((pkg.get("metadata") or {}).get("stube") or {}).get("kind")
        if kind is None:
            errors.append(
                f"{pkg['name']}: missing [package.metadata.stube] kind "
                f"(one of: {', '.join(sorted(ALLOWED))})"
            )
        elif kind not in ALLOWED:
            errors.append(
                f"{pkg['name']}: unknown kind {kind!r} "
                f"(one of: {', '.join(sorted(ALLOWED))})"
            )
        else:
            kinds[pkg["name"]] = kind

    for pkg in packages.values():
        src = kinds.get(pkg["name"])
        if src is None:
            continue
        for dep in pkg["dependencies"]:
            if dep.get("kind") == "dev":
                continue
            dst = kinds.get(dep["name"])
            if dst is None or dep["name"] == pkg["name"]:
                continue
            if dst not in ALLOWED[src]:
                allowed = ", ".join(sorted(ALLOWED[src])) or "nothing"
                errors.append(
                    f"{pkg['name']} ({src}) must not depend on {dep['name']} ({dst}): "
                    f"a {src} crate may depend only on workspace crates of kind {allowed}"
                )
    return errors


def main() -> int:
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--no-deps"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    errors = check(json.loads(out))
    for error in errors:
        print(f"architecture: {error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
