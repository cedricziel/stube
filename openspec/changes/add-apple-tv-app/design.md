## Context

The Flutter apps have no tvOS target. SwiftUI supplies focus navigation and AVKit supplies remote playback controls.

## Decisions

Use XcodeGen and native system styles. The public stube-tv client requests only photos:read and music:read through phone approval. Use HTTPS, no redirects, an ephemeral session without cookies or cache, and clear visible content when backgrounded. Read album pages in server order and tracks by title. Translate Photos IDs to UUIDs and retain Music global IDs. Feed AVFoundation bounded HTTP byte ranges through a resource loader so the token stays out of player URLs.

## Risks / Trade-offs

A shared TV stays signed in until revocation or expiry. Keep only the rotating refresh credential in device-only Keychain storage, bound to the HTTPS origin. Remember the address separately. Original formats depend on tvOS decoding. No database, events, disk library, SDK changes or migrations. Remove the target to roll back.

## Signing

Fastlane uses the existing distribution certificate and the registered tvOS App Store profile for dev.getstube.tv. Require a deliberate versioned upload on main. Keep the existing deployment targets and check the Xcode major before signing. An internal beta does not submit an app for public review.

## Album browsing

Use the album summary count and cover for the focused album. Keep focus local to each shelf. Manual paging and slideshows use loaded stills only, preserving server order and explicit Load more. Open videos separately through AVKit. No extra library access or persistent viewing history.
