#!/usr/bin/env python3
"""Print the profile tables of a workspace root Cargo.toml in a canonical, readable form.

Task 2.7 (ii) binds "the effective profile". Cargo takes profile settings from the workspace
root manifest (member manifests' profile tables are ignored), from `.cargo/config*` and from
`CARGO_PROFILE_*`; the runner refuses the last two, so the root manifest is the only source
left. Every table under `[profile]` is printed, release or not: which profile
`cargo test --release` uses for a test unit (release, or bench, which inherits release) and
which packages are in the build graph are cargo's rules, not ours, so a difference anywhere in
the `[profile.*]` tree, `package.*` and `build-override` tables included, counts as a
difference. Comparing is therefore conservative: it can refuse two builds that would have
built the same, never accept two that would not.

The output has one `key.path = value` line per setting, in sorted order, with the TOML's
comments, whitespace, key order and the checkout path gone. Empty tables are dropped (they
set nothing). Types are kept: `lto = true` and `lto = "fat"` are different lines.
"""

import json
import re
import sys

try:
    import tomllib
except ModuleNotFoundError:  # Python before 3.11
    tomllib = None

BARE = re.compile(r"^[A-Za-z0-9_-]+$")
EMPTY = "(no profile settings)"


def key(name: str) -> str:
    return name if BARE.match(name) else json.dumps(name)


def flatten(prefix: list, value: object, lines: list) -> None:
    if isinstance(value, dict):
        for name in sorted(value):
            flatten(prefix + [key(name)], value[name], lines)
    else:
        lines.append(f"{'.'.join(prefix)} = {json.dumps(value, sort_keys=True)}")


def normalize(text: str) -> str:
    profiles = tomllib.loads(text).get("profile", {})
    if not isinstance(profiles, dict):
        raise SystemExit("[profile] is not a table")
    lines: list = []
    flatten(["profile"], profiles, lines)
    return "\n".join(lines) if lines else EMPTY


def main(argv: list) -> int:
    if tomllib is None:
        print("search-latency-profile.py needs Python 3.11 or newer (tomllib)", file=sys.stderr)
        return 3
    if len(argv) != 2:
        print("usage: search-latency-profile.py CARGO_TOML", file=sys.stderr)
        return 2
    try:
        with open(argv[1], encoding="utf-8") as handle:
            text = handle.read()
        print(normalize(text))
    except OSError as error:
        print(f"cannot read {argv[1]}: {error}", file=sys.stderr)
        return 1
    except tomllib.TOMLDecodeError as error:
        print(f"{argv[1]} is not valid TOML: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
