from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path
from typing import Any, Optional

_spec = importlib.util.spec_from_file_location(
    "check_architecture", Path(__file__).resolve().parents[1] / "check-architecture.py"
)
assert _spec is not None and _spec.loader is not None
check_architecture = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(check_architecture)


def package(
    name: str, kind: Optional[str], deps: Optional[list[tuple[str, str]]] = None
) -> dict[str, Any]:
    """A minimal `cargo metadata` package; deps are (name, kind) pairs."""
    meta = {"stube": {"kind": kind}} if kind else None
    return {
        "id": name,
        "name": name,
        "metadata": meta,
        "dependencies": [
            {"name": n, "kind": None if k == "normal" else k} for n, k in deps or []
        ],
    }


def metadata(*packages: dict[str, Any]) -> dict[str, Any]:
    return {
        "workspace_members": [p["id"] for p in packages],
        "packages": list(packages),
    }


class CheckArchitectureTest(unittest.TestCase):
    def test_clean_graph_passes(self) -> None:
        md = metadata(
            package("helper", "helper"),
            package("sdk", "sdk", [("helper", "normal")]),
            package("files", "module", [("sdk", "normal"), ("helper", "build")]),
            package("core", "core", [("sdk", "normal")]),
            package("server", "bin", [("core", "normal"), ("files", "normal")]),
        )
        self.assertEqual(check_architecture.check(md), [])

    def test_ml_bin_may_depend_on_helpers_only(self) -> None:
        md = metadata(
            package("stube-ml-proto", "helper"),
            package("stube-ml", "bin", [("stube-ml-proto", "normal")]),
        )
        self.assertEqual(check_architecture.check(md), [])

        md = metadata(
            package("stube-ml-proto", "helper"),
            package("sdk", "sdk"),
            package("stube-ml", "bin", [("sdk", "normal")]),
        )
        errors = check_architecture.check(md)
        self.assertTrue(
            any("stube-ml (bin) must not depend on sdk" in error for error in errors),
            errors,
        )

    @unittest.skipIf(sys.version_info < (3, 11), "tomllib needs Python 3.11")
    def test_module_with_web_bundle_passes(self) -> None:
        # The real kinds of the embedding crates (client-architecture task 7.4).
        import tomllib

        crates = Path(__file__).resolve().parents[2] / "server" / "crates"

        def kind(name: str) -> str:
            with open(crates / name / "Cargo.toml", "rb") as f:
                return tomllib.load(f)["package"]["metadata"]["stube"]["kind"]

        md = metadata(
            package("stube-sdk", kind("stube-sdk")),
            package("stube-web-embed-macros", kind("stube-web-embed-macros")),
            package(
                "stube-web-embed",
                kind("stube-web-embed"),
                [("stube-web-embed-macros", "normal"), ("stube-sdk", "dev")],
            ),
            package(
                "notes",
                "module",
                [
                    ("stube-sdk", "normal"),
                    ("stube-web-embed", "normal"),
                    ("stube-web-embed", "build"),
                ],
            ),
        )
        self.assertEqual(check_architecture.check(md), [])

    def test_module_depending_on_core_is_rejected(self) -> None:
        md = metadata(
            package("core", "core"),
            package("files", "module", [("core", "normal")]),
        )
        errors = check_architecture.check(md)
        self.assertEqual(len(errors), 1)
        self.assertIn("files", errors[0])
        self.assertIn("core", errors[0])

    def test_dev_dependencies_are_exempt(self) -> None:
        md = metadata(
            package("core", "core"),
            package("files", "module", [("core", "dev")]),
        )
        self.assertEqual(check_architecture.check(md), [])

    def test_missing_kind_is_rejected(self) -> None:
        errors = check_architecture.check(metadata(package("files", None)))
        self.assertEqual(len(errors), 1)
        self.assertIn("missing", errors[0])

    def test_unknown_kind_is_rejected(self) -> None:
        errors = check_architecture.check(metadata(package("files", "plugin")))
        self.assertEqual(len(errors), 1)
        self.assertIn("unknown kind", errors[0])

    def test_external_dependencies_are_ignored(self) -> None:
        md = metadata(package("core", "core", [("serde", "normal")]))
        self.assertEqual(check_architecture.check(md), [])

    def test_module_enabling_core_mint_fails(self) -> None:
        sdk = package("stube-sdk", "sdk")
        files = package("files", "module")
        files["dependencies"] = [
            {"name": "stube-sdk", "kind": None, "features": ["core-mint"]},
        ]
        errors = check_architecture.check(metadata(sdk, files))
        self.assertEqual(len(errors), 1)
        self.assertIn("files", errors[0])
        self.assertIn("core-mint", errors[0])

        # Through the module's own feature table, too.
        files["dependencies"] = [{"name": "stube-sdk", "kind": None, "features": []}]
        files["features"] = {"default": ["stube-sdk?/core-mint"]}
        errors = check_architecture.check(metadata(sdk, files))
        self.assertEqual(len(errors), 1)
        self.assertIn("'default'", errors[0])
        files["features"] = {}

        # Tests may mint principals and scopes; production builds may not.
        files["dependencies"] = [
            {"name": "stube-sdk", "kind": None, "features": []},
            {"name": "stube-sdk", "kind": "dev", "features": ["core-mint"]},
        ]
        self.assertEqual(check_architecture.check(metadata(sdk, files)), [])

        # Core crates and the binary may enable it.
        core = package("stube-db", "core")
        core["dependencies"] = [
            {"name": "stube-sdk", "kind": None, "features": ["core-mint"]},
        ]
        self.assertEqual(check_architecture.check(metadata(sdk, core)), [])

    def test_module_crates_are_listed_for_standalone_builds(self) -> None:
        md = metadata(
            package("stube-sdk", "sdk"),
            package("photos", "module"),
            package("files", "module"),
            package("stube", "bin"),
        )
        self.assertEqual(check_architecture.module_crates(md), ["files", "photos"])


if __name__ == "__main__":
    unittest.main()
