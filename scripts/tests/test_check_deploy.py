from __future__ import annotations

import copy
import importlib.util
import os
import shutil
import stat
import subprocess
import tempfile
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

    def test_photos_runtime_includes_av1_encoder_and_media_tools(self) -> None:
        packages = {
            line.split("#", 1)[0].strip()
            for line in (check_deploy.ROOT / "deploy/image/runtime-packages.txt")
            .read_text()
            .splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        }

        self.assertTrue(
            {
                "ffmpeg",
                "libheif-plugin-aomenc",
                "libheif1",
                "libvips-tools",
            }.issubset(packages)
        )

    def test_database_healthcheck_waits_for_tcp(self) -> None:
        # The image's first-run server listens on the socket only, so a socket check
        # reports healthy before `upgrade` can connect.
        compose = (check_deploy.ROOT / "deploy/compose/compose.yaml").read_text()

        self.assertRegex(compose, r"pg_isready -h 127\.0\.0\.1 ")

    def test_unpinned_from_is_reported(self) -> None:
        dockerfile = "FROM rust:1-trixie AS build\nFROM build AS again\n" + DOCKERFILE
        errors = image_errors(dockerfile)
        self.assertEqual(len(errors), 1)
        self.assertIn("server/Dockerfile:1", errors[0])
        self.assertIn("rust:1-trixie", errors[0])

    def test_the_worker_image_pins_its_bases_and_downloads(self) -> None:
        path = "server/crates/stube-ml/Dockerfile"
        dockerfile = (check_deploy.ROOT / path).read_text()
        self.assertEqual(check_deploy.check_pins(path, dockerfile), [])
        loose = dockerfile.replace("ADD --checksum=", "ADD --chown=0:0 --link=", 1) + "FROM debian:trixie-slim\n"
        errors = check_deploy.check_pins(path, loose)
        self.assertEqual(len(errors), 2, errors)
        self.assertIn("has no --checksum", errors[0])
        self.assertIn("`FROM debian:trixie-slim` has no sha256 digest", errors[1])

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


HAS_COMPOSE = shutil.which("docker") is not None and (
    subprocess.run(["docker", "compose", "version"], capture_output=True).returncode == 0
)
PUBLIC_URL = "https://stube.example.test"


@unittest.skipUnless(HAS_COMPOSE, "needs the docker compose CLI (no daemon)")
class ComposeTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.config = check_deploy.render_compose({"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL})

    def errors(self, mutate) -> list[str]:
        config = copy.deepcopy(self.config)
        mutate(config)
        return check_deploy.check_compose(config)

    def test_shipped_stack_passes(self) -> None:
        self.assertEqual(check_deploy.check_compose(self.config), [])

    def test_compose_config_lists_seven_services(self) -> None:
        self.assertEqual(
            set(self.config["services"]), {"db", "upgrade", "stube", "ml-models", "ml", "backup", "geo-data"}
        )

    def test_database_volume_can_target_a_verified_major_upgrade_copy(self) -> None:
        config = check_deploy.render_compose(
            {"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL, "STUBE_DB_VOLUME_NAME": "ix-stube-pg19-rehearsal_target_data"}
        )
        self.assertEqual(config["volumes"]["db"]["name"], "ix-stube-pg19-rehearsal_target_data")

    def test_database_data_path_is_pinned_for_major_version_changes(self) -> None:
        def use_image_default_path(config: dict) -> None:
            config["services"]["db"]["environment"].pop("PGDATA")

        errors = self.errors(use_image_default_path)
        self.assertEqual(len(errors), 1)
        self.assertIn("PGDATA", errors[0])

    def test_missing_public_url_fails_before_start(self) -> None:
        with self.assertRaises(check_deploy.ComposeError) as raised:
            check_deploy.render_compose({"STUBE_SERVER__PUBLIC_URL": ""})
        self.assertIn("STUBE_SERVER__PUBLIC_URL", str(raised.exception))

    def test_depends_on_conditions(self) -> None:
        def stube_waits_for_ml(config: dict) -> None:
            config["services"]["stube"]["depends_on"]["ml"] = {"condition": "service_started"}

        def upgrade_waits_for_start_only(config: dict) -> None:
            config["services"]["upgrade"]["depends_on"]["db"]["condition"] = "service_started"

        for mutate in (stube_waits_for_ml, upgrade_waits_for_start_only):
            with self.subTest(mutate=mutate.__name__):
                self.assertEqual(len(self.errors(mutate)), 1)

    def test_every_stube_service_is_hardened(self) -> None:
        for key in ("read_only", "tmpfs", "cap_drop", "security_opt", "user"):
            with self.subTest(key=key):
                errors = self.errors(lambda config: config["services"]["backup"].pop(key))
                self.assertEqual(len(errors), 1)
                self.assertIn("backup", errors[0])
                self.assertIn(key, errors[0])

    def test_only_stube_publishes_a_port(self) -> None:
        def publish_db(config: dict) -> None:
            config["services"]["db"]["ports"] = [{"target": 5432, "published": "5432", "host_ip": "127.0.0.1"}]

        def publish_admin(config: dict) -> None:
            config["services"]["stube"]["ports"].append({"target": 9464, "published": "9464", "host_ip": "127.0.0.1"})

        for mutate in (publish_db, publish_admin):
            with self.subTest(mutate=mutate.__name__):
                self.assertEqual(len(self.errors(mutate)), 1)

    def test_db_ml_and_fetchers_are_networked_correctly(self) -> None:
        def db_on_frontend(config: dict) -> None:
            config["services"]["db"]["networks"]["frontend"] = None

        def fetcher_on_backend(config: dict) -> None:
            config["services"]["ml-models"]["networks"]["backend"] = None

        def backend_with_egress(config: dict) -> None:
            config["networks"]["backend"].pop("internal")

        for mutate in (db_on_frontend, fetcher_on_backend, backend_with_egress):
            with self.subTest(mutate=mutate.__name__):
                self.assertEqual(len(self.errors(mutate)), 1)

    def test_forbidden_options_are_rejected(self) -> None:
        for key, value in (
            ("privileged", True),
            ("network_mode", "host"),
            ("pid", "host"),
            ("image", "ghcr.io/cedricziel/stube:latest"),
            ("image", "ghcr.io/cedricziel/stube@sha256:" + "a" * 64),
        ):
            with self.subTest(key=key):
                errors = self.errors(lambda config: config["services"]["stube"].__setitem__(key, value))
                self.assertTrue(any("stube" in error and key in error for error in errors), errors)
        socket = {"type": "bind", "source": "/var/run/docker.sock", "target": "/var/run/docker.sock"}
        errors = self.errors(lambda config: config["services"]["upgrade"]["volumes"].append(socket))
        self.assertTrue(any("docker.sock" in error for error in errors), errors)

    def test_recovery_overlay(self) -> None:
        config = check_deploy.render_compose({
            "STUBE_SERVER__PUBLIC_URL": PUBLIC_URL,
            "STUBE_BACKUP_PATH": "/mnt/offsite/stube",
            "COMPOSE_FILE": "compose.yaml:compose.recovery.yaml",
        })
        mounts = {v["target"]: v for v in config["services"]["upgrade"]["volumes"]}
        self.assertEqual(mounts["/data"]["source"], "data")
        self.assertEqual(mounts["/recovery"]["source"], "/mnt/offsite/stube")
        self.assertTrue(mounts["/recovery"]["read_only"])
        self.assertFalse(mounts["/recovery"].get("bind", {}).get("create_host_path", False))

    def test_backup_overlay(self) -> None:
        config = check_deploy.render_compose({
            "STUBE_SERVER__PUBLIC_URL": PUBLIC_URL,
            "STUBE_BACKUP_PATH": "/mnt/offsite/stube",
            "COMPOSE_FILE": "compose.yaml:compose.backup.yaml",
        })
        mounts = config["services"]["backup"]["volumes"]
        destination = next(m for m in mounts if m["target"] == "/backups")
        self.assertEqual(destination["source"], "/mnt/offsite/stube")
        self.assertEqual(destination["type"], "bind")
        self.assertFalse(destination.get("bind", {}).get("create_host_path", False))
        self.assertEqual(check_deploy.check_compose(config), [])

    def test_upgrade_service_runs_the_copy_step(self) -> None:
        # Provisioning first, then the copy step, with the backup login's folder named for that
        # command alone: the recovery overlay runs `restore` and `verify` on the same service
        # with the application login, so the folder is not a service-wide setting.
        upgrade = self.config["services"]["upgrade"]
        command = " ".join(upgrade["entrypoint"])
        self.assertRegex(command, r"provision\.sh\s*&&\s*STUBE_OPS__SECRETS_DIR=/backups/db exec stube upgrade$")
        self.assertNotIn("STUBE_OPS__SECRETS_DIR", upgrade["environment"])
        # No overlay, no destination: the step says so and the update goes on.
        self.assertNotIn("STUBE_BACKUP__DIR", upgrade["environment"])
        self.assertNotIn("/destination", {v["target"] for v in upgrade["volumes"]})
        self.assertIn("STUBE_UPGRADE__WITHOUT_COPY", upgrade["environment"])
        # What it decides reaches the server as `update.json` next to the master key, on the keys
        # volume both mount writable. It is no setting: an older server refuses one it does not know.
        for name in ("upgrade", "stube"):
            keys = next(v for v in self.config["services"][name]["volumes"] if v["target"] == "/keys")
            self.assertEqual(keys["source"], "keys")
            self.assertFalse(keys.get("read_only", False), name)
            self.assertNotIn("STUBE_SERVER__UPDATE_RECORD_FILE", self.config["services"][name]["environment"])
        # The step needs the backup login and nothing of the server's.
        sources = {v["source"] for v in upgrade["volumes"]}
        self.assertIn("backup_keys", sources)

    def test_backup_overlay_gives_the_copy_step_the_destination(self) -> None:
        config = check_deploy.render_compose({
            "STUBE_SERVER__PUBLIC_URL": PUBLIC_URL,
            "STUBE_BACKUP_PATH": "/mnt/offsite/stube",
            "COMPOSE_FILE": "compose.yaml:compose.backup.yaml",
        })
        upgrade = config["services"]["upgrade"]
        self.assertEqual(upgrade["environment"]["STUBE_BACKUP__DIR"], "/destination")
        destination = next(v for v in upgrade["volumes"] if v["target"] == "/destination")
        self.assertEqual(destination["source"], "/mnt/offsite/stube")
        self.assertFalse(destination.get("read_only", False))
        self.assertFalse(destination.get("bind", {}).get("create_host_path", False))
        self.assertEqual(check_deploy.check_compose(config), [])

    def test_the_switch_reaches_the_copy_step(self) -> None:
        config = check_deploy.render_compose({
            "STUBE_SERVER__PUBLIC_URL": PUBLIC_URL,
            "STUBE_UPGRADE__WITHOUT_COPY": "true",
        })
        self.assertEqual(config["services"]["upgrade"]["environment"]["STUBE_UPGRADE__WITHOUT_COPY"], "true")

    def test_backup_credential_is_isolated(self) -> None:
        services = self.config["services"]
        readers = {name for name, service in services.items()
                   if any(v.get("source") == "backup_keys" for v in service.get("volumes", []))}
        self.assertEqual(readers, {"backup", "upgrade"})
        self.assertNotIn("keys", {v.get("source") for v in services["backup"]["volumes"]})

    def test_named_volumes_and_modes(self) -> None:
        self.assertEqual(set(self.config["volumes"]), {"db", "data", "keys", "backups", "models", "backup_keys"})

        def mount(service: str, target: str):
            def find(config: dict) -> dict:
                return next(v for v in config["services"][service]["volumes"] if v["target"] == target)

            return find

        for service, target in (("stube", "/backups"), ("backup", "/data"), ("backup", "/keys"), ("ml", "/models")):
            with self.subTest(service=service, target=target):
                errors = self.errors(lambda config: mount(service, target)(config).pop("read_only"))
                self.assertEqual(len(errors), 1)

    def test_no_password_in_config_output(self) -> None:
        text = check_deploy.render_compose({"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL}, raw=True)
        self.assertNotRegex(text.lower(), r"password[^_\"]*\"?\s*:\s*\"[^/\"]")
        self.assertNotRegex(text, r"postgres://[^\s\"]*:[^\s\"]*@")

    def test_ml_has_the_stated_limits(self) -> None:
        # Design D0: 1.5 GB, 2 cores, and a quarter of the normal weight when others need them.
        worker = self.config["services"]["ml"]
        self.assertEqual(int(worker["mem_limit"]), 1536 * 1024 * 1024)
        self.assertEqual(float(worker["cpus"]), 2)
        self.assertEqual(worker["cpu_shares"], 256)
        self.assertEqual(worker["environment"]["STUBE_ML_MAX_MEMORY"], "1GiB")
        changed = check_deploy.render_compose(
            {"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL, "STUBE_ML_MEMORY": "2g", "STUBE_ML_CPUS": "1.5"}
        )["services"]["ml"]
        self.assertEqual((int(changed["mem_limit"]), float(changed["cpus"])), (2 * 1024**3, 1.5))
        for key in ("mem_limit", "cpus", "cpu_shares"):
            with self.subTest(key=key):
                errors = self.errors(lambda config: config["services"]["ml"].pop(key))
                self.assertEqual(len(errors), 1)
                self.assertIn(key, errors[0])

    def test_ml_is_off_without_its_profile(self) -> None:
        for name in ("ml", "ml-models"):
            self.assertEqual(self.config["services"][name]["profiles"], ["ml"])
        # An older server refuses a setting it does not know, so the server gets these only when
        # the operator sets them. Then a new Compose file still starts an older image.
        settings = {"STUBE_MODULES__PHOTOS__ML_URL", "STUBE_MODULES__PHOTOS__ML_TOKEN_FILE"}
        environment = self.config["services"]["stube"]["environment"]
        self.assertEqual({key: environment[key] for key in settings}, dict.fromkeys(settings))

    def test_stube_and_ml_read_the_same_token_file(self) -> None:
        example = (check_deploy.ROOT / "deploy/compose/.env.example").read_text()
        lines = dict(line[2:].split("=", 1) for line in example.splitlines() if line.startswith("# STUBE_MODULES__PHOTOS__ML"))
        config = check_deploy.render_compose({"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL, **lines})
        stube, worker = config["services"]["stube"], config["services"]["ml"]
        self.assertEqual(stube["environment"]["STUBE_MODULES__PHOTOS__ML_URL"], "http://ml:8091")

        def file(service: dict, path: str) -> tuple[str, str]:
            mount = next(v for v in service["volumes"] if path.startswith(v["target"] + "/"))
            inside = mount.get("volume", {}).get("subpath", "")
            return mount["source"], str(Path(inside) / Path(path).relative_to(mount["target"]))

        token = file(stube, stube["environment"]["STUBE_MODULES__PHOTOS__ML_TOKEN_FILE"])
        self.assertEqual(token, ("keys", "ml/token"))
        self.assertEqual(token, file(worker, worker["environment"]["STUBE_ML_TOKEN_FILE"]))

    def test_the_models_that_are_fetched_are_served(self) -> None:
        for profile in ("default", "quality"):
            config = check_deploy.render_compose({"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL, "STUBE_ML_PROFILE": profile})
            for name in ("ml", "ml-models"):
                self.assertEqual(config["services"][name]["environment"]["STUBE_ML_MODELS"], profile)

    def test_plain_compose_example_of_the_guide_matches_the_stack(self) -> None:
        guide = (check_deploy.ROOT / "docs/operations/photo-worker.md").read_text()
        example = guide.split("```yaml\n")[1].split("```")[0]
        # The reader's own service has an image; the example only adds to it.
        plain = check_deploy.render_text(example.replace("# Your own lines stay here.", "image: stube:own"))
        ours, services = self.config["services"], plain["services"]
        self.assertEqual(set(services), {"stube", "ml-token", "ml-models", "ml"})
        same = ("image", "command", "mem_limit", "cpus", "cpu_shares", "healthcheck", "stop_grace_period", "restart")
        for name in ("ml", "ml-models"):
            for key in (*same, *check_deploy.HARDENING):
                with self.subTest(service=name, key=key):
                    self.assertEqual(services[name].get(key), ours[name].get(key))
            self.assertEqual(services[name]["environment"], ours[name]["environment"])
            self.assertNotIn("ports", services[name])
            self.assertNotIn("profiles", services[name])
        # The worker reaches the server and nothing else, and only the download has a way out.
        self.assertEqual(set(services["ml"]["networks"]), {"ml"})
        self.assertTrue(plain["networks"]["ml"]["internal"])
        self.assertIn("ml", services["stube"]["networks"])
        self.assertIn("default", services["stube"]["networks"])
        self.assertNotIn("ml", services["ml-models"]["networks"])
        self.assertEqual(services["ml-token"]["network_mode"], "none")
        # Both read the file that `ml-token` writes, and cannot change it.
        environment = services["stube"]["environment"]
        self.assertEqual(environment["STUBE_MODULES__PHOTOS__ML_URL"], "http://ml:8091")
        self.assertEqual(environment["STUBE_MODULES__PHOTOS__ML_TOKEN_FILE"], services["ml"]["environment"]["STUBE_ML_TOKEN_FILE"])
        for name, read_only in (("stube", True), ("ml", True), ("ml-token", False)):
            mount = next(v for v in services[name]["volumes"] if v["target"] == "/run/ml")
            self.assertEqual((mount["source"], mount.get("read_only", False)), ("ml_token", read_only))
        self.assertTrue(next(v for v in services["ml"]["volumes"] if v["target"] == "/models")["read_only"])
        for name in ("stube", "ml"):
            self.assertEqual(services[name]["depends_on"]["ml-token"]["condition"], "service_completed_successfully")

    def test_agent_access_is_off_until_env_turns_it_on(self) -> None:
        def setting(config: dict) -> str | None:
            return config["services"]["stube"]["environment"].get("STUBE_MCP__ENABLED")

        self.assertEqual(setting(self.config), "false")
        enabled = check_deploy.render_compose(
            {"STUBE_SERVER__PUBLIC_URL": PUBLIC_URL, "STUBE_MCP__ENABLED": "true"}
        )
        self.assertEqual(setting(enabled), "true")

    def test_published_port_binds_loopback_by_default(self) -> None:
        self.assertEqual([port["host_ip"] for port in self.config["services"]["stube"]["ports"]], ["127.0.0.1"])


class InitScriptTest(unittest.TestCase):
    def test_the_worker_token_is_created_once_and_kept(self) -> None:
        script = check_deploy.ROOT / "deploy/tests/ml_token_test.sh"
        result = subprocess.run([str(script)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_init_creates_env_and_secret_once(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            shutil.copy(check_deploy.ROOT / "deploy/compose/init.sh", directory)
            shutil.copy(check_deploy.ROOT / "deploy/compose/.env.example", directory)
            shutil.copy(check_deploy.ROOT / "deploy/compose/provision.sh", directory)
            script = os.path.join(directory, "init.sh")
            subprocess.run(["sh", script], check=True, capture_output=True)
            secret = os.path.join(directory, "secrets", "db_admin_password")
            first = Path(secret).read_text()
            self.assertRegex(first, r"^[0-9a-f]{64}$")
            self.assertEqual(stat.S_IMODE(os.stat(os.path.dirname(secret)).st_mode), 0o700)
            with open(os.path.join(directory, ".env"), "a") as env:
                env.write("STUBE_SERVER__PUBLIC_URL=https://kept.test\n")
            subprocess.run(["sh", script], check=True, capture_output=True)
            self.assertEqual(Path(secret).read_text(), first)
            self.assertIn("https://kept.test", Path(directory, ".env").read_text())


class WorkflowTest(unittest.TestCase):
    def test_pr_image_job_has_read_only_packages_permission(self) -> None:
        ci = (check_deploy.ROOT / ".github/workflows/ci.yml").read_text()
        self.assertEqual(check_deploy.job_permissions(ci, "image"), {"contents": "read", "packages": "read"})

    def test_edge_job_can_write_packages_through_the_reusable_workflow(self) -> None:
        workflows = check_deploy.ROOT / ".github/workflows"
        self.assertEqual(
            check_deploy.job_permissions((workflows / "edge.yml").read_text(), "image"),
            {"contents": "read", "packages": "write"},
        )
        # A called workflow's own top-level permissions would cap the caller's grant.
        self.assertNotRegex((workflows / "images.yml").read_text(), r"(?m)^permissions:")

    def test_the_worker_image_is_built_in_ci_and_published_from_main(self) -> None:
        workflows = check_deploy.ROOT / ".github/workflows"
        for workflow, packages in (("ci.yml", "read"), ("edge.yml", "write")):
            text = (workflows / workflow).read_text()
            self.assertIn("    uses: ./.github/workflows/ml-image.yml\n", text)
            self.assertEqual(
                check_deploy.job_permissions(text, "ml-image"), {"contents": "read", "packages": packages}
            )
        image = (workflows / "ml-image.yml").read_text()
        self.assertIn("run: deploy/tests/ml_image_test.sh stube-ml:ci\n", image)
        self.assertNotRegex(image, r"(?m)^permissions:")

    def test_job_permissions_reads_the_named_job_only(self) -> None:
        workflow = "jobs:\n  a:\n    permissions:\n      packages: write\n  b:\n    permissions:\n      packages: read\n"
        self.assertEqual(check_deploy.job_permissions(workflow, "b"), {"packages": "read"})


if __name__ == "__main__":
    unittest.main()
