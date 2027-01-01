# Spec Delta

## Purpose

Let a member shop, finish a chore and check today's plans on the Apple Watch while the iPhone is switched off or at home.

## ADDED Requirements

### Requirement: The server first, then the iPhone

A Watch with its own sign-in SHALL ask the server directly and SHALL ask the paired iPhone only when the server cannot be reached. A refusal by the server SHALL NOT be tried again through the iPhone. A Watch without its own sign-in SHALL behave as before.

#### Scenario: iPhone switched off

- **WHEN** a member opens a shared list with the iPhone switched off and the Watch on cellular or Wi-Fi
- **THEN** the current list appears, including an item another member just added.

#### Scenario: Server not reachable from outside

- **WHEN** the Watch cannot reach the server and the iPhone can
- **THEN** the list loads through the iPhone and the member needs to do nothing.

#### Scenario: Refused by the server

- **WHEN** the server answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the Watch removes the affected data and does not ask the iPhone for it.

#### Scenario: Only the server is reachable

- **WHEN** the Watch reaches the server but not the iPhone
- **THEN** shared lists, weekly tasks, **My due tasks** and Today all work.
- **AND** only a change that the iPhone may already have sent waits for the iPhone, and the Watch says so.

#### Scenario: Sign-in ended

- **WHEN** renewing access returns `invalid_grant` or a request returns 401 `urn:stube:problem:unauthenticated` after a renewal
- **THEN** the Watch deletes its sign-in and stored data, uses the iPhone again and says that **Use the Watch without iPhone** can be turned on in Hub.

### Requirement: The same lists by either path

Shared lists, items, chores and Today SHALL follow the same rules whether they come from the server or the iPhone: shared lists only, every page read, and chores by assignee and local date.

#### Scenario: Compare both paths

- **WHEN** the same member reads the same data directly and through the iPhone
- **THEN** both show the same lists, items, chores and event, and match REST, MCP, the web and Hub within the Watch's filters.
- **AND** after access is taken away neither path shows protected data.

#### Scenario: Today on the Watch's own clock

- **WHEN** a member opens Today with the iPhone switched off
- **THEN** it shows the day in the Watch's own time zone, without events of calendars that the member hides.
- **AND** at midnight, or when the time zone of the Watch changes, the old day disappears and the new one is read.

#### Scenario: Only one part of Today

- **WHEN** the calendar or the tasks answer 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, or cannot be read while the other part can
- **THEN** that part is shown as unavailable, never as empty, and the other one stays.
- **AND** if neither part reaches the server, the Watch asks the iPhone.

#### Scenario: Private list

- **WHEN** the member has a private list
- **THEN** it never appears on the Watch, although the server would return it to this member.

### Requirement: Read a list without a connection

A Watch with its own sign-in SHALL keep the shared list opened last for four hours after its last successful refresh, also when the app is closed. It SHALL show when the list was refreshed and SHALL NOT offer changes. The stored list SHALL be encrypted while the Watch is locked and excluded from backups. Chores and events SHALL NOT be stored.

#### Scenario: Shop in the basement

- **WHEN** a member opened the list with a connection and opens it again an hour later without one
- **THEN** the items appear with the time of the last refresh, and ticking off and adding are disabled.

#### Scenario: Connection returns

- **WHEN** the Watch reaches the server or the iPhone again while the list is open
- **THEN** the list refreshes and changes become possible.

#### Scenario: Four hours pass

- **WHEN** four hours have passed since the last successful refresh
- **THEN** the stored list is deleted and the Watch says that it is offline.
- **AND** if the app was closed by then, the list is deleted when the app next runs, before anything is shown.

#### Scenario: Phone in another household

- **WHEN** the iPhone answers for another account or household than the Watch's own sign-in, or does not say for which
- **THEN** the Watch does not store that list and deletes the one it stored.

#### Scenario: Access ended while offline

- **WHEN** the member's access was ended while the Watch had no connection
- **THEN** the stored list stays readable for the rest of its four hours at most, and is deleted at the first contact with the server.

### Requirement: Change a list without the iPhone

Adding, ticking off, undoing and completing a chore SHALL work directly, with the revision or due date that was shown and one `Idempotency-Key` per action. An action whose result is unknown SHALL be repeated only by the path that sent it first.

#### Scenario: Tick off milk

- **WHEN** a member ticks off an item with the iPhone switched off
- **THEN** it moves to **Done** after the server confirms it, and another member sees that after a refresh.

#### Scenario: Reply lost

- **WHEN** the connection drops after the Watch sent a new item
- **THEN** the Watch shows the result as unconfirmed, and a retry with the same `Idempotency-Key` over the direct connection adds the item once.
- **AND** the Watch does not send that action through the iPhone, where the key would count as a new request.

#### Scenario: First request still running

- **WHEN** a retry of a new item or of a completion answers 409 `urn:stube:problem:conflict`, or any change answers 5xx
- **THEN** the result stays unconfirmed, and the next retry uses the same path and `Idempotency-Key`.

#### Scenario: Finish a chore once

- **WHEN** a member completes an overdue weekly chore, the reply is lost, and the member tries again
- **THEN** the retry sends the due date that was shown first with the same `Idempotency-Key`, and the chore moves on by one week, not two.
- **AND** the retry waits until the Watch has read the chores again. If the date has moved on by then, completing the new date is a new decision.

#### Scenario: Nothing was sent

- **WHEN** the connection fails before any of the change left the Watch
- **THEN** the change may go through the iPhone, and then stays there.

#### Scenario: Changed by somebody else

- **WHEN** the server answers ticking off, undoing or the first try to complete a chore with 409 `urn:stube:problem:conflict`
- **THEN** the Watch refreshes the list and waits for a new decision.

#### Scenario: Change denied

- **WHEN** the server answers a change with 403 `urn:stube:problem:forbidden`
- **THEN** nothing changes, and the Watch says so without naming hidden data.

### Requirement: A count that stays current

With its own sign-in, the Watch SHALL refresh the count on the watch face in the background when the system allows it, and SHALL remove a count older than one hour. The widget itself SHALL hold no credential.

#### Scenario: Partner adds an item

- **WHEN** another member adds an item and the system grants a background refresh
- **THEN** the count changes without opening Hub.

#### Scenario: No refresh for an hour

- **WHEN** the last successful refresh is more than an hour old
- **THEN** the face shows the symbol without a number.

#### Scenario: Access denied in the background

- **WHEN** a background refresh is refused
- **THEN** the count and the stored list are removed.
