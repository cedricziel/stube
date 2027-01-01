"""Select CI jobs from NUL-delimited paths, including both sides of moves."""

import json
import os
import re
import subprocess

ALL = {"rust", "architecture", "deny", "dart", "api", "web", "specs", "machete", "semver", "image", "restore-drill", "swift"}
SERVER = {"rust", "architecture", "api", "image"}
WEB = {"web", "architecture", "image"}


def drills(path: str) -> bool:
    """Whether a change can alter what the restore drill proves."""
    if path.endswith(".md"):
        return False
    return path.startswith(("deploy/", "server/crates/stube-ops/", "server/crates/stube-db/")) or bool(
        re.match(r"server/crates/[^/]+/migrations/", path)
    )


def decodes(path: str) -> bool:
    """Whether a change can alter what the decoder tests prove: the real media programs run
    through the real sandbox launcher (`deploy/tests/decoder_tests.sh`). Not part of `ALL`: a
    push to main does not run them, the daily schedule of `decoder-tests.yml` does."""
    if path.endswith(".md"):
        return False
    return path.startswith(
        (
            "server/crates/stube-sandbox/",
            "server/crates/stube-photos-sandbox/",
            "server/crates/stube-document-text/",
            "server/crates/stube-thumbnails/src/decode.rs",
            "server/crates/stube-thumbnails/src/job",
            "server/crates/stube-thumbnails/testdata/",
            "server/crates/stube-image-size/",
            "server/crates/stube-photos/src/derive/",
            "server/crates/stube-files/testdata/pdf/",
        )
    ) or path in {
        "server/crates/stube-photos/src/derive.rs",
        "server/crates/stube-photos/src/extract.rs",
        "server/crates/stube-files/src/pdf_text.rs",
        "server/crates/stube-files/src/content_text.rs",
        "server/crates/stube-files/tests/pdf_text.rs",
        "server/crates/stube-files/src/page_reader.rs",
        "server/crates/stube-files/tests/scan_text.rs",
        "server/crates/stube-files/src/document_text.rs",
        "server/crates/stube/tests/files_document_text.rs",
        "server/crates/stube/tests/files_office_search.rs",
        "deploy/image/runtime-packages.txt",
        "deploy/tests/decoder_tests.sh",
        ".github/workflows/decoder-tests.yml",
    }


def embeds(path: str) -> bool:
    """Whether a change can alter the photo worker's image or what its published model answers.
    Not part of `ALL`: after a push to main `edge.yml` asks this about every change since the
    published image (`ml_image.py`), and the weekly schedule of `ml-models.yml` checks the answers."""
    if path.endswith(".md"):
        return False
    return path.startswith("server/crates/stube-ml") or path in {
        ".github/workflows/ml-image.yml",
        ".github/workflows/ml-models.yml",
        "deploy/tests/ml_image_test.sh",
        "Cargo.lock",
        "Cargo.toml",
        "rust-toolchain.toml",
    }


def affected(path: str) -> set[str]:
    return (
        jobs_for(path)
        | ({"restore-drill"} if drills(path) else set())
        | ({"decoder-tests"} if decodes(path) else set())
        | ({"ml-models", "ml-image"} if embeds(path) else set())
    )


def jobs_for(path: str) -> set[str]:
    if path.startswith("openspec/") or path == "scripts/check-requires.py":
        return {"specs"}
    if path == "docs/design/tokens.json":
        return {"web"}
    if path in {"docs/design/stube-mark.svg", "docs/design/stube-mark-candidate.svg"}:
        return {"web", "image"}
    if path.startswith("design/"):
        return {"web", "dart"}
    if path == "clients/tools/stube_api_gen/test/fixtures/utoipa.json":
        return {"dart", "api", "rust"}
    if path in {
        "clients/packages/stube_tokens/lib/src/icons.g.dart",
        "clients/packages/stube_tokens/lib/src/tokens.g.dart",
    }:
        return {"dart", "architecture", "web"}
    if path == "docs/operations/photo-worker.md":
        # Tests compare its Compose example with the stack and start its token service.
        return {"architecture", "ml-image"}
    if path == "docs/sign-in-providers.md":
        # Its guide test checks the deny guidance and the shipped Compose pass-through.
        return {"architecture"}
    if path == "docs/build-a-module.md":
        # A test compares its workflow with the one of the example.
        return {"architecture"}
    if path == ".claude/skills/verify/SKILL.md":
        return {"architecture"}
    if path.endswith(".md") and not path.startswith(("web/", "server/")):
        return set()
    # Web tests load these from outside the web workspaces.
    if path.startswith((
        "clients/packages/stube_module/assets/host/",
        "clients/packages/stube_module/test/fixtures/",
        "clients/packages/stube_module/web/",
    )):
        return {"web", "dart", "architecture"}
    if path.startswith("clients/swift/"):
        return {"swift", "api"} if "/Generated/" in path else {"swift", "architecture"}
    if path.startswith("clients/"):
        if "/test/" in path or "/tests/" in path:
            return {"dart"}
        jobs = {"architecture"}
        if not path.startswith(("clients/fastlane/", "clients/Gemfile", "clients/.ruby-version")):
            jobs.add("dart")
        if path.startswith(("clients/tools/stube_api_gen/", "clients/packages/stube_api/")) or path in {
            "clients/pubspec.yaml",
            "clients/pubspec.lock",
            "clients/.fvmrc",
        }:
            jobs.add("api")
        return jobs
    if path in {".prettierrc.json", ".prettierignore", "eslint.config.js", "eslint-suppressions.json", "vitest.config.ts"}:
        return {"web"}
    if path == "web/packages/sdk/src/contract.ts":
        return WEB | {"dart"}
    if path == "web/packages/sdk/src/index.ts":
        return WEB | SERVER | {"dart"}
    # The generated types and the version and options of their generator.
    # TypeScript, which prints them, has its version in the workspace file.
    if path.startswith("web/packages/sdk/src/generated/") or path in {
        "web/packages/sdk/package.json",
        "pnpm-workspace.yaml",
    }:
        return WEB | {"api"}
    if path in {
        "web/packages/sdk/shared-specifiers.json",
        "web/packages/tokens/dist/tokens.css",
    }:
        return WEB | SERVER
    if path.startswith("web/") or re.match(r"server/crates/[^/]+/web/", path):
        if "/test/" in path or "/tests/" in path or path.endswith(".md"):
            return {"web"}
        return WEB
    if path in {
        ".nvmrc",
        "package.json",
        "pnpm-lock.yaml",
        "tsconfig.base.json",
        "tsconfig.json",
    }:
        return WEB
    if path.startswith("actions/"):
        return {"architecture"}
    if path.startswith("examples/modules/"):
        # A script test reads the example's manifest and workflow.
        return {"rust", "architecture"}
    if path == "server/openapi.json":
        return {"api"}
    if path in {"clippy.toml", "rustfmt.toml"}:
        return {"rust"}
    if path == "deny.toml":
        return {"deny"}
    if path == "scripts/sdk-semver.sh":
        return {"semver"}
    if path in {"Cargo.lock", "rust-toolchain.toml"}:
        return SERVER | {"deny", "semver"}
    if path == "Cargo.toml" or path.endswith("/Cargo.toml"):
        return SERVER | {"deny", "semver", "machete"}
    if re.match(r"server/crates/[^/]+/(tests|benches|examples)/", path):
        return {"rust", "machete"}
    if path.startswith("server/crates/"):
        jobs = SERVER | {"machete"}
        if path.startswith(tuple(f"server/crates/stube-identity/{part}/" for part in ("static", "templates", "testdata"))):
            jobs.add("web")
        if path.startswith("server/crates/stube-sdk/"):
            jobs.add("semver")
        if path in {"server/crates/stube-sdk/src/web_contract.rs", "server/crates/stube-web/src/serve.rs"}:
            jobs.add("dart")
        if path == "server/crates/stube-sdk/src/icons.rs":
            jobs.add("web")
        return jobs
    if path.startswith(("deploy/", "scripts/check-deploy.py")) or path == ".github/workflows/images.yml":
        return {"image", "architecture"}
    if path in {"server/Dockerfile", ".dockerignore", ".hadolint.yaml", "LICENSE"}:
        return {"image"}
    if path in {".github/workflows/ci.yml", "scripts/pr_jobs.py", "Makefile"}:
        return ALL
    if path.startswith(("scripts/", "tools/ml-export/", ".github/workflows/")):
        return {"architecture"}
    if path in {
        ".github/dependabot.yml",
        "release-please-config.json",
        ".release-please-manifest.json",
        "t3.json",
    }:
        return set()
    if path.startswith(("docs/", ".agents/", ".claude/", "assets/", "website/")):
        return set()
    return ALL


def selected_jobs(filter_pr: bool) -> set[str]:
    if not filter_pr:
        return ALL
    # The first parent of GitHub's test merge is the PR base. Treat a move
    # as a deletion and addition so both workspaces get checked.
    diff = subprocess.check_output(["git", "diff", "--no-renames", "--name-only", "-z", "HEAD^1", "HEAD"])
    jobs = set()
    for path in diff.split(b"\0"):
        if path:
            jobs.update(affected(os.fsdecode(path)))
    return jobs


if __name__ == "__main__":
    jobs = selected_jobs(os.environ["FILTER_PR"] == "true")
    print("jobs=" + json.dumps(sorted(jobs)))
