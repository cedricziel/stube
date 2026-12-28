"""Inspect the actual signed Mac installer before uploading it to TestFlight."""

import plistlib
import subprocess
import sys
import tempfile
from pathlib import Path


def verify_metadata(info, rights, bundle, team, version, number, domain):
    expected = {
        "CFBundleIdentifier": bundle,
        "CFBundleShortVersionString": version,
        "CFBundleVersion": number,
        "DTPlatformName": "macosx",
        "CFBundleSupportedPlatforms": ["MacOSX"],
    }
    for key, value in expected.items():
        if info.get(key) != value:
            raise ValueError(f"Unexpected Mac app {key}")
    if (
        rights.get("com.apple.application-identifier") != f"{team}.{bundle}"
        or rights.get("com.apple.developer.team-identifier") != team
        or rights.get("com.apple.security.app-sandbox") is not True
        or rights.get("com.apple.security.network.client") is not True
        or rights.get("com.apple.security.files.user-selected.read-write") is not True
        or rights.get("com.apple.security.get-task-allow")
    ):
        raise ValueError("Unexpected Mac signing entitlements")
    domains = rights.get("com.apple.developer.associated-domains")
    if not isinstance(domains, list) or f"webcredentials:{domain}" not in domains:
        raise ValueError("The Mac app cannot receive its sign-in callback")


def verify_architecture(binary):
    archs = subprocess.check_output(["lipo", "-archs", binary], text=True)
    if archs.split() != ["arm64"]:
        raise ValueError("Mac Hub requires an Apple silicon only executable")


def verify_package(package, bundle, team, version, number, domain):
    subprocess.run(["pkgutil", "--check-signature", package], check=True)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "expanded"
        subprocess.run(["pkgutil", "--expand-full", package, root], check=True)
        app, = root.rglob("Payload/Stube Hub.app")
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
        info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
        verify_architecture(app / "Contents/MacOS" / info["CFBundleExecutable"])
        rights = plistlib.loads(subprocess.check_output(
            ["codesign", "--display", "--entitlements", "-", "--xml", app]
        ))
        verify_metadata(info, rights, bundle, team, version, number, domain)


if __name__ == "__main__":
    verify_package(*sys.argv[1:])
