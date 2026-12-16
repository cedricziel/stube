from __future__ import annotations

import importlib.util
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "search-latency-normalize-tree.py"
_spec = importlib.util.spec_from_file_location("search_latency_normalize_tree", SCRIPT)
tree = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(tree)

TREE = "stube v0.1.0 ({root}/crates/stube)\n├── dep v1.0.0 ({root}/crates/dep)\n│   └── dep feature \"x\"\n└── serde v1.0.0\n"


class NormalizeTest(unittest.TestCase):
    def test_only_the_workspace_root_prefix_is_replaced(self) -> None:
        out = tree.normalize(TREE.format(root="/tmp/a"), ["/tmp/a"])

        self.assertIn("(<WORKSPACE>/crates/stube)", out)
        self.assertIn("dep feature \"x\"", out)
        self.assertIn("serde v1.0.0", out)
        self.assertNotIn("/tmp/a", out)

    def test_the_same_tree_in_two_checkouts_normalizes_equal(self) -> None:
        first = tree.normalize(TREE.format(root="/tmp/one"), ["/tmp/one"])
        second = tree.normalize(TREE.format(root="/var/work/two"), ["/var/work/two"])

        self.assertEqual(first, second)

    def test_a_changed_feature_set_normalizes_different(self) -> None:
        changed = TREE.replace('feature "x"', 'feature "y"')

        self.assertNotEqual(
            tree.normalize(TREE.format(root="/tmp/a"), ["/tmp/a"]),
            tree.normalize(changed.format(root="/tmp/a"), ["/tmp/a"]),
        )

    def test_a_path_outside_the_root_is_not_rewritten(self) -> None:
        text = "x (/tmp/a/crates/x)\ny (/tmp/ab/crates/y)\nz (/opt/tmp/a/crates/z)\nw (/tmp/a)\n"

        out = tree.normalize(text, ["/tmp/a"])

        self.assertEqual(out, "x (<WORKSPACE>/crates/x)\ny (/tmp/ab/crates/y)\nz (/opt/tmp/a/crates/z)\nw (<WORKSPACE>)\n")

    def test_several_spellings_of_the_root_are_all_replaced(self) -> None:
        out = tree.normalize("a (/var/x/c)\nb (/private/var/x/c)\n", ["/var/x", "/private/var/x"])

        self.assertEqual(out, "a (<WORKSPACE>/c)\nb (<WORKSPACE>/c)\n")


@unittest.skipUnless(shutil.which("cargo"), "needs cargo")
class RealCargoTest(unittest.TestCase):
    def workspace(self, parent: Path) -> Path:
        root = parent / "ws"
        (root / "crates" / "dep" / "src").mkdir(parents=True)
        (root / "crates" / "app" / "src").mkdir(parents=True)
        (root / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\nresolver = "2"\n')
        (root / "crates/dep/Cargo.toml").write_text('[package]\nname = "dep"\nversion = "1.0.0"\nedition = "2021"\n[features]\nx = []\n')
        (root / "crates/dep/src/lib.rs").write_text("")
        (root / "crates/app/Cargo.toml").write_text('[package]\nname = "app"\nversion = "1.0.0"\nedition = "2021"\n[dependencies]\ndep = { path = "../dep", features = ["x"] }\n')
        (root / "crates/app/src/lib.rs").write_text("")
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True, capture_output=True)
        return root

    def feature_tree(self, root: Path) -> str:
        return subprocess.run(
            ["cargo", "tree", "-p", "app", "--locked", "--offline", "--edges", "features"],
            cwd=root, check=True, capture_output=True, text=True,
        ).stdout

    def test_cargo_tree_differs_between_checkouts_until_normalized(self) -> None:
        with tempfile.TemporaryDirectory() as one, tempfile.TemporaryDirectory() as two:
            first_root, second_root = self.workspace(Path(one)), self.workspace(Path(two))
            first, second = self.feature_tree(first_root), self.feature_tree(second_root)

            self.assertNotEqual(first, second, "the absolute workspace path is in cargo tree's output")
            roots = lambda root: [str(root), str(root.resolve())]
            self.assertEqual(tree.normalize(first, roots(first_root)), tree.normalize(second, roots(second_root)))
            self.assertIn('dep feature "x"', tree.normalize(first, roots(first_root)))


if __name__ == "__main__":
    unittest.main()
