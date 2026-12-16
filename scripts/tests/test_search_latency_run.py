"""Shell-level tests of scripts/search-latency-run.sh.

The script runs against real throwaway git repositories and the real provenance script, with
fake `cargo`, `docker` and `rustc` on PATH. The fake `cargo test` is the measuring step: every
refusal must leave it uncalled, which each negative test asserts from the fake's own log.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

SCRIPT = Path(os.environ.get("SEARCH_LATENCY_RUN_SCRIPT") or Path(__file__).resolve().parent.parent / "search-latency-run.sh")
REAL_GIT = shutil.which("git")
SYSTEM_PATH = "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin"
ROOT_MANIFEST = """[workspace]
members = []

[profile.release]
opt-level = 3
lto = "fat"

[profile.release.package.foo]
opt-level = 1
"""
DIGEST_ID = "sha256:" + "d" * 64
DIGEST_MANIFEST = "sha256:" + "e" * 64

FAKE_CARGO = '''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
log = os.environ["FAKE_LOG"]
env = {k: v for k, v in os.environ.items() if k.startswith("STUBE_LATENCY_")}
with open(log, "a") as handle:
    handle.write(json.dumps({"tool": "cargo", "args": args, "cwd": os.getcwd(), "env": env}) + "\\n")
mode = os.environ.get("FAKE_MODE", "")
if args[:1] == ["-vV"]:
    print("cargo 1.95.0 (aaaaaaaaa 2026-04-14)\\nrelease: 1.95.0\\ncommit-hash: " + "a" * 40)
    sys.exit(0)
if args[:1] in (["tree"], ["test"]) and "--locked" not in args:
    sys.stderr.write("fake cargo: --locked is required\\n")
    sys.exit(97)
if args[:1] == ["tree"]:
    features = open("features.txt").read() if os.path.exists("features.txt") else "x"
    print("stube v0.1.0 (%s/server/crates/stube)" % os.getcwd())
    print('+-- dep v1.0.0 (%s/crates/dep)' % os.getcwd())
    print('    +-- dep feature "%s"' % features.strip())
    sys.exit(0)
if args[:1] == ["test"]:
    exact = args[args.index("--exact") + 1]
    if mode == "dirty-lock":
        open("Cargo.lock", "a").write("# changed\\n")
    if mode == "dirty-file":
        open("tracked.txt", "a").write("changed\\n")
    if mode == "hang-forever":
        import time; time.sleep(3600)
    if mode == "zero-tests":
        print("running 0 tests\\n\\ntest result: ok. 0 passed; 0 failed; 0 ignored")
        sys.exit(0)
    if mode == "two-tests":
        print("running 2 tests\\n\\ntest result: ok. 2 passed; 0 failed; 0 ignored")
        sys.exit(0)
    if exact == "search_latency_proof":
        scenario = os.environ["STUBE_LATENCY_SCENARIO"]
        build = os.environ["STUBE_LATENCY_BUILD"]
        directory = os.environ["STUBE_LATENCY_PROOF_DIR"]
        if mode == "proof-fails":
            sys.stderr.write("fake proof: a plan did not bind\\n")
            sys.exit(1)
        if not (mode == "skip-proof" and scenario == "hybrid-hnsw" and build == "candidate"):
            open(os.path.join(directory, build + "-" + scenario + ".json"), "w").write("{}")
        if mode == "extra-proof" and scenario == "lexical" and build == "baseline":
            open(os.path.join(directory, "extra.json"), "w").write("{}")
    elif exact == "search_latency_timing":
        scenario = os.environ["STUBE_LATENCY_SCENARIO"]
        sequence = os.environ["STUBE_LATENCY_SEQUENCE"]
        directory = os.environ["STUBE_LATENCY_RECORD_DIR"]
        if mode == "skip-last-record" and scenario == "hybrid-hnsw" and sequence == "3":
            pass
        else:
            open(os.path.join(directory, scenario + "-" + sequence + ".json"), "w").write("{}")
        if mode == "extra-record" and scenario == "lexical" and sequence == "0":
            open(os.path.join(directory, "extra.json"), "w").write("{}")
    elif exact == "search_latency_gate":
        out = os.environ["STUBE_LATENCY_OUT_DIR"]
        if mode != "gate-writes-nothing":
            for name in ("p95.md", "result.json", "samples.csv"):
                open(os.path.join(out, name), "w").write("x\\n")
        if mode == "stale-result":
            os.utime(os.path.join(out, "result.json"), (1, 1))
    print("running 1 test\\ntest x ... ok\\n\\ntest result: ok. 1 passed; 0 failed; 0 ignored")
'''

FAKE_RUSTC = '''#!/usr/bin/env python3
import os, sys
if os.environ.get("FAKE_RUSTC_FAIL"):
    sys.exit(3)
channel = open("rust-toolchain.toml").read().strip() if os.path.exists("rust-toolchain.toml") else "none"
print("rustc 1.95.0 (aaaaaaaaa 2026-04-14) [" + channel + "]\\nbinary: rustc\\ncommit-hash: " + "a" * 40 +
      "\\ncommit-date: 2026-04-14\\nhost: x86_64-unknown-linux-gnu\\nrelease: 1.95.0\\nLLVM version: 21.1.1")
'''

FAKE_DOCKER = '''#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
with open(os.environ["FAKE_LOG"], "a") as handle:
    handle.write(json.dumps({"tool": "docker", "args": args}) + "\\n")
if args[:1] == ["info"]:
    sys.exit(1 if os.environ.get("FAKE_NO_DOCKER") else 0)
if args[:1] == ["pull"]:
    sys.exit(1 if os.environ.get("FAKE_PULL_FAIL") else 0)
if args[:2] == ["image", "inspect"]:
    fmt = args[args.index("--format") + 1]
    if ".Id" in fmt:
        print(os.environ.get("FAKE_IMAGE_ID", "%(id)s"))
    else:
        print("pgvector/pgvector@%(manifest)s")
    sys.exit(0)
sys.exit(0)
''' % {"id": DIGEST_ID, "manifest": DIGEST_MANIFEST}

GIT_WRAPPER = f'''#!/bin/sh
if [ -n "$FAIL_GIT_HASH_OBJECT" ]; then
  for a in "$@"; do
    if [ "$a" = hash-object ]; then echo "fake git: hash-object failed" >&2; exit 1; fi
  done
fi
exec {REAL_GIT} "$@"
'''

ENV_KEYS = ("FAKE_MODE", "FAKE_RUSTC_FAIL", "FAKE_PULL_FAIL", "FAKE_NO_DOCKER", "FAKE_IMAGE_ID", "FAIL_GIT_HASH_OBJECT")


def sh(*command: str, cwd: Path, env: dict | None = None) -> str:
    return subprocess.run(command, cwd=cwd, env=env or git_env(), check=True, capture_output=True, text=True).stdout.strip()


def git_env() -> dict:
    return {
        "PATH": SYSTEM_PATH, "HOME": "/nonexistent", "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid",
        "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid", "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_CONFIG_SYSTEM": "/dev/null",
    }


def write(path: Path, text: str, executable: bool = False) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    if executable:
        path.chmod(path.stat().st_mode | stat.S_IXUSR)


class Case(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name).resolve()
        self.home = self.root / "home"
        self.tmpdir = self.root / "tmp"
        self.bin = self.root / "bin"
        self.log = self.root / "fake.log"
        for directory in (self.home, self.tmpdir, self.bin):
            directory.mkdir()
        for name, body in (("cargo", FAKE_CARGO), ("docker", FAKE_DOCKER), ("rustc", FAKE_RUSTC), ("git", GIT_WRAPPER)):
            write(self.bin / name, body, executable=True)
        self.origin = self.root / "origin.git"
        self.base = self.root / "work" / "base"
        self.base.mkdir(parents=True)
        sh("git", "init", "-q", "--bare", "-b", "main", str(self.origin), cwd=self.root)
        sh("git", "config", "uploadpack.allowAnySHA1InWant", "true", cwd=self.origin)
        sh("git", "init", "-q", "-b", "main", cwd=self.base)
        sh("git", "remote", "add", "origin", str(self.origin), cwd=self.base)
        write(self.base / "server/crates/stube-db/src/testing.rs", 'const IMAGE: &str = "pgvector/pgvector:0.8.7-pg19-trixie";\n')
        write(self.base / "server/crates/stube/tests/search_latency.rs", "// harness\n")
        for crate in ("stube-testkit", "stube-identity", "stube-blobs"):
            write(self.base / f"server/crates/{crate}/src/lib.rs", "//\n")
        for crate in ("stube-testkit", "stube-db", "stube-identity", "stube-blobs"):
            write(self.base / f"server/crates/{crate}/Cargo.toml", "[package]\n")
        write(self.base / "Cargo.lock", "# lock\n")
        write(self.base / "Cargo.toml", ROOT_MANIFEST)
        write(self.base / "tracked.txt", "tracked\n")
        write(self.base / "rust-toolchain.toml", "stable-a\n")
        sh("git", "add", "-A", cwd=self.base)
        sh("git", "commit", "-q", "-m", "main", cwd=self.base)
        self.main = sh("git", "rev-parse", "HEAD", cwd=self.base)
        sh("git", "push", "-q", "origin", "main", cwd=self.base)
        self.tip = self.commit_on_branch("tip", {"tip.txt": "tip\n"})

    def commit_on_branch(self, branch: str, files: dict) -> str:
        sh("git", "checkout", "-q", "-b", branch, self.main, cwd=self.base)
        for name, text in files.items():
            write(self.base / name, text)
        sh("git", "add", "-A", cwd=self.base)
        sh("git", "commit", "-q", "-m", branch, cwd=self.base)
        sha = sh("git", "rev-parse", "HEAD", cwd=self.base)
        sh("git", "push", "-q", "origin", branch, cwd=self.base)
        sh("git", "checkout", "-q", "main", cwd=self.base)
        return sha

    def environment(self, extra: dict | None = None) -> dict:
        env = {
            "PATH": f"{self.bin}:{SYSTEM_PATH}", "HOME": str(self.home), "TMPDIR": str(self.tmpdir), "FAKE_LOG": str(self.log),
            "GITHUB_RUN_ID": "1", "GITHUB_RUN_ATTEMPT": "1", "SEARCH_LATENCY_MIN_FREE_KIB": "1",
            "SEARCH_LATENCY_CHILD_TIMEOUT_SECS": "900", "SEARCH_LATENCY_BUILD_BUDGET_SECS": "60",
            "SEARCH_LATENCY_JOB_TIMEOUT_MINUTES": "360",
            "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid", "GIT_COMMITTER_NAME": "t",
            "GIT_COMMITTER_EMAIL": "t@example.invalid", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null",
        }
        env.update(extra or {})
        return env

    def run_script(self, *args: str, extra: dict | None = None, cwd: Path | None = None) -> subprocess.CompletedProcess:
        return subprocess.run(["bash", str(SCRIPT), *args], cwd=cwd or self.base, env=self.environment(extra), capture_output=True, text=True, timeout=120)

    def gate(self, out: Path | None = None, main: str | None = None, tip: str | None = None, extra: dict | None = None) -> subprocess.CompletedProcess:
        out = out or self.root / "out"
        return self.run_script("run", main or self.main, tip or self.tip, str(out), extra=extra)

    def calls(self, tool: str) -> list:
        if not self.log.exists():
            return []
        entries = [json.loads(line) for line in self.log.read_text().splitlines()]
        return [entry for entry in entries if entry["tool"] == tool]

    def measuring(self) -> list:
        return [call for call in self.calls("cargo") if call["args"][:1] == ["test"]]

    def refused(self, result: subprocess.CompletedProcess, message: str) -> None:
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(message, result.stderr)
        self.assertEqual(self.measuring(), [], "a refusal must come before any measurement")
        for call in self.calls("docker"):
            self.assertNotIn(call["args"][0], ("rm", "system", "container", "volume", "image-prune"), call)
            self.assertNotEqual(call["args"][:2], ["image", "prune"], call)


class PositiveTest(Case):
    def test_valid_input_proves_six_runs_then_measures_exactly_the_twelve_blocks_and_the_gate(self) -> None:
        result = self.gate()

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        every = self.measuring()
        self.assertEqual(len(every), 19)
        proofs, runs = every[:6], every[6:]
        proof_args = ["test", "--locked", "--release", "-p", "stube", "--test", "search_latency", "--", "--ignored", "--exact", "search_latency_proof", "--test-threads=1"]
        self.assertEqual([proof["args"] for proof in proofs], [proof_args] * 6)
        self.assertEqual(
            [(proof["env"]["STUBE_LATENCY_SCENARIO"], proof["env"]["STUBE_LATENCY_BUILD"]) for proof in proofs],
            [(scenario, build) for scenario in ("lexical", "hybrid-exact", "hybrid-hnsw") for build in ("baseline", "candidate")],
        )
        for proof in proofs:
            env = proof["env"]
            self.assertEqual(env["STUBE_LATENCY_PROOF_DIR"], str(self.root / "out" / "proofs"))
            self.assertEqual(env["STUBE_LATENCY_CHILD_TIMEOUT_SECS"], "900")
            for timing_only in ("STUBE_LATENCY_SEQUENCE", "STUBE_LATENCY_RECORD_DIR"):
                self.assertNotIn(timing_only, env)
            same_build = [run["env"] for run in runs[:12] if run["env"]["STUBE_LATENCY_BUILD"] == env["STUBE_LATENCY_BUILD"]]
            for name in [key for key in env if key.startswith("STUBE_LATENCY_BIND_")] + ["STUBE_LATENCY_REVISION", "STUBE_LATENCY_TREE"]:
                self.assertEqual({timing[name] for timing in same_build}, {env[name]}, name)
        self.assertEqual(len([key for key in proofs[0]["env"] if key.startswith("STUBE_LATENCY_BIND_")]), 11)
        expected = ["test", "--locked", "--release", "-p", "stube", "--test", "search_latency", "--", "--ignored", "--exact", "search_latency_timing", "--test-threads=1"]
        self.assertEqual([run["args"] for run in runs[:12]], [expected] * 12)
        order = [(run["env"]["STUBE_LATENCY_SCENARIO"], run["env"]["STUBE_LATENCY_SEQUENCE"], run["env"]["STUBE_LATENCY_BUILD"]) for run in runs[:12]]
        self.assertEqual(order[:4], [("lexical", "0", "baseline"), ("lexical", "1", "candidate"), ("lexical", "2", "candidate"), ("lexical", "3", "baseline")])
        self.assertEqual(runs[12]["args"][-3:], ["--exact", "search_latency_gate", "--test-threads=1"])
        self.assertEqual(runs[12]["env"]["STUBE_LATENCY_PROOF_DIR"], str(self.root / "out" / "proofs"))
        self.assertEqual({run["env"].get("STUBE_LATENCY_CHILD_TIMEOUT_SECS") for run in runs[:12]}, {"900"})
        toolchain = runs[0]["env"]["STUBE_LATENCY_BIND_TOOLCHAIN"]
        self.assertIn("\n", toolchain)
        self.assertIn("rustc 1.95.0 (aaaaaaaaa 2026-04-14) [stable-a]", toolchain)
        self.assertEqual(runs[0]["env"]["STUBE_LATENCY_BIND_IMAGE_DIGEST"], DIGEST_ID)
        self.assertEqual(runs[0]["env"]["STUBE_LATENCY_BIND_RUSTFLAGS"], "")
        self.assertEqual(runs[0]["env"]["STUBE_LATENCY_BIND_CARGO_COMMAND"], "cargo " + " ".join(expected))
        out = self.root / "out"
        self.assertEqual(len(list((out / "records").glob("*.json"))), 12)
        self.assertEqual(sorted(path.name for path in (out / "proofs").glob("*.json")), sorted(f"{build}-{scenario}.json" for scenario in ("lexical", "hybrid-exact", "hybrid-hnsw") for build in ("baseline", "candidate")))
        self.assertEqual((out / "STATUS").read_text().splitlines(), ["run=1-1", "state=complete"])
        self.assertIn("manifest_digest=" + DIGEST_MANIFEST, (out / "image-baseline.txt").read_text())
        self.assertEqual(list(self.tmpdir.glob("search-latency.*")), [], "the run's own directory is removed")

    def test_two_checkouts_of_the_same_tree_record_the_same_readable_feature_tree(self) -> None:
        self.assertEqual(self.gate().returncode, 0)

        base = (self.root / "out" / "features-baseline.txt").read_text()
        candidate = (self.root / "out" / "features-candidate.txt").read_text()
        self.assertEqual(base, candidate)
        self.assertIn('dep feature "x"', base)
        self.assertIn("<WORKSPACE>/server/crates/stube", base)
        self.assertNotIn(str(self.base), base)
        bound = self.measuring()[0]["env"]["STUBE_LATENCY_BIND_FEATURES"]
        self.assertTrue(bound.startswith("sha256:") and len(bound) == 71)

    def test_a_changed_feature_set_is_refused_before_measuring(self) -> None:
        tip = self.commit_on_branch("features", {"features.txt": "y\n"})

        self.refused(self.gate(tip=tip), "bound inputs differ")


class RefusalBeforeMeasurementTest(Case):
    def test_each_failed_input_stops_the_run_before_any_measurement(self) -> None:
        cases = [
            ({"FAKE_RUSTC_FAIL": "1"}, "cannot read the toolchain"),
            ({"FAIL_GIT_HASH_OBJECT": "1"}, "cannot hash"),
            ({"FAKE_PULL_FAIL": "1"}, "pulling"),
            ({"FAKE_IMAGE_ID": "sha256:abc def"}, "image id is not sha256"),
            ({"FAKE_IMAGE_ID": ""}, "image id is not sha256"),
            ({"FAKE_NO_DOCKER": "1"}, "docker is not available"),
        ]
        for index, (extra, message) in enumerate(cases):
            with self.subTest(extra=extra):
                self.log.unlink(missing_ok=True)
                self.refused(self.gate(out=self.root / f"out-{index}", extra=extra), message)

    def test_forbidden_environment_is_refused_by_name(self) -> None:
        names = [
            "STUBE_X", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTDOCFLAGS", "RUSTC",
            "CARGO_PROFILE_RELEASE_LTO", "CARGO_BUILD_JOBS", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTFLAGS",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER", "CARGO_TARGET_DIR",
        ]
        for index, name in enumerate(names):
            with self.subTest(name=name):
                self.log.unlink(missing_ok=True)
                self.refused(self.gate(out=self.root / f"out-{index}", extra={name: "1"}), f"{name} is set")

    def test_stray_cargo_configuration_is_refused(self) -> None:
        spots = {
            "checkout": self.base / ".cargo" / "config.toml",
            "parent": self.base.parent / ".cargo" / "config",
            "cargo-home": self.home / ".cargo" / "config.toml",
        }
        for label, path in spots.items():
            with self.subTest(label=label):
                write(path, "[build]\n")
                self.log.unlink(missing_ok=True)
                self.refused(self.gate(out=self.root / f"out-{label}"), "Cargo configuration is refused")
                path.unlink()

    def test_different_toolchains_per_checkout_are_refused(self) -> None:
        tip = self.commit_on_branch("toolchain", {"rust-toolchain.toml": "stable-b\n"})

        self.refused(self.gate(tip=tip), "bound inputs differ")

    def test_bad_commit_inputs_are_refused(self) -> None:
        cases = [
            (self.main.upper(), self.tip, "main_sha is not a 40-digit lowercase hex"),
            (self.main[:12], self.tip, "main_sha is not a 40-digit lowercase hex"),
            (self.main, "f" * 40, "stack_tip_sha is not a commit"),
            (self.main, self.main, "same commit"),
            ("0" * 40, self.tip, "main_sha is not a 40-digit lowercase hex"),
        ]
        for main, tip, message in cases:
            with self.subTest(main=main[:8], tip=tip[:8]):
                self.refused(self.gate(out=self.root / f"out-{main[:8]}-{tip[:8]}", main=main, tip=tip), message)

    def test_a_checkout_that_is_not_at_main_sha_is_refused(self) -> None:
        sh("git", "checkout", "-q", self.tip, cwd=self.base)

        self.refused(self.gate(), "not at main_sha")

    def test_a_dirty_tracked_tree_is_refused_before_measuring(self) -> None:
        write(self.base / "tracked.txt", "edited\n")

        self.refused(self.gate(), "changes to tracked files")

    def test_cargo_without_locked_would_fail_the_fake_and_so_the_run(self) -> None:
        script = SCRIPT.read_text()

        self.assertIn("TIMING_ARGS=(test --locked", script)
        self.assertIn("GATE_ARGS=(test --locked", script)
        self.assertIn("cargo tree -p stube --locked", script)


class FalseSuccessTest(Case):
    def test_zero_tests_two_tests_and_missing_records_are_failures(self) -> None:
        cases = [
            ({"FAKE_MODE": "zero-tests"}, "did not run exactly one test"),
            ({"FAKE_MODE": "two-tests"}, "did not run exactly one test"),
            ({"FAKE_MODE": "skip-last-record"}, "left no record"),
            ({"FAKE_MODE": "extra-record"}, "13 records, expected 12"),
            ({"FAKE_MODE": "proof-fails"}, "proof lexical (baseline) failed"),
            ({"FAKE_MODE": "skip-proof"}, "proof hybrid-hnsw (candidate) left no record"),
            ({"FAKE_MODE": "extra-proof"}, "7 proof records, expected 6"),
        ]
        for extra, message in cases:
            with self.subTest(extra=extra):
                self.log.unlink(missing_ok=True)
                result = self.gate(out=self.root / f"out-{extra['FAKE_MODE']}", extra=extra)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                gates = [call for call in self.measuring() if "search_latency_gate" in call["args"]]
                self.assertEqual(gates, [], "the gate must not run on an incomplete set")
                if "proof" in extra["FAKE_MODE"]:
                    timed = [call for call in self.measuring() if "search_latency_timing" in call["args"]]
                    self.assertEqual(timed, [], "nothing is timed after a proof that failed or is absent")
                self.assertEqual((self.root / f"out-{extra['FAKE_MODE']}" / "STATUS").read_text().splitlines()[:2], ["run=1-1", "state=failed"])

    def test_the_gate_must_run_exactly_one_test_and_leave_a_fresh_report(self) -> None:
        cases = [
            ({"FAKE_MODE": "gate-writes-nothing"}, "wrote no report"),
            ({"FAKE_MODE": "stale-result"}, "not created by this run"),
        ]
        for extra, message in cases:
            with self.subTest(extra=extra):
                result = self.gate(out=self.root / f"out-{extra['FAKE_MODE']}", extra=extra)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)

    def test_a_build_that_changes_cargo_lock_or_a_tracked_file_is_refused(self) -> None:
        for mode, message in (("dirty-lock", "Cargo.lock changed"), ("dirty-file", "has changes to tracked files")):
            with self.subTest(mode=mode):
                result = self.gate(out=self.root / f"out-{mode}", extra={"FAKE_MODE": mode})
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                self.assertEqual(len(self.measuring()), 1, "the first block ran and the run stopped")
                self.log.unlink()
                sh("git", "checkout", "-q", "--", ".", cwd=self.base)


class OwnershipTest(Case):
    def test_two_sequential_runs_do_not_collide_and_leave_nothing_behind(self) -> None:
        first = self.gate(out=self.root / "one")
        second = self.gate(out=self.root / "two")

        self.assertEqual((first.returncode, second.returncode), (0, 0), first.stderr + second.stderr)
        for name in ("one", "two"):
            self.assertEqual(len(list((self.root / name / "records").glob("*.json"))), 12)
        self.assertEqual(list(self.tmpdir.glob("search-latency.*")), [])
        self.assertEqual(sh("git", "worktree", "list", "--porcelain", cwd=self.base).count("worktree "), 1)

    def test_a_previous_runs_output_directory_is_refused_and_left_alone(self) -> None:
        stale = self.root / "out"
        write(stale / "records" / "lexical-0.json", "stale")
        write(stale / "STATUS", "run=0-0\nstate=complete\n")

        result = self.gate()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("previous run's artifacts", result.stderr)
        self.assertEqual((stale / "records" / "lexical-0.json").read_text(), "stale")
        self.assertEqual((stale / "STATUS").read_text(), "run=0-0\nstate=complete\n")
        self.assertEqual(self.measuring(), [])

    def test_a_failed_run_removes_only_its_own_directory(self) -> None:
        sentinel = self.tmpdir / "search-latency.sentinel"
        write(sentinel / "keep.txt", "keep")
        stale_candidate = self.root / "work" / "candidate"
        write(stale_candidate / "keep.txt", "keep")
        stale_out = self.root / "out-old"
        write(stale_out / "keep.txt", "keep")

        result = self.gate(extra={"FAKE_MODE": "zero-tests"})

        self.assertNotEqual(result.returncode, 0)
        self.assertEqual((sentinel / "keep.txt").read_text(), "keep")
        self.assertEqual((stale_candidate / "keep.txt").read_text(), "keep")
        self.assertEqual((stale_out / "keep.txt").read_text(), "keep")
        self.assertEqual([p.name for p in self.tmpdir.glob("search-latency.*")], ["search-latency.sentinel"])
        self.assertEqual(sh("git", "worktree", "list", "--porcelain", cwd=self.base).count("worktree "), 1)

    def test_the_run_never_touches_docker_objects(self) -> None:
        self.gate()

        verbs = {call["args"][0] for call in self.calls("docker")}
        self.assertTrue(verbs <= {"info", "pull", "image"}, verbs)


class EvidenceTest(Case):
    def found(self, out: Path, extra: dict | None = None) -> str:
        result = self.run_script("evidence-found", str(out), extra=extra)
        return result.stdout.strip()

    def test_a_failed_preflight_leaves_no_evidence_even_beside_stale_evidence(self) -> None:
        out = self.root / "out"
        write(out / "STATUS", "run=0-0\nstate=complete\n")
        write(out / "records" / "lexical-0.json", "stale")

        result = self.gate(out=out, extra={"SEARCH_LATENCY_MIN_FREE_KIB": str(10**11)})

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("KiB free, need", result.stderr)
        self.assertEqual(self.found(out), "found=false")
        self.assertEqual(self.found(self.root / "never-created"), "found=false")

    def test_only_this_runs_finished_evidence_is_found(self) -> None:
        out = self.root / "out"
        self.assertEqual(self.gate(out=out).returncode, 0)
        self.assertEqual(self.found(out), "found=true")
        self.assertEqual(self.found(out, extra={"GITHUB_RUN_ATTEMPT": "2"}), "found=false", "a re-run attempt must not adopt the old evidence")
        self.assertEqual(self.found(out, extra={"GITHUB_RUN_ID": "2"}), "found=false")
        (out / "STATUS").write_text("run=1-1\nstate=incomplete\n")
        self.assertEqual(self.found(out), "found=false", "a half-written run is not evidence")

    def test_a_failed_run_is_labelled_failed_and_is_found(self) -> None:
        out = self.root / "out"
        self.gate(out=out, extra={"FAKE_MODE": "zero-tests"})

        self.assertEqual((out / "STATUS").read_text().splitlines()[:2], ["run=1-1", "state=failed"])
        self.assertEqual(self.found(out), "found=true")

    def test_the_run_requires_the_workflow_run_identity(self) -> None:
        result = self.gate(extra={"GITHUB_RUN_ID": ""})

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("GITHUB_RUN_ID is not set", result.stderr)
        self.assertEqual(self.measuring(), [])


class PreflightTest(Case):
    def test_the_floor_must_be_set_explicitly(self) -> None:
        for value in ("", "abc", "0", "-5"):
            with self.subTest(value=value):
                result = self.run_script("preflight", extra={"SEARCH_LATENCY_MIN_FREE_KIB": value})
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("SEARCH_LATENCY_MIN_FREE_KIB is not set to a positive number", result.stderr)

    def test_the_child_limit_must_be_set_explicitly(self) -> None:
        for value in ("", "abc", "0", "-5", "1.5", "010x"):
            with self.subTest(value=value):
                result = self.run_script("preflight", extra={"SEARCH_LATENCY_CHILD_TIMEOUT_SECS": value})
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("SEARCH_LATENCY_CHILD_TIMEOUT_SECS is not set to a positive number", result.stderr)

    def test_the_build_budget_and_the_job_timeout_must_be_set_explicitly(self) -> None:
        for name in ("SEARCH_LATENCY_BUILD_BUDGET_SECS", "SEARCH_LATENCY_JOB_TIMEOUT_MINUTES"):
            for value in ("", "abc", "0", "-5", "1.5", "9" * 13):
                with self.subTest(name=name, value=value):
                    result = self.run_script("preflight", extra={name: value})
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f"{name} is not set to a positive number", result.stderr)

    def test_a_missing_setting_is_refused_not_defaulted(self) -> None:
        names = (
            "SEARCH_LATENCY_MIN_FREE_KIB", "SEARCH_LATENCY_CHILD_TIMEOUT_SECS",
            "SEARCH_LATENCY_BUILD_BUDGET_SECS", "SEARCH_LATENCY_JOB_TIMEOUT_MINUTES",
        )
        for name in names:
            with self.subTest(name=name):
                env = self.environment()
                del env[name]
                result = subprocess.run(["bash", str(SCRIPT), "preflight"], cwd=self.base, env=env, capture_output=True, text=True, timeout=120)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"{name} is not set to a positive number", result.stderr)
                self.assertIn("until a measured value is reviewed", result.stderr)

    def test_a_run_that_cannot_fit_the_job_is_refused_before_any_measurement(self) -> None:
        # 12 blocks and 6 proofs of the child limit plus the build budget, against the job's own timeout.
        fits = {"SEARCH_LATENCY_CHILD_TIMEOUT_SECS": "1193", "SEARCH_LATENCY_BUILD_BUDGET_SECS": "120", "SEARCH_LATENCY_JOB_TIMEOUT_MINUTES": "360"}
        self.assertEqual(self.run_script("preflight", extra=fits).returncode, 0)
        for name, value in (
            ("SEARCH_LATENCY_CHILD_TIMEOUT_SECS", "1194"),
            ("SEARCH_LATENCY_BUILD_BUDGET_SECS", "127"),
            ("SEARCH_LATENCY_JOB_TIMEOUT_MINUTES", "359"),
        ):
            with self.subTest(name=name):
                result = self.gate(out=self.root / f"out-{name}", extra={**fits, name: value})
                self.refused(result, "the job budget is exceeded")

    def test_the_limits_the_workflow_commits_pass_the_preflight(self) -> None:
        text = (SCRIPT.parent.parent / ".github" / "workflows" / "search-latency.yml").read_text()
        names = ("SEARCH_LATENCY_CHILD_TIMEOUT_SECS", "SEARCH_LATENCY_BUILD_BUDGET_SECS", "SEARCH_LATENCY_JOB_TIMEOUT_MINUTES")
        values = {name: re.search(rf"^      {name}: (\d+)$", text, re.MULTILINE).group(1) for name in names}
        # The floor is not applied to this machine's disk, which the test does not control.
        result = self.run_script("preflight", extra={**values, "SEARCH_LATENCY_MIN_FREE_KIB": "1"})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(re.search(r"^      SEARCH_LATENCY_MIN_FREE_KIB: (\d+)$", text, re.MULTILINE).group(1), "16777216")

    def test_less_free_disk_than_the_floor_is_refused_before_any_measurement(self) -> None:
        result = self.gate(out=self.root / "out-floor", extra={"SEARCH_LATENCY_MIN_FREE_KIB": str(10**11)})
        self.refused(result, "KiB free, need")


class ProfileTest(Case):
    """Task 2.7 (ii): the effective profile is bound, not just the word `release`."""

    def with_manifest(self, name: str, text: str) -> str:
        return self.commit_on_branch(name, {"Cargo.toml": text})

    def test_a_profile_only_difference_is_refused_before_any_measurement(self) -> None:
        cases = {
            "lto": ROOT_MANIFEST.replace('lto = "fat"', 'lto = "thin"'),
            "removed-lto": ROOT_MANIFEST.replace('lto = "fat"\n', ""),
            "added-key": ROOT_MANIFEST.replace("opt-level = 3", "opt-level = 3\ncodegen-units = 1"),
            "package-override": ROOT_MANIFEST.replace("[profile.release.package.foo]\nopt-level = 1", "[profile.release.package.foo]\nopt-level = 2"),
            "new-package-override": ROOT_MANIFEST + "\n[profile.release.package.bar]\nopt-level = 0\n",
            "build-override": ROOT_MANIFEST + "\n[profile.release.build-override]\nopt-level = 2\n",
            "inherits": ROOT_MANIFEST.replace("[profile.release]\n", '[profile.release]\ninherits = "dev"\n', 1),
            "panic": ROOT_MANIFEST.replace("opt-level = 3", 'opt-level = 3\npanic = "abort"'),
            "type-only": ROOT_MANIFEST.replace('lto = "fat"', "lto = true"),
            # Not necessarily the profile `cargo test --release` uses, or a package outside
            # the build graph: cargo's rules decide that, so any difference is refused.
            "other-profile": ROOT_MANIFEST + "\n[profile.dev]\ndebug = 0\n",
            "package-not-built": ROOT_MANIFEST + "\n[profile.release.package.not-in-the-graph]\nopt-level = 0\n",
        }
        for name, text in cases.items():
            with self.subTest(case=name):
                self.log.unlink(missing_ok=True)
                tip = self.with_manifest(f"profile-{name}", text)
                self.refused(self.gate(tip=tip, out=self.root / f"out-{name}"), "effective build profiles differ")
                self.assertTrue((self.root / f"out-{name}" / "profile-baseline.txt").exists())
                self.assertTrue((self.root / f"out-{name}" / "profile-candidate.txt").exists())

    def test_equivalent_profiles_pass_whatever_their_spelling_order_or_checkout_path(self) -> None:
        respelled = """# the same settings, written differently
[workspace]
members=[]
[profile.release.package.foo]   # a comment
opt-level   =   1

[profile.release]
lto = "fat"
opt-level = 3
[profile.release.build-override]
[profile.dev]
"""
        tip = self.with_manifest("respelled", respelled)

        result = self.gate(tip=tip)

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        out = self.root / "out"
        baseline = (out / "profile-baseline.txt").read_text()
        self.assertEqual(baseline, (out / "profile-candidate.txt").read_text())
        self.assertEqual(
            baseline.splitlines(),
            ['profile.release.lto = "fat"', "profile.release.opt-level = 3", "profile.release.package.foo.opt-level = 1"],
        )
        self.assertNotIn(str(self.base), baseline)
        run = (out / "run.txt").read_text()
        self.assertRegex(run, r"profile_tables_hash=[0-9a-f]{40}")
        self.assertEqual(len(self.measuring()), 19)

    def test_a_manifest_that_cannot_be_read_stops_the_run(self) -> None:
        tip = self.with_manifest("broken", "[profile.release\nlto = 1\n")

        self.refused(self.gate(tip=tip), "cannot read the build profile")


if __name__ == "__main__":
    unittest.main()
