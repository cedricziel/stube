"""Decide whether main needs a new image of the photo worker.

Usage: ml_image.py <commit>, with the output of
`docker buildx imagetools inspect <image>:edge --format '{{json .Image}}'` on stdin, empty when
there is no image. Prints `build=true` or `build=false` for $GITHUB_OUTPUT.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

from pr_jobs import embeds

LABEL = "org.opencontainers.image.revision"


def built_revision(inspected: str) -> str | None:
    """The commit every platform of the image was built from, or None when it cannot be told."""
    try:
        revisions = {image["config"]["Labels"][LABEL] for image in json.loads(inspected).values()}
    except (ValueError, AttributeError, KeyError, TypeError):
        return None
    revision = revisions.pop() if len(revisions) == 1 else None
    return revision if isinstance(revision, str) and re.fullmatch(r"[0-9a-f]{40}", revision) else None


def needs_build(inspected: str, commit: str, root: Path) -> bool:
    """Whether something that goes into the image changed after the commit it was built from."""
    revision = built_revision(inspected)
    if revision is None:
        return True
    diff = subprocess.run(
        ["git", "diff", "--no-renames", "--name-only", "-z", revision, commit, "--"], cwd=root, capture_output=True
    )
    if diff.returncode != 0:
        return True
    return any(embeds(os.fsdecode(path)) for path in diff.stdout.split(b"\0") if path)


if __name__ == "__main__":
    build = needs_build(sys.stdin.read(), sys.argv[1], Path.cwd())
    print("build=" + str(build).lower())
