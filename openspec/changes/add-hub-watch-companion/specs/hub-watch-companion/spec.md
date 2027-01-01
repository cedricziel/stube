# Spec Delta

## Purpose

Let a household member shop, finish a chore and check today's plans on a Watch paired with Hub.

## ADDED Requirements

### Requirement: Paired access

The companion SHALL use the current Hub session and show the selected household. It SHALL accept only results matching the current server, account, household, session generation and request. The phone SHALL retain all its server credentials.

#### Scenario: Open with and without a session

- **WHEN** a signed-in member opens the companion
- **THEN** it loads authorized data through the paired iPhone
- **AND** without a session or on HTTP 401 `urn:stube:problem:unauthenticated` it clears household content and directs the member to sign in on Hub.

#### Scenario: Change household or lose access

- **WHEN** Hub reports sign-out, a context switch, unpairing or an ACL epoch change
- **THEN** discard prior views, drafts and pending retries, reject late replies and require fresh authorization before showing data.
- **AND** Hub rejects any old-context command before issuing a server request.

#### Scenario: Disconnect in the aisle

- **WHEN** the server becomes unreachable, or the phone stays unreachable for a second while the Watch app is active
- **THEN** disable edits and show only the already open shared shopping list with its last refresh time until the view closes or five minutes from that refresh, whichever comes first.
- **AND** hide chores and events, discard expired data and refresh before enabling actions on reconnect.

### Requirement: A sign-in of its own

Only after a member turns on **Use the Watch without iPhone** SHALL the Watch hold a limited sign-in of its own and read and change shared lists on the server first, as `hub-watch-direct-connection` specifies. The scenarios of other requirements about an unreachable phone describe a Watch without one.

#### Scenario: Only the phone is out of reach

- **WHEN** a Watch with its own sign-in reaches the server and the phone stays unreachable for a second
- **THEN** shared lists with their weekly tasks stay and refresh, one-time items can be added, checked off and undone, and **My due tasks** and completing weekly tasks work. Today is disabled, and the Watch says that it needs the iPhone nearby
- **AND** it becomes available again when the phone is back.

### Requirement: Shared shopping

Shopping SHALL offer household lists by stable ID, show the selected list's current name and support refresh, add, check and undo. It SHALL exclude private lists and require confirmation of the entered or dictated label before adding.

#### Scenario: Read a shared list on return

- **WHEN** a member opens a shared list with weekly tasks and no one-time items
- **THEN** the Watch shows weekly titles and due dates from every page and the Crown scrolls a long list without a touch first.
- **AND** after a wrist dip the view refreshes without blanking valid shopping rows. Reopening from the background requires fresh authorization.
- **AND** a stale session can trigger one fresh discovery without previous household data.

#### Scenario: Weekly access revoked

- **WHEN** a weekly page returns HTTP 403 `urn:stube:problem:forbidden` or HTTP 404 `urn:stube:problem:not-found`
- **THEN** discard partial results and show the list as unavailable. Never display weekly rows offline.

#### Scenario: Check and undo from a shared list

- **WHEN** a member taps a one-time item in To do or Done
- **THEN** Hub verifies shared list membership and the displayed item revision, then submits the requested checked state with an idempotency key.
- **AND** the Watch moves the row only after confirmation, disables offline changes and offers a same-key retry for an unchanged item after an uncertain result.
- **AND** a conflict refreshes the list without replaying the change. Weekly tasks remain separate from this action.

#### Scenario: Shop together

- **WHEN** a member adds milk and another adds bread on the web to the same renamed list
- **THEN** refresh shows both, including items beyond the first page, and checking milk appears on web refresh.
- **AND** undo sets milk unchecked using the latest confirmed revision.

#### Scenario: Denied list or item

- **WHEN** list discovery, reading, adding, checking or undoing returns HTTP 403 `urn:stube:problem:forbidden` or HTTP 404 `urn:stube:problem:not-found`
- **THEN** remove affected data and actions, report unavailability without disclosing hidden names and never redirect the edit to another list.

### Requirement: Assigned chores and Today

Tasks SHALL show weekly chores assigned to the member in shared lists due today or overdue. Today SHALL summarize those chores and show the next visible timed occurrence starting today in the phone's local time zone. Both views SHALL distinguish empty, loading and unavailable states.

#### Scenario: Review the day and finish a chore

- **WHEN** a member opens Today with an overdue chore and a recurring event later today
- **THEN** Today shows the event time and title and opens Tasks for the chore.
- **AND** completing the displayed due date advances it by one week, refreshes both views and keeps the chore visible if still due.

#### Scenario: Denied calendar or tasks

- **WHEN** reading occurrences, reading chores or completing a chore returns HTTP 403 `urn:stube:problem:forbidden` or HTTP 404 `urn:stube:problem:not-found`
- **THEN** clear affected entries on both views and show that section as unavailable while keeping independently authorized sections usable.
- **AND** silently filtered records never contribute to counts or titles.

### Requirement: Consistent outcomes across clients

Hub SHALL preserve server authorization and concurrency controls for every Watch action. A write SHALL show success only after confirmation.

#### Scenario: Compare equivalent operations

- **WHEN** the same member uses each REST operation and matching MCP action in the proposal against equivalent fixtures
- **THEN** visible lists, items, due dates and occurrences agree with refreshed web, Hub and Watch views within the Watch filters, and equivalent edits produce the same state.
- **AND** repeating with access revoked yields no protected results or changes through any path.

#### Scenario: Lose a reply or encounter a concurrent edit

- **WHEN** a reply to add, check, undo or complete is lost
- **THEN** show the uncertain outcome and allow retry with the identical payload and Idempotency-Key in the same context, producing one effect.
- **AND** on HTTP 409 `urn:stube:problem:conflict` refresh and require a fresh decision without replaying against a newer revision or due date.

### Requirement: Signed Hub distribution

Hub’s iOS Release archive SHALL embed the Watch companion. Both manual archive and TestFlight lanes SHALL verify the exported companion before accepting the build. Distribution builds SHALL use read-only signing assets.

#### Scenario: Release Hub with the companion

- **WHEN** a signed Hub build is exported
- **THEN** its IPA contains one signed Watch app for the same team, linked to Hub, with matching marketing and build versions
- **AND** only the phone app is submitted to TestFlight.

#### Scenario: Incomplete or invalid archive

- **WHEN** the Watch app is missing, incorrectly signed, attached to another parent or versioned differently
- **THEN** the lane fails before upload without changing profiles or certificates.

### Requirement: German on the Watch

The Watch app SHALL show its texts, dates and times in German when the Watch uses German, and in English otherwise. German texts SHALL avoid addressing the person, because the phone does not say whether they chose "du" or "Sie". Names that people wrote SHALL stay unchanged.

#### Scenario: Read lists on a German Watch

- **WHEN** a member whose Watch uses German opens Hub
- **THEN** titles, sections, buttons, messages and VoiceOver hints are German, and the first two lists read "Einkaufen" and "Hausarbeit" as in Hub on iPhone.
- **AND** a list that someone renamed keeps the name they gave it.

#### Scenario: Denied list on a German Watch

- **WHEN** the phone reports that access was denied or the session ended
- **THEN** the message is German and the Watch clears the household data as before.

### Requirement: Identify the installed companion

The Watch SHALL display its own marketing version and build number at the bottom of the list independently of phone connectivity or sign-in.

#### Scenario: Check an update

- **WHEN** a tester scrolls to the end of the Watch list, including while signed out
- **THEN** the footer shows the installed Watch bundle version and build without requesting household data.

#### Scenario: Incomplete weekly data

- **WHEN** an authorized phone reply omits weekly tasks entirely
- **THEN** the Watch explains that weekly tasks are unavailable and avoids claiming the list is empty.
- **AND** a denial clears all household data while leaving the local build visible.

#### Scenario: Browse shared lists

- **WHEN** a member launches Hub on the Watch
- **THEN** the household and shared lists appear as named navigation links with distinct symbols for shopping, chores and custom lists. The build appears below them.
- **AND** opening a list shows only that list’s rows from the top, with a native back button and refresh control. Returning to the directory requires no new request.

#### Scenario: Return to a page already read

- **WHEN** a member opens a list, **My due tasks** or Today again within five minutes of its last successful refresh and without leaving the app
- **THEN** the Watch shows that page at once and reads it again. A full loading view appears only when it has nothing to show.
- **AND** a tap on a row during that read is sent and replaces the read, while a second tap during a change is not sent. A tap that could not leave the Watch is tried once more after a second.
- **AND** the Watch drops every kept page when the app closes, goes offline or loses access, and every other kept page as soon as Hub no longer names one of their lists or Today reports that tasks are unavailable. Chores on kept pages go after a completion.

#### Scenario: Scan a mixed list

- **WHEN** a shared list includes open items, weekly tasks and checked items
- **THEN** open items appear first, followed by weekly tasks in due-date order and checked items last. Each weekly row shows its due date.
- **AND** switching lists never shows another list's rows under the new name while waiting. Offline access is limited to the already open list.

### Requirement: Watch face count

Hub SHALL offer a privacy-sensitive circular complication opening Hub without exposing task, list or household details.

#### Scenario: Glance after shopping

- **WHEN** an authorized member opens a shared list and returns to the face
- **THEN** show only its confirmed unchecked one-time count, including zero, and schedule an unavailable entry five minutes after the read.
- **AND** tapping opens Hub for its usual authorization check.

#### Scenario: Invalidated count

- **WHEN** Hub reports sign-out, context change, unpairing, disconnection or a denied list read (HTTP 403 `urn:stube:problem:forbidden`)
- **THEN** clear the aggregate and request a timeline reload. Late replies cannot restore it. Missing, invalid, expired or redacted data reveals no count.
