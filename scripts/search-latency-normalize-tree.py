#!/usr/bin/env python3
"""Normalizes `cargo tree` output so the same tree gives the same text in any checkout.

`cargo tree` prints the absolute path of every workspace crate, `name v1.0.0 (/abs/path)`.
Those paths differ between two checkouts of identical content, so a hash of the raw output
would never match. Only the checkout root is replaced, by `<WORKSPACE>`, and only where it is a
whole path prefix: `/tmp/a` is replaced in `/tmp/a/crates/x` but not in `/tmp/ab/crates/y` or
`/opt/tmp/a`. Everything else, feature names included, stays readable.

usage: search-latency-normalize-tree.py ROOT [ROOT...] < cargo-tree-output > normalized
"""

from __future__ import annotations

import re
import sys

TOKEN = "<WORKSPACE>"


def normalize(text: str, roots: list[str]) -> str:
    for root in sorted({root.rstrip("/") for root in roots if root.rstrip("/")}, key=len, reverse=True):
        text = re.sub(r"(?<![\w./-])" + re.escape(root) + r"(?=[/)\s]|$)", TOKEN, text, flags=re.MULTILINE)
    return text


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("usage: search-latency-normalize-tree.py ROOT [ROOT...]")
    sys.stdout.write(normalize(sys.stdin.read(), sys.argv[1:]))
