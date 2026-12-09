## Context

The [Music change](../music/tasks.md) plans authorized library reads and streaming, an account's saved queue per household, and a web player. The [mobile design](../mobile-apps/design.md#risks--trade-offs) leaves native Music playback for a follow-up. Main has two iOS apps, General and Photos. Neither provides the native Music session this change needs.

## Goals / Non-Goals

Keep the phone player usable in the background and give CarPlay a second view of that session. The phone owns the account, household, queue, and audio route. The car offers playback and browsing within that scope.

[Direct media playback](../direct-media-playback/design.md) gives remote receivers their own access path. In CarPlay the iPhone fetches and plays the audio. The scene uses the app's signed-in context and needs no receiver grant.

## Decisions

### Application ownership

Propose a dedicated Stube Music iOS target in the Flutter workspace. It matches the multi-app product direction and gives the audio experience its own identity and release lifecycle. Reuse `stube_core` for account state, secure storage, and token refresh, `stube_api` for Music calls, and `stube_ui` for the phone UI. Account setup and household selection happen on the phone. The phone prerequisite must carry forward [Mobile Apps' per-app claimed HTTPS redirect](../mobile-apps/design.md#d2-sign-in-through-the-platform-browser-rfc-8252). Configure the Music callback and its app association after the app identity is approved and test that a code intended for Music reaches only Music.

General is a viable alternative because it has an existing target and shell. That would reuse onboarding and avoid another app install, but Music would share General's identity and release schedule. It would still need a native Music session and would have to prevent the Music web bundle from becoming a second player on the same phone. The dedicated target follows the mobile plan's iOS 17.4 baseline and leaves Music's web player on its current plan.

### One playback session

Land the native-capable phone playback session as a separate prerequisite. The Flutter app's playback service owns the queue, position, source selection, and command order. Its iOS backend owns one active audio session and decoder. Phone and car act on the same queue. The server's saved queue is a checkpoint, with the Music API's visibility filtering and retry semantics. The server's social Now Playing endpoint has a different purpose. A car attach or detach need not read or write either endpoint.

Use the platform scene manifest to declare the phone scene and a `CPTemplateApplicationScene` with its own delegate. Start or attach to the process-scoped playback service from either scene, including CarPlay-first launch with the phone locked after first unlock. Use a typed local bridge for browse requests, snapshots, and playback commands. The bridge carries display metadata and opaque item IDs. Tokens, stream resolution, and network operations stay in the app's authenticated playback path. Register system media handlers once with the playback backend. If the chosen Flutter backend already handles them, reuse its adapter. [Apple scene setup](https://developer.apple.com/documentation/carplay/building-your-apps-initial-carplay-interface?language=objc) · [Apple media playback configuration](https://developer.apple.com/documentation/avfoundation/configuring-your-app-for-media-playback)

Use `AVAudioSession` with the playback category and the audio background mode. Activate for actual playback. Detach CarPlay observers on disconnect and let the existing session handle route changes. If the route is lost, pause and keep position. Reattach to the current snapshot. After process loss, restore a validated checkpoint paused. After an interruption, resume only if iOS indicates resumption is appropriate, playback was active, and the same session is still eligible. [Apple CarPlay HIG](https://developer.apple.com/design/human-interface-guidelines/carplay)

### Native browsing and controls

Install a `CPListTemplate` root promptly with Albums and, when available, Downloads. Album detail shows selectable tracks in album order. Fetch bounded cursor pages and cap rows and sections to the current vehicle limits, counting continuation rows within those limits. Use native loading, empty, unavailable, and offline states. Show a short status when sign-in is required and leave the driver in the car interface. Apple supplies layout, focus, and input handling. [CarPlay Developer Guide](https://developer.apple.com/download/files/CarPlay-Developer-Guide.pdf) · [List template](https://developer.apple.com/documentation/carplay/cplisttemplate)

Use `CPNowPlayingTemplate.shared` and the playback backend's MediaPlayer integration. Publish title, artist, album, artwork, duration, elapsed time, and rate. Update on track and playback state changes. Start playback when audio is ready and add authorized artwork as it arrives. Publish only artwork for the current item and session. Route supported play, pause, next, previous, and position commands through the session using `MPRemoteCommandCenter`. A command from a head unit and the corresponding system media event must not produce two queue transitions. [Now Playing template](https://developer.apple.com/documentation/carplay/cpnowplayingtemplate) · [Media metadata](https://developer.apple.com/videos/play/wwdc2022/110338/) · [Remote commands](https://developer.apple.com/documentation/mediaplayer/mpremotecommandcenter)

### Authorization and offline

Use the tracked Music IDs and resolve them through the current account and household. The phone session uses the planned album, track, stream, artwork, and saved-queue APIs from Music groups 11, 13, 18, and 25. Online selection and stream or artwork fetches go through the Music authorization checks. Authenticate via the app's existing refresh path. Keep credentials and signed URLs out of templates, system metadata, and logs.

Key browse, queue, artwork, and download state by server, account, and household. Reject callbacks and commands from the previous session when that scope changes. On sign-out, module disablement, or observed access loss, stop serving affected content and clear its metadata and queued entries as applicable. A known denial stays denied offline. On network return, revalidate cached access before resuming online actions. The app cannot detect new server revocations while disconnected.

Expose only complete local downloads that the phone playback service already permits offline. The phone prerequisite owns any offline authorization policy and download index. A partial response, cached cover, or cached library listing grants no playback access. If the prerequisite ships without downloads, the car shows an offline state and keeps the queue paused. A network error differs from a Music problem response, including a 503 for an unavailable source. Follow Music's retry guidance and keep retry under the user's control after playback stops.

## Risks / Trade-offs

- **Apple eligibility.** Apple reviews the proposed audio experience and entitlement request. The dedicated host gives reviewers a Music app focused on audio. Product approval is required for the final bundle ID, signing setup, and entitlement request. Apple must approve `com.apple.developer.carplay-audio`, and the approved capability must appear on the App ID, in the intended development or distribution profile, and in the signed app. Verify approval for each intended distribution method. The deprecated `com.apple.developer.playable-content` path is outside scope. [Prepare for CarPlay](https://developer.apple.com/documentation/carplay/preparing-your-ios-app-for-carplay-development) · [Managed capabilities](https://developer.apple.com/help/account/reference/provisioning-with-managed-capabilities) · [Audio entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.carplay-audio)
- **Signing coordination.** The ongoing [Fastlane work](https://github.com/cedricziel/stube/pull/419) covers General and Photos. Coordinate a later Music lane and explicit profile selection with its owner. Keep routine match access read-only. This plan has no portal, App Store Connect, profile, or CI configuration changes.
- **Release review.** CarPlay entitlement approval is separate from TestFlight external beta review and App Store review. Prepare review instructions and a reachable disposable Stube server with a demo account and seeded audio. Check the submission requirements at release time. Apple currently lists Xcode 26 and the iOS 26 SDK as the floor. Its April 2027 requirements call for the iOS 27 SDK and a minimum iOS 15 deployment target. [TestFlight](https://developer.apple.com/testflight/) · [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/) · [Submission requirements](https://developer.apple.com/app-store/submitting/)

## Migration Plan

The CarPlay adapter owns no database schema, tables, files, or CloudEvents and changes no SDK or module contract. It reads the phone session's queue checkpoint and optional protected downloads through the phone's existing playback contract. Original library media and portable exports stay with Music's existing plan.

Ship the phone session first. If CarPlay must be withdrawn, use a subsequent phone-only build with the CarPlay scene and entitlement omitted. The phone's local queue and supported Music API remain usable. Coordinate any separate provisioning or distribution change with the release owner.
