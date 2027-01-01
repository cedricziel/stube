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


def verify_files_extension(info, rights, hub, hub_rights, bundle, team):
    """Hub stores its tokens in its first Keychain group, which the extension must not have."""
    if info.get("CFBundleIdentifier") != bundle:
        raise ValueError("Unexpected Files extension CFBundleIdentifier")
    for key in ("CFBundleVersion", "CFBundleShortVersionString"):
        if info.get(key) != hub[key]:
            raise ValueError(f"The Files extension {key} must match Hub")
    extension = info.get("NSExtension")
    if (
        not isinstance(extension, dict)
        or extension.get("NSExtensionPointIdentifier") != "com.apple.fileprovider-nonui"
    ):
        raise ValueError("Expected a File Provider extension")
    shared = hub.get("StubeKeychainGroup")
    if (
        rights.get("com.apple.application-identifier") != f"{team}.{bundle}"
        or rights.get("com.apple.developer.team-identifier") != team
        or rights.get("com.apple.security.app-sandbox") is not True
        or rights.get("com.apple.security.network.client") is not True
        or rights.get("com.apple.security.application-groups")
        != [extension.get("NSExtensionFileProviderDocumentGroup")]
        or rights.get("com.apple.security.get-task-allow")
    ):
        raise ValueError("Unexpected Files extension signing entitlements")
    if info.get("StubeKeychainGroup") != shared or rights.get("keychain-access-groups") != [shared]:
        raise ValueError("The Files extension must have its own Keychain group and no other")
    if hub_rights.get("keychain-access-groups") != [f"{team}.{hub['CFBundleIdentifier']}", shared]:
        raise ValueError("Hub must have its own Keychain group first, then that of the Files sign-in")


def verify_architecture(binary):
    archs = subprocess.check_output(["lipo", "-archs", binary], text=True)
    if archs.split() != ["arm64"]:
        raise ValueError("Mac Hub requires an Apple silicon only executable")


def signed_bundle(path):
    """The Info.plist and the entitlements of a signed app or extension."""
    info = plistlib.loads((path / "Contents/Info.plist").read_bytes())
    verify_architecture(path / "Contents/MacOS" / info["CFBundleExecutable"])
    return info, plistlib.loads(subprocess.check_output(
        ["codesign", "--display", "--entitlements", "-", "--xml", path]
    ))


def verify_package(package, bundle, files, team, version, number, domain):
    subprocess.run(["pkgutil", "--check-signature", package], check=True)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "expanded"
        subprocess.run(["pkgutil", "--expand-full", package, root], check=True)
        app, = root.rglob("Payload/Stube Hub.app")
        subprocess.run(["codesign", "--verify", "--deep", "--strict", app], check=True)
        info, rights = signed_bundle(app)
        verify_metadata(info, rights, bundle, team, version, number, domain)
        extension = signed_bundle(app / "Contents/PlugIns/FilesExtension.appex")
        verify_files_extension(*extension, info, rights, files, team)


if __name__ == "__main__":
    verify_package(*sys.argv[1:])
