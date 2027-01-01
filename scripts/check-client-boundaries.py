#!/usr/bin/env python3
"""Check Dart and web package dependency direction and local imports."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DART_ALLOWED = {
    "stube_desktop": {"stube_core", "stube_api", "stube_ui"},
    "general": {"stube_core", "stube_ui", "stube_module", "stube_photos"},
    "photos": {"stube_core", "stube_ui", "stube_module", "stube_photos"},
    "stube_core": {"stube_api"},
    "stube_photos": {"stube_core", "stube_ui", "stube_module"},
    "stube_module": {"stube_api", "stube_core"},
    "stube_ui": {"stube_api", "stube_core", "stube_tokens"},
}
WEB_ALLOWED = {
    "@stube/music-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/shell": {"@stube/kept", "@stube/sdk", "@stube/ui", "@stube/tokens", "@stube/vite-plugin", "@stube/system"},
    "@stube/system": {"@stube/sdk", "@stube/ui", "@stube/tokens", "@stube/vite-plugin"},
    "@stube/contacts-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/files-web": {"@stube/kept", "@stube/sdk", "@stube/ui", "@stube/upload", "@stube/vite-plugin"},
    "@stube/tasks-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/tables-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/workflows-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/calendar-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/photos-web": {"@stube/sdk", "@stube/ui", "@stube/upload", "@stube/vite-plugin"},
    "@stube/ui": {"@stube/sdk", "@stube/tokens"},
    "@stube/kept": {"@stube/sdk"},
    "@stube/upload": {"@stube/sdk"},
    "@stube/vite-plugin": {"@stube/sdk"},
}
IMPORT = re.compile(
    r"(?:\bimport\s*\(\s*[\"']([^\"']+)[\"']\s*\)"
    r"|\b(?:import|export)\s+(?:type\s+)?[^\"']*?\bfrom\s+[\"']([^\"']+)[\"']"
    r"|\b(?:import|export)\s+[\"']([^\"']+)[\"'])"
)


def dart_manifest(path: Path) -> tuple[str | None, dict[str, set[str]]]:
    sections: dict[str, set[str]] = {}
    section = None
    name = None
    for raw in (path / "pubspec.yaml").read_text().splitlines():
        line = raw.split(" #", 1)[0].rstrip()
        if not line.strip():
            continue
        if not line.startswith(" "):
            key, sep, value = line.partition(":")
            if not sep:
                section = None
                continue
            section = key.strip()
            if section == "name":
                name = value.strip().strip("'\"")
            elif section in {"dependencies", "dev_dependencies"}:
                sections.setdefault(section, set())
        elif section in {"dependencies", "dev_dependencies"} and raw.startswith("  "):
            key, sep, _ = raw.strip().partition(":")
            if sep:
                sections.setdefault(section, set()).add(key.strip("'\""))
    if "workspace" in sections or re.search(r"(?m)^workspace:\s*(?:#.*)?$", (path / "pubspec.yaml").read_text()):
        return None, sections
    return name, sections


def dart_name(path: Path) -> str | None:
    manifest = path / "pubspec.yaml"
    if not manifest.exists():
        return None
    return dart_manifest(path)[0]


def dart_dependencies(path: Path) -> set[str]:
    return dart_manifest(path)[1].get("dependencies", set())


def package_owner(source: Path, spec: str, packages: dict[str, Path]) -> str | None:
    target = (source.parent / spec).resolve()
    owners = [(name, path.resolve()) for name, path in packages.items() if target == path.resolve() or path.resolve() in target.parents]
    return max(owners, key=lambda item: len(item[1].parts))[0] if owners else None


def display_path(source: Path) -> str:
    try:
        return str(source.relative_to(ROOT))
    except ValueError:
        return str(source)


def dart_errors(packages: dict[str, Path]) -> list[str]:
    errors = []
    for name, path in packages.items():
        allowed = DART_ALLOWED.get(name, set())
        deps = dart_dependencies(path) & packages.keys()
        for dep in deps:
            if dep != name and dep not in allowed:
                errors.append(f"Dart manifest {name} -> {dep} is not allowed")
        for source in path.rglob("*.dart"):
            parts = source.relative_to(path).parts
            if any(part in {"build", ".dart_tool", "test", "tests"} for part in parts):
                continue
            specs = re.findall(r"(?:import|export)\s+['\"]([^'\"]+)['\"]", source.read_text())
            for spec in specs:
                dep = re.match(r"package:([\w-]+)/", spec)
                owner = dep.group(1) if dep else package_owner(source, spec, packages) if spec.startswith(".") else None
                if owner in packages and owner != name:
                    if owner not in allowed or owner not in deps:
                        errors.append(f"{display_path(source)}: Dart import {name} -> {owner} is not allowed or declared")
    return errors


def web_packages() -> dict[str, Path]:
    result = {}
    for manifest in [*ROOT.glob("web/**/package.json"), *ROOT.glob("server/crates/*/web/package.json")]:
        if "/test/fixtures/" in manifest.as_posix():
            continue
        data = json.loads(manifest.read_text())
        if data.get("name", "").startswith("@stube/"):
            result[data["name"]] = manifest.parent
    return result


def web_errors(packages: dict[str, Path]) -> list[str]:
    errors = []
    for name, path in packages.items():
        allowed = WEB_ALLOWED.get(name, set())
        manifest = json.loads((path / "package.json").read_text())
        runtime_deps = set(manifest.get("dependencies", {})) | set(manifest.get("peerDependencies", {}))
        all_deps = runtime_deps | set(manifest.get("devDependencies", {}))
        for dep in all_deps & packages.keys():
            if dep != name and dep not in allowed:
                errors.append(f"web manifest {name} -> {dep} is not allowed")
        for suffix in ("*.ts", "*.js", "*.svelte"):
            for source in path.rglob(suffix):
                parts = source.relative_to(path).parts
                if any(part in {"node_modules", "dist", ".svelte-kit", "test", "tests"} for part in parts):
                    continue
                is_tooling = source.name.startswith(("vite.config.", "vitest.config.")) or parts[0] == "vite"
                source_deps = all_deps if is_tooling else runtime_deps
                for groups in IMPORT.findall(source.read_text()):
                    spec = next(value for value in groups if value)
                    dep = next((pkg for pkg in packages if spec == pkg or spec.startswith(pkg + "/")), None)
                    dep = dep or (package_owner(source, spec, packages) if spec.startswith(".") else None)
                    if dep and dep != name and (dep not in allowed or dep not in source_deps):
                        errors.append(f"{display_path(source)}: web import {name} -> {dep} is not allowed or declared")
    return errors


def main() -> int:
    dart = {
        name: path.parent
        for path in (ROOT / "clients").rglob("pubspec.yaml")
        if (name := dart_name(path.parent))
    }
    errors = dart_errors(dart) + web_errors(web_packages())
    for error in errors:
        print(f"client-architecture: {error}", file=sys.stderr)
    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
