"""Guards the iPhone Share extension's scaffolding in the Photos Xcode project.

The extension is built only through the `share` flavor (scheme `share`,
configurations `*-share`). Everything a signed build of the default scheme
`Runner` depends on stays as it was: no embedded extension, no new entitlement
and no extra dependency on its default configurations. These checks read the
project files as text, so they run anywhere.
"""

import plistlib
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IOS = ROOT / "clients" / "apps" / "photos" / "ios"
PBXPROJ = IOS / "Runner.xcodeproj" / "project.pbxproj"
SCHEMES = IOS / "Runner.xcodeproj" / "xcshareddata" / "xcschemes"
GROUP = "group.dev.stube.photos"
DEFAULTS = ["Debug", "Release", "Profile"]
SHARE = [f"{name}-share" for name in DEFAULTS]


def project():
    return PBXPROJ.read_text()


def configurations(text, owner):
    """The build settings text of each configuration of one target ('Runner')
    or of the project ('PBXProject "Runner"'), by configuration name."""
    lists = re.findall(
        r'\t\t([0-9A-F]{24}) /\* Build configuration list for '
        + re.escape(owner)
        + r' \*/ = \{\n(.*?)\n\t\t\};',
        text,
        re.S,
    )
    if len(lists) != 1:
        raise AssertionError(f"expected one configuration list for {owner}")
    found = {}
    for cfg, name in re.findall(
        r"\t\t\t\t([0-9A-F]{24}) /\* ([^*]+) \*/,", lists[0][1]
    ):
        block = re.search(
            r"\t\t" + cfg + r" /\* [^*]+ \*/ = \{\n(.*?)\n\t\t\};", text, re.S
        )
        found[name] = block.group(1)
    return found


def setting(block, key):
    match = re.search(r"\b" + re.escape(key) + r" = (\"[^\"]*\"|[^;]+);", block)
    return match.group(1).strip('"') if match else None


def scheme(name):
    return (SCHEMES / f"{name}.xcscheme").read_text()


def entitlements(path):
    with open(path, "rb") as handle:
        return plistlib.load(handle)


class DefaultConfigurationsAreUntouched(unittest.TestCase):
    def test_runner_defaults_keep_their_entitlements_and_embed_nothing(self):
        runner = configurations(project(), 'PBXNativeTarget "Runner"')
        for name in DEFAULTS:
            self.assertEqual(
                setting(runner[name], "CODE_SIGN_ENTITLEMENTS"),
                "Runner/Runner.entitlements",
                name,
            )
            self.assertIsNone(
                setting(runner[name], "STUBE_EMBED_SHARE_EXTENSION"), name
            )

    def test_default_entitlements_name_no_app_group(self):
        keys = entitlements(IOS / "Runner" / "Runner.entitlements")
        self.assertEqual(
            sorted(keys), ["com.apple.developer.associated-domains"]
        )

    def test_runner_does_not_depend_on_or_embed_the_extension(self):
        text = project()
        runner = re.search(
            r"/\* Runner \*/ = \{\n\t\t\tisa = PBXNativeTarget;(.*?)\n\t\t\};",
            text,
            re.S,
        ).group(1)
        self.assertRegex(runner, r"dependencies = \(\n\t\t\t\);")
        # PlugIns (13) is where an embedded app extension goes.
        self.assertNotIn("dstSubfolderSpec = 13", text)
        self.assertNotIn("ShareExtension.appex in", text)

    def test_the_default_scheme_builds_only_the_app(self):
        runner = scheme("Runner")
        self.assertNotIn("ShareExtension", runner)
        names = set(re.findall(r'BuildableName = "([^"]*)"', runner))
        self.assertEqual(names, {"Runner.app", "RunnerTests.xctest"})

    def test_default_project_configurations_are_the_three_flutter_ones(self):
        project_configs = configurations(project(), 'PBXProject "Runner"')
        for name in DEFAULTS:
            self.assertIn(name, project_configs)


class TheShareFlavor(unittest.TestCase):
    def test_runner_share_configurations_embed_and_claim_the_group(self):
        runner = configurations(project(), 'PBXNativeTarget "Runner"')
        for name in SHARE:
            self.assertEqual(
                setting(runner[name], "STUBE_EMBED_SHARE_EXTENSION"), "YES", name
            )
            self.assertEqual(
                setting(runner[name], "CODE_SIGN_ENTITLEMENTS"),
                "Runner/RunnerShare.entitlements",
                name,
            )
            self.assertEqual(
                setting(runner[name], "PRODUCT_BUNDLE_IDENTIFIER"),
                "dev.stube.photos",
                name,
            )

    def test_share_flavor_does_not_name_the_store_profile(self):
        runner = configurations(project(), 'PBXNativeTarget "Runner"')
        for name in SHARE:
            self.assertNotIn("match AppStore", runner[name], name)

    def test_the_share_entitlements_add_only_the_group(self):
        base = entitlements(IOS / "Runner" / "Runner.entitlements")
        share = entitlements(IOS / "Runner" / "RunnerShare.entitlements")
        self.assertEqual(
            share.pop("com.apple.security.application-groups"), [GROUP]
        )
        self.assertEqual(share, base)

    def test_extension_configurations_exist_for_every_project_configuration(self):
        text = project()
        project_configs = set(configurations(text, 'PBXProject "Runner"'))
        extension = configurations(text, 'PBXNativeTarget "ShareExtension"')
        self.assertEqual(set(extension), project_configs)
        self.assertTrue(set(SHARE) <= project_configs)

    def test_extension_is_its_own_bundle_with_the_group_only(self):
        extension = configurations(project(), 'PBXNativeTarget "ShareExtension"')
        for name, block in extension.items():
            self.assertEqual(
                setting(block, "PRODUCT_BUNDLE_IDENTIFIER"),
                "dev.stube.photos.share",
                name,
            )
        keys = entitlements(IOS / "ShareExtension" / "ShareExtension.entitlements")
        self.assertEqual(
            keys, {"com.apple.security.application-groups": [GROUP]}
        )

    def test_extension_takes_the_apps_version(self):
        with open(IOS / "ShareExtension" / "Info.plist", "rb") as handle:
            info = plistlib.load(handle)
        self.assertEqual(info["CFBundleShortVersionString"], "$(FLUTTER_BUILD_NAME)")
        self.assertEqual(info["CFBundleVersion"], "$(FLUTTER_BUILD_NUMBER)")

    def test_extension_has_a_dictionary_activation_rule_never_true(self):
        with open(IOS / "ShareExtension" / "Info.plist", "rb") as handle:
            info = plistlib.load(handle)
        extension = info["NSExtension"]
        self.assertEqual(
            extension["NSExtensionPointIdentifier"], "com.apple.share-services"
        )
        rule = extension["NSExtensionAttributes"]["NSExtensionActivationRule"]
        self.assertIsInstance(rule, dict)
        self.assertEqual(
            set(rule),
            {
                "NSExtensionActivationSupportsImageWithMaxCount",
                "NSExtensionActivationSupportsMovieWithMaxCount",
            },
        )

    def test_embed_script_does_nothing_unless_the_flavor_asks(self):
        script = re.search(
            r'name = "Embed Share Extension";.*?shellScript = "(.*?)";\n',
            project(),
            re.S,
        ).group(1)
        first = script.split("\\n")[0]
        self.assertIn("STUBE_EMBED_SHARE_EXTENSION", first)
        self.assertIn("exit 0", first)

    def test_the_share_scheme_builds_the_extension_first_with_share_configurations(self):
        share = scheme("share")
        entries = share[share.index("<BuildActionEntries>") :]
        self.assertLess(
            entries.index('BuildableName = "ShareExtension.appex"'),
            entries.index('BuildableName = "Runner.app"'),
        )
        self.assertIn('parallelizeBuildables = "NO"', share)
        for default in DEFAULTS:
            self.assertNotIn(f'buildConfiguration = "{default}"', share)
        for name in SHARE:
            self.assertIn(f'buildConfiguration = "{name}"', share)

    def test_the_share_flavor_changes_neither_the_signing_lane_nor_its_workflow(self):
        fastfile = (ROOT / "clients" / "fastlane" / "Fastfile").read_text()
        workflow = (ROOT / ".github" / "workflows" / "ios-signing.yml").read_text()
        self.assertNotIn("flavor", workflow)
        self.assertNotRegex(fastfile, r"photos_signed[^\n]*share")


if __name__ == "__main__":
    unittest.main()
