#!/usr/bin/env python3
"""Provenance of the search latency gate (task 2.7 of `search-ranked-refill`).

The gate measures a candidate against a baseline. This script makes the two sides checkable:

* `manifest`: a candidate manifest names exactly two commits, `main_sha` and `stack_tip_sha`,
  and nothing else. It never names the candidate itself, so it cannot be self-referential.
* `candidate`: builds the candidate in a worktree that sits at `main_sha` by merging
  `stack_tip_sha`, then verifies that HEAD's parents are exactly those two commits, in order,
  and that `main` has not moved since the manifest was written.
* `support-hash`: the content hash of every test-support source compiled into the benchmark
  binary, computed over worktree content (tracked, untracked, not ignored), so equal content
  gives equal hashes on both builds.
* `compare`: any difference between the two builds' recorded inputs is a refusal.

Every refusal exits 1 with one line on stderr; nothing here prints a secret.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HARNESS = "server/crates/stube/tests/search_latency.rs"
SUPPORT_CRATES = ("stube-testkit", "stube-db", "stube-identity", "stube-blobs")
SHA = re.compile(r"[0-9a-f]{40}")
PATH_ATTRIBUTE = re.compile(r'^\s*#\[path\s*=\s*"([^"]+)"\]', re.MULTILINE)
IDENTITY = ("-c", "user.name=search-latency", "-c", "user.email=search-latency@invalid")


class Refused(Exception):
    """A check failed; the message says which and never carries a secret."""


def git(root: Path, *args: str, stdin: str | None = None) -> str:
    result = subprocess.run(
        ["git", *args],
        cwd=root,
        input=stdin,
        capture_output=True,
        text=True,
        env={**os.environ, "GIT_TERMINAL_PROMPT": "0"},
    )
    if result.returncode != 0:
        raise Refused(f"git {args[0]} failed: {result.stderr.strip().splitlines()[-1:]}")
    return result.stdout


def check_sha(name: str, value: object) -> str:
    if not isinstance(value, str) or not SHA.fullmatch(value) or set(value) == {"0"}:
        raise Refused(f"{name} is not a 40-digit lowercase hex commit id")
    return value


def parse_manifest(text: str) -> tuple[str, str]:
    """The main and stack-tip commits a candidate manifest names; nothing else is allowed."""
    try:
        manifest = json.loads(text)
    except json.JSONDecodeError:
        raise Refused("the candidate manifest is not JSON") from None
    if not isinstance(manifest, dict) or set(manifest) != {"main_sha", "stack_tip_sha"}:
        raise Refused("the candidate manifest names exactly main_sha and stack_tip_sha")
    main = check_sha("main_sha", manifest["main_sha"])
    tip = check_sha("stack_tip_sha", manifest["stack_tip_sha"])
    if main == tip:
        raise Refused("main_sha and stack_tip_sha are the same commit")
    return main, tip


def verify_parents(root: Path, main: str, tip: str) -> None:
    """HEAD must be a merge whose parents are exactly `main` and `tip`, in that order."""
    fields = git(root, "rev-list", "--parents", "-n1", "HEAD").split()
    if fields[1:] != [main, tip]:
        raise Refused("HEAD's parents are not exactly the manifest's main and stack tip")


def make_candidate(root: Path, main: str, tip: str, current_main: str) -> tuple[str, str]:
    """Merges `tip` into the worktree at `main`; returns the candidate's commit and tree."""
    if current_main != main:
        raise Refused("main moved since the manifest was written")
    if git(root, "rev-parse", "HEAD").strip() != main:
        raise Refused("the worktree is not at the manifest's main")
    if git(root, "status", "--porcelain").strip():
        raise Refused("the worktree is not clean")
    try:
        git(root, "cat-file", "-e", f"{tip}^{{commit}}")
    except Refused:
        raise Refused("the stack tip is not fetched") from None
    try:
        git(root, *IDENTITY, "merge", "--no-ff", "--no-edit", "-m", "search latency candidate", tip)
    except Refused:
        subprocess.run(["git", "merge", "--abort"], cwd=root, capture_output=True)
        raise Refused("the stack tip does not merge onto main") from None
    verify_parents(root, main, tip)
    return git(root, "rev-parse", "HEAD").strip(), git(root, "rev-parse", "HEAD^{tree}").strip()


def compiled_sources(root: Path, entry: str) -> list[str]:
    """`entry` and every file it pulls in through `#[path = "..."]`, repo-relative and sorted."""
    seen: set[str] = set()
    pending = [entry]
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        file = root / current
        if not file.is_file():
            raise Refused(f"{current} is not a file")
        seen.add(current)
        for attribute in PATH_ATTRIBUTE.findall(file.read_text()):
            pending.append(os.path.normpath(os.path.join(os.path.dirname(current), attribute)))
    return sorted(seen)


def support_hash(root: Path, entries: list[str]) -> str:
    """Hash of the `<blob> <path>` manifest of every listed file and directory's files."""
    paths: set[str] = set()
    for entry in entries:
        listed = git(
            root, "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", entry
        )
        files = [path for path in listed.split("\0") if path]
        if not files:
            raise Refused(f"{entry} lists no files")
        paths.update(files)
    ordered = sorted(paths)
    blobs = git(root, "hash-object", "--stdin-paths", stdin="".join(f"{p}\n" for p in ordered))
    manifest = "".join(f"{blob} {path}\n" for blob, path in zip(blobs.split(), ordered))
    return git(root, "hash-object", "--stdin", stdin=manifest).strip()


def support_entries(root: Path) -> list[str]:
    entries = compiled_sources(root, HARNESS)
    for crate in SUPPORT_CRATES:
        entries += [f"server/crates/{crate}/src", f"server/crates/{crate}/Cargo.toml"]
    return entries


def compare_builds(baseline: dict, candidate: dict) -> None:
    """Every recorded input must be present and equal on both builds."""
    for key in sorted(set(baseline) | set(candidate)):
        if key not in baseline or key not in candidate or baseline[key] != candidate[key]:
            raise Refused(f"{key} differs between the baseline and the candidate")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    manifest = commands.add_parser("manifest", help="validate a candidate manifest")
    manifest.add_argument("file", type=Path)
    candidate = commands.add_parser("candidate", help="merge the stack tip onto main and verify")
    candidate.add_argument("--manifest", type=Path, required=True)
    candidate.add_argument("--current-main", required=True)
    candidate.add_argument("--root", type=Path, default=Path.cwd())
    support = commands.add_parser("support-hash", help="hash the compiled test-support sources")
    support.add_argument("--root", type=Path, default=Path.cwd())
    compare = commands.add_parser("compare", help="refuse any difference between two input files")
    compare.add_argument("baseline", type=Path)
    compare.add_argument("candidate", type=Path)
    args = parser.parse_args(argv)
    try:
        if args.command == "manifest":
            main_sha, tip = parse_manifest(args.file.read_text())
            print(f"main_sha={main_sha} stack_tip_sha={tip}")
        elif args.command == "candidate":
            main_sha, tip = parse_manifest(args.manifest.read_text())
            check_sha("--current-main", args.current_main)
            head, tree = make_candidate(args.root, main_sha, tip, args.current_main)
            print(f"candidate={head} tree={tree} parents={main_sha},{tip}")
        elif args.command == "support-hash":
            print(support_hash(args.root, support_entries(args.root)))
        else:
            compare_builds(json.loads(args.baseline.read_text()), json.loads(args.candidate.read_text()))
            print("the builds record identical inputs")
    except Refused as refusal:
        print(f"refused: {refusal}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
