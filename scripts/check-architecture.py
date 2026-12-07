#!/usr/bin/env python3
"""Enforce the crate layering rules between workspace crates.

Every workspace crate declares `[package.metadata.stube] kind = "<kind>"`.
Normal and build dependencies between workspace crates must follow ALLOWED.
Dev-dependencies are exempt.

A module crate must not enable the host-only `core-mint` feature outside its
dev-dependencies. Because Cargo unifies features across a workspace build (the
server binary enables `core-mint`), each module crate is also checked on its own,
where a call to a host-only constructor fails to compile.
"""

from __future__ import annotations

import json
import subprocess
import sys
from typing import Any

# The feature that unlocks host-only constructors in the SDK.
CORE_MINT = "core-mint"

# The ML worker is a separate process with its own toolchain; it may share the ML
# protocol helper crate and nothing else from the workspace (photo-intelligence D1).
ML_BIN_PREFIX = "stube-ml"
ML_BIN_ALLOWED = frozenset({"helper"})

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

    sdk_crates = {name for name, kind in kinds.items() if kind == "sdk"}
    for pkg in packages.values():
        src = kinds.get(pkg["name"])
        if src is None:
            continue
        if src == "module":
            # `[features] x = ["stube-sdk/core-mint"]` (or `stube-sdk?/core-mint`)
            # would enable it without touching the dependency's own feature list.
            for feature, enables in sorted((pkg.get("features") or {}).items()):
                for entry in enables:
                    dep, _, flag = entry.replace("?/", "/").partition("/")
                    if dep in sdk_crates and flag == CORE_MINT:
                        errors.append(
                            f"{pkg['name']} (module) must not enable {dep}/{CORE_MINT} "
                            f"through its feature {feature!r}"
                        )
        for dep in pkg["dependencies"]:
            if dep.get("kind") == "dev":
                continue
            dst = kinds.get(dep["name"])
            if dst is None or dep["name"] == pkg["name"]:
                continue
            if src == "module" and dst == "sdk" and CORE_MINT in dep.get("features", []):
                errors.append(
                    f"{pkg['name']} (module) must not enable {dep['name']}/{CORE_MINT}: "
                    "it unlocks host-only constructors (allowed in dev-dependencies only)"
                )
            allowed_kinds = ALLOWED[src]
            if src == "bin" and pkg["name"].startswith(ML_BIN_PREFIX):
                allowed_kinds = ML_BIN_ALLOWED
            if dst not in allowed_kinds:
                allowed = ", ".join(sorted(allowed_kinds)) or "nothing"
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
    metadata = json.loads(out)
    errors = check(metadata)
    for error in errors:
        print(f"architecture: {error}", file=sys.stderr)
    if errors:
        return 1
    modules = module_crates(metadata)
    if modules:
        # Built without the server, so `core-mint` is off: `check` refused it in the
        # modules' own dependencies, and `--lib --bins` skips dev-dependencies.
        packages = [arg for name in modules for arg in ("-p", name)]
        result = subprocess.run(["cargo", "check", "--locked", "--lib", "--bins", *packages])
        if result.returncode != 0:
            print("architecture: module crates do not build without the server", file=sys.stderr)
            return 1
    return 0


def module_crates(metadata: dict[str, Any]) -> list[str]:
    """Names of the workspace crates of kind `module`."""
    members = set(metadata["workspace_members"])
    return sorted(
        p["name"]
        for p in metadata["packages"]
        if p["id"] in members
        and ((p.get("metadata") or {}).get("stube") or {}).get("kind") == "module"
    )


if __name__ == "__main__":
    sys.exit(main())
