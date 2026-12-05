#!/usr/bin/env python3
"""Check that every `Requires:` line in OpenSpec tasks.md files points at a real task group.

A reference looks like `<change> group <n> ("<title>")` or `<change> groups 1, 3–5`.
References are separated by `;`, `,` or `and`; a final `.` is allowed and nothing else.
The title is optional and needs a single group; when present it must equal the target
group's heading after normalization. Text after the quoted title inside the parentheses
is a free note.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import Callable, Optional

CHANGES = Path(__file__).resolve().parent.parent / "openspec" / "changes"
HEADING = re.compile(r"^##\s+(\d+)\.\s+(.+?)\s*$")
REFERENCE = re.compile(
    r"\s*([a-z][a-z0-9-]*)\s+groups?\s+"
    r"([\d–-]+(?:\s*,\s*[\d–-]+)*)"
    r"(?:\s*\(\s*[\"“]([^\"”]+)[\"”][^)]*\))?"
)
SEPARATOR = re.compile(r"\s*(?:;|,|\band\b)")
END = re.compile(r"\s*\.?\s*$")

Lookup = Callable[[str], Optional[dict]]


def groups_in(changes: Path, change: str) -> dict[int, str] | None:
    tasks = changes / change / "tasks.md"
    if not tasks.is_file():
        exact = re.compile(rf"\d{{4}}-\d{{2}}-\d{{2}}-{re.escape(change)}")
        archived = sorted(
            d for d in (changes / "archive").glob(f"*-{change}") if exact.fullmatch(d.name)
        )
        if not archived or not (archived[-1] / "tasks.md").is_file():
            return None
        tasks = archived[-1] / "tasks.md"
    found = {}
    for line in tasks.read_text().splitlines():
        if m := HEADING.match(line):
            found[int(m.group(1))] = m.group(2)
    return found


def numbers(spec: str) -> list[int]:
    """Expand `1, 3–5` into group numbers; raise ValueError on a malformed or descending part."""
    result = []
    for part in (p.strip() for p in spec.split(",")):
        if m := re.fullmatch(r"(\d+)[–-](\d+)", part):
            low, high = int(m.group(1)), int(m.group(2))
            if low > high:
                raise ValueError(f"descending range `{part}`")
            result.extend(range(low, high + 1))
        elif part.isdigit():
            result.append(int(part))
        else:
            raise ValueError(f"invalid group number `{part}`")
    return result


def normalize(title: str) -> str:
    return re.sub(r"\W+", " ", title).strip().lower()


def check_payload(payload: str, lookup: Lookup) -> list[str]:
    """Return the errors in the text after `Requires:`; `lookup` maps a change to its groups."""
    errors = []
    refs = []
    pos = 0
    while True:
        ref = REFERENCE.match(payload, pos)
        if ref is None:
            errors.append(f"unparseable reference at `{payload[pos:].strip()}`")
            break
        refs.append(ref)
        pos = ref.end()
        if END.fullmatch(payload, pos):
            break
        sep = SEPARATOR.match(payload, pos)
        if sep is None:
            errors.append(f"unexpected text `{payload[pos:].strip()}` after a reference")
            break
        pos = sep.end()

    for ref in refs:
        change, spec, title = ref.group(1), ref.group(2), ref.group(3)
        try:
            wanted = numbers(spec)
        except ValueError as error:
            errors.append(f"{change}: {error}")
            continue
        if title and len(wanted) > 1:
            errors.append(f"{change}: a title needs a single group, got {spec}")
            continue
        target = lookup(change)
        if target is None:
            # The referenced change may not exist yet in this branch of a stack.
            print(f"note: `{change}` not present, skipped", file=sys.stderr)
            continue
        for n in wanted:
            if n not in target:
                errors.append(f"{change} has no group {n}")
            elif title and normalize(title) != normalize(target[n]):
                errors.append(f'{change} group {n} is "{target[n]}", not "{title}"')
    return errors


def main(changes: Path = CHANGES) -> int:
    errors = []
    for tasks in sorted(changes.glob("*/tasks.md")):
        for lineno, line in enumerate(tasks.read_text().splitlines(), 1):
            if not line.lstrip().startswith("Requires:"):
                continue
            payload = line.split("Requires:", 1)[1]
            for error in check_payload(payload, lambda change: groups_in(changes, change)):
                errors.append(f"{tasks.relative_to(changes)}:{lineno}: {error}")
    for error in errors:
        print(error)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
