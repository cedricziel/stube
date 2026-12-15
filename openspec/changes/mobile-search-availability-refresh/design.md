# Design

The decision table below is the single source for what each trigger does in each state; `specs/mobile-discovery-refresh/spec.md` states the rules and scenarios that name its rows, and this file records the seams, the interfaces and the open decisions. Everything is client-side Dart. Line numbers are from `fce9f9c5` and are re-checked before implementation.

## Seams read from the code (`server_registry.dart` unless noted)

- `add()` (:164) returns `ServerAdded(known.first)` with no request while stored metadata is fresh (:178-179), and yields `ServerSwitchRequired` only when `public_url` differs (:194-200). When `public_url` matches it calls `_accept` (:235-273), which fetches OpenID metadata and overwrites the stored server with whatever link and metadata arrive, silently. So `add()` can neither refresh a fresh server nor report an OIDC-only change: **the refresh must not use `add()`, `confirmSwitch()` or `_accept()`**.
- `_discovery` (:305) and `_fetchJson` (:330) fetch with `_http.get` (:337), which follows redirects, so neither the redirect nor the final URL is visible. Non-2xx other than 404/410 is "unreachable" (:347-349), 404/410 is "malformed" (:344-346); `Retry-After` is read nowhere in `stube_core`.
- `_normalized` (:409-413) lowercases scheme and host and drops path, query and userinfo. Dart's `Uri` already omits a scheme's default port: `hasPort` is false for it and `_makePort` returns null for 80 on `http` and 443 on `https` (Dart SDK 3.14.0, `lib/core/uri.dart:602-608` and :2391-2395, applied when parsing, :1911, and in the constructor, :2312), so `https://h:443` and `https://h` are equal and `_normalized` already treats them so. A stored server holds only `name`, `version`, `public_url`, `modules` and `links`; the generated `Discovery` has `mcp` but no `search` (`models.dart:1040`).
- The server flattens capabilities to the document's top level (`discovery.rs:57`; reserved `name`, `version`, `public_url`, `modules`, `links`, :16), so `search` and `mcp` are top-level objects.
- The app can already call `registry.add` outside the refresh: only the person's "Try again" on a refused launch does (`app_root.dart:2009` sets `refresh`, `_run` :478 calls `_refresh`, which calls `registry.add` at :631), plus the address screen (`server_connect_screen.dart:104`) and the confirmed switch (`confirmSwitch`, `app_root.dart:719`, `server_connect_screen.dart:153`). A plain launch calls only `registry.load()` (:402). `add()` skips the request while metadata is fresh and otherwise runs `_accept`, which can rewrite stored metadata. This is existing behavior that this change neither relies on nor alters. A refresh reads the stored server when its reply arrives (not a copy from the round's start), so such a write only moves the baseline, and it is never a confirmation: only a round's own success confirms.
- `AccountSession.server` is a snapshot from sign-in; the refresh result is separate and never written into it. `OwnerAlbumContentsClient` (`owner_album_contents_client.dart:154-176`) is the pattern for "a result applies only to its own session".

## Interfaces (proposed, unapproved; names may change in review)

**Registry fetch (group 1).** `Future<DiscoveryFetch> ServerRegistry.fetchDiscovery(Uri key, {required bool Function() isCurrent, required Server? Function() storedNow})` is the one authoritative path: it does the request and the comparison, so the coordinator never sees the response's identity fields. `key` is the round's normalized stored origin. `storedNow` is **the one lookup** (production: the coordinator's lookup over `registry.servers`, `server_registry.dart:144`; a test returns null or a rewritten server); `isCurrent` is the coordinator's generation and request guard.

- Before sending, it calls `storedNow()`: null, or a server whose origin does not normalize to `key`, sends nothing and returns `failed(storedServerChanged)` (decision-table row 6; the same named path as at reply time). It builds `http.Request('GET', url)..followRedirects = false` for that server's origin, sends it with `_http.send` under the existing 15 s and 256 KiB bounds, with `accept: application/json` only.
- On the reply it reads `Retry-After` first, then calls `isCurrent()` after the headers, after the body read (a streamed body can finish after another identity is bound) and right before `storedNow()`. Any false returns `DiscoveryFetchSuperseded(retryAt)` and **never calls `storedNow`**. Otherwise it calls `storedNow()` once and compares the response's `public_url` and `openid-configuration` link with that one `Server` (`Server.origin`, `server.dart:43`; `ServerInfo.publicUrl`, `server_info.dart:49`; `ServerInfo.links`, :55).
- It never calls `add`, `confirmSwitch`, `_accept` or `_storage.save`, never mutates `_servers`, and never requests `openid-configuration`.
- A sealed result: `DiscoveryFetched(capabilities)` (the top-level members named `[a-z][a-z0-9-]*` whose value is a JSON object, other than the reserved `name`, `version`, `public_url`, `modules` and `links`, `discovery.rs:16`, which are never capabilities; an unmodifiable deep copy), `DiscoveryFetchFailed(reason, retryAt)` (reasons include `serverIdentityChanged` and `storedServerChanged`) or `DiscoveryFetchSuperseded(retryAt)`.

**Coordinator (group 2).** `DiscoveryAvailability`, pure Dart, in a new file:

```dart
enum DiscoveryTrigger { launch, foreground, accountChange, confirmedSwitch, sessionReplacement, manualRetry }
final class DiscoveryIdentity { Uri origin; String accountKey; } // value equality, origin by the comparison rule below
Future<DiscoveryResult> bind(DiscoveryIdentity identity, {required DiscoveryTrigger trigger}); // launch, accountChange, confirmedSwitch, sessionReplacement; never null
Future<DiscoveryResult> refresh(DiscoveryTrigger trigger); // foreground, manualRetry
void unbind({required DiscoveryUnbind reason}); // signOut, confirmedSwitch: nothing is offered until a new identity is bound
void forgetAccount(String accountKey); // on sign-out
DiscoverySnapshot get snapshot; Stream<DiscoverySnapshot> get snapshots;
```

**Generation ownership.** The coordinator alone issues the `generation` (an opaque, increasing int), increments it on every `bind` (each is an identity trigger, even for an equal identity, such as a session replacement), and is the only code that compares it. The app never supplies or compares one: it passes an identity and a trigger and reads `snapshot.generation` and `DiscoveryResult.generation` as opaque values.

**No bind.** A new coordinator is `idle` and unbound: every capability is `unknown` with `lastKnown` `unknown`, nothing is offered, and it sends nothing, so `refresh` with no identity bound returns an idle, discarded result without a request. `bind` takes a non-null identity whose `accountKey` is non-empty (an empty key throws `ArgumentError`); there is no nullable account. "Signed out" is the explicit `unbind`, or never having bound.

`DiscoveryResult` is `{snapshot, generation, discarded, discardReason, shared, heldUntil}` with a getter `held` (`heldUntil != null`): `heldUntil` is the Retry-After deadline when a Retry-After hold stopped the trigger (row 3) and null otherwise, and a held result is neither discarded nor `shared`; the caller reads `held` directly and never infers "no request was sent" (reasons `superseded`, `identityChanged`, `unbound`, `storedServerChanged`; `shared` is `joined` or `reused` when the caller got another trigger's round). A discarded result never carries the round's own outcome: its `snapshot` is the coordinator's current one, and the caller must not act on it. A `DiscoverySnapshot` has `identity`, `generation`, `status` (`idle`, `pending`, `succeeded`, `failed`), `failure`, `retryAt`, `confirmation` (non-null only while `succeeded`; identity and generation) and `capability(name)`.

`capability(name)` returns a `CapabilityAvailability` with a `kind`, a `lastKnown` kind and the member (a read-only copy) when known:

| kind | When | Offer the capability? | Send a request that needs it? |
| --- | --- | --- | --- |
| `supported` | `succeeded` this generation and the member is present | yes | yes |
| `unsupported` | `succeeded` and the member is absent | no | no |
| `unknown` | `idle` or `pending`, no failure this generation | only if `lastKnown` is `supported` | no |
| `failed` | the latest round of this generation failed | only if `lastKnown` is `supported`; never newly | no |

`lastKnown` (`supported`, `unsupported` or `unknown`) is the last applied success for the key **(normalized origin, account key)**, in memory only, so it is never readable under another account or origin. It only lets an app keep showing what it already showed; it never makes a state `supported`. Getters `offered` (offer column) and `confirmed` (send column) spell this out. A consumer that needs more than presence, such as #815's `source_types` containing `photos/asset`, reads the member and applies its own predicate to both.

## Comparison rule (R6)

The refresh reuses `_normalized` (:409-413) and adds no rule of its own. Origins, for `public_url`, the stored origin, the identity origin and the Retry-After and last-known keys, are compared after it: scheme and host lowercased, path dropped (so a trailing slash on `public_url` is equal) and, as the SDK facts above show, an explicit default port equal to none. The `openid-configuration` link is compared as that origin plus the **exact** path, query and fragment, so `/.well-known/openid-configuration/` differs from `/.well-known/openid-configuration`. A `public_url` with a userinfo or a non-http(s) scheme is a change (`_isHttpUrl`, :416).

**Key source.** The (origin, account) key of `lastKnown` and the per-origin Retry-After key are derived from the registered server's **stored origin** (`Server.origin`, which the app passes in the identity), normalized with `_normalized` through a public alias `ServerRegistry.normalizedOrigin(Uri)` (additive, no behavior change). They are never derived from the request URL or from a response's `public_url`, so two spellings of one origin share one key and a response cannot choose its own key.

## Decision table (the single source)

Spec scenarios and tasks name a row. Entry points: **B** `bind` (launch, accountChange, confirmedSwitch once an account of the new origin is bound, sessionReplacement and reauthentication; `confirmSwitch`'s own fetch, :216, confirms nothing), **F** `refresh(foreground)`, **M** `refresh(manualRetry)`, **U** `unbind` (signOut, confirmedSwitch). B always starts a new generation, abandons any in-flight round (its joiners complete `identityChanged`), is never joined, reused or debounced, then continues at rows 6, 3, 7. "State before" is read once, at the instant the trigger is handled on the injected clock, from three things only: what is bound (nothing, or an identity and generation), the latest round that sent (in flight, `succeeded` or `failed(reason)`, with its send time) and this origin's Retry-After deadline (none, ahead or reached). Rows are tried in the order shown (1, 2, 6, 3, 4, 5, 7) and the first match wins, so the stored-server check (row 6) comes before the hold and before reuse and a hold never masks a missing server, and a deadline reached at the instant counts as not ahead; "sent" counts requests; the 2 s window runs on the injected clock from the send of the latest round that **sent**, and only a send starts it. "Fresh" below means `pending`: `unknown`, last known shown, nothing newly offered, no confirmation.

| # | State before | B bind | F foreground | M manual retry | U unbind |
| --- | --- | --- | --- | --- | --- |
| 1 | Unbound | as above | 0 sent; no-op, `discarded(unbound)` | as F | no-op |
| 2 | In flight, F ≤2 s after its send (M: any age) | as above | 0 sent; joined, `shared`, stays pending, window unchanged | as F | idle, unbound; request abandoned, joiners `discarded(unbound)`; 0 sent |
| 6 | Stored server missing or mismatched (any trigger not in row 1 or 2, B included; tried before rows 3, 4 and 5) | 0 sent; `storedServerChanged`: nothing written or offered, no earlier snapshot kept, no held marker; **idle and unbound**; no window | same | same | as row 2 |
| 3 | Hold: stored server matches and this origin's Retry-After deadline is still ahead | 0 sent; bound; snapshot `failed(rateLimited, retryAt)`; confirmation cleared (a new binding); `heldUntil` set; no window | 0 sent; **held**: `heldUntil` set, snapshot and confirmation unchanged, offers as before, no window, never its own confirmation; an in-flight round older than 2 s is joined instead (`shared` joined, `heldUntil` null), not superseded | as F | as row 2 |
| 4 | Success, F ≤2 s after its send | as above | 0 sent; reused, `shared`; stays `succeeded` with that round's confirmation; no new window | to row 7: never reused | as row 2 |
| 5 | Failure other than `rateLimited`, F ≤2 s | as above | 0 sent; reused, `shared`; stays `failed`; offers nothing new | to row 7 | as row 2 |
| 7 | Would send (rows 6 and 3 did not match, so the stored server matches and no hold is ahead): F with a round in flight >2 s, any older finished round, a `rateLimited` round at or past its deadline, any M or B | 1 sent; fresh; window starts | 1 sent; fresh; window starts; an in-flight round is superseded, its joiners `discarded(superseded)` | 1 sent; fresh; window starts | as row 2 |

- **Result versus snapshot.** The result tells what this trigger did: `heldUntil` (held), `shared` (joined or reused), `discarded` and its reason, and it is never the trigger's own confirmation unless it is neither held, discarded nor `shared` and its round ends `succeeded`. The snapshot tells what the latest round established (`status`, `failure`, `retryAt`, `confirmation`, capabilities) and changes only when a round starts, ends or is unbound, or a B binds; a held F or M changes nothing. A consumer decides to send or rerun from the result first, then the snapshot; a held result must never lead to a send, even on a `succeeded` snapshot from an earlier round.
- **Hold (row 3)** wins over reuse: while a deadline is ahead even a success under 2 s old is not reused for a foreground. F and M behave alike: a held F or M started no round, so it changes no state and the snapshot (a `succeeded` confirmation included) stays as the last round left it; `heldUntil` alone carries the hold, and a consumer must not rerun work on a held result. Only B, a new binding, clears the confirmation. Held triggers neither start nor reset the window, and a held trigger never replaces "the latest round that sent". A finished `failed(rateLimited)` round has no reuse row: before its deadline row 3, at or after it row 7, even within 2 s.
- **Retry-After** comes from 429 or 503 (delay-seconds or HTTP-date, capped at 10 minutes; missing or unparsable sets none) and is kept per normalized origin in memory, outliving account, session and generation changes. It is recorded even from a dropped reply. Passing the deadline sends nothing: no timer exists, and only the next trigger sends. Nothing retries inside a generation, `unexpectedStatus` included; automatic rounds are B and F, and M can retry every failure, `serverIdentityChanged` included.
- **Outcomes** (every caller gets exactly one; none is left pending, and a pending status always has a request in flight). A sender gets its own `succeeded` or `failed(reason)`. A joiner gets the joined round's own terminal result flagged `shared` (the snapshot stays pending until it ends), or `discarded` as `superseded` (a later foreground), `identityChanged` (a B) or `unbound` (a U) if that round ends first, never the old or the new round's outcome. A reuser gets the finished round's result flagged `shared`. Row 1 is a no-op, row 6 is `storedServerChanged` and row 3 is held; a superseded or abandoned round itself is never shown. A caller needing more reads `snapshot.confirmation`, never the future.
- **After `storedServerChanged` (row 6)** the coordinator is unbound: F and M are row 1 and send nothing, nothing from the old stored server is offered, and the next B (the registry's current server on launch, account selection, sign-in or session replacement) starts a new generation, subject to its own origin's hold.
- **Unbinding.** After U, every capability is `unknown` with `lastKnown` `unknown`, nothing is offered or sent, and only the next B starts a round, so no refresh request goes out between U and that B. The old (origin, account) `lastKnown` stays keyed but unreadable; `forgetAccount` drops an account's entries on sign-out. A new B sends its own request (its answer must postdate its bind); an abandoned request ends within 15 s.

**Reply table.** `fetchDiscovery` re-checks `isCurrent()` after the headers, after the body read and right before `storedNow()`; the first false returns `DiscoveryFetchSuperseded(retryAt)`. The coordinator then repeats the generation and request-id check **immediately after `await fetchDiscovery`**, before it applies the result or unbinds, because the future can resolve after a synchronous `bind`, which the fetch's own checks cannot see.

| Reply | Retry-After | Effect |
| --- | --- | --- |
| Superseded or abandoned (generation or request id changed at any of those points, or at the coordinator's re-check after the await) | recorded under the round's key | dropped: no lookup, no unbind, no state, no `lastKnown` |
| Current; the one reply-time `storedNow()` matches the key | recorded; 429 or 503 sets the hold | applied: `succeeded` (`lastKnown` written, member present or absent) or `failed(reason)` |
| Current; stored server missing or mismatched | recorded | as row 6, so no state, no `lastKnown`, idle and unbound; the only reply path that may unbind |

Triggers: `launch` is B after the first restore (signed out, nothing bound, means no refresh); `accountChange` is B with another account key; `sessionReplacement` is B with the same identity.
- Nothing retries on its own inside a generation (no timer, no backoff loop), `unexpectedStatus` included; a Retry-After hold ends only when a trigger arrives after the deadline, never by a timer. Automatic rounds are exactly the identity triggers and `foreground`, each a new round; every failure, `serverIdentityChanged` included, can be retried by `manualRetry` and re-evaluated by the next automatic round.

## Failure handling

| Condition | Result | Stored server, links, pin | `lastKnown` | Offered when it was not before |
| --- | --- | --- | --- | --- |
| transport error, timeout, 408, 5xx other than 503 | `failed(unreachable)` | unchanged | kept | never |
| 404 or 410, non-JSON, over 256 KiB, not a Stube document | `failed(notAStubeDocument)` | unchanged | kept | never |
| 429 or 503 | `failed(rateLimited, retryAt)` | unchanged | kept | never |
| 401 or 403: discovery is public and sent without credentials, so this is a proxy, portal or firewall answer | `failed(unexpectedStatus)`; never resent with a token | unchanged | kept | never |
| 400, 405, 406, 413, 415, 422 and any other 4xx | `failed(unexpectedStatus)` | unchanged | kept | never |
| any 3xx, whose `Location` is same-origin, missing or unparsable | `failed(redirected)` | unchanged | kept | never |
| 3xx whose `Location` resolves to another origin | `failed(serverIdentityChanged)` | unchanged | kept | never |
| `public_url` of another origin or omitted where the stored one existed; `openid-configuration` link changed, missing or on another origin | `failed(serverIdentityChanged)`, stop | unchanged; nothing fetched or written | kept | never |
| 2xx, valid, same identity | `succeeded`, `lastKnown` replaced | unchanged | replaced | only if the member is present |

Discovery has no `issuer` field, so a refresh detects no issuer drift. On `serverIdentityChanged` the refresh stops: it shows no prompt, fetches no metadata, writes nothing and never offers the capability newly. Any broader workflow, such as a re-confirm prompt, an OIDC metadata refresh or offering the confirmed switch, is a **separate, unapproved follow-up** that this change does not include; the only way to move the server stays the person's own add and `confirmSwitch` (5.1, 5.2). These are client-side outcomes, so no RFC 9457 type is added.

## Walkthroughs

- **(i) Missing on bind.** `bind(Y)` finds no stored server for Y's key (row 6): 0 requests, `storedServerChanged`, idle and unbound, never pending. A later foreground is row 1 (0 sent); a later `bind` of the registry's current server is row 7 (1 sent).
- **(ii) Late X after Y.** X's round (generation 1) has its headers and its body read held (`MockClient.streaming`). `bind(Y)` starts generation 2. X's body read then completes: `isCurrent()` is false after the read, so X's `Retry-After` is recorded under X's key and the reply is dropped (reply row 1): no `storedNow`, no unbind, Y's round untouched and Y completes normally.
- **(iii) Hold over a fresh success (P4).** t=0: round R1 (generation 1) is in flight; a session replacement binds generation 2, R2 sends and succeeds (count 2, window from 0). R1's late reply, 429 `Retry-After: 1`, is dropped by generation but records a hold until t=1. t=0.5: a foreground and a manual retry are row 3: 0 sent, each result held (`heldUntil` = 1), the snapshot still `succeeded` with R2's confirmation, no window, and neither held result is a confirmation. t=2.3: the hold is past and R2 is older than 2 s, so row 7 sends (count 3); had the held triggers reset the window, 2.3 would have reused.
- **(iv) A hold that ends inside the success's window.** t=0: R sends and succeeds (window to 2.0); a dropped reply sets a hold until 1.0. In separate runs from t=0 (each run is its own, so one trigger never changes what another sees): a foreground at t=0.5 is row 3, held (`heldUntil` = 1.0), snapshot unchanged, 0 sent; at t=1.0, and in another run at t=1.5, the deadline is not ahead and R is a success within 2 s, so row 4 matches before row 7: the foreground reuses R (`shared` reused, not held), 0 sent. At 2.001 it sends (row 7).
- **(v) A 1 s hold, a foreground at 0.5, 0.999, 1.0 or 1.5, each its own run.** At t=0 a round sends (count 1) and gets 429 `Retry-After: 1`. At 0.5 and 0.999 a foreground is row 3 (count 1). At 1.0 and at 1.5, which is within 2 s of that round, the `rateLimited` round is never reused: row 7 sends (count 2).
- **(vi) X to Y.** R1 (generation 1, account A, server X) is in flight; the switch to Y is confirmed (U), X leaves the registry, and after sign-in `bind(Y)` starts generation 2 and R2. R1's reply, 429 `Retry-After: 60`, records 60 s under X's key and is dropped by generation (no `storedNow`, no unbind, R2 untouched). R2 reads Y once, compares and succeeds: Y is `supported` and offered, nothing of X is, and X stays held for 60 s.

## Portability, rollback, SDK

Nothing is written to disk or exported; no schema, event or migration. The change is additive Dart API in `stube_core` plus `ServerRegistry.fetchDiscovery`; no Rust SDK, module contract or web contract moves, and no WIT mapping applies. Rollback removes the coordinator and its wiring; stored servers are untouched.

## Open decisions (proposed, not approved)

1. **Home of the API**: a separate `DiscoveryAvailability` over a read-only fetch (proposed), against state on `ServerRegistry`, which assumes one add or switch at a time (`_accept` doc comment).
2. **Raw JSON**: read top-level members directly (proposed), against waiting for a generated `Discovery.search` from #815 task 1.3.
3. **Last known in memory only**, keyed by (origin, account). A cold launch that cannot reach the server shows `unknown`. Persisting it needs a new file and a compatibility rule.
4. **2 s coalescing window and 10 min Retry-After cap** are placeholders, and a foreground that supersedes a slow request leaves the older one running to its 15 s timeout.
5. **A response that omits `public_url`** where the stored document had one is `serverIdentityChanged` (conservative).
6. **Abandoned requests** may briefly overlap the new generation's request; "one in flight" counts the applicable one.

Risks: `followRedirects = false` is honoured by `IOClient` (mobile); a client that ignores it would still follow, so the test asserts the flag on the request a `MockClient` receives and the 3xx handling on a mock response, not the platform. The raw capability copy is bounded by the 256 KiB cap.
