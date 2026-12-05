# Spec Delta

## Purpose

Pushes change notifications to clients over Server-Sent Events, scoped to the token's household and filtered by authorization, so apps learn when to sync through `/changes` instead of polling.

## ADDED Requirements

### Requirement: Event stream endpoint

The system SHALL serve `GET /api/v1/events` as `text/event-stream` to an authenticated user, service or agent principal of a household, delivering only events of the token's household, in position order, with the event's household position as SSE `id`. The household position is a per-household counter that only the household's own events advance; the instance-wide event position SHALL NOT appear in any SSE field.

#### Scenario: Authenticated stream

- **WHEN** a member of household H opens `GET /api/v1/events` with a valid access token
- **THEN** the response is 200 `text/event-stream` and starts with a `retry:` field

#### Scenario: Unauthenticated request

- **WHEN** a request without an access token opens `GET /api/v1/events`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Share-link principal

- **WHEN** a share-link token opens `GET /api/v1/events`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Other household's events

- **WHEN** household B commits changes while a member of household A is connected
- **THEN** the member of A receives nothing about them

#### Scenario: Ids do not reveal other households' activity

- **WHEN** a member of household A receives an event with `id: 41`, household B then commits 500 events, and A commits one more
- **THEN** the next event the member of A receives has `id: 42`

### Requirement: Discovery of the event stream

The system SHALL advertise the event stream in `/.well-known/stube` under `events` with its URL, formats, retention and heartbeat interval.

#### Scenario: Discovery document

- **WHEN** a client fetches `/.well-known/stube`
- **THEN** it contains `events.href` `/api/v1/events` and `events.retention_seconds` equal to the configured retention

### Requirement: StateChange messages

The system SHALL by default send only `state` events whose data is `{"@type":"StateChange","changed":{"<household_id>":{"<module>/<type>":"<state>"}}}`, coalescing changes within 250 ms, for collections of modules whose `<module>:read` scope the token holds and that are enabled for the household.

#### Scenario: File created

- **WHEN** a member with scope `files:read` is connected and a file is created in household H
- **THEN** within 1 s the member receives a `state` event whose `changed.H` maps `files/file` to a collection state

#### Scenario: Missing module scope

- **WHEN** a token without `files:read` is connected and a file is created
- **THEN** no `state` event mentions `files/file`

#### Scenario: Module disabled

- **WHEN** household H has disabled Photos
- **THEN** no `state` event for H mentions a `photos/…` collection

#### Scenario: State is a sync hint

- **WHEN** a client receives a `state` event for `files/file` and calls the Files `changes` endpoint with its own stored state
- **THEN** the response includes the change that caused the event

### Requirement: Opt-in CloudEvents

The system SHALL send full CloudEvents as `cloudevent` events only when the client requests type patterns via the `types` query parameter, and only for event types their module marked client-visible.

#### Scenario: Client subscribes to file events

- **WHEN** a client opens `/api/v1/events?types=dev.stube.files.file.*` and a readable file is renamed
- **THEN** it receives a `cloudevent` event with the structured CloudEvents JSON

#### Scenario: Internal event type

- **WHEN** a household admin's client requests `types=dev.stube.core.job.*`
- **THEN** no `dev.stube.core.job.dead-lettered` or other job events are sent because they are admin-only

### Requirement: Per-event authorization

The system SHALL send a `cloudevent` only if `Authz::check` grants the principal the read permission declared for that event type on the event's subject at delivery time; a denied or deleted subject drops the event silently.

#### Scenario: Unreadable subject

- **WHEN** a file in a folder not shared with member M is renamed while M streams `dev.stube.files.file.*`
- **THEN** M receives no `cloudevent` for it

#### Scenario: Readable subject

- **WHEN** a file in a folder shared with M is renamed
- **THEN** M receives the `cloudevent`

#### Scenario: Revoked share

- **WHEN** a share to M is revoked and the file is renamed afterwards
- **THEN** M receives no `cloudevent` for the rename

### Requirement: Principal re-validation

The system SHALL re-validate a stream's principal (membership, token revocation, expiry) at least every 60 s and immediately when the account's membership in the household is removed or the stream's token session is revoked, sending `reauth` and closing the stream when validation fails.

#### Scenario: Member removed

- **WHEN** member M is removed from household H while streaming
- **THEN** M's stream receives `reauth` and closes within 5 s

#### Scenario: Personal access token revoked

- **WHEN** the personal access token of an open stream is revoked and `dev.stube.core.token.revoked` is published for its `sid`
- **THEN** the stream receives `reauth` and closes within 5 s

#### Scenario: Logout ends the stream

- **WHEN** the user logs out of the session whose token opened a stream
- **THEN** the stream receives `reauth` and closes within 5 s

#### Scenario: Token expires

- **WHEN** a stream's access token reaches its `exp`
- **THEN** the server sends `event: reauth` and closes the stream

### Requirement: Resume with Last-Event-ID

The system SHALL, when a request carries `Last-Event-ID` within the retained log and at most 10,000 household positions behind the household's head, replay every missed event after it before switching to live delivery, without gaps or duplicates, on any server process.

#### Scenario: Short disconnect

- **WHEN** a client reconnects with `Last-Event-ID: 4711` after missing three file changes
- **THEN** it receives `state` events covering those changes with ids greater than 4711, then live events

#### Scenario: Reconnect to a lagging process

- **WHEN** a client reconnects to a server process whose live tail is behind the client's `Last-Event-ID`
- **THEN** it receives no `reset` and gets the missed events once that process has them

### Requirement: Reset when too far behind

The system SHALL send a `reset` event carrying the household's current head (its highest household position) as its `id`, and then continue live, when `Last-Event-ID` is older than the household's retained log, more than 10,000 household positions behind that head, ahead of it, or unparseable; the client must then resync every collection through `/changes`.

#### Scenario: Client offline for two weeks

- **WHEN** a client reconnects with a `Last-Event-ID` whose event was pruned
- **THEN** the first event is `reset` with an `id` equal to the head and data `{"@type":"Reset","reason":"too-far-behind"}`

#### Scenario: Browser reconnects after reset

- **WHEN** a browser EventSource reconnects after receiving that `reset`
- **THEN** its `Last-Event-ID` is the reset's id and it gets no second `reset`

#### Scenario: Unparseable id

- **WHEN** a client sends `Last-Event-ID: abc`
- **THEN** the first event is `reset` with reason `invalid-id`

#### Scenario: Reset id ignores other households

- **WHEN** a member of household A whose head is 42 sends `Last-Event-ID: abc` twice while household B commits 10,000 events in between
- **THEN** both `reset` events carry `id: 42`

#### Scenario: Unauthenticated resume

- **WHEN** a request without an access token opens `GET /api/v1/events` with `Last-Event-ID: abc`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and no head is revealed

### Requirement: Heartbeats

The system SHALL write an SSE comment line at least every 25 s on an idle stream so that proxies and clients detect dead connections.

#### Scenario: Idle stream

- **WHEN** no events occur for 60 s
- **THEN** the client has received at least two comment lines

### Requirement: Connection limits

The system SHALL allow at most 4 concurrent streams per account and client (configurable) and a configurable instance-wide maximum; excess requests fail. A stream whose client cannot keep up with 1,024 buffered messages receives `reset` and is closed.

#### Scenario: Fifth stream

- **WHEN** the same account and client open a fifth concurrent stream
- **THEN** the response is 429 with problem type `urn:stube:problem:rate-limited` and a `Retry-After` header

#### Scenario: Slow consumer

- **WHEN** a client stops reading and 1,024 messages are buffered
- **THEN** the server sends `reset` with reason `slow-consumer` if possible and closes the stream
