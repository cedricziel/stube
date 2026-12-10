import importlib.util
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "check_client_boundaries", Path(__file__).parents[1] / "check-client-boundaries.py"
)
CHECKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECKER)


class ClientBoundaryTests(unittest.TestCase):
    def test_allowed_dart_dependency_is_accepted(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "pubspec.yaml").write_text("name: stube_core\ndependencies:\n  stube_api: ^0.1.0\n")
            self.assertEqual(CHECKER.dart_errors({"stube_core": root, "stube_api": root}), [])

    def test_forbidden_dart_dependency_is_reported(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "pubspec.yaml").write_text("name: stube_core\ndependencies:\n  photos: ^0.1.0\n")
            self.assertTrue(CHECKER.dart_errors({"stube_core": root, "photos": root}))

    def test_allowed_web_dependency_is_accepted(self):
        self.assertIn("@stube/ui", CHECKER.WEB_ALLOWED["@stube/files-web"])
        self.assertIn("@stube/ui", CHECKER.WEB_ALLOWED["@stube/photos-web"])

    def test_module_web_cannot_depend_on_another_module(self):
        self.assertNotIn("@stube/files-web", CHECKER.WEB_ALLOWED["@stube/photos-web"])


if __name__ == "__main__":
    unittest.main()
