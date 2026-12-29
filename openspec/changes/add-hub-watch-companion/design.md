# Design

## Context

Hub holds the authenticated household session. Tasks separates one-time items from weekly chores even when they share a list. Calendar expands recurrences for a date window. The companion needs small projections of those results.

## Goals / Non-Goals

Keep the phone in a pocket during a shopping trip. Use the same session for due chores and the next timed event. Leave list administration, chore takeover, all-day agendas and disconnected mutation queues out of scope.

## Decisions

- Embed a SwiftUI watchOS target with Hub. Use WatchConnectivity for typed requests to an iOS bridge into Hub's existing session and generated Dart client. Allow only the operations in the proposal. Bind opaque context handles to the current session on the phone and validate before dispatch and on reply. Never accept arbitrary URLs or credentials from the Watch.
- Fetch shared lists by visibility and ID. Follow cursors before declaring a list empty. Scope results to the selected list or aggregate assigned chores across shared lists. Use the phone's local calendar date for due dates and Calendar's occurrence window through the next local midnight. Recompute on activation, refresh, midnight and zone changes.
- Use one shared task row with action variants, system text styles, native controls and explicit VoiceOver labels. Keep dictation in system text entry. Send only confirmed text. Keep titles, transcripts and credentials out of logs.
- Generate one key per user intent before sending it across the device link. Hub forwards it as Idempotency-Key with the item revision or chore due date where applicable. Set take_over false. Coalesce pending taps and ignore superseded reads. After losing retry state require reconciliation by refresh.
- No new schemas, tables, files on disk, events, SDK contracts or migrations. Existing module exports remain authoritative. Removing the companion and bridge rolls back the client change without affecting saved edits.

## Risks / Trade-offs

A disconnected Watch cannot learn about immediate revocation. Limit exposure to the foreground shopping view for five minutes in memory and clear it immediately on known invalidation. Revalidate on return. A paired phone may be unable to serve a request while locked. Prove a round trip with Hub backgrounded and the phone locked before expanding beyond Shopping. If it fails, revisit the bridge before shipping.
