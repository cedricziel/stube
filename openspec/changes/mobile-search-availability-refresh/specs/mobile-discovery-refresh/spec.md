# Spec Delta: mobile-discovery-refresh

## Purpose

Defines how a signed-in Stube app learns the current discovery capabilities of its active server without adding the server or signing in again. A refresh is a separate, read-only fetch that fails closed: it never calls `add`, `confirmSwitch` or `_accept`, never writes storage, never fetches OpenID metadata and never follows a redirect, and its result applies only to the identity and generation that started it. The decision table in design.md is the single source for what each trigger does in each state; every scenario below names its rows. It extends mobile-apps 5.1 and 5.2 and edits neither.

## ADDED Requirements

### Requirement: A refresh is a separate read-only fetch

The app SHALL refresh the active server's discovery with its own credential-free request to `/.well-known/stube` and return its capabilities: top-level members named `[a-z][a-z0-9-]*` whose value is a JSON object, never the reserved `name`, `version`, `public_url`, `modules` and `links` (`discovery.rs:16`). A refresh SHALL NOT call `add`, `confirmSwitch` or `_accept`, write the stored server or start sign-in, and keeps one 15 s deadline (headers, and a 2xx body) and the 256 KiB bound.

#### Scenario: Capability appears after a server upgrade

- **WHEN** a signed-in account's server starts listing a capability member, the stored metadata is still fresh (which makes `add()` return without a request) and the app is next launched or foregrounded more than 2 seconds after its last round (row 7)
- **THEN** the refresh sends its own request, the snapshot reports the member as supported without sign-in, and the stored server file is byte-identical

#### Scenario: No credentials, no metadata

- **WHEN** a trigger sends a refresh request (row 7)
- **THEN** that one request goes to `<origin>/.well-known/stube` with no `Authorization` header and no cookie, and none goes to any `openid-configuration` link; the document is public and identical for every caller, so there is no authorization to deny

#### Scenario: Only object members are capabilities

- **WHEN** a succeeded document carries the reserved members, `search` as an object, `beta: true`, `list: []`, `Bad_Name: {}` and a link whose value is not a string
- **THEN** the fetch returns only `search`; the others are ignored, and `capability` of a reserved or ignored name is never `supported`

#### Scenario: Malformed members reuse the existing parser

- **WHEN** the existing `ServerInfo.fromJson` would throw: `name` or `version` not a string, `modules` not a list or an entry without a string `id` and `version`, `links` not an object, the typed `mcp` not an object, or `public_url` or a link value that does not parse as a URI
- **THEN** the round is `failed(notAStubeDocument)` before any identity comparison, nothing is written or offered; a parseable `public_url` of another origin is `serverIdentityChanged`, and non-string link values are skipped as `ServerInfo` skips them

### Requirement: Redirects are not followed

The refresh SHALL send its request with `followRedirects` set to false and SHALL treat any 3xx response as failed. A 3xx whose `Location` resolves to another origin SHALL fail as `serverIdentityChanged`; one whose `Location` is same-origin, missing or unparsable SHALL fail as `redirected`. It SHALL NOT rely on a client reporting a final URL.

#### Scenario: Redirect fails closed

- **WHEN** the server answers 301 with a same-origin `Location`, or a cross-origin one
- **THEN** the round is failed (`redirected`, or `serverIdentityChanged`), nothing is written, no second request is made and the capability is not newly offered

### Requirement: Availability is supported, unsupported, unknown or failed

For each capability name the app SHALL expose `supported`, `unsupported`, `unknown` or `failed`. `supported` (member present) and `unsupported` (member absent, so no feature is offered) SHALL follow only a successful round of the current generation for the bound identity. Only `supported` SHALL allow a request that depends on the capability.

#### Scenario: Member present or absent

- **WHEN** a round succeeds and the document has the member, or lacks it (an older server of the same version, or no capability objects at all)
- **THEN** the state is `supported`, or `unsupported` and no feature depending on it is offered

#### Scenario: Pending round and what is offered

- **WHEN** a round is in flight (row 7 sent), or the state is `unknown` or `failed`
- **THEN** nothing that needs the capability is sent and the last known value stays readable; the capability is offered only if the last known value was supported, and is never newly offered

### Requirement: Six triggers share one contract

The app SHALL run a round on launch, foreground, account change, confirmed server switch, session replacement or reauthentication (one trigger: both replace the session) and manual retry. A trigger that sends fetches the active server once and ends `succeeded` or `failed`; one that sends nothing ends as its table row says (joined, reused, held, `storedServerChanged`, no-op). A pending status SHALL have a request in flight. Launch and identity triggers start a new generation.

#### Scenario: Every caller reaches one terminal outcome

- **WHEN** each of the six triggers sends against a fake server (row 7), and a joiner, a reuser and a trigger with nothing bound arrive around it
- **THEN** each sender performs one request and ends `succeeded` or `failed`, or `discarded` as `superseded` (a later foreground reaching row 7 after the window), `identityChanged` (a bind, also one landing on row 6), `unbound` or `storedServerChanged` (a foreground reaching row 6); a joiner gets that round's own terminal result flagged `shared`, or the same four `discarded` reasons if the round is abandoned first, and never another round's outcome; a reuser gets the reused result; row 1 is a no-op; every caller receives exactly one outcome after microtasks flush (a second completion is a guarded no-op that never throws) and none stays pending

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

Per origin the app SHALL have at most one applicable request in flight. A manual retry SHALL join an in-flight round. A foreground within 2 seconds of the latest sent round's send SHALL join it or take its finished result; a later one SHALL supersede an in-flight request, or join it while a Retry-After hold is ahead. A hold SHALL win over reuse, a missing or mismatched stored server (row 6) over both, and a finished `rateLimited` round SHALL never be reused.

#### Scenario: Join inside the window

- **WHEN** a manual retry and a foreground 1 second after the send arrive while the round is in flight (row 2)
- **THEN** both resolve with that round's result, flagged `shared`, one request was sent and the snapshot stays pending until it ends

#### Scenario: Supersede after the window

- **WHEN** a manual retry joined a still-pending request at 1 second and a foreground arrives at 3 seconds, with no hold ahead (row 7)
- **THEN** a second request is sent, and the first round is abandoned in the foreground's turn; once microtasks flush the sender and the retry's caller have each received `discarded(superseded)` once, never either round's outcome; the first reply arriving late throws nothing, completes no one, changes no state, writes no last-known value and records at most its own 429 or 503 Retry-After, and the second reply is applied

#### Scenario: A request with no reply times out

- **WHEN** a current round's request gets no reply, or its 200 headers arrive at 10 seconds and the body then stalls, with a joiner waiting, and the clock reaches 14.999 and then 15.001 seconds from the send
- **THEN** the fetch's single timer fires at 15 seconds: the fetch aborts the transport through its own private abort (never the coordinator's `abandoned`), cancels the stream and returns `failed(unreachable)`; the coordinator starts no timer, retires that request id on receiving the return, and the sender and the joiner each receive `failed(unreachable)` once; the settled fetch ignores later headers, data and errors, a late send-future error (`RequestAbortedException` included) raises no uncaught error, and nothing of the retired id is ever applied (no state, no last-known value, no second outcome, no throw); headers arriving after the deadline record no Retry-After, the shared client is never closed, and the result is still pending at 14.999 and `failed(unreachable)` by 15.001

#### Scenario: Window boundary

- **WHEN** a round that sent a request succeeded at t=0 and a foreground arrives at exactly 2.000 seconds (row 4), or at 2.001 seconds (row 7)
- **THEN** the first takes that result and sends nothing, the second sends a new request, and neither uses a clock other than the injected one

#### Scenario: A hold wins over reuse

- **WHEN** a session replacement sends round R2 that succeeds at t=0, a late 429 `Retry-After: 1` from the superseded R1 is dropped at t=0 but records a hold until t=1, a foreground and a manual retry arrive at 0.5, and a foreground arrives at 2.3 (rows 3, 7)
- **THEN** the 0.5 triggers send nothing and each returns a held result (`heldUntil` = 1) with the snapshot unchanged (`succeeded`, R2's confirmation), they start no window (so 2.3 is later than 2 seconds after R2), and the 2.3 foreground sends one request, not held: three in all

#### Scenario: A hold that ends inside the success's window

- **WHEN** round R sends and succeeds at t=0, a dropped reply sets a hold until t=1.0, and a foreground arrives at 0.5, at 1.0 or at 1.5, each in its own run from t=0 (rows 3, 4)
- **THEN** the 0.5 foreground returns a held result with the snapshot unchanged and zero requests; the 1.0 and 1.5 foregrounds find no hold ahead and, as R is a success within 2 seconds, take row 4 before row 7: they reuse R (`shared` reused, not held) and send nothing

#### Scenario: A new binding never joins or reuses an earlier generation

- **WHEN** a success (generation 1) happens at t=0, a dropped same-origin 429 sets a hold until 1.0, a session replacement at 0.5 is held (generation 2, confirmation cleared), and a foreground arrives at 1.2 (rows 3, 7)
- **THEN** the foreground sends one fresh request: it neither reuses nor joins the t=0 success, and no earlier account's or session's confirmation is offered

#### Scenario: A hold over an in-flight round joins it

- **WHEN** a round was sent at t=0 and is in flight, a late 429 `Retry-After: 10` from a superseded request records a hold, and a foreground arrives at 1 second, a manual retry at 2 seconds and a foreground at 3 seconds (rows 2, 3)
- **THEN** all three join that round without a request (the 3-second foreground does not supersede it), none is held (`heldUntil` null; a trigger is held only when no round is in flight), and each receives the round's own terminal result flagged `shared` joined

#### Scenario: Hold expiry takes precedence over reuse

- **WHEN** a round gets 429 `Retry-After: 1` at t=0 and a foreground arrives at 0.5, 0.999, 1.0 or 1.5 seconds, each in its own run from t=0 (rows 3, 7)
- **THEN** the first two send nothing and return held results (`heldUntil` = 1; the snapshot is already `failed(rateLimited)`), the others, at the deadline or after it, each send a fresh request that is not held (the finished `rateLimited` round is never reused, even within 2 seconds), and the held ones started no window

#### Scenario: Joined and reused results are shared

- **WHEN** a foreground joins an in-flight round or takes a finished one within 2 seconds (rows 2, 4, 5)
- **THEN** its result is flagged shared, a reused success offers only what it confirmed and a reused failure offers nothing new

#### Scenario: Identity triggers and manual retry are never coalesced

- **WHEN** an identity trigger arrives within 2 seconds of a finished round, or a manual retry follows a finished one, and no hold applies (rows 4, 5, 7), each in its own run
- **THEN** the identity trigger starts a new generation and the retry fetches again, each with its own request (count two) and no clock advance

### Requirement: A result applies only to the identity and generation that started it

The coordinator alone SHALL issue and compare the generation, incrementing it on every identity trigger. A reply SHALL be applied only if identity, generation and request id still match after the headers, after a current round's body read and before apply; otherwise it is dropped with no state, confirmation or last-known write. Only the current round's reply SHALL read the stored server or unbind. Last-known values are keyed by normalized origin and account key.

#### Scenario: Reply after an account change or session replacement

- **WHEN** account A's request is in flight with a manual-retry joiner created before the trigger, the active account becomes B or the session is replaced, and A's reply arrives
- **THEN** the round is abandoned in the bind's turn and, once microtasks flush, the sender and every joiner have each received `discarded(identityChanged)` once; A's late reply throws nothing, completes no one, writes no last-known value and records at most its own 429 or 503 Retry-After; the bind fetches with its own request, subject to rows 6 and 3, A's result never confirms B, and B cannot read A's last known value

#### Scenario: Reply after sign-out or a confirmed switch

- **WHEN** A's request is in flight with a manual-retry joiner created before the trigger, A signs out or a switch is confirmed (U), and A's reply arrives
- **THEN** the round is abandoned in the unbind's turn and, once microtasks flush, the sender and every joiner have each received `discarded(unbound)` once; the late reply throws nothing, completes no one, writes no last-known value and records at most its own 429 or 503 Retry-After, the state is `idle` with A's last known values forgotten on sign-out, and the request count stays unchanged until the next bind

#### Scenario: A reply that resolves after another identity is bound

- **WHEN** X's round is in flight, before its headers or with its 200 body streaming, X is removed or replaced and Y is bound with its own round
- **THEN** with the 200 body streaming, the fetch has resolved `Superseded(null)`, cancelled it and aborted once microtasks flush, and no chunk, even one queued in the bind's turn, is consumed or parsed; before the headers a later 429 or 503 reply records only its Retry-After (any other status none) and its body is never read, because every non-2xx status ends at its headers; either way `storedNow` is never called, nothing unbinds, any Retry-After is recorded under X's key, and Y's round completes normally

#### Scenario: The coordinator re-checks after the fetch resolves

- **WHEN** over the real registry and a `MockClient`, `bind(X)` (origin `x.example`) sends and X gets a 2xx, X's fetch passes its last `isCurrent()` check, and the coordinator's injected reply-time stored lookup, called for X exactly once, calls `bind(Y)` (origin `y.example`, a distinct stored server) once and synchronously, then returns null
- **THEN** `bind(Y)` advances the generation, abandons X (its callers get `identityChanged`) and sends Y's one request; X's fetch resolves `storedServerChanged` with a null `retryAt` as its first settlement (the later abandon listener is a no-op); the coordinator's continuation after `await fetchDiscovery` runs in a later microtask, finds the generation and request id no longer match and drops X: Y stays bound and pending, exactly one request goes to `y.example`, X's lookup is never called again after its fetch resolved (Y's own preflight and pre-send reads are counted separately), no Retry-After is recorded, and `snapshots` emits no idle event

#### Scenario: The stored server is gone or changed

- **WHEN** the current round's 2xx reply arrives and the stored server for its key was removed, or no longer normalizes to that origin
- **THEN** the reply is discarded as `storedServerChanged`, no state or last-known value is written, nothing is offered, and the coordinator is idle and unbound

#### Scenario: The stored document changes between request and reply

- **WHEN** the stored `public_url` or `openid-configuration` link changes after the request was sent and before its reply arrives, for example because `registry.add` rewrote it on a person's retry of a refused launch
- **THEN** the reply is compared with the stored server read once at reply time (a link equal to the new stored one is accepted, one equal only to the old one is `serverIdentityChanged`, a removed or other-origin stored server is `storedServerChanged`), and the rewrite itself confirms nothing

#### Scenario: Retry-After in a dropped reply

- **WHEN** a round is abandoned (its callers get `superseded`, `identityChanged`, `unbound` or `storedServerChanged`) at 5 seconds, and its headers arrive at 10 seconds with 429 or 503 and `Retry-After`, or no headers arrive by 15 seconds
- **THEN** no transport abort fires at 5 seconds; in the first the fetch returns `Superseded` with `retryAt` (never `storedServerChanged`) and the coordinator records it once under the round's stored origin key (holding that origin only), no body is read, and the transport aborts after the headers; the second returns `Superseded(null)` and aborts at 15 seconds, recording nothing

#### Scenario: No usable stored server

- **WHEN** a bind, foreground or manual retry that does not join a round (a bind's old sender and joiners get `identityChanged`, its own result `storedServerChanged`) finds no stored server for the key or one that does not normalize to it (row 6), even with a hold ahead or a reusable success, or a foreground more than 2 seconds after an in-flight request finds it while manual-retry callers joined that request
- **THEN** row 6 is tried before rows 3, 4 and 5: zero requests are sent, it ends `storedServerChanged` by the same path as at reply time, idle and unbound and never pending, nothing is offered, with no held marker and no earlier snapshot kept; an in-flight request is abandoned, the foreground, the original sender and every joiner receive `discarded(storedServerChanged)` once microtasks flush (not `superseded`, which only a foreground reaching row 7 after the window causes), the round being abandoned in that trigger's turn, and the late reply is the older in-flight request's, superseded or abandoned: it keeps its own status-dependent `retryAt` (recorded only from a 429 or 503), is stale, never a confirmation or current failure, and completes no one

#### Scenario: Preflight and registration are synchronous

- **WHEN** a trigger finds no usable stored server (row 6), and separately two triggers arrive in one synchronous turn with a request to send (row 7)
- **THEN** the first never makes the snapshot `pending`, and the second trigger joins the first's already registered round (row 2), so one request is sent and no second fetch starts

#### Scenario: Recovery after the stored server changed

- **WHEN** a round ended `storedServerChanged`, and later the app binds the registry's current server
- **THEN** nothing from the old stored server is offered in between, a foreground or manual retry while unbound sends nothing (row 1), and the bind sends one request to the new stored origin, subject to its own Retry-After

#### Scenario: The key comes from the stored origin

- **WHEN** one origin is written with two spellings (`https://H.example` and `https://h.example:443`), or a response names another `public_url`
- **THEN** both spellings share one last-known entry and one Retry-After deadline, and the response never chooses a key

### Requirement: Sign-out and a confirmed switch unbind availability

Sign-out and a confirmed server switch SHALL unbind availability: the state becomes `idle`, every capability `unknown` with nothing offered or sent, and the in-flight reply is discarded. It SHALL stay unbound until a new identity is bound after sign-in; no discovery request SHALL be sent before that bind, and only the bind SHALL start a round. A coordinator with nothing bound SHALL be idle and send nothing.

#### Scenario: Nothing from the previous identity is shown

- **WHEN** account A on server X signs out, or a switch to server Y is confirmed, no account of Y is signed in yet, or a coordinator was never bound, and a foreground or manual retry then arrives (rows 1, 2)
- **THEN** it is idle, every capability is `unknown`, no capability of A or X is offered, readable or sent, and the request count stays unchanged; `status` is `idle` exactly when no identity is bound, and every call that ends idle with a changed snapshot emits exactly one `snapshots` event (from bound: unbind, row 6, a reply-time `storedServerChanged`; from unbound: a row 6 bind, whose generation advanced), never two for one call, while a no-op (row 1, an unbind while unbound) emits none and a bind that does not land on row 6 is never idle

#### Scenario: Bind after sign-in

- **WHEN** an account then signs in on server Y
- **THEN** the request count is still unchanged until the bind, then that identity is bound, a new generation starts, one request goes to Y (row 7, or none if the registry has no matching server for Y yet, row 6, or Y's origin is held, row 3), and only its own success confirms

### Requirement: A held trigger is observable and confirms nothing

A trigger that a Retry-After hold stops SHALL send nothing, start no window and return `heldUntil`. A held foreground or manual retry SHALL leave the snapshot and confirmation unchanged; a held bind SHALL clear the confirmation and end `failed(rateLimited, retryAt)`. A result SHALL expose `held` and `confirms` (true only if not discarded, not held and its round ended `succeeded` in the current generation, own, joined or reused); work reruns only when `confirms`.

#### Scenario: A held result is readable and confirms nothing

- **WHEN** a success is on the snapshot, a hold is ahead, and a foreground or a manual retry arrives (row 3)
- **THEN** the result has `held` true and `confirms` false, is not discarded, zero requests are sent and the snapshot is unchanged; a same-generation own, joined or reused success has `confirms` true, and a consumer reads these two getters, never `shared` or the snapshot kind

### Requirement: A failed refresh keeps the last known value and is retryable

A failed round SHALL keep the last known capability, origin, links, metadata and pin, end `failed` with one reason, and never newly enable a capability. 429 or 503 carry the `Retry-After` time (delay-seconds or HTTP-date, capped at 10 minutes), read only from headers that arrive before the 15 s deadline. Nothing SHALL retry on its own inside a generation; manual retry and the next automatic round SHALL, but not under a `Retry-After` hold (row 3).

#### Scenario: Failure keeps the last known value and statuses are classified

- **WHEN** a round that succeeded with the member (or whose last known value was unsupported or unknown) fails: a transport error, 408 or 5xx other than 503; 404 or 410; 429 or 503; or 401, 403, 400, 405, 406, 413, 415, 422 or another 4xx
- **THEN** the state is `failed` with reason `unreachable`; `notAStubeDocument`; `rateLimited`; or `unexpectedStatus` (no credentials are ever resent), the last known value is kept, nothing that needs the capability is sent, no capability is newly offered, and a manual retry fetches again when the failure set no hold (rows 5, 7); during an active `Retry-After` hold (`rateLimited` with a deadline ahead) a manual retry sends nothing and returns a held result with `heldUntil` (row 3, see "A hold blocks every same-origin trigger that would send")

#### Scenario: A failed round sends one request and schedules no timer

- **WHEN** a round fails for any reason that sets no hold (unreachable, `notAStubeDocument`, `unexpectedStatus`, `redirected`, `serverIdentityChanged`, or `rateLimited` without `Retry-After`), the injected clock stays frozen and the fake async is pumped far past any delay
- **THEN** the `MockClient` has received exactly one request, and no timer is pending

#### Scenario: 429 or 503 without a usable Retry-After sets no hold

- **WHEN** a round gets 429 or 503 with a missing or unparsable `Retry-After`, and the next trigger arrives
- **THEN** no deadline is recorded, the round is `failed(rateLimited)` with no `retryAt`, it has no reuse row, and the next trigger sends at once (row 7)

#### Scenario: A hold blocks every same-origin trigger that would send

- **WHEN** a round gets 429 or 503 with `Retry-After: 120`, then a foreground (also more than 2 seconds later), manual retry, account change, session replacement and confirmed switch to the same origin each arrive within the 120 seconds, another origin is fetched too (row 3), and in a separate run the clock only passes the deadline with no trigger
- **THEN** each same-origin trigger returns a held result with the original deadline at once (a bind also ends `failed(rateLimited, retryAt)` with its confirmation cleared) and the request count stays one, the other origin is not held and sends, and passing the deadline alone sends nothing: the next qualifying trigger makes the count two

#### Scenario: A dropped 60 s hold is not shortened by the current round's 1 s reply

- **WHEN** a session replacement sends round R2 while R1 is in flight, R1's dropped reply (429 `Retry-After: 60`) arrives first and records a hold until t=60, then R2's current reply (429 `Retry-After: 1`) arrives at t=0, and a foreground arrives at 5 seconds, or at 30 seconds, each in its own run (row 3)
- **THEN** the origin keeps the later deadline: the snapshot published with R2's reply is `failed(rateLimited)` with `retryAt` = 60, the later retained deadline in force at publication and not the current reply's own 1, the foreground sends nothing and returns a held result with `heldUntil` = 60 (the request count stays two at 5 seconds), and a shorter deadline never shortens an active hold

#### Scenario: A late dropped reply extends the hold without a new snapshot

- **WHEN** a session replacement sends round R2 while R1 is in flight, R2's current 429 `Retry-After: 1` arrives at t=0 and is published (`failed(rateLimited)`, `retryAt` = 1), then R1's dropped 429 `Retry-After: 120` arrives at t=0, and a foreground arrives at 2 seconds, a manual retry at 60 seconds, a foreground at 119 seconds and a foreground at 120 seconds (row 3, then row 7)
- **THEN** the dropped reply emits no snapshot and the published snapshot's `retryAt` stays 1 (it reports the deadline in force at publication), the origin's hold is extended to 120, the triggers at 2, 60 and 119 seconds each send nothing and return a held result with `heldUntil` = 120 (the live deadline), and the trigger at 120 seconds is not held and sends one request

#### Scenario: Overlapping holds keep the later deadline in both response orders

- **WHEN** a session replacement sends round R2 while R1 is in flight, and the two replies of one origin arrive at t=0 in each of two runs: (a) R2's current 429 `Retry-After: 120`, then R1's dropped 429 `Retry-After: 1`; (b) R1's dropped 429 `Retry-After: 1`, then R2's current 429 `Retry-After: 120`; then a foreground arrives at 1 second, a manual retry at 60 seconds and a foreground at 119 seconds, and a foreground at 120 seconds (row 3, then row 7)
- **THEN** in both runs the origin keeps the later deadline: the snapshot is `failed(rateLimited)` with `retryAt` = 120, the triggers at 1, 60 and 119 seconds each send nothing and return a held result with `heldUntil` = 120 (the request count stays two), the trigger at 120 seconds is not held and sends one request (three in all), and a shorter deadline never shortens an active hold

#### Scenario: Manual retry and identity triggers after a failure without a hold

- **WHEN** a round failed without a hold, and a manual retry, an account change, a session replacement or a bound confirmed switch arrives, each in its own run (rows 5, 7)
- **THEN** each makes the request count two at once, with no clock advance; a foreground does so only after the window

### Requirement: A changed server identity is a failed refresh

A refresh whose response names another `public_url` origin, omits one the stored document had, or has a changed, missing or cross-origin `openid-configuration` link SHALL stop as `serverIdentityChanged`. It SHALL show no prompt, fetch no metadata and write nothing. Origins SHALL be compared as `ServerRegistry._normalized` does (lowercased scheme and host, path dropped, a default port omitted by Dart's `Uri`); the link SHALL also match in exact path, query and fragment.

#### Scenario: Another `public_url` or link

- **WHEN** the response names `https://other.example` as `public_url`, or a different `openid-configuration` link (also when only the link differs), while stored metadata is fresh or stale; an origin differing only by case, an explicit `:443` or a trailing slash on `public_url` is no change
- **THEN** the round is `serverIdentityChanged`, the stored server, links, metadata and pin are untouched (where `add()` would have overwritten the link), no OpenID metadata is fetched, no prompt opens, and the capability is not newly offered; a different path or trailing slash on the link is a change
