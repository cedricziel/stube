# Spec Delta: mobile-discovery-refresh

## Purpose

Defines how a signed-in Stube app learns the current discovery capabilities of its active server without adding the server or signing in again. A refresh is read-only: it never changes the stored server, `public_url`, links, metadata or OIDC pin, and its result applies only to the identity that started it. It extends mobile-apps 5.1 and 5.2 and edits neither.

## ADDED Requirements

### Requirement: A refresh reads the active server's discovery and changes nothing stored

The app SHALL refresh discovery for the active server only, by fetching its `/.well-known/stube` without credentials, and SHALL return the document's capability members. A refresh SHALL NOT write the stored server, `public_url`, links, OpenID metadata, OIDC pin or module list, and SHALL NOT start sign-in. It SHALL keep the registry's 15 s and 256 KiB bounds.

#### Scenario: Capability appears after a server upgrade

- **WHEN** a signed-in account's server starts listing a capability member and the app is next launched or foregrounded
- **THEN** the snapshot reports that member as supported without sign-in, and the stored server file is byte-identical

#### Scenario: A refresh sends no credentials and fetches no metadata

- **WHEN** any trigger runs a refresh
- **THEN** exactly one request goes to `<origin>/.well-known/stube` with no `Authorization` header and no cookie, and no request goes to any `openid-configuration` link; the document is public and identical for every caller, so there is no authorization to deny

#### Scenario: Capability members are the non-reserved top-level objects

- **WHEN** the document has `name`, `version`, `public_url`, `modules`, `links`, `search` and `mcp`
- **THEN** only `search` and `mcp` are returned as capability members

### Requirement: Availability is supported, unsupported, unknown or failed

For each capability name the app SHALL expose `supported`, `unsupported`, `unknown` or `failed`. `supported` (member present) and `unsupported` (member absent, so no feature is offered) SHALL follow only a successful refresh of the current cycle for the bound identity. Only `supported` SHALL allow a request that depends on the capability.

#### Scenario: Member present or absent

- **WHEN** a refresh succeeds and the document has the member, or lacks it
- **THEN** the state is `supported`, or `unsupported` and no feature depending on it is offered

#### Scenario: Pending cycle

- **WHEN** a cycle has started and its request is in flight
- **THEN** the state is `unknown` (no answer yet this cycle), nothing that needs the capability is sent, and the last known value stays readable

#### Scenario: Offered only on what was already known

- **WHEN** the state is `unknown` or `failed`
- **THEN** the capability is offered only if the last known value was supported, and is never newly offered

#### Scenario: Older server without the member

- **WHEN** a server of the same version omits the member, or the document has no capability members at all
- **THEN** the state is `unsupported` after a successful refresh and never `supported`

### Requirement: Six triggers share one contract

The app SHALL run one sequence on each of launch, foreground, account change, confirmed server switch, session replacement or reauthentication (one trigger: both replace the session generation) and manual retry: fetch the active server, reach `succeeded` or `failed`, and confirm for the bound identity and cycle. A pending status SHALL always have a request in flight. The three identity triggers SHALL start a new cycle.

#### Scenario: Each trigger reaches a terminal status

- **WHEN** each of the six triggers runs against a fake server
- **THEN** each performs one fetch and ends `succeeded` or `failed`, and none leaves the cycle pending

#### Scenario: Identity triggers start a clean cycle

- **WHEN** the account changes, a switch is confirmed or the session is replaced
- **THEN** the previous confirmation is gone before the request starts, an older request never satisfies the new cycle, and the fetch inside `confirmSwitch` does not confirm the new identity's cycle

#### Scenario: Same identity bound again

- **WHEN** the app rebinds an identity equal to the current one
- **THEN** no cycle starts and no request is sent

### Requirement: One request in flight, coalesced and debounced

Per active server the app SHALL have at most one applicable request in flight. A trigger of the same cycle that arrives during a request SHALL join it. Launch and foreground SHALL send nothing within 15 seconds of the last terminal result of the same cycle and SHALL return that result; identity triggers and manual retry SHALL NOT be debounced. A request superseded by a new cycle SHALL be abandoned and its reply never applied.

#### Scenario: Triggers during a request

- **WHEN** foreground and manual retry arrive while a request of this cycle is in flight
- **THEN** both resolve with that request's result and one request was sent

#### Scenario: Foreground inside the window

- **WHEN** foreground arrives 5 seconds after a terminal result of this cycle
- **THEN** no request is sent and the existing result is returned

### Requirement: A result applies only to the identity that started it

A reply SHALL be applied only if the bound server, account key, session generation, cycle and request id still equal those that started it. Otherwise it SHALL be discarded: no state change, no confirmation and no last-known write, and its caller SHALL be told it was discarded. Status, confirmation and failure SHALL be readable only under their own identity, and sign-out or an unbound state SHALL discard any in-flight request.

#### Scenario: Reply after an account change

- **WHEN** account A's request is in flight, the active account becomes B, and A's reply arrives
- **THEN** the reply is discarded, B's cycle is pending with its own request, and A's result never confirms B

#### Scenario: Reply after session replacement or server switch

- **WHEN** the session generation changes, or a switch to another origin is confirmed, while a request is in flight
- **THEN** the old reply is discarded and the new cycle fetches again

#### Scenario: No crossing between servers

- **WHEN** server X was last known supported and server Y is active
- **THEN** Y's snapshot shows nothing of X's value, confirmation or retry time

### Requirement: A failed refresh keeps the last known value and is retryable

A refresh that fails SHALL keep the last known capability, origin, links, metadata and OIDC pin, SHALL end `failed` with a reason, and SHALL NOT newly enable a capability. It SHALL be retryable by manual retry. On 429 or 503 with `Retry-After` (delay-seconds or HTTP-date, capped at 10 minutes) the app SHALL send no request on any trigger until the deadline, SHALL end `failed` immediately, and SHALL expose the retry time.

#### Scenario: Failure after success

- **WHEN** a refresh succeeded with the member and the next one times out
- **THEN** the state is `failed`, the last known value is still supported, nothing that needs the capability is sent, and a manual retry fetches again

#### Scenario: Failure never enables

- **WHEN** the last known value is unsupported or unknown and a refresh fails
- **THEN** the capability is not offered

#### Scenario: Rate limited

- **WHEN** a refresh gets 429 with `Retry-After: 120` and a manual retry follows after 30 seconds
- **THEN** the second sends no request and reports `failed` with the original retry time

### Requirement: A changed server identity is a failed refresh

A refresh whose response names another normalized `public_url` or `openid-configuration` link, omits one the stored document had, or arrives from another origin SHALL be failed with reason `serverIdentityChanged`. Only the existing confirmed switch, which validates the issuer, SHALL change the server.

#### Scenario: Another `public_url` or link

- **WHEN** the response names `https://other.example` as `public_url`, or a different `openid-configuration` link
- **THEN** the refresh is failed, the stored server, links, metadata and pin are untouched, no OpenID metadata is fetched, and only the switch prompt can move the server

#### Scenario: Equivalent spelling

- **WHEN** the response spells the same origin with another host case, a trailing slash or its default port
- **THEN** it is not a change and the refresh succeeds
