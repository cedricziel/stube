import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "check_client_boundaries", Path(__file__).parents[1] / "check-client-boundaries.py"
)
CHECKER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECKER)


class ClientBoundaryTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.dart_core = self.root / "dart" / "core"
        self.dart_api = self.root / "dart" / "api"
        self.dart_photos = self.root / "dart" / "photos"
        self.dart_core.mkdir(parents=True)
        self.dart_api.mkdir(parents=True)
        self.dart_photos.mkdir()
        (self.dart_core / "lib").mkdir()
        (self.dart_core / "test").mkdir()
        (self.dart_api / "lib").mkdir()
        (self.dart_photos / "lib").mkdir()
        (self.dart_core / "pubspec.yaml").write_text(
            'name: "stube_core"\ndependencies: # runtime deps\n  stube_api: ^0.1.0\n'
        )
        (self.dart_api / "pubspec.yaml").write_text("name: stube_api\n")
        (self.dart_photos / "pubspec.yaml").write_text("name: photos\n")
        self.dart_packages = {
            "stube_core": self.dart_core,
            "stube_api": self.dart_api,
            "photos": self.dart_photos,
        }

    def tearDown(self):
        self.temp.cleanup()

    def test_allowed_dart_import_and_manifest_dependency_pass(self):
        (self.dart_core / "lib" / "core.dart").write_text(
            "import 'package:stube_api/api.dart';\n"
        )
        self.assertEqual(CHECKER.dart_errors(self.dart_packages), [])

    def test_forbidden_dart_import_is_reported(self):
        (self.dart_core / "lib" / "core.dart").write_text(
            "import 'package:photos/photos.dart';\n"
        )
        self.assertTrue(CHECKER.dart_errors(self.dart_packages))

    def test_stube_ui_may_import_stube_core_but_not_the_reverse(self):
        ui = self.root / "dart" / "ui"
        (ui / "lib").mkdir(parents=True)
        (ui / "pubspec.yaml").write_text(
            "name: stube_ui\ndependencies:\n  stube_core: ^0.1.0\n"
        )
        (ui / "lib" / "ui.dart").write_text("import 'package:stube_core/core.dart';\n")
        packages = {**self.dart_packages, "stube_ui": ui}
        self.assertEqual(CHECKER.dart_errors(packages), [])
        (self.dart_core / "lib" / "core.dart").write_text(
            "import 'package:stube_ui/ui.dart';\n"
        )
        self.assertTrue(CHECKER.dart_errors(packages))

    def test_module_package_may_use_the_api_client_but_not_an_app_module(self):
        module = self.root / "dart" / "module"
        (module / "lib").mkdir(parents=True)
        (module / "pubspec.yaml").write_text(
            "name: stube_module\ndependencies:\n  stube_api: ^0.1.0\n"
        )
        (module / "lib" / "host.dart").write_text(
            "import 'package:stube_api/stube_api.dart';\n"
        )
        packages = {"stube_module": module, "stube_api": self.dart_api}
        self.assertEqual(CHECKER.dart_errors(packages), [])

        (module / "lib" / "host.dart").write_text(
            "import 'package:stube_photos/stube_photos.dart';\n"
        )
        (module / "pubspec.yaml").write_text(
            "name: stube_module\ndependencies:\n  stube_photos: ^0.1.0\n"
        )
        photos = self.root / "dart" / "stube_photos"
        (photos / "lib").mkdir(parents=True)
        (photos / "pubspec.yaml").write_text("name: stube_photos\n")
        packages["stube_photos"] = photos
        self.assertTrue(CHECKER.dart_errors(packages))

    def test_module_package_may_use_core_for_the_webview_handoff_but_not_ui(self):
        module = self.root / "dart" / "module"
        (module / "lib").mkdir(parents=True)
        (module / "pubspec.yaml").write_text(
            "name: stube_module\ndependencies:\n  stube_core: ^0.1.0\n"
        )
        (module / "lib" / "handoff.dart").write_text(
            "import 'package:stube_core/core.dart';\n"
        )
        packages = {**self.dart_packages, "stube_module": module}
        self.assertEqual(CHECKER.dart_errors(packages), [])

        (module / "lib" / "handoff.dart").write_text(
            "import 'package:stube_ui/ui.dart';\n"
        )
        ui = self.root / "dart" / "ui"
        (ui / "lib").mkdir(parents=True)
        (ui / "pubspec.yaml").write_text("name: stube_ui\n")
        packages["stube_ui"] = ui
        self.assertTrue(CHECKER.dart_errors(packages))

    def test_dart_test_import_does_not_apply_production_allowlist(self):
        (self.dart_core / "test" / "core_test.dart").write_text(
            "import 'package:photos/photos.dart';\n"
        )
        self.assertEqual(CHECKER.dart_errors(self.dart_packages), [])

    def test_allowed_web_dependency_and_import_pass(self):
        packages = self.web_fixture()
        (packages["@stube/photos-web"] / "src").mkdir()
        (packages["@stube/photos-web"] / "src" / "view.ts").write_text(
            'import { Button } from "@stube/ui";\n'
        )
        self.assertEqual(CHECKER.web_errors(packages), [])

    def test_forbidden_dynamic_and_relative_web_imports_are_reported(self):
        packages = self.web_fixture()
        photos_src = packages["@stube/photos-web"] / "src"
        photos_src.mkdir()
        (photos_src / "view.ts").write_text(
            'const moduleUi = import("@stube/files-web");\n'
            'import { Formats } from "../../../files/web/src/format.ts";\n'
        )
        self.assertEqual(len(CHECKER.web_errors(packages)), 2)

    def test_tables_web_shares_task_module_allowlist_without_cross_module_imports(self):
        def manifest(name, **deps):
            path = self.root / name
            path.mkdir(parents=True)
            (path / "package.json").write_text(
                json.dumps({"name": f"@stube/{name}", **deps})
            )
            return path

        tables = manifest(
            "tables-web",
            dependencies={"@stube/sdk": "workspace:*", "@stube/ui": "workspace:*"},
            devDependencies={"@stube/vite-plugin": "workspace:*"},
        )
        packages = {
            "@stube/tables-web": tables,
            "@stube/sdk": manifest("sdk"),
            "@stube/ui": manifest("ui"),
            "@stube/vite-plugin": manifest("vite-plugin"),
            "@stube/files-web": manifest("files-web"),
            "@stube/shell": manifest("shell"),
        }
        (tables / "src").mkdir()
        (tables / "src" / "view.ts").write_text(
            'import { api } from "@stube/sdk";\n'
            'import { Button } from "@stube/ui";\n'
        )
        (tables / "vite.config.ts").write_text(
            'import { defineConfig } from "@stube/vite-plugin";\n'
        )
        self.assertEqual(CHECKER.web_errors(packages), [])

        (tables / "src" / "view.ts").write_text(
            'import { formats } from "@stube/files-web";\n'
            'import { Shell } from "@stube/shell";\n'
        )
        self.assertEqual(len(CHECKER.web_errors(packages)), 2)

    @staticmethod
    def web_fixture():
        temp_root = Path(tempfile.gettempdir()) / f"stube-boundary-{next(tempfile._get_candidate_names())}"
        files = temp_root / "files" / "web"
        photos = temp_root / "photos" / "web"
        ui = temp_root / "ui"
        files.mkdir(parents=True)
        photos.mkdir(parents=True)
        ui.mkdir(parents=True)
        (files / "package.json").write_text(json.dumps({"name": "@stube/files-web", "dependencies": {}}))
        (photos / "package.json").write_text(
            json.dumps({"name": "@stube/photos-web", "dependencies": {"@stube/ui": "workspace:*"}})
        )
        (ui / "package.json").write_text(json.dumps({"name": "@stube/ui", "dependencies": {}}))
        return {"@stube/files-web": files, "@stube/photos-web": photos, "@stube/ui": ui}


if __name__ == "__main__":
    unittest.main()
