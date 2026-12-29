## Context

See proposal.md for the motivation and scope.

Photos and General each have one iOS `Runner` target and a shared `Runner` scheme. Their bundle IDs are `dev.stube.photos` and `dev.stube.general`. Both entitlements declare Associated Domains for `stube.58lab.org`, using `applinks` and `webcredentials`.

The Apple Developer team is `WPW3QSLZ2F`. App Store Connect has records for `dev.stube.photos` (`Stube Photos`, Apple ID `6844763827`) and `dev.stube.general` (`Stube Personal Cloud`, Apple ID `6844764430`). The match repository already held the team's Apple Distribution certificate under certificate ID `7ZC3Y58BX8`. The signing setup added App Store profiles for both bundle IDs and encrypted them in the existing repository. A repository-scoped deploy key is stored in the Fastlane 1Password vault.

The Mac has Xcode 27.2 and Homebrew Ruby 4.0.10. The project pins Flutter 3.50.1 in `clients/.fvmrc`; the Fastlane lanes call that SDK through `clients/.fvm/flutter_sdk`. macOS system Ruby is 2.6.10 and is too old for current Fastlane guidance.

## Goals / Non-Goals

**Goals:**

- Make local Photos and General IPA builds repeatable with a locked Fastlane bundle and explicit workspace, scheme, team, and bundle IDs.
- Keep normal build lanes read-only against match storage.
- Keep the registered App IDs and matching App Store Connect records under the confirmed team.
- Add only missing signing profiles. Keep every existing certificate and profile intact.
- Keep credentials out of Git, command output, and build logs.
- Build both iOS apps and Hub for Mac when Release Please creates a new repository release and upload them to TestFlight.
- Let anyone with the join link install Photos and Hub.

**Non-Goals:**

- Change app behavior, bundle IDs, or the configured app-link domain.
- Add App Groups, Keychain Sharing, push notifications, extensions, or other unused capabilities.
- Change Android signing or submit builds for App Store review.
- Publish an app or accept new Apple agreements.

## Decisions

### Keep one Fastlane bundle for both apps

Put the `Gemfile` and lockfile in `clients/`. Put the shared `Fastfile`, `Appfile`, and `Matchfile` under `clients/fastlane/`. Define one local build lane per app so each command selects the existing workspace, scheme, and bundle ID explicitly. Use Flutter 3.50.1, the version already pinned by CI, as the build toolchain source of truth. Do not copy release settings into each app.

The alternative is one Fastlane directory per app. That duplicates Ruby dependencies and signing configuration without separating any app-specific release behavior.

### Publish TestFlight builds from Release Please

Expose Release Please's `release_created`, `tag_name`, and `version` outputs as job outputs. Run a macOS job only when Release Please created a release. Check out the release tag and build both apps with the release version.

Use the latest TestFlight build number for each app and version, then increment it. This keeps uploads valid when a release workflow is retried after one app has uploaded. Upload each IPA with the App Store Connect API key. Wait for processing so the builds are available to testers. "Open a release to public testers" below says who gets them. Keep the existing branch archive workflow as signing validation; it does not upload unless someone ticks the manual opt-in described below.

The alternative is a separate workflow triggered by a GitHub release event. GitHub does not start workflows from events created with `GITHUB_TOKEN`, and a separate workflow would add another trigger path. A dependent job in the existing workflow can use Release Please's outputs directly.

### Open a release to public testers

The release workflow calls both upload lanes with `external:true`. Each lane then finds or creates the external group "Public beta" with a public link, writes the review details and the beta description to App Store Connect, and distributes the build to that group for Apple's beta review. A manual upload never passes the option and stays internal.

Apple asks for a contact, a demo account and notes. They live in eight repository secrets (`clients/TESTING.md`, "Public beta on TestFlight"). With any of them missing the lane names it and uploads for internal testers only, so a release never fails for a missing review detail. The details go to the App Store Connect API directly: Fastlane prints an action's options as a table into a public log, and a wrapped line can defeat the masking of a secret.

Apple reviews one build per version and platform. A retried release therefore expires its own waiting build first. Fastlane's `reject_build_waiting_for_review` does not look at the platform, so Hub for Mac would withdraw Hub for iPhone.

A separate job with write access appends the join links to the GitHub release; the job that holds the signing credentials keeps read access. An existing group is left as it is, so a link that the maintainer turned off stays off.

Release Please creates releases as pre-releases (`"prerelease": true`), which it does only for versions below 1.0.0. Marking a release as latest will send it to the App Store in a later change, which must also settle how 1.0.0 and later start as pre-releases.

The alternative is one public group made by hand and links in the README now. The links would lead nowhere until Apple approves a build, so the README and the website follow after that.

### Allow a manual internal Photos or Hub TestFlight build from main

Internal testers need a Photos or Hub build before the first public release exists, and Release Please only uploads after it creates one. Add two inputs to the signed archives workflow: a boolean `testflight` (default off) and a `version` string. Ticking `testflight` replaces the archive step with `fastlane ios testflight version:… app:"$APP"`, which uses the same lane and the same internal-only upload as a release.

The request check runs first, before any signing credential is read, and passes the inputs through environment variables only. With the box ticked it requires a manual dispatch on `main`, one app (`photos` for Photos or `general` for Hub), and a strict `MAJOR.MINOR.PATCH` version without leading zeros or suffixes. A version without the box ticked is refused as a likely mistake. Archive-only runs, including pushes to `ci/fastlane-apps`, never upload.

The lane keeps asking for the latest TestFlight build number for that version and adds one. A manual build of `0.1.0` therefore never collides with a later release build of the same version. The lane's `app:` option is optional; without it the lane still builds and uploads both apps, as Release Please expects. Signing stays read-only, and external groups, beta review and App Store submission stay off.

Manual uploads queue separately for each app, so one app cannot replace a pending build for the other. A running upload is never cancelled. GitHub keeps at most one pending run per group, so a third dispatch replaces the pending one. Archive-only runs get a group of their own per run and are not affected. The release workflow is outside this group. Two uploads for the same app and version that run at once can both read build N and pick N+1. App Store Connect then rejects the second upload and overwrites nothing; rerun it. Do not dispatch a manual upload while a Release Please TestFlight job is running.

The alternatives are a second workflow that repeats the signing steps, and triggering Release Please early. The first duplicates credential handling in two places. The second creates a public release and tag for what is only a test build.

### Verify the signed app entitlements before upload

The build 2 log could only show the intended entitlements, not the ones the signed app carries. After `build_signed_app` and before `upload_to_testflight`, the lane unzips the IPA, reads the app's entitlements with `codesign`, and requires the selected app's identifier (`WPW3QSLZ2F.dev.stube.photos` or `WPW3QSLZ2F.dev.stube.general`), the team identifier and `applinks:` and `webcredentials:` entries for the Release xcconfig's `APP_LINK_DOMAIN`. A mismatch or a failed command stops the lane before the upload. Messages name the key and the expected value; they never print the raw entitlements, paths or tool output.

### Separate read-only builds from signing setup

Each signed lane generates Flutter's iOS configuration with `--no-codesign`, then calls `match(type: "appstore", readonly: true)` before the signed archive. This avoids requiring a development certificate before match installs the existing distribution identity. The lane fails if the required App Store profile is missing. A separate, explicit signing-setup lane handles only the two Stube identifiers and writes new profile files to the existing match repository. It must not call `match nuke`, replace current files, or upload an IPA.

Before writing match storage, require the existing certificate-ID-named `.cer` and `.p12` distribution files, then run match in read-only mode with that certificate ID. If the team certificate is absent, stop and request a secure certificate import or other user-approved signing path instead of generating or revoking a certificate implicitly.

The alternative is automatic Xcode signing. It hides profile selection and can create portal assets during a build, so it does not meet the repeatability and preservation constraints.

### Use only capabilities already present in the apps

Register App IDs `dev.stube.photos` and `dev.stube.general` with Associated Domains enabled. Create App Store Connect records named `Stube Photos` and `Stube Personal Cloud`; set Photos' iOS bundle name and on-device display name to `Stube Photos` (Apple rejects `Photos` as taken, ITMS-90129) and set General's to `Stube Hub`. Use stable internal SKUs `stube-photos` and `stube-general`, with English (U.S.) as the initial locale.

Do not create an App Group for Keychain credentials. `stube_core` stores refresh tokens in the iOS Keychain with `AfterFirstUnlockThisDeviceOnly`; each app keeps its own credentials. If cross-app credential sharing becomes a requirement, add a Keychain access group and update the secure-storage configuration as a separate security change. An App Group would provide shared files or preferences, not Keychain access.

### Keep credentials external

Read `MATCH_PASSWORD`, the repository-scoped SSH key, and the App Store Connect API key from the existing 1Password items. Store them as repository Actions secrets named `MATCH_PASSWORD`, `MATCH_GIT_PRIVATE_KEY_B64`, and `ASC_API_KEY_JSON`. Materialize the decoded SSH key and API JSON into mode-0600 temporary files at runtime. Do not reuse another app's deploy key or print a credential.

Use the authenticated App Store Connect browser session to confirm the app records. Use the existing API key for profile management and TestFlight uploads at runtime; do not add it to the repository. The release lane uploads to TestFlight and does not submit builds to App Store review.

No database, tables, CloudEvents, REST routes, MCP tools, or app data formats change. Build products stay under ignored local `build/` directories. No migration is needed. Roll back by removing the Fastlane files and any newly added Stube-only profile files; do not delete or revoke existing certificates or profiles.

## Risks / Trade-offs

- [The host Flutter or Ruby version may differ from the project pins] → Install Flutter 3.50.1 with FVM and use the pinned Ruby from `clients/.ruby-version`.
- [A release could upload a build before signing is available] → Require the existing match password, repository-scoped key, API key, certificate, and profiles before the TestFlight lane runs.
- [A retry could reuse an App Store Connect build number] → Query the latest build number for each app and release version before building.
- [A release reaches the public] → That is intended, after Apple's beta review. Without the review details it stays internal, and turning the group's link off closes the beta.
- [Apple's reviewers cannot sign in] → A password account needs an authenticator code, so the notes must cover it. A rejection leaves the internal build in place.
- [An Apple bundle ID may be unavailable outside this team] → Let the Developer portal report the collision. Do not rename a bundle ID automatically.
- [A manual upload could reach people outside the household] → The workflow never passes `external:true`, so the lane keeps `distribute_external: false` and `submit_beta_review: false`, and the request check allows only one known app, from `main`, by manual dispatch.
- [A mistyped version could take a version number meant for a release] → Require strict `MAJOR.MINOR.PATCH`. Uploads still go to internal testers only, and the next release build number increments from the latest one.
- [Two uploads could pick the same build number] → Manual uploads queue by app. A manual upload and the release job can still overlap, and then App Store Connect rejects the second upload without overwriting the first. Check Actions before dispatching, or rerun the rejected upload.
