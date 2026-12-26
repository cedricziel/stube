import importlib.util
import json
import tempfile
import unittest
from pathlib import Path


MODULE_PATH = Path(__file__).with_name("export.py")
SPEC = importlib.util.spec_from_file_location("ml_export", MODULE_PATH)
ml_export = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ml_export)


class ExportConfigTests(unittest.TestCase):
    def test_sources_are_pinned_to_immutable_revisions(self):
        for source in ml_export.SOURCES.values():
            self.assertRegex(source["revision"], r"^[0-9a-f]{40}$")

    def test_export_uses_opset_18_and_int8_text_towers(self):
        self.assertEqual(ml_export.ONNX_OPSET, 18)
        self.assertEqual(ml_export.TEXT_QUANTIZATION, "QInt8")

    def test_requirements_match_exporter_version_pins(self):
        requirements = Path(__file__).with_name("requirements.txt").read_text().splitlines()
        pins = dict(requirement.split("==") for requirement in requirements)

        self.assertEqual(pins, ml_export.VERSIONS)
        self.assertTrue(pins["torch"].endswith("+cpu"))
        self.assertTrue(pins["torchvision"].endswith("+cpu"))

    def test_transformers_has_no_known_model_pin_bypass(self):
        # GHSA-p9cj-vqc4-6qf6: fixed in 5.25.0.
        version = tuple(map(int, ml_export.VERSIONS["transformers"].split(".")))

        self.assertGreaterEqual(version, (5, 25, 0))

    def test_artifact_names_match_catalog_assets(self):
        self.assertEqual(
            set(ml_export.ARTIFACTS),
            {
                "clip-xlmr-b32-visual.onnx",
                "clip-xlmr-b32-textual.onnx",
                "clip-xlmr-b32-tokenizer.json",
                "clip-xlmr-b32-LICENSE",
                "clip-xlmr-b32-NOTICE",
                "siglip2-b16-visual.onnx",
                "siglip2-b16-textual.onnx",
                "siglip2-b16-tokenizer.json",
                "siglip2-b16-LICENSE",
                "siglip2-b16-NOTICE",
            },
        )

    def test_artifact_metadata_records_size_and_sha256(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            artifact = output / "visual.onnx"
            artifact.write_bytes(b"onnx asset")
            (output / ".work").mkdir()

            ml_export.write_metadata(output)

            metadata = json.loads((output / "artifacts.json").read_text())
            self.assertEqual(metadata["opset"], 18)
            self.assertEqual(metadata["text_quantization"], "QInt8")
            self.assertEqual(
                metadata["artifacts"],
                [
                    {
                        "name": "visual.onnx",
                        "size": 10,
                        "sha256": "0d0c897b010606a105e3d0bba0bc3c23116bdf97033154c72924ebc7714363b4",
                    }
                ],
            )


if __name__ == "__main__":
    unittest.main()
