#!/usr/bin/env python3
"""Validate byte-bound design approvals before a brand asset exporter runs."""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path
from typing import Any


APPROVAL_RECORD = Path("docs/design/brand-asset-approval.json")
SOURCE_PATHS = (
    Path("docs/design/stube-mark-candidate.svg"),
    Path("docs/design/photos-mark-candidate.svg"),
)
REVIEW_NAMES = ("small_size", "monochrome")
SHA256_PATTERN = re.compile(r"[0-9a-f]{64}")


class ApprovalError(ValueError):
    """The brand sources lack current, complete design approval."""


def _read_json(path: Path) -> dict[str, Any]:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError) as error:
        raise ApprovalError(f"cannot read approval record {path}") from error
    if not isinstance(value, dict):
        raise ApprovalError("approval record must be a JSON object")
    return value


def _sha256(root: Path, relative_path: Path) -> str:
    path = root / relative_path
    if path.is_symlink() or not path.is_file():
        raise ApprovalError(f"required file is missing or not a regular file: {relative_path}")
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _evidence_path(root: Path, value: Any) -> Path:
    if not isinstance(value, str) or not value:
        raise ApprovalError("approved reviews must name evidence files")
    relative_path = Path(value)
    if relative_path.is_absolute() or ".." in relative_path.parts:
        raise ApprovalError("review evidence path must stay inside the repository")
    candidate = root / relative_path
    try:
        candidate.resolve(strict=True).relative_to(root.resolve(strict=True))
    except (OSError, ValueError) as error:
        raise ApprovalError(f"review evidence is missing or outside the repository: {value}") from error
    if candidate.is_symlink() or not candidate.is_file():
        raise ApprovalError(f"review evidence is missing or not a regular file: {value}")
    return relative_path


def _validate_review(root: Path, source: Path, review_name: str, review: Any) -> None:
    if not isinstance(review, dict) or review.get("status") != "approved":
        raise ApprovalError(f"{source}: {review_name} review is not approved")
    reviewer = review.get("reviewer")
    reviewed_at = review.get("reviewed_at")
    if not isinstance(reviewer, str) or not reviewer.strip():
        raise ApprovalError(f"{source}: {review_name} approval must name a reviewer")
    if not isinstance(reviewed_at, str) or not reviewed_at.strip():
        raise ApprovalError(f"{source}: {review_name} approval must include a review date")

    evidence = review.get("evidence")
    if not isinstance(evidence, dict):
        raise ApprovalError(f"{source}: {review_name} approval must include evidence")
    evidence_path = _evidence_path(root, evidence.get("path"))
    expected_hash = evidence.get("sha256")
    if not isinstance(expected_hash, str) or not SHA256_PATTERN.fullmatch(expected_hash):
        raise ApprovalError(f"{source}: {review_name} evidence needs a lowercase SHA-256 digest")
    if _sha256(root, evidence_path) != expected_hash:
        raise ApprovalError(f"{source}: {review_name} evidence bytes do not match the approval record")


def require_approved_brand_assets(repository_root: Path) -> None:
    """Raise ApprovalError unless both masters and both reviews are current."""
    root = repository_root.resolve(strict=True)
    record = _read_json(root / APPROVAL_RECORD)
    if record.get("schema_version") != 1:
        raise ApprovalError("unsupported brand approval record schema")

    sources = record.get("sources")
    expected_sources = {source.as_posix() for source in SOURCE_PATHS}
    if not isinstance(sources, dict) or set(sources) != expected_sources:
        raise ApprovalError("approval record must cover exactly both canonical brand sources")

    for source in SOURCE_PATHS:
        source_key = source.as_posix()
        entry = sources[source_key]
        if not isinstance(entry, dict):
            raise ApprovalError(f"{source}: missing source approval entry")
        expected_hash = entry.get("sha256")
        if not isinstance(expected_hash, str) or not SHA256_PATTERN.fullmatch(expected_hash):
            raise ApprovalError(f"{source}: source needs a lowercase SHA-256 digest")
        if _sha256(root, source) != expected_hash:
            raise ApprovalError(f"{source}: source bytes do not match the approval record")

        reviews = entry.get("reviews")
        if not isinstance(reviews, dict) or set(reviews) != set(REVIEW_NAMES):
            raise ApprovalError(f"{source}: approval must cover small-size and monochrome reviews")
        for review_name in REVIEW_NAMES:
            _validate_review(root, source, review_name, reviews[review_name])


def main() -> int:
    try:
        require_approved_brand_assets(Path(__file__).resolve().parents[1])
    except ApprovalError as error:
        print(f"Brand export blocked: {error}", file=sys.stderr)
        return 1
    print("Brand source approvals are current.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
