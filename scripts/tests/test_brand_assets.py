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
from scripts.brand_raster import Canvas, SvgError, decode_png, parse_path, parse_svg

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


SQUARE_OUTER = "M0 0H20V20H0z"
SQUARE_INNER_SAME_WAY = "M5 5H15V15H5z"
SQUARE_INNER_OPPOSITE = "M5 5V15H15V5z"


def _alpha_at(canvas: Canvas, x: int, y: int) -> int:
    return canvas.rows[y][x * 4 + 3]


class BrandRasterTest(unittest.TestCase):
    def test_a_negative_arc_radius_is_its_absolute_value(self) -> None:
        # The chord is 10 long, so a radius of 8 bows less than a half circle; a negative radius
        # must not be mistaken for "too small" and enlarged to the half circle of radius 5.
        positive = parse_path("M10 0a8 8 0 0 1 0 10")
        negative = parse_path("M10 0a-8 -8 0 0 1 0 10")
        self.assertEqual(positive, negative)
        half_circle = parse_path("M10 0a5 5 0 0 1 0 10")
        self.assertNotEqual(negative, half_circle)

    def test_a_zero_radius_arc_is_a_straight_line(self) -> None:
        for data in ("M0 0a0 5 0 0 1 10 10", "M0 0a5 0 0 0 1 10 10", "M0 0A0 0 0 1 0 10 10"):
            self.assertEqual(parse_path(data), ([(0.0, 0.0), (10.0, 10.0)],), data)

    def test_a_too_small_radius_is_still_enlarged_to_reach_the_end(self) -> None:
        (polygon,) = parse_path("M0 0a1 1 0 0 1 10 0")
        self.assertAlmostEqual(polygon[-1][0], 10.0)
        self.assertAlmostEqual(polygon[-1][1], 0.0)
        self.assertAlmostEqual(max(abs(y) for _, y in polygon), 5.0, places=1)

    def test_path_data_outside_the_supported_commands_is_rejected(self) -> None:
        for data in (
            "M0 0C1 1 2 2 3 3",
            "M0 0L10 10 Q5 5 0 0z",
            "M0 0 L1 1 #",
            "M0 0 L1 1 z foo",
            "M0 0 L1",
            "M0 0 L",
            "10 10 L5 5",
        ):
            with self.assertRaises(SvgError, msg=data):
                parse_path(data)

    def test_the_supported_commands_with_separators_still_parse(self) -> None:
        polygons = parse_path("M 1,2 l 3,0 h2 v-3 L0 0 Z")
        self.assertEqual(len(polygons), 1)
        self.assertEqual(polygons[0][0], (1.0, 2.0))

    def test_nonzero_and_even_odd_fills_differ_where_subpaths_overlap(self) -> None:
        cases = (
            # (subpaths, even-odd hole at the centre, nonzero hole at the centre)
            (SQUARE_OUTER + SQUARE_INNER_SAME_WAY, True, False),
            (SQUARE_OUTER + SQUARE_INNER_OPPOSITE, True, True),
        )
        for data, evenodd_hole, nonzero_hole in cases:
            polygons = parse_path(data)
            for evenodd, hole in ((True, evenodd_hole), (False, nonzero_hole)):
                canvas = Canvas(20, 20)
                canvas.paint(polygons, (255, 0, 0), 1.0, 0.0, 0.0, evenodd=evenodd)
                self.assertEqual(_alpha_at(canvas, 10, 10), 0 if hole else 255, (data, evenodd))
                self.assertEqual(_alpha_at(canvas, 2, 10), 255, "the ring is painted")

    def test_the_fill_rule_attribute_reaches_the_layer_and_defaults_to_nonzero(self) -> None:
        def layer(attribute: str) -> bool:
            svg = (
                '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">'
                f'<path id="a" d="{SQUARE_OUTER}" fill="#112233"{attribute}/></svg>'
            )
            return parse_svg(svg).layers[0].evenodd

        self.assertFalse(layer(""))
        self.assertFalse(layer(' fill-rule="nonzero"'))
        self.assertTrue(layer(' fill-rule="evenodd"'))
        with self.assertRaises(SvgError):
            layer(' fill-rule="inherit"')

    def test_the_committed_marks_render_the_same_under_either_rule(self) -> None:
        # Each committed path is a single outline, so honouring the declared (default nonzero)
        # rule must not move a pixel of the approved artwork.
        for source in (STUBE_SOURCE, PHOTOS_SOURCE):
            mark = parse_svg((REPOSITORY / source).read_text(encoding="utf-8"))
            for layer in mark.layers:
                nonzero, evenodd = Canvas(64, 64), Canvas(64, 64)
                nonzero.paint(layer.polygons, layer.fill, 1.0, 0.0, 0.0)
                evenodd.paint(layer.polygons, layer.fill, 1.0, 0.0, 0.0, evenodd=True)
                self.assertEqual(nonzero.rows, evenodd.rows, f"{source} {layer.ident}")

    def test_a_png_with_an_unsupported_ihdr_method_is_rejected_before_decoding(self) -> None:
        canvas = Canvas(2, 2)
        canvas.fill((1, 2, 3))
        good = canvas.to_rgba().encode()
        self.assertEqual(decode_png(good).width, 2)
        # IHDR body starts at byte 16: width, height, depth, colour type, then the three methods.
        for name, offset in (("compression", 26), ("filter", 27), ("interlace", 28)):
            bad = bytearray(good)
            bad[offset] = 1
            with self.assertRaisesRegex(ValueError, "compression, filter or interlace", msg=name):
                decode_png(bytes(bad))
