# Design

## Context

`clients/apps/general` currently has Android and iOS runners. Its Dart app already uses a shared `ServerRegistry`, `AccountSessions`, browser authenticator abstraction and module shell. Startup calls `AppStorage.open` before it constructs account sessions. That storage gate currently grants account storage only for Android (declared backup rules) or iOS (a native URL backup-exclusion flag) and deliberately refuses macOS.

## Decisions

- Add a standard Flutter macOS runner under `clients/apps/general/macos`; do not create or depend on `clients/apps/desktop` for Hub identity or navigation.
- Keep sign-in in the shared Dart flow. Use `FlutterBrowserAuthenticator` on macOS unless the existing plugin's macOS implementation requires an app-owned system authentication session; preserve the claimed HTTPS callback and PKCE validation.
- Claim the callback domain (`webcredentials`) in the signed TestFlight app only. The entitlement needs a provisioning profile, so a locally signed build carrying it would not start, and such a build cannot sign in.
- On macOS, send the same app-private support directory path to a General-owned method channel. The Runner sets `URLResourceValues.isExcludedFromBackup = true` and returns success only after the OS confirms the operation. Dart grants account storage only on an explicit `true`, and follows the existing path-free failure and retry behavior otherwise.
- Use app-private application support storage, the existing secure storage for refresh tokens, and the same account records. No schema, server, module SDK or API changes are needed.
- Include only macOS-native project metadata needed to build and launch the Hub, and extend the shared brand exporter to generate the approved Stube house mark in the macOS app icon catalog.

## Data portability and privacy

No new user data format is introduced. Existing app-private server/account records remain in their current files, refresh tokens remain in the platform secure store, and user files remain in Files. The native runner marks the app's private storage folder excluded from Time Machine/device migration backups before account records are opened. If that cannot be confirmed, no account storage is accessed.

## Failure handling

Native backup-exclusion errors return a short path-free method-channel error. A missing handler, unexpected result or exception is treated as refusal by `AppStorage`, and the user can retry through the existing startup state.

## Scope boundary

The macOS Hub shell is the first platform slice. Files folder pairing, reconciliation, Finder integration and background work remain in the existing desktop folder-sync change and require a separate stacked task group after this runner is buildable.

## Internal Mac builds

Use the existing signing workflow with a distinct manual Mac selection on main. Read the team's distribution and installer identities from match without changing them. Fetch the existing Mac App Store profile for Hub. Build the macOS Runner for Apple silicon only, verify the exported executable contains exactly arm64 with lipo, check the signed app and sandbox, package it with the installer identity, and wait for Apple processing. Increment the Mac build number across release versions. A failed check stops the upload. Stop dispatching this option to roll back. Never replace the iOS lane. A release also sends this build to the public group (`ios-fastlane-builds`, "Open a release to public testers"); a manual build stays internal.
