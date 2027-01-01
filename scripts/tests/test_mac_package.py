import unittest
from pathlib import Path
from unittest.mock import patch

from clients.fastlane.verify_mac import verify_architecture, verify_files_extension, verify_metadata


class MacPackageTest(unittest.TestCase):
    @patch("clients.fastlane.verify_mac.subprocess.check_output")
    def test_apple_silicon_only(self, output):
        binary = Path("Stube Hub.app/Contents/MacOS/Stube Hub")
        output.return_value = "arm64\n"
        verify_architecture(binary)
        output.assert_called_once_with(["lipo", "-archs", binary], text=True)
        for archs in ("x86_64", "arm64 x86_64", "x86_64 arm64", ""):
            with self.subTest(archs=archs), self.assertRaises(ValueError):
                output.return_value = archs
                verify_architecture(binary)

    def test_files_extension_cannot_reach_hubs_own_sign_in(self):
        shared, own = "TEAM.hub.files-sign-in", "TEAM.hub"
        hub = {"CFBundleIdentifier": "hub", "CFBundleVersion": "7",
               "CFBundleShortVersionString": "0.1.0", "StubeKeychainGroup": shared}
        hub_rights = {"keychain-access-groups": [own, shared]}
        info = {**hub, "CFBundleIdentifier": "hub.files", "NSExtension": {
            "NSExtensionPointIdentifier": "com.apple.fileprovider-nonui",
            "NSExtensionFileProviderDocumentGroup": "group.hub.files"}}
        rights = {
            "com.apple.application-identifier": "TEAM.hub.files",
            "com.apple.developer.team-identifier": "TEAM",
            "com.apple.security.app-sandbox": True,
            "com.apple.security.network.client": True,
            "com.apple.security.application-groups": ["group.hub.files"],
            "keychain-access-groups": [shared],
        }

        def verify(info=info, rights=rights, hub_rights=hub_rights):
            verify_files_extension(info, rights, hub, hub_rights, "hub.files", "TEAM")

        verify()
        for key in info:
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify(info={**info, key: "wrong"})
        for key in rights:
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify(rights={**rights, key: "wrong"})
        for groups in ([shared, own], [own, shared], [], None):
            with self.subTest(extension=groups), self.assertRaises(ValueError):
                verify(rights={**rights, "keychain-access-groups": groups})
        for groups in ([shared, own], [own], [shared], None):
            with self.subTest(hub=groups), self.assertRaises(ValueError):
                verify(hub_rights={"keychain-access-groups": groups})
        with self.assertRaises(ValueError):
            verify(rights={**rights, "com.apple.security.get-task-allow": True})

    def test_native_signed_hub_only(self):
        info = {
            "CFBundleIdentifier": "dev.stube.general",
            "CFBundleShortVersionString": "0.1.0",
            "CFBundleVersion": "7",
            "DTPlatformName": "macosx",
            "CFBundleSupportedPlatforms": ["MacOSX"],
        }
        rights = {
            "com.apple.security.app-sandbox": True,
            "com.apple.security.network.client": True,
            "com.apple.security.files.user-selected.read-write": True,
            "com.apple.developer.team-identifier": "TEAM",
            "com.apple.application-identifier": "TEAM.dev.stube.general",
            "com.apple.developer.associated-domains": ["webcredentials:home.example.org"],
        }
        args = ("dev.stube.general", "TEAM", "0.1.0", "7", "home.example.org")
        verify_metadata(info, rights, *args)
        for key, value in info.items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify_metadata({**info, key: ["iPhoneOS"] if isinstance(value, list) else "iphoneos"}, rights, *args)
        for key in rights:
            missing = rights.copy()
            del missing[key]
            with self.subTest(key=key, state="missing"), self.assertRaises(ValueError):
                verify_metadata(info, missing, *args)
            with self.subTest(key=key, state="false"), self.assertRaises(ValueError):
                verify_metadata(info, {**rights, key: False}, *args)
        with self.assertRaises(ValueError):
            verify_metadata(info, {**rights, "com.apple.security.get-task-allow": True}, *args)
        for domains in ([], ["applinks:home.example.org"], ["webcredentials:other.example.org"],
                        "webcredentials:home.example.org"):
            with self.subTest(domains=domains), self.assertRaises(ValueError):
                verify_metadata(info, {**rights, "com.apple.developer.associated-domains": domains}, *args)
