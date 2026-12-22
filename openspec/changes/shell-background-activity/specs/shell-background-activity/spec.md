# Shell background activity

## Purpose

Show ongoing server work independently of module windows. Let authorized users inspect the work from the shell and continue to the module that owns it.

## ADDED Requirements

### Requirement: Discover authorized background activity providers

The authenticated UI manifest SHALL advertise bounded, typed background activity providers for enabled modules the caller may use. A provider SHALL declare a stable module-qualified ID, shell icon, label, registered read operation with MCP parity, and optional declared module route. The shell SHALL fetch and render the typed summary without loading the module bundle. First- and third-party modules SHALL use the same registration and validation.

#### Scenario: Another module adds a provider

- **WHEN** a third-party module registers a valid provider and an authorized household member signs in
- **THEN** the provider appears in the manifest and reports work in the shell without a shell code change or a module window
- **AND** if the member lacks module read scope or provider discovery permission, the manifest omits the provider

#### Scenario: Registration rejects a foreign operation

- **WHEN** a provider declares another module's API path, an external link, raw markup, or a duplicate ID
- **THEN** registration refuses the descriptor, and the shell neither fetches nor renders it

#### Scenario: Registration rejects a reference the shell cannot follow as written

- **WHEN** a provider's read or details reference has a `.` or `..` segment or an encoded character, or its read operation requires a parameter or a request body
- **THEN** registration refuses the descriptor and the server keeps starting

### Requirement: Read only work the caller may inspect

The provider SHALL check household binding, module authorization and relevant domain permissions before computing any phase, count, reason, or link. The response SHALL omit filenames, paths, subject IDs, actor names, raw job payloads, and internal errors. Provider reads SHALL use one service and authorization check for REST and MCP. A denied or disabled provider SHALL leave no count, icon, or control in the shell.

#### Scenario: Files mount scans are household management data

- **WHEN** a caller with `files:read` and `core/household#manage` reads Files status through REST and MCP for the same scan state
- **THEN** both return the same bounded summary for eligible mounts in the caller's household, with private cache reuse disabled
- **AND** an ordinary member without `manage` gets the same problem on both paths, HTTP status 403 and type `urn:stube:problem:forbidden`
- **AND** adding active scans in another household leaves the caller's counts and actions identical

#### Scenario: A track is invisible to the caller

- **WHEN** the current household has a pending track the caller cannot read alongside one they can read
- **THEN** the visible track contributes to the same summary on REST and MCP, and the hidden track contributes no count, wait status, or link
- **AND** after access to the second track is revoked, the next authorized snapshot excludes it too

#### Scenario: Session or module authorization fails

- **WHEN** the caller is signed out, uses a share link, presents a standalone instance-admin token, or reads from a module disabled in their household
- **THEN** the read fails with 401 `urn:stube:problem:unauthenticated`, 403 `urn:stube:problem:forbidden`, 403 `urn:stube:problem:household-required`, or 404 `urn:stube:problem:not-found`, respectively
- **AND** no cached data from that provider is displayed after denial

### Requirement: Present live work with honest progress

The shell SHALL show transient service icons for current work, bounded in number and consistently ordered with accessible overflow. Details SHALL show evidenced phases and may show backlog, a verified wait reason, progress, and an authorized destination. The shell SHALL keep transfers and durable notification counts independent of background work.

#### Scenario: A Files scan survives reload

- **WHEN** a household manager closes the Files window and reloads while an eligible mount still records a live scan attempt
- **THEN** Files reappears from a fresh server snapshot with the active mount count, an unknown total, and the Files mounts link
- **AND** after the last live scan ends, its icon disappears and any open details show no background work
- **AND** if the caller loses household management permission during the reload, the scan and link are absent

#### Scenario: A transfer and a notification overlap a job

- **WHEN** an authorized member has one upload in the browser, active server thumbnail work, and an unread notification
- **THEN** the transfer tray, background work detail, and notification centre show their respective states
- **AND** ending the transfer or marking the notification read does not change the thumbnail status
- **AND** access to another person's notifications or private thumbnail work contributes no row or badge

#### Scenario: An old snapshot arrives after a switch or revocation

- **WHEN** a household switch, lock, session end, module disable, or known ACL epoch change happens during a background read
- **THEN** the shell clears the prior values and ignores responses from the previous session generation or ACL epoch
- **AND** a timed-out or expired authorized snapshot shows status unavailable in already open details without showing old progress values

#### Scenario: A navigation target now denies access

- **WHEN** a member uses a provider's detail link after the destination permission is revoked
- **THEN** the owning route denies access with its normal 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **AND** the shell does not issue privileged job mutations or select admin credentials for this navigation

### Requirement: Use verified counts and wait reasons

The shell SHALL show determinate progress only for a known numerator and denominator for the same finite work set. Unknown totals SHALL remain indeterminate. The shell SHALL NOT infer resource consumption or causes of delay from backlog or progress.

#### Scenario: A wait reason is supported by evidence

- **WHEN** a provider confirms an earliest retry time and a source-unavailable reason for authorized work
- **THEN** details show the reason and earliest retry time without a completion estimate or hardware attribution
- **AND** if the caller lacks authorization for the waiting work, it contributes neither the reason nor the retry time

### Requirement: Share and bound provider refreshes

The shell SHALL use one snapshot store and scheduler across its views. It SHALL reconcile on boot, return to foreground, reconnect, and authorization changes. It SHALL cap concurrent requests, coalesce refreshes for each provider, and respect server backoff.

#### Scenario: Opening multiple views does not multiply reads

- **WHEN** an authorized member opens details with the widget visible while a request for the same provider is already running
- **THEN** both views use the same snapshot and at most one refresh is pending for that provider
- **AND** if the provider returns 403 `urn:stube:problem:forbidden`, both views clear the provider without retrying under another identity

### Requirement: Offer an optional desktop widget

The shell SHALL keep the widget sidebar off by default and use the same background work store for bar, details, and widget. The desktop preference SHALL be per account and household. The compact layout SHALL use a single labelled entry with the same details and no sidebar reservation. The shell SHALL provide keyboard access, focus return, and text status cues.

#### Scenario: Turn on widgets and resize

- **WHEN** a signed-in member with desktop write scope enables widgets and retries the same desktop save with the same `Idempotency-Key`
- **THEN** the server replays the original 204 with its ETag, and the sidebar preference survives a desktop reload
- **AND** on compact width the member can open the same status from **Background work** with no horizontal scrolling
- **AND** a request without desktop write scope gets 403 `urn:stube:problem:forbidden` and changes no preference
- **AND** another account or household gets only its own preference and its own authorized work

#### Scenario: Close details after an icon disappears

- **WHEN** a keyboard user opens details and the provider finishes, or access is revoked and the provider is removed
- **THEN** the shell moves focus on close to the originating button if present or to a surviving toolbar control
- **AND** it shows no previous counts after revocation
