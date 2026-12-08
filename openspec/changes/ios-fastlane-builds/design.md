## Context

See proposal.md for the motivation and scope.

Photos and General each have one iOS `Runner` target and a shared `Runner` scheme. Their bundle IDs are `dev.stube.photos` and `dev.stube.general`. Both entitlements declare Associated Domains for `stube.58lab.org`, using `applinks` and `webcredentials`.

The authenticated Apple Developer account and the local Apple Distribution certificate both identify team `WPW3QSLZ2F`. The team has App IDs and App Store Connect records for both apps: `Stube Photos` (Apple ID `6844763827`) and `Stube Personal Cloud` (Apple ID `6844764430`). The private match repository already holds assets for other apps, but has no distribution certificate for the Stube team or provisioning profiles for either Stube bundle ID. Its configured deploy keys are read-only, and no Stube-specific key is present.

The Mac has Xcode 27.2, Flutter 3.47.6, and Homebrew Ruby 4.0.10. CI pins Flutter 3.50.1. macOS system Ruby is 2.6.10 and is too old for current Fastlane guidance.

## Goals / Non-Goals

**Goals:**

- Make local Photos and General IPA builds repeatable with a locked Fastlane bundle and explicit workspace, scheme, team, and bundle IDs.
- Keep normal build lanes read-only against match storage.
- Keep the registered App IDs and matching App Store Connect records under the confirmed team.
- Add only missing signing profiles. Keep every existing certificate and profile intact.
- Keep credentials out of Git, command output, and build logs.

**Non-Goals:**

- Change app behavior, bundle IDs, or the configured app-link domain.
- Add App Groups, Keychain Sharing, push notifications, extensions, or other unused capabilities.
- Change Android signing or add store upload, TestFlight, or submission lanes.
- Publish an app or accept new Apple agreements.

## Decisions

### Keep one Fastlane bundle for both apps

Put the `Gemfile` and lockfile in `clients/`. Put the shared `Fastfile`, `Appfile`, and `Matchfile` under `clients/fastlane/`. Define one local build lane per app so each command selects the existing workspace, scheme, and bundle ID explicitly. Use Flutter 3.50.1, the version already pinned by CI, as the build toolchain source of truth. Do not copy release settings into each app.

The alternative is one Fastlane directory per app. That duplicates Ruby dependencies and signing configuration without separating any app-specific release behavior.

### Separate read-only builds from signing setup

Each build lane calls `match(type: "appstore", readonly: true)` before building. It fails if the required profile is missing. A separate, explicit signing-setup lane handles only the two Stube identifiers and writes new profile files to the existing match repository. It must not call `match nuke`, replace current files, or upload an IPA.

Before writing match storage, require the existing team-ID-named `.cer` and `.p12` distribution files, then run match in read-only mode with that certificate ID. If the team certificate is absent, stop and request a secure certificate import or other user-approved signing path instead of generating or revoking a certificate implicitly.

The alternative is automatic Xcode signing. It hides profile selection and can create portal assets during a build, so it does not meet the repeatability and preservation constraints.

### Use only capabilities already present in the apps

Register App IDs `dev.stube.photos` and `dev.stube.general` with Associated Domains enabled. Create App Store Connect records named `Stube Photos` and `Stube Personal Cloud`; keep the on-device display names `Photos` and `General`. Use stable internal SKUs `stube-photos` and `stube-general`, with English (U.S.) as the initial locale.

Do not create an App Group for Keychain credentials. `stube_core` stores refresh tokens in the iOS Keychain with `AfterFirstUnlockThisDeviceOnly`; each app keeps its own credentials. If cross-app credential sharing becomes a requirement, add a Keychain access group and update the secure-storage configuration as a separate security change. An App Group would provide shared files or preferences, not Keychain access.

### Keep credentials external

Read `MATCH_PASSWORD` from the existing 1Password item at runtime. Use a Stube-specific credential for write access to the match repository; do not reuse another app's deploy key. If no such credential is available, request it through the secure secret flow. Do not put credential values in Fastlane files, GitHub logs, or shell history.

Use the authenticated App Store Connect browser session only for registering the app records. Do not add an App Store Connect API key to the repository because these lanes do not upload or submit builds.

No database, tables, CloudEvents, REST routes, MCP tools, or app data formats change. Build products stay under ignored local `build/` directories. No migration is needed. Roll back by removing the Fastlane files and any newly added Stube-only profile files; do not delete or revoke existing certificates or profiles.

## Risks / Trade-offs

- [The existing match repository may not contain the active team's distribution identity] → Inspect its encrypted asset metadata before the first write. Stop if the certificate is absent or mismatched.
- [The Stube-scoped write key is missing] → Request a dedicated credential through the secure secret flow. Do not use another app's key.
- [The host Flutter version differs from CI] → Use the CI-pinned Flutter 3.50.1 for release validation and report if it cannot be installed or selected.
- [An Apple bundle ID may be unavailable outside this team] → Let the Developer portal report the collision. Do not rename a bundle ID automatically.
