# Design

## Context

Hub holds the authenticated household session. Tasks separates one-time items from weekly chores even when they share a list. Calendar expands recurrences for a date window. The companion needs small projections of those results.

## Goals / Non-Goals

Keep the phone in a pocket during a shopping trip. Use the same session for due chores and the next timed event. Leave list administration, chore takeover, all-day agendas and disconnected mutation queues out of scope.

## Decisions

- Embed a SwiftUI watchOS target with Hub. Use WatchConnectivity for typed requests to an iOS bridge into Hub's existing session and generated Dart client. Allow only the operations in the proposal. Bind opaque context handles to the current session on the phone and validate before dispatch and on reply. Never accept arbitrary URLs or credentials from the Watch. A Watch with its own sign-in also asks the server itself, as `hub-watch-direct-connection` describes.
- Fetch shared lists by visibility and ID. Follow cursors before declaring a list empty. Scope results to the selected list or aggregate assigned chores across shared lists. Use the phone's local calendar date for due dates and Calendar's occurrence window through the next local midnight. Recompute on activation, refresh, midnight and zone changes.
- Use one shared task row with action variants, system text styles, native controls and explicit VoiceOver labels. Keep dictation in system text entry. Send only confirmed text. Keep titles, transcripts and credentials out of logs.
- Generate one key per user intent before sending it across the device link. Hub forwards it as Idempotency-Key with the item revision or chore due date where applicable. Set take_over false. Coalesce pending taps and ignore superseded reads. After losing retry state require reconciliation by refresh.
- No new schemas, tables, events, SDK contracts or migrations. Existing module exports remain authoritative. Removing the companion and bridge rolls back the client change without affecting saved edits.

## Returning to a shared list

Use the same selected list ID for both paginated Tasks reads. The phone sends only the weekly task ID, title and due date in an optional chores array. Older replies omit the array. This view mirrors the shared list in Hub, including future and unassigned weekly tasks. The separate Tasks summary filters by assignment and date. For a due assignment, both views include the source list ID to enable completion. Hub rechecks the list, account and displayed date, then refreshes the originating view and returns the server-confirmed next date. Re-exporting the generated CompleteChore request from stube_core is additive and leaves the module contract version unchanged.

Distinguish a brief inactive phase from leaving the app. Retain the current shopping view across a wrist dip within its existing lifetime. Refresh on return and reauthorize after backgrounding. A stale context can trigger one fresh discovery without the old selection. Never retry a denial as a different list.

Keep the pages read since the app opened in memory, each for the same five minutes, and show a kept page while it is read again. Before, one page was kept, so each move between lists and Today began with a loading view. Separate reads from changes, so that a tap does not wait for a read. watchOS often reports the phone out of reach for a moment on wake, so wait one second before the Watch calls itself offline. While the wrist is down, leave that decision to the next raise or to the closing of the app. Hub starts reads that do not depend on each other at the same time.

## Risks / Trade-offs

A disconnected Watch cannot learn about immediate revocation. Limit content to the open app for five minutes in memory and clear it immediately on known invalidation. Revalidate on return. A paired phone may be unable to serve a request while locked. Prove a round trip with Hub backgrounded and the phone locked before expanding beyond Shopping. If it fails, revisit the bridge before shipping.

## Distribution and development builds

Hub embeds `dev.stube.general.watchkitapp` in Debug and Release. Sign the nested app with its own App Store profile and the existing Hub distribution identity. Keep all profiles in encrypted Match storage. CI reads them without write access. Verify the exported Watch signature, identity, companion association and version against the phone before upload. Keep the existing single Hub listing. Revert the signing and embedding change together to restore phone-only archives without revoking signing assets.

Run `flutter pub get` in `clients/apps/general`, then `flutter build ios --config-only --no-codesign --debug` on a Mac with both SDKs installed. Open `ios/Runner.xcworkspace`, select a development team for Runner and HubWatch and run Runner on the paired iPhone. Install Hub on the Watch if automatic installation is off. For a compile check without devices, run the following from the app directory.

```sh
xcodebuild -workspace ios/Runner.xcworkspace -scheme Runner -configuration Debug \
  -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build-for-testing
```

## Paired shopping test

Use two synthetic members and record build, simulator and physical results separately in [#2618](https://github.com/cedricziel/stube/issues/2618). Run the phone-side checks from `clients/apps/general` with `flutter test test/watch_shopping_test.dart test/tasks_tab_test.dart`. Those tests simulate the channel and cannot verify iPhone wake-up.

1. In web Tasks create a shared list and a private list with distinct names. Add milk to both. Sign in to Hub on the paired iPhone as the same member, select that household, leave Hub on Home and lock the phone.
2. Open Shopping on the Watch. Verify the household, absence of the private list and presence of milk in the shared list. Have the other member rename the shared list, check milk and add bread. Refresh on the Watch with the phone still locked. Verify selection follows the rename and both items have the correct state.
3. Repeat with large text and VoiceOver. Check the household, list name, checked state and refresh action on a small watch face.
4. Disconnect the server and refresh. Check the stale time. Close the view and reopen offline. Verify no list remains. Repeat without closing and verify expiry five minutes after the last successful read.
5. Reconnect and refresh. Switch households during a read, then sign out. Verify that late replies cannot restore the first household. Repeat after access is revoked and check that refresh removes the list even if it was previously visible offline.

## Watch face

The Watch writes only an unchecked count and five-minute deadline as protected JSON in group.dev.stube.general.watch. Leave this aggregate available after closing the view. On known access loss or disconnect remove it and request a WidgetKit reload. Schedule a blank entry at expiry since reload timing and delivery of phone invalidations are system controlled. Use WidgetKit’s default tap to launch Hub and its privacy redaction. Sign dev.stube.general.watchkitapp.hubtasks separately and enable the group only for the two watchOS targets.
