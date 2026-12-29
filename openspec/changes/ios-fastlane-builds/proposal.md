## Why

Stube has two iOS Flutter apps, but no shared Fastlane setup. Release builds depend on each Mac's automatic-signing state, and the repository has no repeatable way to select the confirmed Apple team or sync signing assets.

## What Changes

- Add a locked Fastlane bundle with separate build lanes for Photos and General.
- Configure match for the existing bundle IDs and the confirmed Apple Developer team `WPW3QSLZ2F`.
- Register the missing App IDs and create App Store Connect records named `Stube Photos` and `Stube Personal Cloud`. Enable Associated Domains because both apps already declare `applinks` and `webcredentials`.
- Keep routine signing reads in match's read-only mode. Add only missing profiles to the existing match repository, preserve current certificates and profiles, and never run `match nuke`.
- Document required credentials by name and source. Keep all secret values out of the repository and logs.
- When Release Please creates a repository release, build both apps with that release version and upload them to TestFlight for internal testing.
- Let the maintainer start an internal-only Photos or Hub TestFlight build by hand from `main`, before the first release exists, through an opt-in input on the signed archives workflow.
- Before a Photos or Hub TestFlight upload, check that the signed IPA carries the intended application identifier, team and associated domains, and stop otherwise.
- Send the builds of a release, Hub for Mac included, to a public TestFlight group with a join link, once the details Apple's beta review needs are set. Create releases as GitHub pre-releases and add the join links to their notes.
- Keep production App Store submission out of the release lane.

The bundle IDs remain `dev.stube.photos` and `dev.stube.general`. Photos' iOS bundle name and on-device display name are `Stube Photos`, because Apple rejects `Photos` as already taken (ITMS-90129); General displays as `Stube Hub`. The App Store Connect listing names are `Stube Photos` and `Stube Personal Cloud`. A website domain is not required for these bundle IDs. App Groups and Keychain Sharing stay out of scope because neither app currently shares its container or Keychain items with the other.

No REST endpoints or MCP tools change. Apple code signing and App Store Connect are platform conventions; no RFC, W3C recommendation, or IETF standard fits this tooling change. This change adds no user-facing app behavior, so `.openspec.yaml` sets `skip_specs: true`.

## Capabilities

### New Capabilities

None. This change adds developer tooling and Apple account records only.

### Modified Capabilities

None.

## Impact

The change affects the Flutter workspace under `clients/`, the Apple Developer team `WPW3QSLZ2F`, the existing private match repository `cedricziel/certificates`, and the Release Please workflow. The App Store Connect records are `Stube Photos` (Apple ID `6844763827`) and `Stube Personal Cloud` (Apple ID `6844764430`). It adds no API, server, or module surface. It does not change Android signing, bundle IDs, app-link domains, or app behavior. App-link work stays outside this change. It uploads release builds to TestFlight, for the public group when Apple's review details are set, and does not submit them to the App Store.
