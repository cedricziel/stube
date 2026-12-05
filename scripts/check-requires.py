#!/usr/bin/env python3
"""Check that every `Requires:` line in OpenSpec tasks.md files points at a real task group.

A reference looks like `<change> group <n> ("<title>")`; several may share one line.
The title is optional, but when present it must match the target group's heading.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

CHANGES = Path(__file__).resolve().parent.parent / "openspec" / "changes"
HEADING = re.compile(r"^##\s+(\d+)\.\s+(.+?)\s*$")
REFERENCE = re.compile(
    r"\b([a-z][a-z0-9-]*)\s+groups?\s+([\d,\s–-]+?)"
    r"(?:\s*\((?:\s*[\"“]([^\"”]+)[\"”][^)]*|([^)]*))\))?"
    r"(?=[;,.]|\s+and\b|\s*$)"
)


def groups_of(change: str) -> dict[int, str] | None:
    tasks = CHANGES / change / "tasks.md"
    if not tasks.is_file():
        archived = sorted((CHANGES / "archive").glob(f"*-{change}/tasks.md"))
        if not archived:
            return None
        tasks = archived[-1]
    found = {}
    for line in tasks.read_text().splitlines():
        if m := HEADING.match(line):
            found[int(m.group(1))] = m.group(2)
    return found


def numbers(spec: str) -> list[int]:
    result = []
    for part in re.split(r"[,\s]+", spec.strip()):
        if not part:
            continue
        if m := re.fullmatch(r"(\d+)[–-](\d+)", part):
            result.extend(range(int(m.group(1)), int(m.group(2)) + 1))
        elif part.isdigit():
            result.append(int(part))
    return result


def normalize(title: str) -> str:
    return re.sub(r"\W+", " ", title).strip().lower()


def main() -> int:
    errors = []
    for tasks in sorted(CHANGES.glob("*/tasks.md")):
        for lineno, line in enumerate(tasks.read_text().splitlines(), 1):
            if not line.lstrip().startswith("Requires:"):
                continue
            refs = list(REFERENCE.finditer(line.split("Requires:", 1)[1]))
            if not refs:
                errors.append(f"{tasks.relative_to(CHANGES)}:{lineno}: unparseable Requires line")
            for ref in refs:
                change, spec = ref.group(1), ref.group(2)
                title = ref.group(3) or ref.group(4)
                target = groups_of(change)
                if target is None:
                    # The referenced change may not exist yet in this branch of a stack.
                    print(f"note: {tasks.relative_to(CHANGES)}:{lineno}: `{change}` not present, skipped", file=sys.stderr)
                    continue
                for n in numbers(spec):
                    if n not in target:
                        errors.append(f"{tasks.relative_to(CHANGES)}:{lineno}: {change} has no group {n}")
                    elif title and len(numbers(spec)) == 1 and normalize(title) not in normalize(target[n]):
                        errors.append(
                            f"{tasks.relative_to(CHANGES)}:{lineno}: {change} group {n} is "
                            f'"{target[n]}", not "{title}"'
                        )
    for error in errors:
        print(error)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
