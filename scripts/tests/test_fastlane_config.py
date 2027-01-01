import json
import os
import plistlib
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FASTFILE = ROOT / "clients" / "fastlane" / "Fastfile"
GEMFILE = ROOT / "clients" / "Gemfile"
FVMRC = ROOT / "clients" / ".fvmrc"
RUBY_VERSION = ROOT / "clients" / ".ruby-version"
MATCHFILE = ROOT / "clients" / "fastlane" / "Matchfile"
APPS = {
    "photos": "dev.stube.photos",
    "general": "dev.stube.general",
}
SIGNING_WORKFLOW = ROOT / ".github" / "workflows" / "ios-signing.yml"
RELEASE_PLEASE_WORKFLOW = ROOT / ".github" / "workflows" / "release-please.yml"
RUBY = Path(shutil.which("ruby") or "/usr/bin/ruby")
ENTITLEMENTS_HELPER = ROOT / "clients" / "fastlane" / "signed_entitlements.rb"
PUBLIC_BETA_HELPER = ROOT / "clients" / "fastlane" / "public_beta.rb"
REVIEW_SECRETS = [
    "BETA_FEEDBACK_EMAIL",
    "REVIEW_CONTACT_FIRST_NAME",
    "REVIEW_CONTACT_LAST_NAME",
    "REVIEW_CONTACT_PHONE",
    "REVIEW_CONTACT_EMAIL",
    "REVIEW_DEMO_USERNAME",
    "REVIEW_DEMO_PASSWORD",
    "REVIEW_NOTES",
]
BAD_VERSIONS = [
    "",
    "01.2.3",
    "1.2",
    "1.2.3-beta",
    "1.2.3\n",
    "v1.2.3",
    " 1.2.3",
    "1.2.3.4",
    "$(id)",
]


def signing_step(name):
    """The text of one step of the signing workflow, from its name line."""
    workflow = SIGNING_WORKFLOW.read_text()
    return workflow.split(f"- name: {name}\n", 1)[1].split("\n      - ", 1)[0]


def run_blocks(workflow):
    """Every `run: |` script in a workflow, dedented."""
    blocks = []
    for match in re.finditer(r"(?m)^( *)run: \|\n((?:\1 +.*\n|\n)+)", workflow):
        blocks.append(textwrap.dedent(match.group(2)))
    return blocks


def run_helper(script, stdin="", helper=ENTITLEMENTS_HELPER):
    """Run a Ruby snippet with a Fastlane helper loaded; return parsed JSON."""
    if not RUBY.is_file():
        raise unittest.SkipTest("ruby is not installed")
    prelude = f'require "json"; require {str(helper)!r}; '
    result = subprocess.run(
        [str(RUBY), "-e", prelude + script],
        input=stdin,
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(result.stdout)


class FastlaneConfigTest(unittest.TestCase):
    def test_build_lanes_match_runner_targets(self):
        self.assertTrue(FASTFILE.is_file(), "clients/fastlane/Fastfile is missing")
        fastfile = FASTFILE.read_text()

        for app, bundle_id in APPS.items():
            with self.subTest(app=app):
                self.assertRegex(fastfile, rf"lane\s+:{app}\b")
                self.assertIn(bundle_id, fastfile)
                self.assertIn(f"{app}_unsigned", fastfile)
                project = ROOT / "clients" / "apps" / app / "ios/Runner.xcodeproj/project.pbxproj"
                self.assertIn(bundle_id, project.read_text())
                self.assertIn(f"apps/{app}/ios/Runner.xcworkspace", fastfile)

    def test_photos_unsigned_builds_the_extension_target(self):
        fastfile = FASTFILE.read_text()
        apps = fastfile.split("APPS = {", 1)[1].split("}.freeze", 1)[0]
        photos = apps.split("photos: {", 1)[1].split("},", 1)[0]
        general = apps.split("general: {", 1)[1]
        lane = fastfile.split("private_lane :build_unsigned_app do", 1)[1].split(
            "  private_lane :prepare_flutter_project", 1
        )[0]

        # Only Photos has an extension, built through its `share` flavor; Hub is built as before.
        self.assertIn('unsigned_flavor: "share"', photos)
        self.assertIn('extension: "ShareExtension.appex"', photos)
        self.assertNotIn("flavor", general)
        self.assertIn('"--flavor", app[:unsigned_flavor]', lane)
        self.assertIn("--no-codesign", lane)
        # The lane fails when the appex is not in the app and lists what it found otherwise.
        self.assertIn("PlugIns", lane)
        self.assertIn('UI.user_error!', lane)
        self.assertIn('UI.success("', lane)
        self.assertIn("app[:extension]", lane)
        project = ROOT / "clients/apps/photos/ios/Runner.xcodeproj/project.pbxproj"
        self.assertIn("path = ShareExtension.appex;", project.read_text())

    def test_build_tool_versions_are_pinned(self):
        self.assertIn('ruby "4.0.10"', GEMFILE.read_text())
        self.assertIn('gem "fastlane", "2.243.0"', GEMFILE.read_text())
        self.assertEqual("4.0.10", RUBY_VERSION.read_text().strip())
        self.assertEqual("3.50.1", json.loads(FVMRC.read_text())["flutter"])
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        self.assertIn('flutter-version: "3.50.1"', workflow)

    def test_flutter_commands_run_from_the_selected_app_root(self):
        fastfile = FASTFILE.read_text()

        self.assertIn('CLIENTS_DIR = File.expand_path("..", __dir__)', fastfile)
        self.assertIn('FLUTTER_BIN = File.join(CLIENTS_DIR, ".fvm/flutter_sdk/bin/flutter")', fastfile)
        self.assertIn('Dir.chdir(File.join(CLIENTS_DIR, "apps/#{name}"))', fastfile)
        self.assertNotIn("PROVISIONING_PROFILE_SPECIFIER=", fastfile)
        for app, bundle_id in APPS.items():
            project = ROOT / "clients/apps" / app / "ios/Runner.xcodeproj/project.pbxproj"
            self.assertIn(f'"match AppStore {bundle_id}"', project.read_text())

    def test_ios_config_only_generation_does_not_require_a_development_certificate(
        self,
    ):
        fastfile = FASTFILE.read_text()
        config_only = fastfile.split('"--config-only"', 1)[1].split(')', 1)[0]

        self.assertIn('"--no-codesign"', config_only)

    def test_release_lanes_are_readonly(self):
        self.assertTrue(FASTFILE.is_file(), "clients/fastlane/Fastfile is missing")
        fastfile = FASTFILE.read_text()

        self.assertRegex(
            fastfile,
            r"match\(\s*type:\s*['\"]appstore['\"],\s*readonly:\s*true",
        )

    def test_local_archive_lanes_do_not_upload(self):
        self.assertTrue(FASTFILE.is_file(), "clients/fastlane/Fastfile is missing")
        fastfile = FASTFILE.read_text()
        local_lanes = fastfile.split("lane :testflight do", 1)[0]

        for action in ("deliver", "upload_to_app_store", "pilot", "upload_to_testflight"):
            with self.subTest(action=action):
                self.assertNotRegex(local_lanes, rf"(?m)^\s*{action}\s*(?:\(|$)")

    def test_testflight_release_uses_release_version_and_next_build_number(self):
        fastfile = FASTFILE.read_text()
        release_lane = fastfile.split("lane :testflight do", 1)[1].split(
            "private_lane :build_signed_app", 1
        )[0]

        self.assertIn("options.fetch(:version)", release_lane)
        self.assertIn("latest_testflight_build_number(", release_lane)
        self.assertIn("initial_build_number: 0", release_lane)
        self.assertIn("build_number: build_number", release_lane)
        self.assertIn("upload_to_testflight(", release_lane)

    def test_testflight_upload_stays_internal_unless_external_is_asked_for(self):
        fastfile = FASTFILE.read_text()
        ios = fastfile.split("lane :testflight do", 1)[1].split(
            "private_lane :build_signed_app", 1
        )[0]
        mac = fastfile.split("lane :hub_beta do", 1)[1]
        prepare = fastfile.split("def prepare_beta_distribution(", 1)[1].split("\nend\n", 1)[0]

        for lane in (ios, mac):
            self.assertIn("external: options[:external]", lane)
            self.assertLess(
                lane.index("prepare_beta_distribution("), lane.index("upload_to_testflight(")
            )
            self.assertIn("**beta", lane.split("upload_to_testflight(", 1)[1])
            self.assertIn("skip_waiting_for_build_processing: false", lane)
        first = prepare.split("\n")[1].strip()
        self.assertEqual("return PublicBeta::INTERNAL unless external", first)
        self.assertLess(prepare.index("PublicBeta.missing(ENV)"), prepare.index("Spaceship"))
        self.assertNotIn("external:true", SIGNING_WORKFLOW.read_text())
        self.assertEqual(
            run_helper("puts JSON.generate(PublicBeta::INTERNAL)", helper=PUBLIC_BETA_HELPER),
            {"distribute_external": False, "submit_beta_review": False},
        )

    def test_public_beta_needs_every_review_detail(self):
        script = "puts JSON.generate(PublicBeta.missing(JSON.parse(STDIN.read)))"
        complete = {name: "x" for name in REVIEW_SECRETS}

        def missing(env):
            return run_helper(script, json.dumps(env), PUBLIC_BETA_HELPER)

        self.assertEqual([], missing(complete))
        self.assertEqual(REVIEW_SECRETS, missing({}))
        for name in REVIEW_SECRETS:
            with self.subTest(name=name):
                self.assertEqual([name], missing({**complete, name: " \n"}))

    def test_public_beta_upload_options_carry_no_review_detail(self):
        options = run_helper(
            'puts JSON.generate(PublicBeta.upload_options(title: "Stube Hub", version: "0.1.0"))',
            helper=PUBLIC_BETA_HELPER,
        )
        self.assertEqual(["Public beta"], options["groups"])
        self.assertTrue(options["distribute_external"])
        self.assertTrue(options["submit_beta_review"])
        self.assertIn("Stube Hub 0.1.0", options["changelog"])
        # Fastlane prints its options, and the logs of this repository are public.
        self.assertEqual(
            {"distribute_external", "submit_beta_review", "notify_external_testers", "groups", "changelog"},
            set(options),
        )

    def test_only_a_waiting_build_of_the_same_platform_is_replaced(self):
        filters = {
            platform: run_helper(
                f'puts JSON.generate(PublicBeta.waiting_builds(version: "0.1.0", platform: {platform!r}))',
                helper=PUBLIC_BETA_HELPER,
            )
            for platform in ("ios", "osx")
        }
        self.assertEqual("IOS", filters["ios"]["preReleaseVersion.platform"])
        self.assertEqual("MAC_OS", filters["osx"]["preReleaseVersion.platform"])
        for value in filters.values():
            self.assertEqual("0.1.0", value["preReleaseVersion.version"])
        self.assertNotIn("reject_build_waiting_for_review", FASTFILE.read_text())

    def test_releases_start_as_pre_releases(self):
        config = json.loads((ROOT / "release-please-config.json").read_text())
        self.assertIs(True, config["packages"]["."]["prerelease"])

    def test_a_release_sends_all_three_builds_to_the_public_beta(self):
        workflow = RELEASE_PLEASE_WORKFLOW.read_text()
        job = workflow.split("\n  testflight:\n", 1)[1].split("\n  beta-links:\n", 1)[0]
        self.assertIn('fastlane ios testflight version:"$RELEASE_VERSION" external:true', job)
        self.assertIn('fastlane mac hub_beta version:"$RELEASE_VERSION" external:true', job)
        for name in REVIEW_SECRETS:
            with self.subTest(name=name):
                self.assertIn(f"{name}: ${{{{ secrets.{name} }}}}", job)
        self.assertIn("contents: read", job)
        self.assertNotIn("contents: write", job)

    def test_beta_links_are_added_to_the_release_once(self):
        workflow = RELEASE_PLEASE_WORKFLOW.read_text()
        job = workflow.split("\n  beta-links:\n", 1)[1]
        self.assertIn("contents: write", job)
        script = run_blocks("jobs:\n" + job)[0]
        links = "- [Stube Hub](https://testflight.apple.com/join/abc)"
        gh = textwrap.dedent(
            """
            gh() {
              if [[ "$2" == view ]]; then cat "$NOTES"; else cat > "$NOTES.new"; mv "$NOTES.new" "$NOTES"; fi
            }
            """
        )
        with tempfile.TemporaryDirectory() as directory:
            notes = Path(directory) / "notes"
            notes.write_text("## 0.1.0\n\n* a change\n")
            env = {
                "PATH": "/usr/bin:/bin", "NOTES": str(notes), "TAG": "stube-v0.1.0",
                "BETA_LINKS": links, "GH_REPO": "o/r",
            }
            for _ in range(2):
                subprocess.run(["bash", "-c", gh + script], env=env, check=True, capture_output=True)
            text = notes.read_text()
        self.assertTrue(text.startswith("## 0.1.0\n\n* a change\n"))
        self.assertEqual(1, text.count(links))

    def test_release_please_runs_testflight_only_for_a_new_release(self):
        workflow = (ROOT / ".github/workflows/release-please.yml").read_text()

        self.assertIn("release_created: ${{ steps.release.outputs.release_created }}", workflow)
        self.assertIn("tag_name: ${{ steps.release.outputs.tag_name }}", workflow)
        self.assertIn("version: ${{ steps.release.outputs.version }}", workflow)
        self.assertIn("needs: release-please", workflow)
        self.assertIn(
            "if: needs.release-please.outputs.release_created == 'true'", workflow
        )
        self.assertIn(
            'fastlane ios testflight version:"$RELEASE_VERSION"', workflow
        )

    def test_testflight_lane_defaults_to_both_apps_and_accepts_one_known_app(self):
        fastfile = FASTFILE.read_text()
        lane = fastfile.split("lane :testflight do", 1)[1].split(
            "private_lane :build_signed_app", 1
        )[0]

        self.assertIn("RELEASE_VERSION_PATTERN", lane)
        self.assertIn("options[:app]", lane)
        self.assertIn("APPS.keys.map(&:to_s)", lane)
        self.assertLess(lane.index("APPS.keys.map(&:to_s)"), lane.index("to_sym"))
        self.assertIn("UI.user_error!", lane.split("APPS.keys.map(&:to_s)", 1)[1])
        self.assertRegex(lane, r"\.each do \|name, app\|")
        self.assertIn("APPS", lane.split("selected", 1)[1])

    @unittest.skipUnless(RUBY.is_file(), "ruby is not installed")
    def test_release_version_pattern_is_strict(self):
        line = next(
            line
            for line in FASTFILE.read_text().splitlines()
            if line.startswith("RELEASE_VERSION_PATTERN = ")
        )
        pattern = line.split("=", 1)[1].strip()
        script = f"puts({pattern}.match?(ARGV.fetch(0)))"

        def accepts(value):
            result = subprocess.run(
                [str(RUBY), "-e", script, value],
                capture_output=True,
                text=True,
                check=True,
            )
            return result.stdout.strip() == "true"

        for value in ["0.1.0", "1.2.3", "10.20.30"]:
            with self.subTest(accepted=value):
                self.assertTrue(accepts(value))
        for value in BAD_VERSIONS:
            with self.subTest(rejected=value):
                self.assertFalse(accepts(value))

    def test_mac_build_number_continues_across_version_bumps(self):
        mac = FASTFILE.read_text().split("lane :hub_beta do", 1)[1]
        lookup = mac.split("latest_testflight_build_number(", 1)[1].split(")", 1)[0]
        self.assertIn('platform: "osx"', lookup)
        self.assertNotIn("version:", lookup)
        self.assertIn('app_version: version', mac)

    def test_mac_lane_signs_and_verifies_the_sign_in_domain(self):
        mac = FASTFILE.read_text().split("lane :hub_beta do", 1)[1]
        self.assertIn('"CODE_SIGN_ENTITLEMENTS" => "Runner/AppStore.entitlements"', mac)
        verify = mac.split("verify_mac.py", 1)[1].split("upload_to_testflight", 1)[0]
        self.assertIn("SignedEntitlements.app_link_domain", verify)

    def test_mac_lane_signs_and_verifies_the_files_extension(self):
        mac = FASTFILE.read_text().split("lane :hub_beta do", 1)[1]
        self.assertIn("app_identifier: [bundle, files]", mac)
        self.assertIn('"FilesExtension" => [files,', mac)
        self.assertIn("STUBE_FILES_EXTENSION=YES", mac)
        self.assertIn("provisioningProfiles: profiles", mac)
        self.assertIn("bundle, files, TEAM_ID", mac.split("verify_mac.py", 1)[1])
        folder = ROOT / "clients/apps/general/macos"
        hub, extension = (
            plistlib.loads((folder / path).read_bytes())
            for path in ("Runner/AppStore.entitlements", "FilesExtension/FilesExtension.entitlements")
        )
        # An installed Hub keeps its tokens in the group named like the app, so it stays first.
        self.assertEqual(
            ["$(AppIdentifierPrefix)dev.stube.general", *extension["keychain-access-groups"]],
            hub["keychain-access-groups"],
        )
        info = plistlib.loads((folder / "FilesExtension/Info.plist").read_bytes())
        self.assertEqual(
            [info["NSExtension"]["NSExtensionFileProviderDocumentGroup"]],
            extension["com.apple.security.application-groups"],
        )
        self.assertNotIn("com.apple.security.application-groups", hub)

    def test_finder_gets_its_own_menu_entries(self):
        # An extension on iOS can neither open its app nor keep a file downloaded.
        apps = ROOT / "clients/apps/general"
        ios, mac = (
            plistlib.loads((apps / f"{system}/FilesExtension/Info.plist").read_bytes()) for system in ("ios", "macos")
        )
        actions = mac["NSExtension"].pop("NSExtensionFileProviderActions")
        self.assertEqual(ios, mac)
        source = (ROOT / "clients/swift/StubeFiles/Sources/StubeFiles/ProviderActions.swift").read_text()
        german = (apps / "ios/FilesExtension/de.lproj/Localizable.strings").read_text()
        for action in actions:
            self.assertIn(f'"{action["NSExtensionFileProviderActionIdentifier"]}"', source)
            self.assertIn(f'"{action["NSExtensionFileProviderActionName"]}" = ', german)
        self.assertEqual(
            ["Open in Hub", "Keep Downloaded", "Stop Keeping Downloaded"],
            [action["NSExtensionFileProviderActionName"] for action in actions],
        )
        self.assertIn(
            "INFOPLIST_FILE = FilesExtension/Info.plist\n",
            (apps / "macos/FilesExtension/FilesExtension.xcconfig").read_text(),
        )
        # Hub takes the link only if it claims the scheme.
        [kind] = plistlib.loads((apps / "macos/Runner/Info.plist").read_bytes())["CFBundleURLTypes"]
        self.assertEqual(["dev.stube.general"], kind["CFBundleURLSchemes"])

    def test_mac_testflight_dispatch(self):
        step = signing_step("Build and upload the selected internal TestFlight build")
        script = textwrap.dedent(step.split("run: |\n", 1)[1])
        for app, command in [
            ("tv", "ios tv_beta version:0.1.0"),
            ("mac", "mac hub_beta version:0.1.0"),
            ("photos", "ios testflight version:0.1.0 app:photos"),
            ("general", "ios testflight version:0.1.0 app:general"),
        ]:
            with self.subTest(app=app):
                result = subprocess.run(
                    ["bash", "-c", 'bundle() { echo "$@"; }\n' + script],
                    env={"APP": app, "RELEASE_VERSION": "0.1.0", "PATH": "/usr/bin:/bin"},
                    check=True, text=True, capture_output=True,
                )
                self.assertEqual(result.stdout.strip(), "exec fastlane " + command)

    def test_signing_workflow_testflight_request_check(self):
        script = textwrap.dedent(
            signing_step("Check the TestFlight request").split("run: |\n", 1)[1]
        )
        archive_only = {
            "TESTFLIGHT": "false",
            "RELEASE_VERSION": "",
            "APP": "both",
            "EVENT": "push",
            "REF": "refs/heads/ci/fastlane-apps",
        }
        upload = {
            "TESTFLIGHT": "true",
            "RELEASE_VERSION": "0.1.0",
            "APP": "photos",
            "EVENT": "workflow_dispatch",
            "REF": "refs/heads/main",
        }

        def check(**overrides):
            env = {"PATH": "/usr/bin:/bin"}
            env.update(overrides)
            return subprocess.run(
                ["/bin/bash", "-c", script],
                env=env,
                capture_output=True,
                text=True,
            )

        self.assertEqual(0, check(**archive_only).returncode)
        manual_archive = {**archive_only, "EVENT": "workflow_dispatch", "REF": "refs/heads/main"}
        self.assertEqual(0, check(**manual_archive).returncode)
        self.assertEqual(0, check(**upload).returncode)
        self.assertEqual(0, check(**{**upload, "APP": "general"}).returncode)

        self.assertEqual(0, check(**{**upload, "APP": "mac"}).returncode)
        self.assertEqual(0, check(**{**upload, "APP": "tv"}).returncode)
        failing = {
            "tv without upload": {**manual_archive, "APP": "tv"},
            "tv outside main": {**upload, "APP": "tv", "REF": "refs/heads/topic"},
            "mac without upload": {**manual_archive, "APP": "mac"},
            "mac outside main": {**upload, "APP": "mac", "REF": "refs/heads/topic"},
            "version without opt-in": {**archive_only, "RELEASE_VERSION": "0.1.0"},
            "opt-in off main": {**upload, "REF": "refs/heads/ci/fastlane-apps"},
            "opt-in on push": {**upload, "EVENT": "push"},
            "opt-in for both apps": {**upload, "APP": "both"},
            "unknown app": {**upload, "APP": "unknown"},
            "missing app": {**upload, "APP": ""},
        }
        for name, env in failing.items():
            with self.subTest(name):
                result = check(**env)
                self.assertNotEqual(0, result.returncode)
                self.assertNotEqual("", result.stderr)
        for version in BAD_VERSIONS:
            with self.subTest(version=version):
                result = check(**{**upload, "RELEASE_VERSION": version})
                self.assertNotEqual(0, result.returncode)
                if version.strip():
                    self.assertNotIn(version.strip(), result.stdout + result.stderr)

    def test_signing_workflow_uploads_selected_app_on_explicit_main_dispatch(self):
        workflow = SIGNING_WORKFLOW.read_text()
        inputs = workflow.split("      testflight:\n", 1)[1].split("\npermissions:", 1)[0]
        upload = signing_step("Build and upload the selected internal TestFlight build")
        archive = signing_step("Build signed archives")

        self.assertIn("type: boolean", inputs.split("version:", 1)[0])
        self.assertIn("default: false", inputs.split("version:", 1)[0])
        self.assertIn("internal TestFlight", inputs)
        self.assertIn("Photos", inputs)
        self.assertIn("Hub", inputs)
        self.assertIn("APP: ${{ inputs.app", workflow)
        for condition in (
            "inputs.testflight",
            "github.event_name == 'workflow_dispatch'",
            "github.ref == 'refs/heads/main'",
        ):
            with self.subTest(condition=condition):
                self.assertIn(condition, upload.split("working-directory", 1)[0])
        self.assertIn('fastlane ios testflight version:"$RELEASE_VERSION" app:"$APP"', upload)
        self.assertIn("RELEASE_VERSION: ${{ inputs.version }}", upload)
        self.assertIn("if: ${{ !inputs.testflight }}", archive)
        self.assertIn("timeout-minutes: ${{ inputs.testflight && 120 || 90 }}", workflow)
        self.assertLess(
            workflow.index("name: Check the TestFlight request"),
            workflow.index("name: Prepare signing credentials"),
        )
        concurrency = workflow.split("    concurrency:\n", 1)[1].split("\n    env:", 1)[0]
        group = next(
            line for line in concurrency.splitlines() if line.strip().startswith("group:")
        )
        self.assertIn("inputs.testflight && format('ios-testflight-{0}', inputs.app) ||", group)
        self.assertIn("github.run_id", group.split("||", 1)[1])
        self.assertEqual(1, workflow.count("ios-testflight-"))
        self.assertIn("cancel-in-progress: false", concurrency)
        self.assertIn("permissions:\n  contents: read", workflow)
        self.assertIn("readonly: true", FASTFILE.read_text())

        for block in run_blocks(workflow):
            self.assertNotIn("${{", block)
        self.assertNotIn("external", upload)

        release = RELEASE_PLEASE_WORKFLOW.read_text()
        self.assertIn('fastlane ios testflight version:"$RELEASE_VERSION"', release)
        self.assertNotIn("app:", release.split("fastlane ios testflight", 1)[1].split("\n", 1)[0])
        self.assertNotIn("concurrency", release)

    def test_hub_watch_release_signing(self):
        ios = ROOT / "clients/apps/general/ios"
        watch = "dev.stube.general.watchkitapp"
        project = (ios / "Runner.xcodeproj/project.pbxproj").read_text()
        self.assertNotIn("EXCLUDED_SOURCE_FILE_NAMES = HubWatch.app", project)
        self.assertIn(f'"match AppStore {watch}"', project)
        self.assertIn(watch, MATCHFILE.read_text())
        self.assertIn(watch, FASTFILE.read_text())
        for workflow in (SIGNING_WORKFLOW, RELEASE_PLEASE_WORKFLOW):
            self.assertIn("xcrun --sdk watchos --show-sdk-path", workflow.read_text())

    def test_complication_distribution(self):
        bundle = "dev.stube.general.watchkitapp.hubtasks"
        for path in (MATCHFILE, FASTFILE, ROOT / "clients/apps/general/ios/Runner.xcodeproj/project.pbxproj"):
            self.assertIn(bundle, path.read_text(), str(path))
        script = """
          data = JSON.parse(STDIN.read)
          puts JSON.generate(SignedEntitlements.complication_problems(
            data["info"], data["signed"], watch: data["watch"],
            team_id: "TEAM", bundle_id: "hub.watch.complication"
          ))
        """
        watch = {"CFBundleVersion": "23", "CFBundleShortVersionString": "1.2.3"}
        info = {**watch, "CFBundleIdentifier": "hub.watch.complication",
                "NSExtension": {"NSExtensionPointIdentifier": "com.apple.widgetkit-extension"}}
        signed = {"application-identifier": "TEAM.hub.watch.complication",
                  "com.apple.developer.team-identifier": "TEAM",
                  "com.apple.security.application-groups": ["group.dev.stube.general.watch"]}
        data = {"info": info, "signed": signed, "watch": watch}
        self.assertEqual([], run_helper(script, json.dumps(data)))
        for section in ("info", "signed"):
            for key in data[section]:
                with self.subTest(key=key):
                    changed = {**data, section: {**data[section], key: "wrong"}}
                    self.assertTrue(run_helper(script, json.dumps(changed)))

    def test_watch_distribution_identity(self):
        script = """
          data = JSON.parse(STDIN.read)
          puts JSON.generate(SignedEntitlements.watch_problems(
            data["info"], data["signed"], phone: data["phone"],
            team_id: "TEAM", bundle_id: "hub.watchkitapp"
          ))
        """
        phone = {"CFBundleIdentifier": "hub", "CFBundleVersion": "23",
                 "CFBundleShortVersionString": "1.2.3"}
        info = {**phone, "CFBundleIdentifier": "hub.watchkitapp",
                "WKCompanionAppBundleIdentifier": "hub"}
        signed = {"application-identifier": "TEAM.hub.watchkitapp",
                  "com.apple.security.application-groups": ["group.dev.stube.general.watch"],
                  "com.apple.developer.team-identifier": "TEAM"}
        data = {"info": info, "signed": signed, "phone": phone}
        self.assertEqual([], run_helper(script, json.dumps(data)))
        for section in ("info", "signed"):
            for key in data[section]:
                with self.subTest(key=key):
                    changed = {**data, section: {**data[section], key: "wrong"}}
                    self.assertTrue(run_helper(script, json.dumps(changed)))

    def test_files_extension_distribution_identity(self):
        script = """
          data = JSON.parse(STDIN.read)
          puts JSON.generate(SignedEntitlements.files_problems(
            data["info"], data["signed"], phone: data["phone"], phone_signed: data["phone_signed"],
            team_id: "TEAM", bundle_id: "hub.files"
          ))
        """
        group = "TEAM.hub.files-sign-in"
        phone = {"CFBundleIdentifier": "hub", "CFBundleVersion": "23",
                 "CFBundleShortVersionString": "1.2.3", "StubeKeychainGroup": group}
        info = {**phone, "CFBundleIdentifier": "hub.files",
                "NSExtension": {"NSExtensionPointIdentifier": "com.apple.fileprovider-nonui",
                                "NSExtensionFileProviderDocumentGroup": "group.hub.files"}}
        signed = {"application-identifier": "TEAM.hub.files",
                  "com.apple.developer.team-identifier": "TEAM", "keychain-access-groups": [group],
                  "com.apple.security.application-groups": ["group.hub.files"]}
        data = {"info": info, "signed": signed, "phone": phone,
                "phone_signed": {"keychain-access-groups": ["TEAM.hub", group]}}
        self.assertEqual([], run_helper(script, json.dumps(data)))
        for section in ("info", "signed"):
            for key in data[section]:
                with self.subTest(section=section, key=key):
                    changed = {**data, section: {**data[section], key: "wrong"}}
                    self.assertTrue(run_helper(script, json.dumps(changed)))
        # The App Store refuses an extension that names no app group (error 90360).
        point = {"NSExtensionPointIdentifier": "com.apple.fileprovider-nonui"}
        for named, held in ((None, None), (None, []), ("", [""]), ("group.hub.files", []),
                            ("group.hub.files", ["group.hub.files", "group.other"])):
            with self.subTest(named=named, held=held):
                extension = {**point, "NSExtensionFileProviderDocumentGroup": named}
                changed = {**data, "info": {**info, "NSExtension": extension},
                           "signed": {**signed, "com.apple.security.application-groups": held}}
                self.assertTrue(run_helper(script, json.dumps(changed)))
        # Hub stores its own tokens in its first group, which the extension must not share.
        for groups in ([group, "TEAM.hub"], [group], ["TEAM.hub"], None):
            with self.subTest(groups=groups):
                changed = {**data, "phone_signed": {"keychain-access-groups": groups}}
                self.assertTrue(run_helper(script, json.dumps(changed)))
        # An extension that could read Hub's own group.
        changed = {**data, "signed": {**signed, "keychain-access-groups": [group, "TEAM.hub"]}}
        self.assertTrue(run_helper(script, json.dumps(changed)))

    def test_files_extension_is_signed_and_checked(self):
        fastfile = FASTFILE.read_text()
        self.assertIn('files_id: "dev.stube.general.files"', fastfile)
        self.assertEqual(5, fastfile.count(":files_id"))
        self.assertEqual(3, fastfile.count("files_extension?"))
        self.assertIn("SignedEntitlements.files_problems", fastfile)
        ios = ROOT / "clients/apps/general/ios"
        self.assertIn("dev.stube.general.files\n", (ios / "FilesExtension/FilesExtension.xcconfig").read_text())
        self.assertIn(
            '"match AppStore dev.stube.general.files"',
            (ios / "Runner.xcodeproj/project.pbxproj").read_text(),
        )
        hub = plistlib.loads((ios / "Runner/Runner.entitlements").read_bytes())["keychain-access-groups"]
        files = plistlib.loads(
            (ios / "FilesExtension/FilesExtension.entitlements").read_bytes()
        )["keychain-access-groups"]
        self.assertEqual("$(AppIdentifierPrefix)dev.stube.general", hub[0])
        self.assertEqual(hub[1:], files)

    def test_hub_on_ios_contains_the_files_extension_with_its_app_group(self):
        ios = ROOT / "clients/apps/general/ios"
        self.assertIn("STUBE_FILES_EXTENSION = YES\n", (ios / "FilesExtension/Switch.xcconfig").read_text())
        info = plistlib.loads((ios / "FilesExtension/Info.plist").read_bytes())
        rights = plistlib.loads((ios / "FilesExtension/FilesExtension.entitlements").read_bytes())
        group = "group.dev.stube.general.files"
        self.assertEqual(group, info["NSExtension"]["NSExtensionFileProviderDocumentGroup"])
        self.assertEqual([group], rights["com.apple.security.application-groups"])
        # Only the extension is in the group: Hub's own profile does not have it.
        hub = plistlib.loads((ios / "Runner/Runner.entitlements").read_bytes())
        self.assertNotIn("com.apple.security.application-groups", hub)

    def test_hub_on_ios_can_leave_the_files_extension_out(self):
        ios = ROOT / "clients/apps/general/ios"
        for name in ("Debug", "Release"):
            self.assertIn('#include "../FilesExtension/LeftOut.xcconfig"', (ios / f"Flutter/{name}.xcconfig").read_text())
        # Signing it would need its profile.
        self.assertIn(
            "CODE_SIGNING_ALLOWED = $(STUBE_FILES_EXTENSION)\n",
            (ios / "FilesExtension/FilesExtension.xcconfig").read_text(),
        )
        # Without the channel Hub hides the setting, also for somebody who had turned it on.
        self.assertIn("if FilesPlaceHandler.isIncluded", (ios / "Runner/AppDelegate.swift").read_text())

    def test_files_extension_switch_decides_what_is_signed(self):
        script = (
            "data = JSON.parse($stdin.read); "
            "print JSON.generate([SignedEntitlements.files_extension?(data['switch']), "
            "SignedEntitlements.files_presence(data['there'], data['on'])])"
        )
        switch = (ROOT / "clients/apps/general/ios/FilesExtension/Switch.xcconfig").read_text()

        def run(there, on, text=switch):
            return run_helper(script, json.dumps({"switch": text, "there": there, "on": on}))

        self.assertEqual([True, []], run(True, True))
        self.assertEqual([False, []], run(False, False, "// a note\nSTUBE_FILES_EXTENSION = NO\n"))
        self.assertTrue(run(False, True)[1])
        self.assertTrue(run(True, False)[1])
        for broken in ("", "STUBE_FILES_EXTENSION = maybe\n"):
            with self.assertRaises(subprocess.CalledProcessError):
                run(True, True, broken)

    def test_mac_files_extension_stays_out_of_hubs_own_sign_in(self):
        mac = ROOT / "clients/apps/general/macos"

        def read(path):
            return plistlib.loads((mac / path).read_bytes())

        files = read("FilesExtension/FilesExtension.entitlements")
        self.assertEqual([read("Runner/Info.plist")["StubeKeychainGroup"]], files["keychain-access-groups"])
        self.assertNotEqual("$(AppIdentifierPrefix)dev.stube.general", files["keychain-access-groups"][0])
        self.assertTrue(files["com.apple.security.app-sandbox"])
        self.assertTrue(files["com.apple.security.network.client"])
        self.assertIn("dev.stube.general.files\n", (mac / "FilesExtension/FilesExtension.xcconfig").read_text())
        # macOS refuses to start a program with Keychain groups and no profile, so builds
        # without a team leave them and the extension out.
        for name in ("DebugProfile", "Release"):
            self.assertNotIn("keychain-access-groups", read(f"Runner/{name}.entitlements"))
        self.assertIn("STUBE_FILES_EXTENSION = NO\n", (mac / "FilesExtension/Switch.xcconfig").read_text())

    def test_match_targets_the_existing_team_and_apps(self):
        matchfile = MATCHFILE.read_text()

        self.assertIn("git@github.com:cedricziel/certificates.git", matchfile)
        self.assertIn('team_id("WPW3QSLZ2F")', matchfile)
        self.assertIn('certificate_id("7ZC3Y58BX8")', matchfile)
        self.assertIn('api_key_path(ENV["ASC_API_KEY_PATH"])', matchfile)
        for bundle_id in APPS.values():
            with self.subTest(bundle_id=bundle_id):
                self.assertIn(bundle_id, matchfile)

    def test_match_uses_a_private_key_path_from_the_environment(self):
        self.assertIn(
            'git_private_key(ENV["MATCH_GIT_PRIVATE_KEY"])',
            MATCHFILE.read_text(),
        )

    def test_signed_archive_workflow_decodes_its_ssh_key_secret(self):
        workflow = (ROOT / ".github/workflows/ios-signing.yml").read_text()

        self.assertIn("MATCH_GIT_PRIVATE_KEY_B64", workflow)
        self.assertIn("Base64.strict_decode64", workflow)

    def test_apple_tv_builds_install_a_verified_xcodegen(self):
        workflow = SIGNING_WORKFLOW.read_text()
        step = workflow.split("- name: Install XcodeGen for Apple TV", 1)[1]
        step = step.split("- name:", 1)[0]

        self.assertRegex(step, r"XCODEGEN_SHA256: [0-9a-f]{64}\n")
        self.assertLess(step.index("shasum -a 256 -c"), step.index("unzip"))
        self.assertIn('>> "$GITHUB_PATH"', step)

    def test_profile_setup_checks_for_existing_certificate_before_writing(self):
        self.assertTrue(FASTFILE.is_file(), "clients/fastlane/Fastfile is missing")
        fastfile = FASTFILE.read_text()
        setup = fastfile.split("lane :setup_signing do", 1)[1]

        self.assertIn("verify_existing_distribution_identity\n", setup)
        self.assertLess(
            setup.index("verify_existing_distribution_identity\n"),
            setup.index("readonly: false"),
        )
        self.assertRegex(
            fastfile,
            re.compile(
                r"private_lane\s+:verify_existing_distribution_identity do.*?"
                r"match\(\s*type:\s*['\"]appstore['\"],\s*readonly:\s*true,.*?"
                r"skip_provisioning_profiles:\s*true.*?end",
                re.DOTALL,
            ),
        )
        self.assertNotIn("match_nuke", fastfile)
        self.assertNotIn("nuke!", fastfile)
        self.assertRegex(
            fastfile,
            r"lane\s+:check_signing do\s+verify_existing_distribution_identity\b",
        )

    def test_signing_preflight_checks_team_certificate_files_in_match_storage(self):
        fastfile = FASTFILE.read_text()
        preflight = fastfile.split(
            "private_lane :verify_existing_distribution_identity do", 1
        )[1].split("lane :check_signing do", 1)[0]

        self.assertIn("certs/distribution/#{MATCH_CERTIFICATE_ID}", preflight)
        self.assertIn('MATCH_CERTIFICATE_ID = "7ZC3Y58BX8"', fastfile)
        self.assertIn('[".cer", ".p12"]', preflight)
        self.assertLess(preflight.index("git"), preflight.index("match("))

    def test_verify_skill_covers_mobile_builds(self):
        skill = (ROOT / ".claude/skills/verify/SKILL.md").read_text()
        self.assertIn("bundle exec fastlane", skill)
        self.assertIn("--no-codesign", skill)

    def test_photos_ios_names_are_not_taken(self):
        runner = ROOT / "clients" / "apps" / "photos" / "ios" / "Runner"
        with (runner / "Info.plist").open("rb") as plist:
            info = plistlib.load(plist)
        self.assertEqual(info["CFBundleDisplayName"], "Stube Photos")
        self.assertEqual(info["CFBundleName"], "Stube Photos")
        self.assertEqual(info["CFBundleIdentifier"], "$(PRODUCT_BUNDLE_IDENTIFIER)")
        # A translation may give reasons for permissions, but never another name.
        for strings in runner.rglob("InfoPlist.strings"):
            for name in ("CFBundleDisplayName", "CFBundleName"):
                self.assertNotIn(name, strings.read_text(), strings)
        self.assertEqual(list(runner.rglob("InfoPlist.xcstrings")), [])


    def test_signed_entitlements_helper_accepts_matching_and_rejects_mismatches(self):
        good = {
            "application-identifier": "WPW3QSLZ2F.dev.stube.photos",
            "com.apple.developer.team-identifier": "WPW3QSLZ2F",
            "com.apple.developer.associated-domains": [
                "applinks:stube.58lab.org",
                "webcredentials:stube.58lab.org",
            ],
        }
        domains = "com.apple.developer.associated-domains"
        cases = {
            "valid": (good, 0),
            "wrong app id": ({**good, "application-identifier": "OTHERTEAM.dev.stube.photos"}, 1),
            "wrong team": ({**good, "com.apple.developer.team-identifier": "OTHERTEAM"}, 1),
            "missing team": ({k: v for k, v in good.items() if k != "com.apple.developer.team-identifier"}, 1),
            "missing domains": ({k: v for k, v in good.items() if k != domains}, 2),
            "only applinks": ({**good, domains: ["applinks:stube.58lab.org"]}, 1),
            "only webcredentials": ({**good, domains: ["webcredentials:stube.58lab.org"]}, 1),
            "other domain": ({**good, domains: ["applinks:evil.example", "webcredentials:evil.example"]}, 2),
            "domains not an array": ({**good, domains: "applinks:stube.58lab.org"}, 1),
            "not a hash": (["nope"], 1),
        }
        script = (
            'e = JSON.parse(STDIN.read); '
            'puts JSON.generate(SignedEntitlements.problems(e, team_id: "WPW3QSLZ2F", '
            'bundle_id: "dev.stube.photos", domain: "stube.58lab.org"))'
        )
        for name, (entitlements, minimum) in cases.items():
            with self.subTest(case=name):
                problems = run_helper(script, json.dumps(entitlements))
                if minimum == 0:
                    self.assertEqual(problems, [])
                    continue
                self.assertGreaterEqual(len(problems), minimum)
                for problem in problems:
                    self.assertLess(len(problem), 120)
                    self.assertNotIn("OTHERTEAM", problem)
                    self.assertNotIn("evil.example", problem)

    def test_signed_entitlements_domain_comes_from_release_xcconfig(self):
        script = (
            'begin; puts JSON.generate(SignedEntitlements.app_link_domain(STDIN.read)); '
            'rescue => e; puts JSON.generate({"error" => e.class.name}); end'
        )
        for app in ("photos", "general"):
            with self.subTest(app=app):
                release = (ROOT / f"clients/apps/{app}/ios/Flutter/Release.xcconfig").read_text()
                self.assertEqual(run_helper(script, release), "stube.58lab.org")
        self.assertEqual(run_helper(script, "// APP_LINK_DOMAIN = no.example\nAPP_LINK_DOMAIN = a.example // x\n"), "a.example")
        for name, text in {
            "missing": "OTHER = 1\n",
            "commented out": "// APP_LINK_DOMAIN = a.example\n",
            "empty": "APP_LINK_DOMAIN =\n",
            "path": "APP_LINK_DOMAIN = stube.58lab.org/evil\n",
            "variable": "APP_LINK_DOMAIN = $(X)\n",
            "no dot": "APP_LINK_DOMAIN = localhost\n",
        }.items():
            with self.subTest(case=name):
                self.assertEqual(run_helper(script, text), {"error": "ArgumentError"})

    def test_testflight_lane_verifies_each_app_before_upload(self):
        fastfile = FASTFILE.read_text()
        self.assertIn('require_relative "signed_entitlements"', fastfile)
        lane = fastfile.split("lane :testflight", 1)[1].split("private_lane :build_signed_app", 1)[0]
        build = lane.index("build_signed_app(")
        verify = lane.index("verify_signed_entitlements")
        upload = lane.index("upload_to_testflight(")
        self.assertLess(build, verify)
        self.assertLess(verify, upload)
        self.assertIn("verify_signed_entitlements(app: name, ipa: ipa_path)", [line.strip() for line in lane.splitlines()])
        self.assertNotIn("verify_entitlements", fastfile)
        for tool in ("/usr/bin/codesign", "/usr/bin/unzip", "/usr/bin/plutil"):
            self.assertIn(tool, fastfile)


if __name__ == "__main__":
    unittest.main()
