"""Find the published image of the photo worker that a commit on main can use.

Usage: ml_image.py <commit>, with GitHub's list of the successful runs of edge.yml on main, newest
first, on stdin. Prints the commit that the newest one published when nothing that goes into the
image changed since then, and nothing when the image must be built.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

from pr_jobs import embeds


def published_commit(runs: str) -> str | None:
    """The commit in the title that edge.yml gives its runs, or None when it cannot be told."""
    try:
        title = json.loads(runs)["workflow_runs"][0]["display_title"]
        return re.fullmatch(r"edge ([0-9a-f]{40})", title)[1]
    except (ValueError, KeyError, IndexError, TypeError):
        return None


def reusable(runs: str, commit: str, root: Path) -> str | None:
    """The published commit whose image is also the image of `commit`."""
    published = published_commit(runs)
    if published is None:
        return None
    ancestor = subprocess.run(
        ["git", "merge-base", "--is-ancestor", published, commit], cwd=root, capture_output=True
    )
    if ancestor.returncode != 0:
        return None
    diff = subprocess.run(
        ["git", "diff", "--no-renames", "--name-only", "-z", published, commit, "--"], cwd=root, capture_output=True
    )
    if diff.returncode != 0:
        return None
    changed = any(embeds(os.fsdecode(path)) for path in diff.stdout.split(b"\0") if path)
    return None if changed else published


if __name__ == "__main__":
    print(reusable(sys.stdin.read(), sys.argv[1], Path.cwd()) or "")
