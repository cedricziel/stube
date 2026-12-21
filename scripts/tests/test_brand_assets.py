import hashlib
import json
import re
import shutil
import tempfile
import unittest
from pathlib import Path
from typing import Any, Callable

from scripts.brand_assets import ApprovalError, require_approved_brand_assets
from scripts.brand_export import (
    PHOTOS_SOURCE,
    STUBE_SOURCE,
    export_approved,
    stale_files,
)

REPOSITORY = Path(__file__).resolve().parents[2]


class BrandAssetApprovalTest(unittest.TestCase):
    def test_exports_require_approved_small_and_monochrome_review(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            root = Path(temporary_directory)
            products = {
                "stube": {
                    "source": "docs/design/stube-mark-candidate.svg",
                    "source_bytes": b"<svg>stube</svg>",
                },
                "photos": {
                    "source": "docs/design/photos-mark-candidate.svg",
                    "source_bytes": b"<svg>photos</svg>",
                },
            }
            record_path = root / "docs/design/brand-asset-approval.json"

            def digest(content: bytes) -> str:
                return hashlib.sha256(content).hexdigest()

            def write_record(record: dict[str, Any]) -> None:
                record_path.write_text(json.dumps(record), encoding="utf-8")

            def approved_fixture() -> tuple[dict[str, Any], dict[str, bytes]]:
                record: dict[str, Any] = {"schema_version": 1, "sources": {}}
                evidence_bytes: dict[str, bytes] = {}
                for product, details in products.items():
                    source_path = details["source"]
                    source_bytes = details["source_bytes"]
                    source_file = root / source_path
                    source_file.parent.mkdir(parents=True, exist_ok=True)
                    source_file.write_bytes(source_bytes)
                    reviews = {}
                    for review_name in ("small_size", "monochrome"):
                        evidence_path = f"docs/design/reviews/{product}-{review_name}.txt"
                        content = f"Synthetic {product} {review_name} evidence".encode()
                        evidence_file = root / evidence_path
                        evidence_file.parent.mkdir(parents=True, exist_ok=True)
                        evidence_file.write_bytes(content)
                        evidence_bytes[evidence_path] = content
                        reviews[review_name] = {
                            "status": "approved",
                            "reviewer": "Synthetic unit test reviewer",
                            "reviewed_at": "2026-01-01",
                            "evidence": {"path": evidence_path, "sha256": digest(content)},
                        }
                    record["sources"][source_path] = {
                        "sha256": digest(source_bytes),
                        "reviews": reviews,
                    }
                write_record(record)
                return record, evidence_bytes

            def assert_rejected(
                reason: str,
                mutate: Callable[[dict[str, Any], dict[str, bytes]], None],
            ) -> None:
                record, evidence_bytes = approved_fixture()
                require_approved_brand_assets(root)
                mutate(record, evidence_bytes)
                if record_path.exists():
                    write_record(record)
                with self.assertRaisesRegex(ApprovalError, re.escape(reason)):
                    require_approved_brand_assets(root)

            assert_rejected(
                "cannot read approval record",
                lambda _record, _evidence: record_path.unlink(),
            )

            for product, details in products.items():
                source_path = details["source"]
                source = root / source_path

                assert_rejected(
                    f"required file is missing or not a regular file: {source_path}",
                    lambda _record, _evidence: source.unlink(),
                )
                assert_rejected(
                    f"{source_path}: source bytes do not match the approval record",
                    lambda _record, _evidence: source.write_bytes(b"altered master"),
                )
                assert_rejected(
                    "approval record must cover exactly both canonical brand sources",
                    lambda record, _evidence: record["sources"].pop(source_path),
                )

                for review_name in ("small_size", "monochrome"):
                    reason_prefix = f"{source_path}: {review_name}"

                    def remove_review(
                        record: dict[str, Any], _evidence: dict[str, bytes]
                    ) -> None:
                        record["sources"][source_path]["reviews"].pop(review_name)

                    assert_rejected(
                        f"{source_path}: approval must cover small-size and monochrome reviews",
                        remove_review,
                    )

                    def pend_review(
                        record: dict[str, Any], _evidence: dict[str, bytes]
                    ) -> None:
                        record["sources"][source_path]["reviews"][review_name][
                            "status"
                        ] = "pending"

                    assert_rejected(f"{reason_prefix} review is not approved", pend_review)

                    def remove_evidence_record(
                        record: dict[str, Any], _evidence: dict[str, bytes]
                    ) -> None:
                        record["sources"][source_path]["reviews"][review_name][
                            "evidence"
                        ] = None

                    assert_rejected(
                        f"{reason_prefix} approval must include evidence", remove_evidence_record
                    )

                    evidence_path = f"docs/design/reviews/{product}-{review_name}.txt"
                    evidence_file = root / evidence_path

                    def alter_evidence(
                        _record: dict[str, Any], _evidence: dict[str, bytes]
                    ) -> None:
                        evidence_file.write_bytes(b"altered evidence")

                    assert_rejected(
                        f"{reason_prefix} evidence bytes do not match the approval record",
                        alter_evidence,
                    )

                    def remove_evidence_file(
                        _record: dict[str, Any], _evidence: dict[str, bytes]
                    ) -> None:
                        evidence_file.unlink()

                    assert_rejected(
                        f"review evidence is missing or outside the repository: {evidence_path}",
                        remove_evidence_file,
                    )


class BrandExportTest(unittest.TestCase):
    def test_committed_sources_and_reviews_are_approved_for_these_bytes(self) -> None:
        require_approved_brand_assets(REPOSITORY)

    def test_generated_assets_match_pinned_regeneration(self) -> None:
        self.assertEqual(stale_files(REPOSITORY), [])

    def test_export_without_approval_opens_no_output_path(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            root = Path(temporary_directory)
            for source in (PHOTOS_SOURCE, STUBE_SOURCE):
                (root / source).parent.mkdir(parents=True, exist_ok=True)
                (root / source).write_bytes((REPOSITORY / source).read_bytes())
            shutil.copytree(REPOSITORY / "docs/design/reviews", root / "docs/design/reviews")
            record = json.loads(
                (REPOSITORY / "docs/design/brand-asset-approval.json").read_text(encoding="utf-8")
            )
            record["sources"][PHOTOS_SOURCE.as_posix()]["reviews"]["monochrome"]["status"] = "pending"
            (root / "docs/design/brand-asset-approval.json").write_text(
                json.dumps(record), encoding="utf-8"
            )
            before = sorted(path for path in root.rglob("*"))

            with self.assertRaisesRegex(ApprovalError, "monochrome review is not approved"):
                export_approved(root)

            self.assertEqual(sorted(path for path in root.rglob("*")), before)
            self.assertFalse((root / "clients").exists())

    def test_an_edited_source_is_no_longer_the_approved_one(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            root = Path(temporary_directory)
            for source in (PHOTOS_SOURCE, STUBE_SOURCE):
                (root / source).parent.mkdir(parents=True, exist_ok=True)
                (root / source).write_bytes((REPOSITORY / source).read_bytes())
            shutil.copytree(REPOSITORY / "docs/design/reviews", root / "docs/design/reviews")
            shutil.copy(
                REPOSITORY / "docs/design/brand-asset-approval.json",
                root / "docs/design/brand-asset-approval.json",
            )
            require_approved_brand_assets(root)
            edited = (root / PHOTOS_SOURCE).read_text(encoding="utf-8").replace("#f0c171", "#f0c172")
            (root / PHOTOS_SOURCE).write_text(edited, encoding="utf-8")

            with self.assertRaisesRegex(ApprovalError, "source bytes do not match"):
                export_approved(root)

            self.assertFalse((root / "clients").exists())


if __name__ == "__main__":
    unittest.main()
