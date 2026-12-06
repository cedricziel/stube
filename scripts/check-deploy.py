#!/usr/bin/env python3
"""Checks the deployment inputs (distribution design D2): image pins and runtime packages.

Usage: scripts/check-deploy.py. Exits 1 and prints one line per problem.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")
CLIENT_PACKAGE = "postgresql-client-${PG_MAJOR}"


def logical_lines(text: str) -> list[tuple[int, str]]:
    """Joins backslash continuations; each entry keeps its first line number."""
    lines: list[tuple[int, str]] = []
    start, buffer = 0, ""
    for number, line in enumerate(text.splitlines(), 1):
        if buffer and line.lstrip().startswith("#"):
            continue  # Docker drops comment lines inside a continuation.
        if not buffer:
            start = number
        if line.rstrip().endswith("\\"):
            buffer += line.rstrip()[:-1] + " "
            continue
        lines.append((start, buffer + line))
        buffer = ""
    if buffer:
        lines.append((start, buffer))
    return lines


def declared_packages(path: str, text: str) -> tuple[set[str], list[str]]:
    """Reads `runtime-packages.txt`: `<package>  # <change>: <reason>` per line."""
    packages: set[str] = set()
    errors: list[str] = []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        name, _, comment = line.partition("#")
        name = name.strip()
        if not re.fullmatch(r"[^:\s]+:\s*\S.*", comment.strip()):
            errors.append(f"{path}:{number}: `{name}` needs a trailing `# <change>: <reason>` comment")
        packages.add(name)
    return packages, errors


def installed_packages(line: str) -> list[str]:
    """Package names that an `apt-get install` command line names literally."""
    names: list[str] = []
    for command in re.split(r"&&|;|\|\|?", re.sub(r"\$\([^)]*\)", " ", line)):
        words = command.split()
        tools = [i for i, word in enumerate(words) if word in ("apt-get", "apt")]
        if not tools or "install" not in words[tools[0] :]:
            continue
        for word in words[words.index("install", tools[0]) + 1 :]:
            if not word.startswith("-"):
                names.append(word.split("=", 1)[0])
    return names


def check_image(dockerfile_path: str, dockerfile: str, packages_text: str, versions: dict) -> list[str]:
    """The image rules: digest-pinned `FROM`, declared packages, client major equals database major."""
    errors: list[str] = []
    packages_path = "deploy/image/runtime-packages.txt"
    declared, errors_in_list = declared_packages(packages_path, packages_text)
    errors += errors_in_list
    stages: set[str] = set()
    pg_major: str | None = None
    # Only the last stage ships; build stages may install what they need.
    runtime_installs: list[tuple[int, str]] = []
    for number, line in logical_lines(dockerfile):
        words = line.split()
        if words and words[0].upper() == "FROM":
            args = [word for word in words[1:] if not word.startswith("--")]
            image = args[0]
            if image not in stages and image != "scratch" and not re.search(r"@sha256:[0-9a-f]{64}$", image):
                errors.append(f"{dockerfile_path}:{number}: `FROM {image}` has no sha256 digest")
            if len(args) >= 3 and args[1].upper() == "AS":
                stages.add(args[2])
            runtime_installs = []
            pg_major = None
        if match := re.match(r"\s*ARG\s+PG_MAJOR=(\S+)", line):
            pg_major = match.group(1)
        runtime_installs += [(number, name) for name in installed_packages(line)]
    for number, name in runtime_installs:
        if name != CLIENT_PACKAGE and name not in declared:
            errors.append(f"{dockerfile_path}:{number}: package `{name}` is not listed in {packages_path}")

    database = versions.get("database", {})
    major = str(database.get("major", ""))
    if not DIGEST.match(str(database.get("digest", ""))):
        errors.append("deploy/image/versions.toml: [database] digest must be `sha256:<64 hex>`")
    tag_major = re.search(r"-pg(\d+)(?:-|$)", str(database.get("tag", "")))
    if not tag_major or tag_major.group(1) != major:
        errors.append(f"deploy/image/versions.toml: [database] tag `{database.get('tag')}` does not name major {major}")
    if pg_major != major:
        errors.append(
            f"{dockerfile_path}: PostgreSQL client major `ARG PG_MAJOR={pg_major}` differs from the database major {major}"
        )
    return errors


def check_node_version(dockerfile_path: str, dockerfile: str, nvmrc: str) -> list[str]:
    """The web stage's Node image has the version `.nvmrc` names."""
    wanted = nvmrc.strip()
    return [
        f"{dockerfile_path}:{number}: Node image `{match.group(1)}` differs from .nvmrc `{wanted}`"
        for number, line in logical_lines(dockerfile)
        if (match := re.match(r"\s*FROM\s+(?:--\S+\s+)*node:([^-@\s]+)", line, re.IGNORECASE))
        and match.group(1) != wanted
    ]


def main() -> int:
    import tomllib  # Python 3.11+; imported here so the unit tests run on older interpreters.

    dockerfile = "server/Dockerfile"
    versions = tomllib.loads((ROOT / "deploy/image/versions.toml").read_text())
    errors = check_image(
        dockerfile,
        (ROOT / dockerfile).read_text(),
        (ROOT / "deploy/image/runtime-packages.txt").read_text(),
        versions,
    )
    errors += check_node_version(dockerfile, (ROOT / dockerfile).read_text(), (ROOT / ".nvmrc").read_text())
    for error in errors:
        print(error, file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
