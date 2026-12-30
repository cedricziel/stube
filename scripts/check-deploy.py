#!/usr/bin/env python3
"""Checks the deployment inputs (distribution design D2, D9): image pins, runtime packages and the Compose stack.

Usage: scripts/check-deploy.py. Exits 1 and prints one line per problem.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIGEST = re.compile(r"^sha256:[0-9a-f]{64}$")
CLIENT_PACKAGE = "postgresql-client-${PG_MAJOR}"


def logical_lines(text: str) -> list[tuple[int, str]]:
    """Joins backslash continuations; each entry keeps its first line number."""
    lines: list[tuple[int, str]] = []
    start, buffer = 0, ""
    for number, line in enumerate(text.splitlines(), 1):
        if buffer and line.lstrip().startswith("#"):
            continue  # Docker drops comment lines inside a continuation.
        if not buffer:
            start = number
        if line.rstrip().endswith("\\"):
            buffer += line.rstrip()[:-1] + " "
            continue
        lines.append((start, buffer + line))
        buffer = ""
    if buffer:
        lines.append((start, buffer))
    return lines


def declared_packages(path: str, text: str) -> tuple[set[str], list[str]]:
    """Reads `runtime-packages.txt`: `<package>  # <change>: <reason>` per line."""
    packages: set[str] = set()
    errors: list[str] = []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        name, _, comment = line.partition("#")
        name = name.strip()
        if not re.fullmatch(r"[^:\s]+:\s*\S.*", comment.strip()):
            errors.append(f"{path}:{number}: `{name}` needs a trailing `# <change>: <reason>` comment")
        packages.add(name)
    return packages, errors


def installed_packages(line: str) -> list[str]:
    """Package names that an `apt-get install` command line names literally."""
    names: list[str] = []
    for command in re.split(r"&&|;|\|\|?", re.sub(r"\$\([^)]*\)", " ", line)):
        words = command.split()
        tools = [i for i, word in enumerate(words) if word in ("apt-get", "apt")]
        if not tools or "install" not in words[tools[0] :]:
            continue
        for word in words[words.index("install", tools[0]) + 1 :]:
            if not word.startswith("-"):
                names.append(word.split("=", 1)[0])
    return names


def check_pins(dockerfile_path: str, dockerfile: str) -> list[str]:
    """Every base image has a digest and every download a checksum."""
    errors: list[str] = []
    stages: set[str] = set()
    for number, line in logical_lines(dockerfile):
        words = line.split()
        if not words:
            continue
        args = [word for word in words[1:] if not word.startswith("--")]
        if words[0].upper() == "FROM":
            image = args[0]
            if image not in stages and image != "scratch" and not re.search(r"@sha256:[0-9a-f]{64}$", image):
                errors.append(f"{dockerfile_path}:{number}: `FROM {image}` has no sha256 digest")
            if len(args) >= 3 and args[1].upper() == "AS":
                stages.add(args[2])
        elif words[0].upper() == "ADD" and "://" in args[0]:
            if not any(re.fullmatch(r"--checksum=sha256:[0-9a-f]{64}", word) for word in words):
                errors.append(f"{dockerfile_path}:{number}: `ADD {args[0]}` has no --checksum")
    return errors


def check_image(dockerfile_path: str, dockerfile: str, packages_text: str, versions: dict) -> list[str]:
    """The image rules: digest-pinned `FROM`, declared packages, client major equals database major."""
    errors: list[str] = []
    packages_path = "deploy/image/runtime-packages.txt"
    declared, errors_in_list = declared_packages(packages_path, packages_text)
    errors += errors_in_list
    errors += check_pins(dockerfile_path, dockerfile)
    pg_major: str | None = None
    # Only the last stage ships; build stages may install what they need.
    runtime_installs: list[tuple[int, str]] = []
    for number, line in logical_lines(dockerfile):
        words = line.split()
        if words and words[0].upper() == "FROM":
            runtime_installs = []
            pg_major = None
        if match := re.match(r"\s*ARG\s+PG_MAJOR=(\S+)", line):
            pg_major = match.group(1)
        runtime_installs += [(number, name) for name in installed_packages(line)]
    for number, name in runtime_installs:
        if name != CLIENT_PACKAGE and name not in declared:
            errors.append(f"{dockerfile_path}:{number}: package `{name}` is not listed in {packages_path}")

    database = versions.get("database", {})
    major = str(database.get("major", ""))
    if not DIGEST.match(str(database.get("digest", ""))):
        errors.append("deploy/image/versions.toml: [database] digest must be `sha256:<64 hex>`")
    tag_major = re.search(r"-pg(\d+)(?:-|$)", str(database.get("tag", "")))
    if not tag_major or tag_major.group(1) != major:
        errors.append(f"deploy/image/versions.toml: [database] tag `{database.get('tag')}` does not name major {major}")
    if pg_major != major:
        errors.append(
            f"{dockerfile_path}: PostgreSQL client major `ARG PG_MAJOR={pg_major}` differs from the database major {major}"
        )
    return errors


def check_node_version(dockerfile_path: str, dockerfile: str, nvmrc: str) -> list[str]:
    """The web stage's Node image has the version `.nvmrc` names."""
    wanted = nvmrc.strip()
    return [
        f"{dockerfile_path}:{number}: Node image `{match.group(1)}` differs from .nvmrc `{wanted}`"
        for number, line in logical_lines(dockerfile)
        if (match := re.match(r"\s*FROM\s+(?:--\S+\s+)*node:([^-@\s]+)", line, re.IGNORECASE))
        and match.group(1) != wanted
    ]


class ComposeError(Exception):
    """`docker compose config` refused the stack."""


def render_compose(env: dict[str, str], raw: bool = False):
    """`docker compose config` of deploy/compose with every profile, `.env.example` and `env` on top.

    Runs on a copy with a placeholder secret, so it never reads or writes an operator's files.
    """
    with tempfile.TemporaryDirectory() as directory:
        stack = Path(directory) / "compose"
        shutil.copytree(ROOT / "deploy/compose", stack, ignore=shutil.ignore_patterns(".env", "secrets"))
        (stack / "secrets").mkdir()
        (stack / "secrets/db_admin_password").write_text("placeholder\n")
        clean = {k: v for k, v in os.environ.items() if not k.startswith(("STUBE_", "COMPOSE_"))}
        result = subprocess.run(
            ["docker", "compose", "--env-file", ".env.example", "--profile", "*", "config", "--format", "json"],
            cwd=stack,
            env={**clean, **env},
            capture_output=True,
            text=True,
        )
    if result.returncode != 0:
        raise ComposeError(result.stderr.strip())
    return result.stdout if raw else json.loads(result.stdout)


def render_text(text: str) -> dict:
    """`docker compose config` of a file that needs no other file and no setting."""
    clean = {k: v for k, v in os.environ.items() if not k.startswith(("STUBE_", "COMPOSE_"))}
    command = ["docker", "compose", "--project-name", "example", "-f", "-", "config", "--format", "json"]
    with tempfile.TemporaryDirectory() as directory:
        result = subprocess.run(command, input=text, cwd=directory, env=clean, capture_output=True, text=True)
    if result.returncode != 0:
        raise ComposeError(result.stderr.strip())
    return json.loads(result.stdout)


# Compose rules (compose-deployment spec).
HARDENING = {
    "read_only": lambda v: v is True,
    "tmpfs": lambda v: "/tmp" in (v or []),
    "cap_drop": lambda v: v == ["ALL"],
    "security_opt": lambda v: "no-new-privileges:true" in (v or []),
    "user": lambda v: bool(v) and v.split(":")[0] not in ("0", "root"),
}
NETWORKS = {
    "db": {"backend"},
    "upgrade": {"backend"},
    "backup": {"backend"},
    "ml": {"backend"},
    "stube": {"backend", "frontend"},
    "ml-models": {"fetch"},
    "geo-data": {"fetch"},
}
DEPENDS_ON = {
    "upgrade": {"db": "service_healthy"},
    "stube": {"upgrade": "service_completed_successfully"},
    "backup": {"upgrade": "service_completed_successfully"},
    "ml": {"upgrade": "service_completed_successfully", "ml-models": "service_completed_successfully"},
}
READ_ONLY_MOUNTS = {("stube", "/backups"), ("backup", "/data"), ("backup", "/keys"), ("ml", "/models"), ("ml", "/run/ml")}
# The photo worker takes only what a small home server can spare (photo-intelligence D0).
WORKER_LIMITS = ("mem_limit", "cpus", "cpu_shares")
VOLUMES = {"db", "data", "keys", "backups", "models", "backup_keys"}


def check_compose(config: dict) -> list[str]:
    errors: list[str] = []
    services = config.get("services", {})
    if set(services) != set(NETWORKS):
        errors.append(f"compose: services are {sorted(services)}, expected {sorted(NETWORKS)}")
    if set(config.get("volumes", {})) != VOLUMES:
        errors.append(f"compose: volumes are {sorted(config.get('volumes', {}))}, expected {sorted(VOLUMES)}")
    if not config.get("networks", {}).get("backend", {}).get("internal"):
        errors.append("compose: network `backend` must be `internal: true`")
    for name, service in services.items():
        where = f"compose: service `{name}`"
        if name == "db":
            if (service.get("environment") or {}).get("PGDATA") != "/var/lib/postgresql/data":
                errors.append(f"{where} must pin PGDATA to /var/lib/postgresql/data for the existing database volume")
            if "no-new-privileges:true" not in (service.get("security_opt") or []):
                errors.append(f"{where} lacks security_opt no-new-privileges:true")
            if service.get("stop_signal") != "SIGINT" or service.get("stop_grace_period") != "1m0s":
                errors.append(f"{where} needs stop_signal SIGINT and stop_grace_period 60s")
        else:
            errors += [f"{where} lacks hardening `{key}`" for key, ok in HARDENING.items() if not ok(service.get(key))]
        if name == "ml":
            errors += [f"{where} lacks the limit `{key}`" for key in WORKER_LIMITS if not service.get(key)]
        if service.get("privileged"):
            errors.append(f"{where} sets privileged")
        for key in ("network_mode", "pid", "ipc"):
            if service.get(key) == "host":
                errors.append(f"{where} sets {key}: host")
        reference = str(service.get("image", "")).split("@")[0]
        if reference.endswith(":latest") or ":" not in reference.rsplit("/", 1)[-1]:
            errors.append(f"{where} uses image `{reference}` without a tag other than `latest`")
        for mount in service.get("volumes") or []:
            if "docker.sock" in str(mount.get("source", "")):
                errors.append(f"{where} mounts the Docker socket ({mount['source']})")
            if (name, mount.get("target")) in READ_ONLY_MOUNTS and not mount.get("read_only"):
                errors.append(f"{where} must mount {mount['target']} read-only")
        ports = service.get("ports") or []
        if ports and name != "stube":
            errors.append(f"{where} publishes a port; only `stube` may")
        elif any(int(port.get("target", 0)) != 8080 for port in ports):
            errors.append(f"{where} publishes a port other than 8080")
        if name in NETWORKS and set(service.get("networks") or {}) != NETWORKS[name]:
            errors.append(f"{where} is on networks {sorted(service.get('networks') or {})}, expected {sorted(NETWORKS[name])}")
        depends = {dep: (spec or {}).get("condition") for dep, spec in (service.get("depends_on") or {}).items()}
        if name in DEPENDS_ON or depends:
            if depends != DEPENDS_ON.get(name, {}):
                errors.append(f"{where} depends_on {depends}, expected {DEPENDS_ON.get(name, {})}")
    return errors


def job_permissions(workflow: str, job: str) -> dict[str, str]:
    """The `permissions:` map of one job in a workflow file (two-space YAML, as in this repo)."""
    permissions: dict[str, str] = {}
    in_job = in_permissions = False
    for line in workflow.splitlines():
        if re.match(r"^  \S", line):
            in_job = line.strip() == f"{job}:"
            in_permissions = False
        elif in_job and re.match(r"^    permissions:\s*$", line):
            in_permissions = True
        elif in_job and in_permissions and (match := re.match(r"^      ([\w-]+):\s*(\S+)", line)):
            permissions[match.group(1)] = match.group(2)
        elif re.match(r"^    \S", line):
            in_permissions = False
    return permissions


def main() -> int:
    import tomllib  # Python 3.11+; imported here so the unit tests run on older interpreters.

    dockerfile = "server/Dockerfile"
    versions = tomllib.loads((ROOT / "deploy/image/versions.toml").read_text())
    errors = check_image(
        dockerfile,
        (ROOT / dockerfile).read_text(),
        (ROOT / "deploy/image/runtime-packages.txt").read_text(),
        versions,
    )
    worker = "server/crates/stube-ml/Dockerfile"
    errors += check_pins(worker, (ROOT / worker).read_text())
    errors += check_node_version(dockerfile, (ROOT / dockerfile).read_text(), (ROOT / ".nvmrc").read_text())
    if shutil.which("docker") is None:
        print("deploy-check: skipped the Compose rules, the docker CLI is not installed", file=sys.stderr)
    else:
        try:
            errors += check_compose(render_compose({"STUBE_SERVER__PUBLIC_URL": "https://stube.example.test"}))
        except ComposeError as error:
            errors.append(f"deploy/compose/compose.yaml: docker compose config failed: {error}")
    for error in errors:
        print(error, file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
