#!/usr/bin/env python3
"""Check Dart and web package dependency direction and local imports."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DART_ALLOWED = {
    "general": {"stube_core", "stube_ui", "stube_module", "stube_photos"},
    "photos": {"stube_core", "stube_ui", "stube_module", "stube_photos"},
    "stube_core": {"stube_api"},
    "stube_ui": {"stube_api", "stube_tokens"},
}
WEB_ALLOWED = {
    "@stube/shell": {"@stube/sdk", "@stube/ui", "@stube/tokens", "@stube/vite-plugin", "@stube/system"},
    "@stube/system": {"@stube/sdk", "@stube/ui", "@stube/tokens", "@stube/vite-plugin"},
    "@stube/files-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/photos-web": {"@stube/sdk", "@stube/ui", "@stube/vite-plugin"},
    "@stube/ui": {"@stube/sdk", "@stube/tokens"},
    "@stube/vite-plugin": {"@stube/sdk"},
}
IMPORT = re.compile(r"(?:import|export)\s+(?:type\s+)?(?:[^\"']*?\s+from\s+)?[\"']([^\"']+)[\"']")


def dart_name(path: Path) -> str | None:
    manifest = path / "pubspec.yaml"
    if not manifest.exists():
        return None
    text = manifest.read_text()
    if re.search(r"(?m)^workspace:\s*$", text):
        return None
    match = re.search(r"(?m)^name:\s*([\w-]+)\s*$", text)
    return match.group(1) if match else None


def dart_dependencies(path: Path) -> set[str]:
    text = (path / "pubspec.yaml").read_text()
    section = None
    result: set[str] = set()
    for line in text.splitlines():
        if not line.startswith(" ") and line.rstrip().endswith(":"):
            section = line.strip()[:-1]
        elif section == "dependencies" and re.match(r"^  [\w-]+:", line):
            result.add(line.strip().split(":", 1)[0])
    return result


def dart_errors(packages: dict[str, Path]) -> list[str]:
    errors = []
    for name, path in packages.items():
        allowed = DART_ALLOWED.get(name, set())
        for dep in dart_dependencies(path) & packages.keys():
            if dep != name and dep not in allowed:
                errors.append(f"Dart manifest {name} -> {dep} is not allowed")
        for source in path.rglob("*.dart"):
            if any(part in {"build", ".dart_tool"} for part in source.parts):
                continue
            for match in re.finditer(r"package:([\w-]+)/", source.read_text()):
                dep = match.group(1)
                if dep in packages and dep != name and dep not in allowed:
                    errors.append(f"{source.relative_to(ROOT)}: Dart import {name} -> {dep} is not allowed")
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
        deps = set().union(*(set(manifest.get(k, {})) for k in ("dependencies", "devDependencies", "peerDependencies")))
        for dep in deps & packages.keys():
            if dep != name and dep not in allowed:
                errors.append(f"web manifest {name} -> {dep} is not allowed")
        for suffix in ("*.ts", "*.js", "*.svelte"):
            for source in path.rglob(suffix):
                if any(part in {"node_modules", "dist", ".svelte-kit", "test", "tests"} for part in source.parts):
                    continue
                for spec in IMPORT.findall(source.read_text()):
                    dep = next((pkg for pkg in packages if spec == pkg or spec.startswith(pkg + "/")), None)
                    if dep and dep != name and dep not in allowed:
                        errors.append(f"{source.relative_to(ROOT)}: web import {name} -> {dep} is not allowed")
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
