# Spec Delta: mobile-discovery-refresh

## Purpose

Defines how a signed-in Stube app learns the current discovery capabilities of its active server without adding the server or signing in again. A refresh is a separate, read-only fetch that fails closed: it never calls `add`, `confirmSwitch` or `_accept`, never writes storage, never fetches OpenID metadata and never follows a redirect, and its result applies only to the identity and generation that started it. The decision table in design.md is the single source for what each trigger does in each state; every scenario below names its rows. It extends mobile-apps 5.1 and 5.2 and edits neither.

## ADDED Requirements

### Requirement: A refresh is a separate read-only fetch

The app SHALL refresh the active server's discovery with its own credential-free request to `/.well-known/stube` and return its capability members: every top-level member except the reserved `name`, `version`, `public_url`, `modules` and `links` (`discovery.rs:16`), which SHALL never be capabilities. A refresh SHALL NOT call `add`, `confirmSwitch` or `_accept`, write the stored server or start sign-in, and keeps the 15 s and 256 KiB bounds.

#### Scenario: Capability appears after a server upgrade

- **WHEN** a signed-in account's server starts listing a capability member, the stored metadata is still fresh (which makes `add()` return without a request) and the app is next launched or foregrounded more than 2 seconds after its last round (row 7)
- **THEN** the refresh sends its own request, the snapshot reports the member as supported without sign-in, and the stored server file is byte-identical

#### Scenario: No credentials, no metadata

- **WHEN** a trigger sends a refresh request (row 7)
- **THEN** that one request goes to `<origin>/.well-known/stube` with no `Authorization` header and no cookie, and none goes to any `openid-configuration` link; the document is public and identical for every caller, so there is no authorization to deny

#### Scenario: Reserved members are never capabilities

- **WHEN** a succeeded document carries `name`, `version`, `public_url`, `modules`, `links` and `search`
- **THEN** the fetch returns only `search`, and `capability` of any reserved name is never `supported`

### Requirement: Redirects are not followed

The refresh SHALL send its request with `followRedirects` set to false and SHALL treat any 3xx response as failed. A 3xx whose `Location` resolves to another origin SHALL fail as `serverIdentityChanged`; one whose `Location` is same-origin, missing or unparsable SHALL fail as `redirected`. It SHALL NOT rely on a client reporting a final URL.

#### Scenario: Redirect fails closed

- **WHEN** the server answers 301 with a same-origin `Location`, or a cross-origin one
- **THEN** the round is failed (`redirected`, or `serverIdentityChanged`), nothing is written, no second request is made and the capability is not newly offered

### Requirement: Availability is supported, unsupported, unknown or failed

For each capability name the app SHALL expose `supported`, `unsupported`, `unknown` or `failed`. `supported` (member present) and `unsupported` (member absent, so no feature is offered) SHALL follow only a successful round of the current generation for the bound identity. Only `supported` SHALL allow a request that depends on the capability.

#### Scenario: Member present or absent

- **WHEN** a round succeeds and the document has the member, or lacks it (an older server of the same version, or no capability members at all)
- **THEN** the state is `supported`, or `unsupported` and no feature depending on it is offered

#### Scenario: Pending round

- **WHEN** a round is in flight (row 7 sent)
- **THEN** the state is `unknown`, nothing that needs the capability is sent, and the last known value stays readable

#### Scenario: Offered only on what was already known

- **WHEN** the state is `unknown` or `failed`
- **THEN** the capability is offered only if the last known value was supported, and is never newly offered

### Requirement: Six triggers share one contract

The app SHALL run a round on launch, foreground, account change, confirmed server switch, session replacement or reauthentication (one trigger: both replace the session) and manual retry. A trigger that sends fetches the active server once and ends `succeeded` or `failed`; one that sends nothing ends as its table row says (joined, reused, held, `storedServerChanged`, no-op). A pending status SHALL have a request in flight. Launch and identity triggers start a new generation.

#### Scenario: Each sending trigger reaches a terminal status

- **WHEN** each of the six triggers sends against a fake server (row 7)
- **THEN** each performs one request and ends `succeeded` or `failed`, and none leaves the round pending

#### Scenario: Identity triggers start a clean generation

- **WHEN** the account changes, a switch is confirmed or the session is replaced, even for an equal identity, and the origin is not held (rows 1, 2, 7)
- **THEN** the previous state and confirmation are gone before the request starts, an older request never satisfies the new generation, its joiners complete `identityChanged`, and the fetch inside `confirmSwitch` does not confirm the new identity

#### Scenario: A confirmed switch unbinds first

- **WHEN** a server switch is confirmed (U)
- **THEN** availability unbinds at once and the new identity's round starts only when that identity is bound

#### Scenario: Foreground confirms only from its own round

- **WHEN** the app returns to the foreground after an earlier success more than 2 seconds old (row 7), or within 2 seconds (row 4)
- **THEN** the first sends, becomes `unknown` with the last known value shown, and is `supported` again only when its own round succeeds; the second sends nothing and stays `succeeded` on the earlier round's confirmation

### Requirement: One request in flight, coalesced

Per origin the app SHALL have at most one applicable request in flight. A manual retry SHALL join an in-flight round. A foreground within 2 seconds of the latest sent round's send SHALL join it or take its finished result; a later one SHALL supersede an in-flight request, unless a Retry-After hold is ahead, when it joins that round and sends nothing. A hold SHALL win over reuse; a finished `rateLimited` round SHALL never be reused; a superseded reply SHALL never be applied.

#### Scenario: Join inside the window

- **WHEN** a manual retry and a foreground 1 second after the send arrive while the round is in flight (row 2)
- **THEN** both resolve with that round's result, flagged `shared`, one request was sent and the snapshot stays pending until it ends

#### Scenario: Supersede after the window

- **WHEN** a manual retry joined a still-pending request at 1 second and a foreground arrives at 3 seconds, with no hold ahead (row 7)
- **THEN** a second request is sent, the retry's caller completes as `superseded` at once and never receives either round's outcome, the first reply arriving late changes no state and writes no last-known value, and the second reply is applied

#### Scenario: Window boundary

- **WHEN** a round that sent a request succeeded at t=0 and a foreground arrives at exactly 2.000 seconds (row 4), or at 2.001 seconds (row 7)
- **THEN** the first takes that result and sends nothing, the second sends a new request, and neither uses a clock other than the injected one

#### Scenario: A hold wins over reuse

- **WHEN** a session replacement sends round R2 that succeeds at t=0, a late 429 `Retry-After: 1` from the superseded R1 is dropped at t=0 but records a hold until t=1, a foreground and a manual retry arrive at 0.5, and a foreground arrives at 2.3 (rows 3, 7)
- **THEN** the 0.5 triggers send nothing and each returns a held result (`heldUntil` = 1) with the snapshot unchanged (`succeeded`, R2's confirmation), they start no window (so 2.3 is later than 2 seconds after R2), and the 2.3 foreground sends one request, not held: three in all

#### Scenario: A hold that ends inside the success's window

- **WHEN** round R sends and succeeds at t=0, a dropped reply sets a hold until t=1.0, and a foreground arrives at 0.5, and in separate runs at 1.0 and at 1.5 (rows 3, 4)
- **THEN** the 0.5 foreground returns a held result with the snapshot unchanged and zero requests; the 1.0 and 1.5 foregrounds find no hold ahead and, as R is a success within 2 seconds, take row 4 before row 7: they reuse R (`shared` reused, not held) and send nothing

#### Scenario: A hold over an in-flight round joins it

- **WHEN** a round was sent at t=0 and is in flight, a late 429 `Retry-After: 10` from a superseded request records a hold, and a foreground arrives at 1 second, a manual retry at 2 seconds and a foreground at 3 seconds (rows 2, 3)
- **THEN** all three join that round without a request (the 3-second foreground does not supersede it), none is held (`heldUntil` null; a trigger is held only when no round is in flight), and each receives the round's own terminal result flagged `shared` joined

#### Scenario: Hold expiry takes precedence over reuse

- **WHEN** a round gets 429 `Retry-After: 1` at t=0 and a foreground arrives at 0.5, 0.999, 1.0 and 1.5 seconds (rows 3, 7)
- **THEN** the first two send nothing and return held results (`heldUntil` = 1; the snapshot is already `failed(rateLimited)`), the others, at the deadline or after it, each send a fresh request that is not held (the finished `rateLimited` round is never reused, even within 2 seconds), and the held ones started no window

#### Scenario: Joined and reused results are shared

- **WHEN** a foreground joins an in-flight round or takes a finished one within 2 seconds (rows 2, 4, 5)
- **THEN** its result is flagged shared, a reused success offers only what it confirmed and a reused failure offers nothing new

#### Scenario: Identity triggers and manual retry are never coalesced

- **WHEN** an identity trigger arrives within 2 seconds of a finished round, or a manual retry follows a finished one, and no hold applies (rows 4, 5, 7), each in its own run
- **THEN** the identity trigger starts a new generation and the retry fetches again, each with its own request (count two) and no clock advance

### Requirement: A result applies only to the identity and generation that started it

The coordinator alone SHALL issue and compare the generation, incrementing it on every identity trigger. A reply SHALL be applied only if identity, generation and request id still match after the headers, after the body read and before apply; otherwise it is dropped with no state, confirmation or last-known write. Only the current round's reply SHALL read the stored server or unbind. Last-known values are keyed by normalized origin and account key.

#### Scenario: Reply after an account change

- **WHEN** account A's request is in flight, the active account becomes B, and A's reply arrives
- **THEN** it is discarded, B's round is pending with its own request, A's result never confirms B, and B cannot read A's last known value

#### Scenario: Reply after session replacement, switch or sign-out

- **WHEN** the session is replaced, a switch is confirmed or the account signs out while a request is in flight
- **THEN** the old reply is discarded and writes no last-known value, a new generation fetches again, and a signed-out account is `idle` with its last known values forgotten

#### Scenario: A body read that completes after another identity is bound

- **WHEN** X's headers arrived, its streamed body read is held, Y is bound with its own round and X's body read then completes
- **THEN** the generation check after the read drops it: `storedNow` is never called, nothing unbinds, X's Retry-After is recorded under X's key, and Y completes normally

#### Scenario: The stored server is gone or changed

- **WHEN** the current round's reply arrives and the stored server for its key was removed, or no longer normalizes to that origin
- **THEN** the reply is discarded as `storedServerChanged`, no state or last-known value is written, nothing is offered, and the coordinator is idle and unbound

#### Scenario: The stored document changes between request and reply

- **WHEN** the stored `public_url` or `openid-configuration` link changes after the request was sent and before its reply arrives, for example because `registry.add` rewrote it on a person's retry of a refused launch
- **THEN** the reply is compared with the stored server read once at reply time (a link equal to the new stored one is accepted, one equal only to the old one is `serverIdentityChanged`, a removed or other-origin stored server is `storedServerChanged`), and the rewrite itself confirms nothing

#### Scenario: An old round for a removed server

- **WHEN** a round for server X is in flight, X is removed, Y is bound with its own round in flight, and X's reply arrives
- **THEN** it is dropped by generation before any registry lookup: no lookup call, no unbind, Y's round untouched, and Y completes normally

#### Scenario: Retry-After in a dropped reply

- **WHEN** a superseded, identity-changed, unbound or `storedServerChanged` reply carries 429 or 503 with `Retry-After`
- **THEN** the deadline is recorded under the key of the round's stored origin and holds that origin only

#### Scenario: No usable stored server before the request

- **WHEN** a bind, foreground or manual retry would send and no stored server has the round's key, or the one found does not normalize to it (row 6)
- **THEN** zero requests are sent, it ends `storedServerChanged` by the same path as at reply time, the coordinator is idle and unbound and never pending, and nothing is offered

#### Scenario: Recovery after the stored server changed

- **WHEN** a round ended `storedServerChanged`, and later the app binds the registry's current server
- **THEN** nothing from the old stored server is offered in between, a foreground or manual retry while unbound sends nothing (row 1), and the bind sends one request to the new stored origin, subject to its own Retry-After

#### Scenario: The key comes from the stored origin

- **WHEN** one origin is written with two spellings (`https://H.example` and `https://h.example:443`), or a response names another `public_url`
- **THEN** both spellings share one last-known entry and one Retry-After deadline, and the response never chooses a key

### Requirement: Sign-out and a confirmed switch unbind availability

Sign-out and a confirmed server switch SHALL unbind availability: the state becomes `idle`, every capability `unknown` with nothing offered or sent, and the in-flight reply is discarded. It SHALL stay unbound until a new identity is bound after sign-in; no discovery request SHALL be sent before that bind, and only the bind SHALL start a round. A coordinator with nothing bound SHALL be idle and send nothing.

#### Scenario: Nothing from the previous identity is shown

- **WHEN** account A on server X signs out, or a switch to server Y is confirmed, and no account of Y is signed in yet, and a foreground or manual retry then arrives (rows 1, 2)
- **THEN** no capability of A or X is offered, readable or sent while unbound, and the request count stays unchanged

#### Scenario: Bind after sign-in

- **WHEN** an account then signs in on server Y
- **THEN** the request count is still unchanged until the bind, then that identity is bound, a new generation starts, one request goes to Y (row 7, or none if Y's origin is held, row 3), and only its own success confirms

#### Scenario: Nothing bound yet

- **WHEN** a coordinator has never been bound and a foreground or manual retry arrives (row 1)
- **THEN** it is idle, every capability is `unknown`, nothing is offered and zero requests are sent

### Requirement: A held trigger is observable and confirms nothing

A foreground, manual retry or bind that a Retry-After hold stops SHALL send no request, start no window and return a result whose `heldUntil` is the deadline. A held foreground or manual retry SHALL leave the snapshot and its confirmation unchanged; a held bind SHALL clear the confirmation and end `failed(rateLimited, retryAt)`. A held result SHALL NOT count as its own confirmation, and a consumer SHALL NOT rerun work on it.

#### Scenario: A held result is readable and not a confirmation

- **WHEN** a success is on the snapshot, a hold is ahead, and a foreground or a manual retry arrives (row 3)
- **THEN** the result has `heldUntil` set, is neither discarded nor `shared`, zero requests are sent and the snapshot is unchanged (the result says what the trigger did, the snapshot what the last round established); a consumer that reruns only from its own non-held, non-discarded, non-shared `succeeded` result sends nothing

### Requirement: A failed refresh keeps the last known value and is retryable

A failed round SHALL keep the last known capability, origin, links, metadata and pin, end `failed` with one reason, and never newly enable a capability. 429 or 503 carry the `Retry-After` time (delay-seconds or HTTP-date, capped at 10 minutes). Nothing SHALL retry on its own inside a generation; manual retry and the next automatic round SHALL.

#### Scenario: Failure keeps the last known value

- **WHEN** a round succeeded with the member and the next one times out, or the last known value was unsupported or unknown and a round fails
- **THEN** the state is `failed`, the last known value is kept, nothing that needs the capability is sent, a capability not already supported is not offered, and a manual retry fetches again

#### Scenario: Statuses are classified

- **WHEN** discovery answers a transport error, 408 or 5xx other than 503; or 404 or 410; or 429 or 503; or 401, 403, 400, 405, 406, 413, 415, 422 or another 4xx
- **THEN** the reason is `unreachable`; `notAStubeDocument`; `rateLimited`; or `unexpectedStatus` (no credentials are ever resent), and none of them newly offers a capability

#### Scenario: A failed round sends one request and schedules no timer

- **WHEN** a round fails for any reason that sets no hold (unreachable, `notAStubeDocument`, `unexpectedStatus`, `redirected`, `serverIdentityChanged`, or `rateLimited` without `Retry-After`), the injected clock stays frozen and the fake async is pumped far past any delay
- **THEN** the `MockClient` has received exactly one request, and no timer is pending

#### Scenario: A hold blocks every same-origin trigger that would send

- **WHEN** a round gets 429 or 503 with `Retry-After: 120`, then a foreground (also more than 2 seconds later), manual retry, account change, session replacement and confirmed switch to the same origin each arrive within the 120 seconds, and another origin is fetched too (row 3)
- **THEN** each same-origin trigger returns a held result with the original deadline at once (a bind also ends `failed(rateLimited, retryAt)` with its confirmation cleared) and the request count stays one, while the other origin is not held and sends

#### Scenario: Passing the deadline alone sends nothing

- **WHEN** the injected clock is advanced past the `Retry-After` deadline and no trigger arrives
- **THEN** the request count stays one, and the next qualifying trigger makes it two

#### Scenario: Manual retry and identity triggers after a failure without a hold

- **WHEN** a round failed without a hold, and a manual retry, an account change, a session replacement or a bound confirmed switch arrives, each in its own run (rows 5, 7)
- **THEN** each makes the request count two at once, with no clock advance; a foreground does so only after the window

### Requirement: A changed server identity is a failed refresh

A refresh whose response names another `public_url` origin, omits one the stored document had, or has a changed, missing or cross-origin `openid-configuration` link SHALL stop as `serverIdentityChanged`. It SHALL show no prompt, fetch no metadata and write nothing. Origins SHALL be compared as `ServerRegistry._normalized` does (lowercased scheme and host, path dropped, a default port omitted by Dart's `Uri`); the link SHALL also match in exact path, query and fragment.

#### Scenario: Another `public_url` or link

- **WHEN** the response names `https://other.example` as `public_url`, or a different `openid-configuration` link, while stored metadata is fresh or stale
- **THEN** the round is failed, the stored server, links, metadata and pin are untouched, no OpenID metadata is fetched, no prompt opens, and the capability is not newly offered

#### Scenario: Only the OIDC link changed

- **WHEN** `public_url` matches but the `openid-configuration` link differs
- **THEN** it is `serverIdentityChanged` and nothing is written, where `add()` would have overwritten the stored link

#### Scenario: Equivalent and different spellings

- **WHEN** the origin differs only by case, an explicit `:443` on `https`, or a trailing slash on `public_url`
- **THEN** it is not a change; a different path or trailing slash on the link is a change
