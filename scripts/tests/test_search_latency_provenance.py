from __future__ import annotations

import importlib.util
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "search-latency-provenance.py"
_spec = importlib.util.spec_from_file_location("search_latency_provenance", SCRIPT)
provenance = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(provenance)

ENV = {
    "GIT_AUTHOR_NAME": "t",
    "GIT_AUTHOR_EMAIL": "t@example.invalid",
    "GIT_COMMITTER_NAME": "t",
    "GIT_COMMITTER_EMAIL": "t@example.invalid",
    "GIT_CONFIG_GLOBAL": "/dev/null",
    "GIT_CONFIG_SYSTEM": "/dev/null",
}


def git(root: Path, *args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=root, env=ENV, check=True, capture_output=True, text=True
    ).stdout.strip()


def commit(root: Path, name: str, content: str, message: str) -> str:
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content)
    git(root, "add", name)
    git(root, "commit", "-q", "-m", message)
    return git(root, "rev-parse", "HEAD")


class Repo(unittest.TestCase):
    def setUp(self) -> None:
        self._dir = tempfile.TemporaryDirectory()
        self.addCleanup(self._dir.cleanup)
        self.root = Path(self._dir.name)
        git(self.root, "init", "-q", "-b", "main")
        self.main = commit(self.root, "a.txt", "main\n", "main")
        git(self.root, "checkout", "-q", "-b", "tip")
        self.tip = commit(self.root, "b.txt", "tip\n", "tip")
        git(self.root, "checkout", "-q", "main")


class ManifestTest(unittest.TestCase):
    GOOD = {"main_sha": "a" * 40, "stack_tip_sha": "b" * 40}

    def test_a_manifest_names_exactly_main_and_the_stack_tip(self) -> None:
        self.assertEqual(provenance.parse_manifest(json.dumps(self.GOOD)), ("a" * 40, "b" * 40))

    def test_a_self_referential_or_malformed_manifest_is_refused(self) -> None:
        bad = [
            {**self.GOOD, "candidate_sha": "c" * 40},
            {"main_sha": "a" * 40},
            {**self.GOOD, "stack_tip_sha": "A" * 40},
            {**self.GOOD, "stack_tip_sha": "b" * 39},
            {"main_sha": "a" * 40, "stack_tip_sha": "a" * 40},
            {**self.GOOD, "main_sha": "0" * 40},
        ]
        for manifest in bad:
            with self.subTest(manifest=manifest), self.assertRaises(provenance.Refused):
                provenance.parse_manifest(json.dumps(manifest))
        with self.assertRaises(provenance.Refused):
            provenance.parse_manifest("not json")


class CandidateTest(Repo):
    def test_the_candidate_is_a_merge_of_exactly_main_and_the_stack_tip(self) -> None:
        head, tree = provenance.make_candidate(self.root, self.main, self.tip, self.main)

        self.assertEqual(git(self.root, "rev-parse", "HEAD"), head)
        self.assertEqual(git(self.root, "rev-parse", "HEAD^{tree}"), tree)
        self.assertEqual(git(self.root, "rev-list", "--parents", "-n1", "HEAD").split()[1:], [self.main, self.tip])

    def test_main_that_moved_since_the_manifest_is_refused(self) -> None:
        moved = commit(self.root, "c.txt", "moved\n", "moved")

        with self.assertRaisesRegex(provenance.Refused, "main moved"):
            provenance.make_candidate(self.root, self.main, self.tip, moved)

    def test_a_worktree_not_at_the_manifest_main_is_refused(self) -> None:
        commit(self.root, "c.txt", "other\n", "other")

        with self.assertRaisesRegex(provenance.Refused, "not at the manifest's main"):
            provenance.make_candidate(self.root, self.main, self.tip, self.main)

    def test_a_stack_that_does_not_merge_is_refused_and_leaves_no_merge_state(self) -> None:
        git(self.root, "checkout", "-q", "tip")
        tip = commit(self.root, "a.txt", "tip edit\n", "conflicting")
        git(self.root, "checkout", "-q", "main")
        commit(self.root, "a.txt", "main edit\n", "main edit")
        main = git(self.root, "rev-parse", "HEAD")

        with self.assertRaisesRegex(provenance.Refused, "does not merge"):
            provenance.make_candidate(self.root, main, tip, main)

        self.assertEqual(git(self.root, "status", "--porcelain"), "")
        self.assertEqual(git(self.root, "rev-parse", "HEAD"), main)

    def test_a_fast_forward_candidate_has_the_wrong_parents_and_is_refused(self) -> None:
        git(self.root, "checkout", "-q", "tip")
        with self.assertRaisesRegex(provenance.Refused, "parents"):
            provenance.verify_parents(self.root, self.main, self.tip)


class SupportHashTest(Repo):
    def test_the_hash_follows_content_not_commits(self) -> None:
        entries = ["a.txt"]
        before = provenance.support_hash(self.root, entries)
        commit(self.root, "unrelated.txt", "x\n", "unrelated")
        self.assertEqual(provenance.support_hash(self.root, entries), before)

        (self.root / "a.txt").write_text("changed\n")
        self.assertNotEqual(provenance.support_hash(self.root, entries), before)

    def test_untracked_files_count_and_ignored_files_do_not(self) -> None:
        (self.root / ".gitignore").write_text("skip.txt\n")
        before = provenance.support_hash(self.root, ["."])
        (self.root / "skip.txt").write_text("ignored\n")
        self.assertEqual(provenance.support_hash(self.root, ["."]), before)
        (self.root / "new.txt").write_text("untracked\n")
        self.assertNotEqual(provenance.support_hash(self.root, ["."]), before)

    def test_the_same_content_in_two_worktrees_hashes_equal(self) -> None:
        other = tempfile.TemporaryDirectory()
        self.addCleanup(other.cleanup)
        git(self.root, "worktree", "add", "-q", "--detach", other.name, self.main)

        self.assertEqual(
            provenance.support_hash(self.root, ["a.txt"]),
            provenance.support_hash(Path(other.name), ["a.txt"]),
        )

    def test_a_missing_entry_is_refused_rather_than_skipped(self) -> None:
        with self.assertRaisesRegex(provenance.Refused, "missing.txt"):
            provenance.support_hash(self.root, ["a.txt", "missing.txt"])

    def test_the_compiled_sources_follow_the_path_attributes(self) -> None:
        commit(
            self.root,
            "tests/search_latency.rs",
            '#[path = "search_latency/x.rs"]\nmod x;\n#[path = "common/net.rs"]\nmod net;\n#[path = "parity/mod.rs"]\nmod parity;\n',
            "entry",
        )
        commit(self.root, "tests/search_latency/x.rs", "// x\n", "x")
        commit(self.root, "tests/common/net.rs", "// net\n", "net")
        commit(self.root, "tests/parity/mod.rs", '#[path = "../common/other.rs"]\nmod other;\n', "parity")
        commit(self.root, "tests/common/other.rs", "// other\n", "other")

        self.assertEqual(
            provenance.compiled_sources(self.root, "tests/search_latency.rs"),
            [
                "tests/common/net.rs",
                "tests/common/other.rs",
                "tests/parity/mod.rs",
                "tests/search_latency.rs",
                "tests/search_latency/x.rs",
            ],
        )


class CompareTest(unittest.TestCase):
    def test_any_difference_between_the_builds_is_not_recorded(self) -> None:
        same = {"support_hash": "a" * 40, "toolchain": "rustc 1"}
        provenance.compare_builds(same, dict(same))
        with self.assertRaisesRegex(provenance.Refused, "support_hash"):
            provenance.compare_builds(same, {**same, "support_hash": "b" * 40})
        with self.assertRaisesRegex(provenance.Refused, "toolchain"):
            provenance.compare_builds(same, {"support_hash": "a" * 40})


if __name__ == "__main__":
    unittest.main()
