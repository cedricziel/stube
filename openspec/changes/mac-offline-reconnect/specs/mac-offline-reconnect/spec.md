# Mac offline edits

## Purpose

Let a member edit a verified document offline and reconnect without losing either writer’s work.

## ADDED Requirements

### Requirement: Local consent and offline progress

Hub SHALL default to receive-only, bind consent to the current account, household, directory and reviewed document identities, and show pending counts and last verified check offline.

#### Scenario: Existing copy without history

- **WHEN** a member enables edits with a matching itinerary and a different untracked draft
- **THEN** only the verified itinerary can join after confirmation and the draft remains available for review
- **AND** without confirmation or on HTTP 403 `urn:stube:problem:forbidden` no enrollment or upload occurs

#### Scenario: Restart offline

- **WHEN** the member edits the itinerary without connectivity and reopens Hub
- **THEN** Hub shows the pending edit without network access and no later check time
- **AND** another account or household cannot inspect or resume that pairing

### Requirement: Safe reconnect

Hub SHALL reconcile only eligible existing documents while open, verify both copies before reporting checked and preserve any uncertain edit.

#### Scenario: One writer

- **WHEN** Hub reconnects or the member chooses Check now after one side changed
- **THEN** a local edit reaches the original Files item or a remote edit reaches the unchanged Mac copy, and both hashes match
- **AND** HTTP 404 `urn:stube:problem:not-found` stops the pass without replacing local files or reporting success

#### Scenario: Publication races a move or another edit

- **WHEN** the target moves, changes name or changes version during a guarded PUT
- **THEN** a still-visible stale target returns HTTP 412 `urn:stube:problem:precondition-failed` without attachment and Hub preserves local bytes
- **AND** revoked edit permission returns HTTP 403 `urn:stube:problem:forbidden` or hidden targets return HTTP 404 `urn:stube:problem:not-found` before disclosing the mismatch

#### Scenario: Response lost and another edit saved

- **WHEN** an authorized member restarts after losing the replacement response
- **THEN** reconciliation or an exact retry with the same Idempotency-Key, body, bytes and If-Match produces at most one replacement and retains the next edit as pending
- **AND** on HTTP 403 `urn:stube:problem:forbidden` the retry stops without sending more bytes

#### Scenario: Both writers changed

- **WHEN** local and Files copies differ from each other and the verified baseline
- **THEN** Hub preserves both drafts separately and requires an explicit decision against the reviewed server version before publishing
- **AND** on HTTP 404 `urn:stube:problem:not-found` Hub retains local work and exposes no new server bytes

#### Scenario: Stop during transfer

- **WHEN** the member stops during upload or download, even offline or after permission loss
- **THEN** Hub cancels further work, retains pending drafts through restart and cannot resume without fresh local confirmation

#### Scenario: Inspect from another client

- **WHEN** the owner inspects a reported pending edit or conflict via REST GET, files_sync_report, web Files or embedded Files
- **THEN** all show the same latest observation and freshness without exposing any local paths or permitting remote publication
- **AND** another account receives HTTP 404 `urn:stube:problem:not-found` through REST and MCP and neither view reveals the report

#### Scenario: Write revoked or legacy server

- **WHEN** edit access is unproven, revoked with HTTP 403 `urn:stube:problem:forbidden`, or guarded replacement support is unknown
- **THEN** Hub sends zero draft bytes, preserves the pending edit and never falls back to ordinary replacement

#### Scenario: A reviewed copy changes

- **WHEN** local identity, exact name, reviewed digest or server version changes before confirmation
- **THEN** the old decision cannot publish either copy and Hub asks for fresh review
- **AND** HTTP 404 `urn:stube:problem:not-found` leaves local drafts intact without further transfers

#### Scenario: Check before transferring draft bytes

- **WHEN** a new or resumed transfer checks the exact target with the current session and original content precondition
- **THEN** only a fresh HTTP 204 permits draft upload and final replacement independently rechecks authorization, location and version
- **AND** a missing, ambiguous or unsupported response, HTTP 403 `urn:stube:problem:forbidden`, HTTP 404 `urn:stube:problem:not-found` or HTTP 412 `urn:stube:problem:precondition-failed` sends zero draft bytes

#### Scenario: Session grant changes during review

- **WHEN** a signed-in member reviews an existing draft and the current grant lacks Files write or core write, including after a refresh
- **THEN** Hub sends no draft bytes and keeps the local copy recoverable, even if an earlier server check succeeded
- **AND** an omitted refresh scope preserves only a known grant from the same rotation, never a different account, household exchange or cold start
- **AND** a complete grant still requires a successful server check and guarded replacement
