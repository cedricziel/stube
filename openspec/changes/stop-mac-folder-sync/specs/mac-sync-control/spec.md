# Mac folder control

## Purpose

Let a member recognize and disconnect one reported Mac pairing while keeping local work.

## ADDED Requirements

### Requirement: Identify reported pairings privately

Files SHALL list only the caller's reported pairings for an owned live managed Home folder. Each entry SHALL contain only a pairing UUID, member-selected preset label, last contact receipt time, freshness and control state. Clients SHALL present a readable label, localized where the client has translations, and matching Mac code and distinguish reports from live connectivity.

#### Scenario: Recognize a Mac away from home

- **WHEN** a member enables remote control on two Macs as Home Mac and Work Mac and opens the folder on their phone
- **THEN** they can select Work Mac without consulting either computer and confirm its label and code without affecting Home Mac
- **AND** repeated labels remain distinguishable by code, no target is preselected and a single-pairing GET returns only the requested owner-visible row

#### Scenario: Upgrade and rollback

- **WHEN** an existing Mac updates Hub against a server without pairing support
- **THEN** its existing sync continues, Hub explains that remote control is unavailable and it sends no registration
- **AND** only an explicit opt-in after successful discovery starts enrollment, and once enrollment begins neither a lost registration reply nor server rollback permits uncontrolled transfers

#### Scenario: Two Macs and a legacy client

- **WHEN** two Macs report for the same folder and a Linux client updates the aggregate report
- **THEN** GET, files_sync_pairings, web and embedded Hub Files show the same two independent pairings and server times, matching the codes in Mac Offline folder
- **AND** at two minutes each contact becomes stale, silence never proves offline or stopped and an empty list means no reported pairings

#### Scenario: Protect local details

- **WHEN** a client adds a path, hostname or filename to a contact
- **THEN** Files returns HTTP 400 with type `urn:stube:problem:validation` and stores and logs none of those values

#### Scenario: Hide reads and mutations from nonowners

- **WHEN** a different member including a manager or shared editor, or the owner in another household, tries to list, contact, stop or replay against the folder
- **THEN** with otherwise valid scopes the service returns HTTP 404 type `urn:stube:problem:not-found` or the equivalent MCP error, changes nothing and both views discard prior rows
- **AND** the same refusal applies to a missing folder or a stop targeting an unknown pairing in that folder

#### Scenario: Agent cannot impersonate a Mac

- **WHEN** an owner-delegated agent attempts registration or acknowledgement with otherwise valid Files scopes
- **THEN** contact returns HTTP 404 type `urn:stube:problem:not-found` without changing the observation and MCP exposes no contact tool

#### Scenario: Lost membership or write access

- **WHEN** a former member presents an invalidated household credential for any operation including retry
- **THEN** authentication returns HTTP 401 type `urn:stube:problem:unauthenticated` and Hub performs no transfer
- **AND** with valid credentials but lost folder edit permission a contact or stop fails with HTTP 404 type `urn:stube:problem:not-found` and no mutation

### Requirement: Stop one pairing on contact

Files SHALL record an owner request independently of Mac acknowledgement. Enrolled Hub SHALL require a fresh authorized check for that pairing before each transfer request and keep local copies when disconnecting. A stop SHALL NOT sign out a session or change file permissions.

#### Scenario: Confirm or cancel

- **WHEN** a member selects a pairing in web or embedded Files
- **THEN** confirmation identifies the folder, label and Mac code, explains retained copies, possible delay and separate whole-session sign-out, and cancellation sends nothing
- **AND** confirmation through either view, REST stop or an approved files_stop_sync_pairing produces the same stop_requested state without advancing last contact or affecting another pairing

#### Scenario: Retry and late delivery

- **WHEN** a contact or stop is retried with the same Idempotency-Key after a lost response and another observation intervenes
- **THEN** after fresh authorization the original success is replayed without advancing timestamps or reversing a stop, and repeated MCP stop has the same effect
- **AND** both views reload after uncertain delivery, never infer success from failure and require confirmation for another attempt

#### Scenario: Closed Mac returns

- **WHEN** the request arrives while Hub is closed or offline
- **THEN** it remains pending until Hub reports disconnect, even if the session expires
- **AND** on start once the household is known, foreground, reconnect, Check now or reviewed upload including resume, Hub checks first, blocks further transfers, preserves local copies and unsent drafts, disconnects locally and reports stopped
- **AND** lost acknowledgement is retried after restart without reactivating the binding, and explicit re-pairing uses a new ID

#### Scenario: Detached Mac signs back in

- **WHEN** Hub disconnects locally but loses its session before acknowledgement
- **THEN** other clients still show “Stop requested” and explain that disconnect is unconfirmed and transfers may continue until the Mac checks in
- **AND** after sign-in under the original account and household Hub retries acknowledgement even without a current binding, and only a successful report changes the display to “Stopped”

#### Scenario: Unavailable check or failed recovery

- **WHEN** the check fails, lacks the expected pairing, or Hub cannot preserve an unsent draft during stop
- **THEN** Hub sends and installs no further file data, retains recoverable work and offers retry without reporting a completed stop
- **AND** local Stop remains available offline, including after an offline restart from the screen that says the apps could not load
- **AND** that screen offers only a folder paired by the same account in the household the server last confirmed, and once the server names another household, no further action on that page checks, sends or stops anything

#### Scenario: An unsent draft cannot be read

- **WHEN** a stop, including one continued after restart, finds a stored unsent draft that is damaged
- **THEN** Hub keeps its stored bytes unchanged in a separate folder in Hub's Documents with a note, verifies that copy, then disconnects and reports stopped
- **AND** the Offline folder page says that an unsent copy could not be read and names that folder until the member removes it
- **AND** when those bytes cannot be opened or saved, the folder stays paired and Hub names that reason, suggesting free space only after a failed save

#### Scenario: An uncertain registration races local Stop

- **WHEN** the member stops locally before registration is confirmed, whether the server already received registration or the first message is delayed
- **THEN** local detach can proceed offline and the original registration identity, preset and request key survive detach
- **AND** before reporting stopped, Hub resolves that registration with the original key, without resuming transfers, and late registration cannot reopen a stopped pairing

#### Scenario: Restart during disconnect

- **WHEN** Hub exits before or after draft preservation, native detach or acknowledgement
- **THEN** restart continues the recorded stop phase without resuming transfers, losing drafts or detaching a replacement binding
- **AND** acknowledgement requires verified preservation and detach of the exact old binding
- **AND** missing or invalid controlled metadata blocks sync and prompts recovery and explicit re-pairing, never silent enrollment or legacy fallback

#### Scenario: Stop or permission loss during a transfer

- **WHEN** a stop is recorded or edit permission is lost after contact but before a subsequent chunk, publication or installation of staged bytes
- **THEN** the next individual pairing check blocks that operation, discards pending installations and preserves local work
- **AND** each check requires live membership, managed Home ownership, view and edit permission in addition to the ordinary authorization for the actual file operation

#### Scenario: Agent confirmation is bound to the pairing

- **WHEN** an agent requests a stop without current Files write approval, declines confirmation, cannot obtain confirmation or changes the folder or pairing after confirmation
- **THEN** no pairing changes, including when the agent tries the REST write route directly
- **AND** an approved destructive call commits the stop and its replay together and rechecks authorization before replay

#### Scenario: An agent has unattended write approval

- **WHEN** an agent with unattended Files writes requests a stop for one of two Macs on the same folder
- **THEN** the host still requires explicit confirmation showing the folder and selected pairing global IDs even without resolved names, and selecting the other Mac produces a distinct prompt
- **AND** consent never offers unattended execution for this action and the host refuses the stop when it cannot ask
