import json
import re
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

    def test_build_tool_versions_are_pinned(self):
        self.assertIn('ruby "4.0.10"', GEMFILE.read_text())
        self.assertIn('gem "fastlane", "2.240.1"', GEMFILE.read_text())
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

    def test_testflight_upload_stays_internal(self):
        fastfile = FASTFILE.read_text()
        release_lane = fastfile.split("lane :testflight do", 1)[1].split(
            "private_lane :build_signed_app", 1
        )[0]

        self.assertIn("distribute_external: false", release_lane)
        self.assertIn("submit_beta_review: false", release_lane)
        self.assertIn("skip_waiting_for_build_processing: false", release_lane)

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


if __name__ == "__main__":
    unittest.main()
