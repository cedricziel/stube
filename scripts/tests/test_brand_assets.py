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
            products = {
                "stube": {
                    "source": "docs/design/stube-mark.svg",
                    "source_bytes": b"<svg>stube</svg>",
                },
                "photos": {
                    "source": "docs/design/photos-mark-candidate.svg",
                    "source_bytes": b"<svg>photos</svg>",
                },
            }
            record_path = root / "docs/design/brand-asset-approval.json"
            evidence_bytes: dict[str, bytes] = {}

            def digest(content: bytes) -> str:
                return hashlib.sha256(content).hexdigest()

            record: dict[str, object] = {"schema_version": 1, "sources": {}}
            source_records = record["sources"]
            assert isinstance(source_records, dict)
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
                source_records[source_path] = {"sha256": digest(source_bytes), "reviews": reviews}

            def write_record() -> None:
                record_path.write_text(json.dumps(record), encoding="utf-8")

            def assert_rejected() -> None:
                with self.assertRaises(ApprovalError):
                    require_approved_brand_assets(root)

            write_record()
            require_approved_brand_assets(root)

            record_path.unlink()
            assert_rejected()
            write_record()

            for product, details in products.items():
                source_path = details["source"]
                product_record = source_records[source_path]
                reviews = product_record["reviews"]

                source_file = root / source_path
                source_file.unlink()
                assert_rejected()
                source_file.write_bytes(details["source_bytes"])

                source_record = source_records.pop(source_path)
                write_record()
                assert_rejected()
                source_records[source_path] = source_record

                for review_name in ("small_size", "monochrome"):
                    review_record = reviews.pop(review_name)
                    write_record()
                    assert_rejected()
                    reviews[review_name] = review_record

                    review_record["status"] = "pending"
                    write_record()
                    assert_rejected()
                    review_record["status"] = "approved"

                original_source = source_file.read_bytes()
                source_file.write_bytes(original_source + b" altered")
                assert_rejected()
                source_file.write_bytes(original_source)

            for product in products:
                evidence_path = f"docs/design/reviews/{product}-small_size.txt"
                evidence_file = root / evidence_path
                evidence_file.write_bytes(b"altered evidence")
                assert_rejected()
                evidence_file.unlink()
                assert_rejected()
                evidence_file.write_bytes(evidence_bytes[evidence_path])


if __name__ == "__main__":
    unittest.main()
