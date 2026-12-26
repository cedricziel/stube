import unittest

from clients.fastlane.verify_mac import verify_metadata


class MacPackageTest(unittest.TestCase):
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
            "com.apple.developer.team-identifier": "TEAM",
            "com.apple.application-identifier": "TEAM.dev.stube.general",
        }
        args = ("dev.stube.general", "TEAM", "0.1.0", "7")
        verify_metadata(info, rights, *args)
        for key, value in info.items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify_metadata({**info, key: ["iPhoneOS"] if isinstance(value, list) else "iphoneos"}, rights, *args)
        for key in rights:
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify_metadata(info, {**rights, key: False}, *args)
        with self.assertRaises(ValueError):
            verify_metadata(info, {**rights, "com.apple.security.get-task-allow": True}, *args)
