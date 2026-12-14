import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from scripts.brand_assets import ApprovalError, require_approved_brand_assets


class BrandAssetApprovalTest(unittest.TestCase):
    def test_exports_require_approved_small_and_monochrome_review(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_directory:
            root = Path(temporary_directory)
            sources = {
                "docs/design/stube-mark.svg": b"<svg>stube</svg>",
                "docs/design/photos-mark-candidate.svg": b"<svg>photos</svg>",
            }
            evidence = {
                "docs/design/reviews/stube-small.svg": b"small stube review",
                "docs/design/reviews/stube-monochrome.svg": b"mono stube review",
                "docs/design/reviews/photos-small.svg": b"small photos review",
                "docs/design/reviews/photos-monochrome.svg": b"mono photos review",
            }
            for relative_path, content in {**sources, **evidence}.items():
                path = root / relative_path
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(content)

            def digest(content: bytes) -> str:
                return hashlib.sha256(content).hexdigest()

            record = {
                "schema_version": 1,
                "sources": {
                    source_path: {
                        "sha256": digest(content),
                        "reviews": {
                            review_name: {
                                "status": "approved",
                                "reviewer": "Synthetic unit test reviewer",
                                "reviewed_at": "2026-01-01",
                                "evidence": {
                                    "path": evidence_path,
                                    "sha256": digest(evidence[evidence_path]),
                                },
                            }
                            for review_name, evidence_path in (
                                ("small_size", f"docs/design/reviews/{'stube' if 'stube' in source_path else 'photos'}-small.svg"),
                                ("monochrome", f"docs/design/reviews/{'stube' if 'stube' in source_path else 'photos'}-monochrome.svg"),
                            )
                        },
                    }
                    for source_path, content in sources.items()
                },
            }
            record_path = root / "docs/design/brand-asset-approval.json"

            def write_record() -> None:
                record_path.write_text(json.dumps(record), encoding="utf-8")

            def assert_rejected() -> None:
                with self.assertRaises(ApprovalError):
                    require_approved_brand_assets(root)

            write_record()
            require_approved_brand_assets(root)

            for source_path in sources:
                record["sources"][source_path]["reviews"]["small_size"]["status"] = "pending"
                write_record()
                assert_rejected()
                record["sources"][source_path]["reviews"]["small_size"]["status"] = "approved"

                record["sources"][source_path]["reviews"]["monochrome"]["status"] = "pending"
                write_record()
                assert_rejected()
                record["sources"][source_path]["reviews"]["monochrome"]["status"] = "approved"

                original_source = (root / source_path).read_bytes()
                (root / source_path).write_bytes(original_source + b" altered")
                write_record()
                assert_rejected()
                (root / source_path).write_bytes(original_source)

            original_evidence = evidence["docs/design/reviews/stube-small.svg"]
            (root / "docs/design/reviews/stube-small.svg").write_bytes(b"altered evidence")
            assert_rejected()
            (root / "docs/design/reviews/stube-small.svg").unlink()
            assert_rejected()
            (root / "docs/design/reviews/stube-small.svg").write_bytes(original_evidence)

            (root / "docs/design/photos-mark-candidate.svg").unlink()
            assert_rejected()


if __name__ == "__main__":
    unittest.main()
