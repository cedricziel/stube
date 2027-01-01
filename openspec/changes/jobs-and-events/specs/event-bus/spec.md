# Spec Delta

## Purpose

Lets the core and modules announce changes as CloudEvents written in the same transaction as the change, and react to each other's events through durable, ordered, at-least-once in-process subscriptions without calling each other.

## ADDED Requirements

### Requirement: CloudEvents envelope

The system SHALL store and deliver every event as a CloudEvents 1.0 JSON envelope with `specversion` `1.0`, a UUIDv7 `id`, `type` `dev.stube.<module>.<type>.<verb-past-tense>`, `source` `/households/<household_id>/<module>`, `subject` a global ID, `time`, `datacontenttype` `application/json`, extension `household`, and optional extension `subjectversion`.

#### Scenario: Envelope fields

- **WHEN** Files publishes `dev.stube.files.file.created` for file `stube:files:file:0190…` in household H
- **THEN** the delivered envelope has `source` `/households/H/files`, `subject` `stube:files:file:0190…`, `household` H and a UUIDv7 `id`

### Requirement: Producer validation

The system SHALL reject a publish whose type is not under the publishing module's `dev.stube.<module>.` prefix, is not declared by that module, or whose subject is not a valid global ID, and SHALL reject publishing from a module that did not declare the `events` capability.

#### Scenario: Module publishes another module's type

- **WHEN** Photos publishes `dev.stube.files.file.created`
- **THEN** publish fails with an invalid-event error and nothing is written

#### Scenario: Undeclared capability

- **WHEN** a module without the `events` capability calls publish
- **THEN** publish fails with a capability error and nothing is written

### Requirement: Transactional outbox

The system SHALL write an event only as part of the producer's transaction, so that an event exists if and only if the producing transaction commits.

#### Scenario: Rolled-back change emits nothing

- **WHEN** a module creates a file and publishes `dev.stube.files.file.created` in a transaction that rolls back
- **THEN** no subscriber and no client ever receives that event

### Requirement: Final, increasing positions

The system SHALL assign each committed event a position that strictly increases in the producing transactions' id order, and SHALL assign it only when no transaction with a lower id can still commit an event, so a consumer never sees a lower position appear later. Positions may have gaps.

#### Scenario: Later-committing lower transaction

- **WHEN** transaction T1 (lower id) inserts E1, T2 inserts E2 and commits, then T1 commits
- **THEN** E1 gets a lower position than E2, and E2 is not visible to any consumer before E1 has its position

#### Scenario: Gaps are tolerated

- **WHEN** positions 41 and 43 exist and 42 was never assigned
- **THEN** consumers deliver 43 right after 41 without waiting

### Requirement: Single sequencer

The system SHALL assign positions from at most one sequencing transaction at a time across all processes, so that positions never commit out of order even when a process loses its database connection mid-sequencing.

#### Scenario: Leader connection drops

- **WHEN** the sequencing process's connection drops while it assigns positions and another process takes over
- **THEN** the first process's uncommitted positions are discarded and every event is delivered exactly once in position order

### Requirement: Per-subject ordering by version

The system SHALL carry a producer-supplied `subjectversion` on events that set one; positions alone SHALL NOT be relied on for causal order between concurrent transactions.

#### Scenario: Stale update after newer one

- **WHEN** a subscriber receives an event for subject S with `subjectversion` 7 after it applied version 8
- **THEN** the subscriber can recognise and ignore it by comparing `subjectversion`

### Requirement: Prompt dispatch

The system SHALL deliver a committed event to matching subscribers within 1 s under normal load, waking on database notification, and SHALL also poll at least every 5 s so that a missed notification only delays delivery.

#### Scenario: Notification lost

- **WHEN** the dispatcher's notification connection drops while an event commits
- **THEN** the event is delivered within 5 s by polling and the connection is re-established

### Requirement: Late events are reported

The system SHALL log a warning when the oldest event without a position is more than 60 s old, repeat it at most every 10 minutes while that lasts, and log one line when it is over. The lines SHALL hold only how long and how many events wait, and nothing about another program on the PostgreSQL server.

#### Scenario: Another program holds a write open

- **WHEN** a writing transaction in any database of the PostgreSQL server holds events back for more than 60 s
- **THEN** the log has one warning with the age of the oldest event and the number that wait
- **AND** after the transaction ends, the events are delivered in order and the log says so once

#### Scenario: Normal running

- **WHEN** an event gets its position in the next pass, also one from a transaction that was open for more than 60 s
- **THEN** the log says nothing

### Requirement: Subscriptions by type pattern

The system SHALL deliver to each module-declared subscriber exactly the events whose type matches one of its patterns, where `*` matches one dot-separated segment and a trailing `**` matches one or more segments.

#### Scenario: Pattern match

- **WHEN** a subscriber declares `dev.stube.files.*.created` and events `dev.stube.files.file.created` and `dev.stube.files.file.deleted` are published
- **THEN** it receives only `dev.stube.files.file.created`

#### Scenario: Subscriber sees all households

- **WHEN** events from households A and B match a subscriber
- **THEN** the subscriber receives both, each handled in a transaction scoped to the event's household

### Requirement: Atomic per-household cursor

The system SHALL keep a durable cursor per subscriber and household and advance it in the same transaction as the handler; if the cursor cannot be advanced because the delivery lost its lease, the handler's writes SHALL roll back.

#### Scenario: Crash before commit

- **WHEN** the server crashes while a subscriber handles event E
- **THEN** after restart E is delivered again with the same `id` and the handler's earlier database writes were rolled back

#### Scenario: Lost lease

- **WHEN** a delivery's lease expires during a slow handler and another process advances the cursor first
- **THEN** the slow handler's transaction rolls back and its writes are not committed

#### Scenario: New subscriber starts at head

- **WHEN** a module adds a new subscriber to a running instance
- **THEN** it receives events committed after its registration, not the retained history

#### Scenario: Registered before the server is ready

- **WHEN** the server starts with a subscriber the database does not know yet
- **THEN** it does not report ready before the subscriber is registered, so the subscriber receives every matching event a request causes

### Requirement: Ordered delivery per household

The system SHALL deliver events to each subscriber one at a time per household in position order; only an event that was dead-lettered and later redelivered arrives out of order.

#### Scenario: Create before rename

- **WHEN** a file is created and, after that commit, renamed in a second transaction
- **THEN** every matching subscriber handles `created` before `renamed`

### Requirement: Household isolation of failures

The system SHALL keep delivering a subscriber's events for other households while it fails on one household's event.

#### Scenario: Poison event in one household

- **WHEN** a subscriber keeps failing on an event of household A
- **THEN** events of household B for that subscriber are still delivered within 1 s

### Requirement: Subscriber failure and dead-lettering

The system SHALL retry a failing delivery to a household-scope subscriber with exponential backoff (1 s doubling, capped at 5 min, jittered) until 8 attempts or 10 minutes have passed, then record a `dead` job of kind `core.event-redeliver` in the event's household and advance that household's cursor; retrying that job redelivers the event.

#### Scenario: Poison event

- **WHEN** a subscriber fails 8 times on event E
- **THEN** a dead `core.event-redeliver` job referencing the subscriber and E exists and the subscriber continues with the household's next event

#### Scenario: Admin redelivers

- **WHEN** a household admin retries that `core.event-redeliver` job after a fix
- **THEN** the subscriber handles E once more

### Requirement: Disabled modules skip delivery

The system SHALL not call a subscriber for events of a household that has disabled the subscriber's module, except for `dev.stube.core.*` lifecycle events.

#### Scenario: Photos disabled

- **WHEN** household H has disabled Photos and a file is created in H
- **THEN** the Photos subscriber is not called for it, while H's `dev.stube.core.household.deleted` would still reach it

### Requirement: Event log retention

The system SHALL retain events for a configurable period (default 7 days), SHALL not prune events an active subscriber has not handled unless older than a hard limit (default 30 days), SHALL never prune household-deletion or module-purge events before every active subscriber handled them, and SHALL count events dropped from lagging subscribers.

#### Scenario: Old events pruned

- **WHEN** the prune job runs and every subscriber is past events older than 7 days
- **THEN** those events are deleted

#### Scenario: Lagging subscriber protects events

- **WHEN** a subscriber's cursor for a household is 10 days behind
- **THEN** that household's events newer than 30 days that it has not handled are kept

#### Scenario: Deletion event outlives the hard limit

- **WHEN** a `dev.stube.core.household.deleted` event is 31 days old and one subscriber has not handled it
- **THEN** the event is kept

#### Scenario: Household row hard-deleted

- **WHEN** identity hard-deletes a household row while its events are still retained
- **THEN** the household's events remain and are delivered to lagging subscribers

### Requirement: Instance subscribers never dead-letter
The system SHALL retry a failing delivery to an instance-scope subscriber, such as a purge, indefinitely with exponential backoff capped at 15 minutes, never skipping the event, and SHALL raise an alert metric once it has failed for more than 1 hour.

#### Scenario: Purge keeps retrying
- **WHEN** an instance-scope purge subscriber fails on `dev.stube.core.household.deleted` for 2 hours
- **THEN** no dead-letter job exists, the lane has not advanced, retries are at most 15 minutes apart, and the stuck-lane alert metric is set

#### Scenario: Long purge work handed to a job
- **WHEN** a purge subscriber has to delete 100,000 rows for household H
- **THEN** its delivery commits quickly after enqueueing one deduplicated instance job for H, and redelivery of the same event does not enqueue a second job

### Requirement: Lane completion query
The system SHALL answer whether every subscriber lane matching an event has advanced past it, only for events of the caller's household or for instance-scope callers, and SHALL answer an unknown or foreign event id as not found.

#### Scenario: All lanes passed
- **WHEN** every subscriber matching `dev.stube.core.household.deleted` for H has handled that event
- **THEN** `lanes_passed` for it returns true

#### Scenario: One lane behind
- **WHEN** one matching subscriber's lane for H has not handled the event
- **THEN** `lanes_passed` returns false

#### Scenario: Foreign household
- **WHEN** a module scoped to household A asks about an event of household B
- **THEN** the call fails as not found

### Requirement: Snapshot backfill
The system SHALL, for a subscriber declaring backfill, deliver snapshot records of the household's current objects before live events when its lane is created, when its module is re-enabled for the household, or after its own data was purged, then continue with live events from the position recorded at backfill start.

#### Scenario: New subscriber on existing household
- **WHEN** a search subscriber with backfill is added to an instance where household H has 1,200 contacts
- **THEN** it receives 1,200 `dev.stube.contacts.contact.snapshot` records for H, then live contact events committed after the backfill started

#### Scenario: Backfill survives a crash
- **WHEN** the process crashes after 2 of 3 snapshot pages were delivered
- **THEN** the backfill resumes at page 3 and no second backfill runs in parallel

#### Scenario: Backfill page waits for older transactions
- **WHEN** a handler reports during a backfill page that older transactions are still open
- **THEN** the page is rolled back and read again later without using an attempt of the job, and the module can be turned off in between

#### Scenario: Restart fences an older backfill page
- **WHEN** generation 1 pauses before its page transaction locks the lane, and a restart creates generation 2
- **THEN** generation 1 exits without delivering snapshot records, advancing the cursor, or clearing generation 2's pending state

#### Scenario: Restart fences an older completion
- **WHEN** generation 1 reaches its completion update after generation 2 has restarted the lane
- **THEN** generation 1 cannot clear generation 2's pending state

#### Scenario: Module re-enabled
- **WHEN** household H re-enables a module whose subscriber declares backfill
- **THEN** that subscriber receives a fresh snapshot for H before further live events

#### Scenario: Change during backfill
- **WHEN** a contact is renamed while its household's backfill is running
- **THEN** the subscriber receives the rename event after the snapshot completes
