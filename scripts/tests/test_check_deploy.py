from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "check-deploy.py"
_spec = importlib.util.spec_from_file_location("check_deploy", SCRIPT)
check_deploy = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(check_deploy)

DIGEST = "sha256:" + "a" * 64
VERSIONS = {"database": {"image": "pgvector/pgvector", "tag": "0.8.7-pg17-trixie", "digest": DIGEST, "major": 17}}
PACKAGES = "ca-certificates  # distribution: TLS roots\ntzdata  # distribution: time zones\n"
DOCKERFILE = f"""\
FROM debian:trixie-slim@{DIGEST} AS runtime
ARG PG_MAJOR=17
COPY runtime-packages.txt /tmp/
RUN apt-get update \\
 && apt-get install -y --no-install-recommends $(sed 's/#.*//' /tmp/runtime-packages.txt) postgresql-client-${{PG_MAJOR}}
"""


def image_errors(dockerfile: str = DOCKERFILE, packages: str = PACKAGES, versions: dict = VERSIONS) -> list[str]:
    return check_deploy.check_image("server/Dockerfile", dockerfile, packages, versions)


class ImageRulesTest(unittest.TestCase):
    def test_valid_inputs_pass(self) -> None:
        self.assertEqual(image_errors(), [])

    def test_unpinned_from_is_reported(self) -> None:
        dockerfile = "FROM rust:1-trixie AS build\nFROM build AS again\n" + DOCKERFILE
        errors = image_errors(dockerfile)
        self.assertEqual(len(errors), 1)
        self.assertIn("server/Dockerfile:1", errors[0])
        self.assertIn("rust:1-trixie", errors[0])

    def test_undeclared_package_fails_naming_it(self) -> None:
        dockerfile = DOCKERFILE + "RUN apt-get install -y --no-install-recommends ffmpeg tzdata\n"
        errors = image_errors(dockerfile)
        self.assertEqual(len(errors), 1)
        self.assertIn("ffmpeg", errors[0])
        self.assertIn("runtime-packages.txt", errors[0])

    def test_undeclared_package_is_found_in_other_spellings(self) -> None:
        for install in (
            "RUN apt-get -y install ffmpeg\n",
            "RUN apt install ffmpeg\n",
            "RUN apt-get install -y \\\n# a comment\n    ffmpeg\n",
        ):
            with self.subTest(install=install):
                errors = image_errors(DOCKERFILE + install)
                self.assertEqual(len(errors), 1)
                self.assertIn("ffmpeg", errors[0])

    def test_build_stage_packages_are_not_runtime_packages(self) -> None:
        build_stage = f"FROM node:26-trixie-slim@{DIGEST} AS web\nRUN apt-get install -y make\n"
        self.assertEqual(image_errors(build_stage + DOCKERFILE), [])

    def test_package_line_needs_owner_and_reason(self) -> None:
        errors = image_errors(packages="ffmpeg\n")
        self.assertEqual(len(errors), 1)
        self.assertIn("ffmpeg", errors[0])

    def test_client_major_must_equal_database_major(self) -> None:
        errors = image_errors(DOCKERFILE.replace("PG_MAJOR=17", "PG_MAJOR=16"))
        self.assertEqual(len(errors), 1)
        self.assertIn("16", errors[0])
        self.assertIn("17", errors[0])

    def test_database_tag_must_name_its_major(self) -> None:
        versions = {"database": {**VERSIONS["database"], "tag": "0.8.7-pg18-trixie"}}
        self.assertEqual(len(image_errors(versions=versions)), 1)

    def test_database_major_is_compared_as_a_number(self) -> None:
        versions = {"database": {**VERSIONS["database"], "major": 1}}
        dockerfile = DOCKERFILE.replace("PG_MAJOR=17", "PG_MAJOR=1")
        self.assertEqual(len(image_errors(dockerfile, versions=versions)), 1)

    def test_database_digest_is_required(self) -> None:
        versions = {"database": {**VERSIONS["database"], "digest": ""}}
        self.assertEqual(len(image_errors(versions=versions)), 1)


class NodeVersionTest(unittest.TestCase):
    def test_node_image_must_match_nvmrc(self) -> None:
        dockerfile = f"FROM node:26.13.0-trixie-slim@{DIGEST} AS web\n"
        errors = check_deploy.check_node_version("server/Dockerfile", dockerfile, "26.14.0\n")
        self.assertEqual(len(errors), 1)
        self.assertIn("26.13.0", errors[0])
        self.assertIn(".nvmrc", errors[0])

    def test_matching_node_image_passes(self) -> None:
        dockerfile = f"FROM node:26.14.0-trixie-slim@{DIGEST} AS web\n"
        self.assertEqual(check_deploy.check_node_version("server/Dockerfile", dockerfile, "26.14.0\n"), [])


if __name__ == "__main__":
    unittest.main()
