# Spec Delta

## Purpose

Gives every account an inbox of notifications per household: modules and the core produce them transactionally, people list, read and dismiss them over REST and MCP, and clients receive new ones on the existing event stream, only the recipient's own.

## ADDED Requirements

### Requirement: Producer API and capability

A module SHALL send notifications only through `ctx.notify()`, which SHALL fail unless it declares `notify`, and is bound to the calling module. `Notify::send` SHALL run in the caller's `HouseholdTx` and fail with `UnknownKind` for a kind the module does not contribute, `Invalid` for an empty or over-long title (120) or an over-long body (500), `ModuleDisabled` when the module is off for the household, and `RecipientNotMember` for a non-member.

#### Scenario: Undeclared capability

- **WHEN** a module without `notify` in its manifest calls `ctx.notify()`
- **THEN** the call returns a capability error and nothing is stored

#### Scenario: Foreign kind

- **WHEN** module `photos` sends kind `files.upload-failed`
- **THEN** `send` fails with `UnknownKind` and nothing is stored

#### Scenario: Recipient outside the household

- **WHEN** a module sends to an account that is not a member of the transaction's household
- **THEN** `send` fails with `RecipientNotMember` and nothing is stored

#### Scenario: Module disabled for the household

- **WHEN** household H has disabled module `calendar` and a calendar job sends a notification in H
- **THEN** `send` fails with `ModuleDisabled`

#### Scenario: Rolled-back transaction

- **WHEN** a module sends a notification and its transaction rolls back
- **THEN** no notification, no event and no delivery job exist

#### Scenario: Oversized title

- **WHEN** a module sends a 121-character title
- **THEN** `send` fails with `Invalid` and nothing is stored

### Requirement: A module marks its notices about an object read

A module SHALL be able to mark, through `ctx.notify()` and in its own `HouseholdTx`, the unread notifications of one recipient about one subject read. Only notifications of the calling module's kinds SHALL change. Marking again SHALL change nothing. Once notification events exist, it SHALL publish the read event that marking over REST publishes.

#### Scenario: The subject was looked at

- **WHEN** module `photos` marks account B's notices about album A read
- **THEN** B's unread `photos.*` notifications about A are read and `unread_count` no longer counts them

#### Scenario: Nothing else changes

- **WHEN** the same call runs while B also has an unread notice of another module about A, one about another album, and account C has one about A
- **THEN** all three stay unread

#### Scenario: Rolled-back transaction

- **WHEN** the transaction rolls back after marking
- **THEN** the notifications are still unread

### Requirement: Stored text names nothing

A notification's title and body SHALL be plain text that names neither an object nor a person, because a stored name outlives the access to it.

#### Scenario: A notice about an album

- **WHEN** a module sends a notification about an album that somebody added to
- **THEN** neither title nor body contains the album's name or a person's name

### Requirement: Kinds and categories

A `NotificationKind` contribution SHALL carry `kind` (`<module>.<name>`, with the contributing module's prefix; `core.*` only from the core), a `category` (`[a-z][a-z0-9-]*`) with `category_title`, `default_channels` (`in_app`, `push`, `email`), an `urgency` and a `ttl` between one minute and 28 days. Startup SHALL fail for duplicate kinds, a foreign prefix, an invalid `ttl`, or two kinds of one category that disagree on `category_title` or `default_channels`.

#### Scenario: Foreign prefix

- **WHEN** module `music` contributes kind `files.scan-failed`
- **THEN** startup fails naming the module and the kind

#### Scenario: Category disagreement

- **WHEN** two kinds of category `sharing` declare different `default_channels`
- **THEN** startup fails naming the category and both kinds

#### Scenario: Invalid ttl

- **WHEN** a kind declares `ttl` of 30 seconds
- **THEN** startup fails naming the kind

### Requirement: Channel decision and deduplication at send time

`Notify::send` SHALL resolve the recipient's effective channels for the kind's category (override, else default) and store the decision with the row. If no channel is on it SHALL return `Suppressed` and write nothing. A notification with a `dedup_key` SHALL be stored at most once per recipient and kind while the row is retained; a repeat SHALL return `Deduplicated` with the existing id and have no further effect.

#### Scenario: All channels off

- **WHEN** the recipient has turned off `in_app`, `push` and `email` for the category
- **THEN** `send` returns `Suppressed` and no row, event or job exists

#### Scenario: Push only

- **WHEN** the recipient has `in_app` off and `push` on for the category
- **THEN** a row exists with `in_app` false, no event is published, no tuple is written, and a delivery job is queued

#### Scenario: Duplicate dedup key

- **WHEN** a module sends the same kind and `dedup_key` to the same recipient twice
- **THEN** the second call returns `Deduplicated` with the first id and the recipient has one notification

#### Scenario: Same key, different recipient

- **WHEN** the same kind and `dedup_key` are sent to two recipients
- **THEN** each recipient has one notification

### Requirement: Listing own notifications

`GET /api/v1/notifications` SHALL return the caller's own in-app notifications of the token's household, newest first, with sealed keyset cursors bound to principal, household and filters, and `unread=true`, `category` and `limit` (1 to 100, default 50). The response SHALL carry `items`, `next_cursor` and `unread_count`.

#### Scenario: Own notifications only

- **WHEN** members A and B of household H each have notifications and A lists
- **THEN** A receives only A's, newest first, with `unread_count` counting A's unread in-app rows

#### Scenario: Another household's notifications

- **WHEN** an account that belongs to households H1 and H2 lists with a token bound to H1
- **THEN** only its H1 notifications are returned

#### Scenario: Unread filter and cursor

- **WHEN** a caller with 120 notifications lists with `limit=50`, follows `next_cursor` twice
- **THEN** it receives 50, 50 and 20 items without repeats

#### Scenario: Cursor of another caller

- **WHEN** a caller presents a cursor issued to another account
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` pointing at `/cursor`

#### Scenario: Unauthenticated

- **WHEN** a request without a token calls `GET /api/v1/notifications`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Share-link principal

- **WHEN** a share-link token calls `GET /api/v1/notifications`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Token without a household

- **WHEN** an `instance:admin` token without a household calls `GET /api/v1/notifications`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

### Requirement: Pages show nothing of hidden notifications

A page of the list SHALL be filled with visible notifications only: hidden ones SHALL NOT shorten it, and `next_cursor` SHALL be set only when another visible notification follows. The same holds for the MCP list.

#### Scenario: Hidden notice between two visible ones

- **WHEN** a caller's notices are visible, hidden and visible, and it lists with `limit=1`
- **THEN** the pages are the same as if the hidden one did not exist: the newer visible one with a `next_cursor`, then the older one with none

#### Scenario: Only hidden notices remain

- **WHEN** every notification older than the page is hidden
- **THEN** `next_cursor` is absent, as if they had been deleted

### Requirement: Bounded unread count

`unread_count` SHALL count only unread notifications the caller may see, and SHALL be at most 100, where 100 means 100 or more; a client SHALL show it as "99+". The system SHALL check each distinct subject at most once per request and SHALL stop counting at 100.

#### Scenario: Many unread

- **WHEN** a caller has 150 unread notifications about 3 albums it can view
- **THEN** `unread_count` is 100, each album was checked once, and the web list shows "99+"

### Requirement: Notification item rendering

Each item SHALL carry `id` (`stube:core:notification:<uuid>`), `kind`, `category`, `title`, `body`, `created_at`, `read_at`, `subject` and `actor`. `subject` SHALL be the live object summary, and `actor` SHALL be `{id, name}` with `name` omitted once the account left the household, or `null`.

#### Scenario: Former member as actor

- **WHEN** the actor of a notification has left the household
- **THEN** the item's `actor` has the `id` and no `name`

### Requirement: Nothing crosses households

A notification SHALL be written, listed, counted and changed only in the household it belongs to.

#### Scenario: One account in two households

- **WHEN** an account that belongs to H1 and H2 lists with a token bound to H2
- **THEN** no item, title or count of H1 appears

### Requirement: Access is checked when notifications are read

A notification with a subject SHALL exist for its recipient only while the recipient can view the subject and the subject's module is on for the household. Otherwise it SHALL be absent from the list and from `unread_count`, answer 404 `urn:stube:problem:not-found` on the detail route and on dismissal, and be skipped by marking read, each exactly as for an id that does not exist. It SHALL be kept until another rule deletes it.

#### Scenario: Access removed after the notice was written

- **WHEN** a notification's subject is an album whose share to the caller was removed, and the caller lists
- **THEN** the item is absent, `unread_count` does not count it, `GET /api/v1/notifications/{id}` is 404 and no response contains the album's name

#### Scenario: Access returns

- **WHEN** the album is shared with the caller again within the retention time
- **THEN** the item is listed again, with its earlier read state

#### Scenario: Renamed subject

- **WHEN** the subject is renamed after the notification was written
- **THEN** the item's `subject` carries the new name

### Requirement: A token sees only the modules it may read

A notification SHALL exist for a token only if the token may read the module of its kind and, when it has a subject, the module of the subject (`<module>:read` or `<module>:write`; `core:read` for `core`). Otherwise it SHALL be treated as a hidden one: in the list, `unread_count`, the cursor, marking read and dismissal.

#### Scenario: A narrow token

- **WHEN** a caller whose token holds `core:read` and `photos:read` lists, and the account also has a Files notice and a Photos notice about a Files folder
- **THEN** it receives only Photos notices whose subject is a Photos object or absent, and `unread_count` counts only those, over REST and MCP alike

### Requirement: Notification detail

`GET /api/v1/notifications/{id}` SHALL return the caller's own notification in the item form above, and SHALL return 404 with problem type `urn:stube:problem:not-found` for a missing id, a malformed id, another account's notification, a row that is not in-app or one whose subject the caller cannot view.

#### Scenario: Own notification

- **WHEN** the recipient requests its notification
- **THEN** the response is 200 with the item

#### Scenario: Another member's notification

- **WHEN** member B requests a notification addressed to member A in the same household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Marking notifications read

`POST /api/v1/notifications/read` SHALL accept exactly one of `ids` (at most 100), `before` (a notification id: it and every older unread in-app notification of the caller) or `all: true`, mark the caller's matching unread rows read, and return `{updated, unread_count}`, where `updated` counts changed rows. Ids that are not the caller's SHALL be skipped. A body with no or several selectors, or more than 100 ids, SHALL fail with 400 `urn:stube:problem:validation`.

#### Scenario: Mark selected

- **WHEN** a caller marks two of five unread notifications read
- **THEN** the response is 200 with `updated` 2 and `unread_count` 3

#### Scenario: Mark all

- **WHEN** a caller sends `{"all": true}`
- **THEN** every unread in-app notification of the caller in the household is read and `unread_count` is 0

#### Scenario: Someone else's id

- **WHEN** member B sends the id of a notification addressed to A
- **THEN** the response is 200 with `updated` 0 and A's notification stays unread

#### Scenario: Two selectors

- **WHEN** a body contains both `ids` and `all`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Retried request

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and a single `dev.stube.core.notification.read` event exists

#### Scenario: Idempotent state

- **WHEN** the same ids are marked read again with a new key
- **THEN** the response is 200 with `updated` 0 and no event is published

#### Scenario: Share-link principal

- **WHEN** a share-link token calls the endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: Dismissal

`DELETE /api/v1/notifications/{id}` SHALL take the caller's own notification out of the list, `unread_count` and marking read, and return 204; any other id SHALL return 404 with problem type `urn:stube:problem:not-found`. It SHALL keep the dedup key until retention, so the same event does not deliver the notice again.

#### Scenario: Dismiss

- **WHEN** the recipient dismisses a notification
- **THEN** the response is 204 and the notification no longer lists

#### Scenario: Dismiss another member's notification

- **WHEN** member B dismisses a notification addressed to A
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and A still has it

#### Scenario: Retried dismissal

- **WHEN** the request is retried with the same `Idempotency-Key`
- **THEN** the stored 204 response is returned

#### Scenario: A dismissed notice does not come back

- **WHEN** the event behind a dismissed notification is delivered again
- **THEN** the send is deduplicated and the inbox stays without it

### Requirement: Per-recipient event stream

For each in-app notification the system SHALL publish in the producing transaction the client-visible event `dev.stube.core.notification.created` (subject `stube:core:notification:<id>`, data `{kind, category, created_at}`, no text); marking read SHALL publish `dev.stube.core.notification.read` (`{ids, unread_count}`) and dismissal `dev.stube.core.notification.dismissed` (`{unread_count}`). Only the recipient holds `view` on the notification, so only the recipient's streams receive them.

#### Scenario: Recipient is notified

- **WHEN** member A streams `GET /api/v1/events?types=dev.stube.core.notification.*` and a notification is sent to A
- **THEN** A receives a `cloudevent` event of type `dev.stube.core.notification.created` within 1 s

#### Scenario: Other members receive nothing

- **WHEN** member B of the same household streams the same types while a notification is sent to A
- **THEN** B receives no event

#### Scenario: No text in events

- **WHEN** a `created` event is read from the event log
- **THEN** its data contains neither the title nor the body

#### Scenario: Read state propagates

- **WHEN** A marks notifications read on one device while streaming on another
- **THEN** the other stream receives `dev.stube.core.notification.read` with the new `unread_count`

#### Scenario: Removed member

- **WHEN** A is removed from the household
- **THEN** A's streams close through the existing re-validation and no further notification event reaches A

### Requirement: Folder-shared notifications

On `dev.stube.core.share.created` for a `files/folder`, Files SHALL notify, with kind `files.folder-shared`, each account in the event's `newly_viewing` that can view the folder, except the sharer. The title SHALL be "A folder was shared with you", the subject the folder, the actor the sharer and `dedup_key` the share id.

#### Scenario: Share with an account

- **WHEN** account X shares folder F with account Y
- **THEN** Y has one `files.folder-shared` notification with subject F and actor X, whose stored text names neither

#### Scenario: Share with a group

- **WHEN** X shares F with a group of three members including X
- **THEN** the two other members each receive one notification and X receives none

#### Scenario: Recipient cannot view the folder

- **WHEN** the share expired or was removed before the event is delivered
- **THEN** no notification is created for that recipient

#### Scenario: Access removed after the notice

- **WHEN** X removes the share after Y was notified
- **THEN** Y's list holds neither the item nor the folder's name, and `unread_count` does not count it

#### Scenario: Household-wide share

- **WHEN** X shares F with the whole household, which Y could already view and Z could not
- **THEN** Z has one notification, and Y and X have none

#### Scenario: Role changed

- **WHEN** X changes Y's share of F from viewer to editor
- **THEN** no notification is created

#### Scenario: Joins later

- **WHEN** an account joins the household after F was shared with it
- **THEN** it has no notification about that share

#### Scenario: Redelivered event

- **WHEN** the same `share.created` event is delivered twice
- **THEN** each recipient has exactly one notification

### Requirement: Member-joined notifications

On `dev.stube.core.membership.created` the system SHALL notify, with kind `core.member-joined`, each account that holds `manage` on the household except the new member, with a title naming the new member and the household, and `dedup_key` equal to the event id.

#### Scenario: Admin learns of a new member

- **WHEN** Ann accepts an invitation to household H
- **THEN** each owner and admin of H, and no member or guest, has a `core.member-joined` notification naming Ann

#### Scenario: New member does not notify themselves

- **WHEN** the new member is also an admin through a later role change
- **THEN** no notification addressed to the new member is created for their own join

### Requirement: Delivery to push and email

A notification with `push` or `email` enabled SHALL be delivered by job `core.notify-deliver`. It SHALL skip a recipient who is no longer a member; enqueue one `core.push-send` per push subscription unless the account already has `[notify] push_per_hour` push notifications in the last hour; and, with mail configured and a verified address from `AccountContacts`, enqueue `core.notification` mail (`dedup_key` = notification id). A skipped channel SHALL be counted and SHALL NOT fail the job.

#### Scenario: Email for a verified address

- **WHEN** a notification has `email` on and the recipient has a verified address
- **THEN** one email with the title as subject and the open link is queued

#### Scenario: Unverified address

- **WHEN** the recipient's address is not verified
- **THEN** no email is queued and `stube_notify_skipped_total{channel="email",reason="no-address"}` increases

#### Scenario: Mail not configured

- **WHEN** mail is not configured
- **THEN** the email channel is skipped and the push channel still runs

#### Scenario: Push throttle

- **WHEN** the account already received 20 push-enabled notifications in the last hour
- **THEN** the next notification keeps its in-app row, queues no `core.push-send` job and increases `stube_notify_skipped_total{channel="push",reason="throttled"}`

#### Scenario: Removed before delivery

- **WHEN** the recipient is removed from the household before the job runs
- **THEN** no push and no email is sent

### Requirement: Open links in push and email

The open link of a push or email SHALL be `<public_url>/?open=<subject global id>` for a notification with a subject and `<public_url>/?notifications=<notification id>` otherwise, both URL-encoded.

#### Scenario: Link without subject

- **WHEN** a notification has no subject
- **THEN** its email link is `<public_url>/?notifications=stube:core:notification:<id>`, URL-encoded

### Requirement: Retention

The system SHALL delete notifications older than 90 days (once configurable: `[notify] retention_days`, default 90, minimum 7) by a daily per-household job in batches of at most 1,000 rows.

#### Scenario: Retention

- **WHEN** a notification is 91 days old
- **THEN** the daily job deletes it

#### Scenario: Minimum retention, once configurable

- **WHEN** `[notify] retention_days = 3` is configured
- **THEN** startup fails naming `notify.retention_days`

### Requirement: Lifecycle purges

Removing a membership SHALL delete that account's notifications, preferences and push subscriptions in the household and their tuples. Deleting a household SHALL delete its rows of the three notify tables in a resumable instance-scope job. Purging a module's data SHALL delete notifications of kinds with its prefix, and deleting an object SHALL delete notifications whose subject it is.

#### Scenario: Member removal stops everything

- **WHEN** an admin removes member M from household H
- **THEN** M's notifications, preferences and push subscriptions in H are deleted and M's next push never leaves the server

#### Scenario: Other household untouched

- **WHEN** M is removed from household H but remains in household G
- **THEN** M's notifications and subscriptions in G remain

#### Scenario: Household deletion

- **WHEN** household H is deleted
- **THEN** no row of the three tables for H remains after the purge job, even if the job was interrupted once

#### Scenario: Module purge

- **WHEN** module `calendar`'s data is purged for household H
- **THEN** H's notifications of kinds `calendar.*` are deleted and others remain

#### Scenario: Subject deleted

- **WHEN** file F is deleted
- **THEN** notifications whose subject is F are deleted for every recipient

### Requirement: MCP parity

`core_list_notifications` and `core_mark_notifications_read` SHALL be MCP tools that call the same service functions as the REST routes and return the same result for the same user; `core_list_notifications` output SHALL be marked untrusted. Dismissal SHALL NOT be exposed over MCP, with a recorded parity exemption.

#### Scenario: List parity

- **WHEN** the same user calls `GET /api/v1/notifications?unread=true` and tool `core_list_notifications` with `unread: true`
- **THEN** both return the same items, `next_cursor` and `unread_count`

#### Scenario: Mark-read parity

- **WHEN** the same user marks the same ids read through REST on one account state and through MCP on an identical state
- **THEN** both return the same `{updated, unread_count}`

#### Scenario: Agent scopes

- **WHEN** an MCP client without `core:write` calls `core_mark_notifications_read`
- **THEN** the call is refused with insufficient scope and nothing changes

#### Scenario: Another account's data over MCP

- **WHEN** an agent acting for member B lists notifications
- **THEN** it receives only B's notifications, never A's

#### Scenario: Retried tool call

- **WHEN** `core_mark_notifications_read` is retried with the same `idempotency_key`
- **THEN** the stored result is returned and the state changes once

### Requirement: Discovery

`GET /.well-known/stube` SHALL contain a top-level `notifications` object with `href` `/api/v1/notifications`, and with `web_push` (`vapid_public_key`, `payload_max_bytes`) only when Web Push is enabled.

#### Scenario: Web push disabled

- **WHEN** a client fetches discovery on an instance with Web Push disabled
- **THEN** `notifications.href` is present and `notifications.web_push` is absent

#### Scenario: Web push enabled

- **WHEN** a client fetches discovery on an instance with Web Push enabled
- **THEN** `notifications.web_push.vapid_public_key` is the base64url uncompressed P-256 public key
