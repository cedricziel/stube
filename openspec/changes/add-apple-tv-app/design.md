## Context

The Flutter apps have no tvOS target. SwiftUI supplies focus navigation and AVKit supplies remote playback controls.

## Decisions

Use XcodeGen and native system styles. A household-scoped personal token from Settings avoids account passwords on the TV. Use HTTPS, no redirects, an ephemeral session without cookies or cache, and clear the session when backgrounded. Read album pages in server order and tracks by title. Translate Photos IDs to UUIDs and retain Music global IDs. Feed AVFoundation bounded HTTP byte ranges through a resource loader so the token stays out of player URLs.

## Risks / Trade-offs

Entering a token each session costs time on a remote. The iPhone keyboard can help. Original formats depend on tvOS decoding. No database, events, disk library, SDK changes or migrations. Remove the target to roll back.

## Signing

Fastlane uses the existing distribution certificate and the registered tvOS App Store profile for dev.getstube.tv. Require a deliberate versioned upload on main. Keep the existing deployment targets and check the Xcode major before signing. An internal beta does not submit an app for public review.
