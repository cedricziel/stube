# Design

The rules live once, in `specs/mobile-discovery-refresh/spec.md`; this file records the seams, the interfaces and the open decisions. Everything is client-side Dart. Line numbers are from `fce9f9c5` and are re-checked before implementation.

## Seams read from the code (`server_registry.dart` unless noted)

- `add()` (:164) returns `ServerAdded(known.first)` with no request while stored metadata is fresh (:178-179), and yields `ServerSwitchRequired` only when `public_url` differs (:194-200). When `public_url` matches it calls `_accept` (:235-273), which fetches OpenID metadata and overwrites the stored server with whatever link and metadata arrive, silently. So `add()` can neither refresh a fresh server nor report an OIDC-only change: **the refresh must not use `add()`, `confirmSwitch()` or `_accept()`**.
- `_discovery` (:305) and `_fetchJson` (:330) fetch with `_http.get` (:337), which follows redirects, so neither the redirect nor the final URL is visible. Non-2xx other than 404/410 is "unreachable" (:347-349), 404/410 is "malformed" (:344-346); `Retry-After` is read nowhere in `stube_core`.
- `_normalized` (:409-413) lowercases scheme and host and drops path, query and userinfo. Dart's `Uri` already omits a scheme's default port: `hasPort` is false for it and `_makePort` returns null for 80 on `http` and 443 on `https` (Dart SDK 3.14.0, `lib/core/uri.dart:602-608` and :2391-2395, applied when parsing, :1911, and in the constructor, :2312), so `https://h:443` and `https://h` are equal and `_normalized` already treats them so. A stored server holds only `name`, `version`, `public_url`, `modules` and `links`; the generated `Discovery` has `mcp` but no `search` (`models.dart:1040`).
- The server flattens capabilities to the document's top level (`discovery.rs:57`; reserved `name`, `version`, `public_url`, `modules`, `links`, :16), so `search` and `mcp` are top-level objects.
- The app can already call `registry.add` outside the refresh: only the person's "Try again" on a refused launch does (`app_root.dart:2009` sets `refresh`, `_run` :478 calls `_refresh`, which calls `registry.add` at :631), plus the address screen (`server_connect_screen.dart:104`) and the confirmed switch (`confirmSwitch`, `app_root.dart:719`, `server_connect_screen.dart:153`). A plain launch calls only `registry.load()` (:402). `add()` skips the request while metadata is fresh and otherwise runs `_accept`, which can rewrite stored metadata. This is existing behavior that this change neither relies on nor alters. A refresh reads the stored server when its reply arrives (not a copy from the round's start), so such a write only moves the baseline, and it is never a confirmation: only a round's own success confirms.
- `AccountSession.server` is a snapshot from sign-in; the refresh result is separate and never written into it. `OwnerAlbumContentsClient` (`owner_album_contents_client.dart:154-176`) is the pattern for "a result applies only to its own session".

## Interfaces (proposed, unapproved; names may change in review)

**Registry fetch (group 1).** `Future<DiscoveryFetch> ServerRegistry.fetchDiscovery(Uri key, {required bool Function() isCurrent, required Server? Function() storedNow})` is the one authoritative path: it does the request and the comparison, so the coordinator never sees the response's identity fields. `key` is the round's normalized stored origin. `storedNow` is **the one lookup** (production: the coordinator's lookup over `registry.servers`, `server_registry.dart:144`; a test returns null or a rewritten server); `isCurrent` is the coordinator's generation and request guard.

- Before sending, it calls `storedNow()`: null sends nothing and returns `failed(storedServerChanged)`. It builds `http.Request('GET', url)..followRedirects = false` for that server's origin, sends it with `_http.send` under the existing 15 s and 256 KiB bounds, with `accept: application/json` only.
- On the reply it reads `Retry-After` first, then calls `isCurrent()`. If false it returns `DiscoveryFetchSuperseded(retryAt)` and **never calls `storedNow`**. Otherwise it calls `storedNow()` once and compares the response's `public_url` and `openid-configuration` link with that one `Server` (`Server.origin`, `server.dart:43`; `ServerInfo.publicUrl`, `server_info.dart:49`; `ServerInfo.links`, :55).
- It never calls `add`, `confirmSwitch`, `_accept` or `_storage.save`, never mutates `_servers`, and never requests `openid-configuration`.
- A sealed result: `DiscoveryFetched(capabilities)` (non-reserved top-level JSON objects, an unmodifiable deep copy), `DiscoveryFetchFailed(reason, retryAt)` (reasons include `serverIdentityChanged` and `storedServerChanged`) or `DiscoveryFetchSuperseded(retryAt)`.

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

`DiscoveryResult` is `{snapshot, generation, discarded, discardReason, shared}` (reasons `superseded`, `identityChanged`, `unbound`, `storedServerChanged`; `shared` is `joined` or `reused` when the caller got another trigger's round). A discarded result never carries the round's own outcome: its `snapshot` is the coordinator's current one, and the caller must not act on it. A `DiscoverySnapshot` has `identity`, `generation`, `status` (`idle`, `pending`, `succeeded`, `failed`), `failure`, `retryAt`, `confirmation` (non-null only while `succeeded`; identity and generation) and `capability(name)`.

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

## The six triggers and debounce

Every trigger runs one round: fetch the active server, reach `succeeded` or `failed`, confirm for the bound identity and generation, and send nothing for another identity.

| Trigger | Entry | New generation | Never debounced | Notes |
| --- | --- | --- | --- | --- |
| `launch` | `bind` after the first restore | yes | yes | no identity bound (signed out) means no refresh |
| `foreground` | `refresh` | no | no | always a fresh round: it unconfirms (`unknown`, last known shown) and `supported` returns only from its own success; coalesces or supersedes as below |
| `accountChange` | `bind`, another `accountKey` | yes | yes | old state and confirmation are gone before the fetch |
| `confirmedSwitch` | `unbind`, then `bind` once an account of the new origin is active | yes, at the bind | yes | the switch unbinds at once (below); `confirmSwitch`'s own fetch (:216) confirms nothing; the bound identity's round fetches again |
| `sessionReplacement` | `bind`, same identity | yes | yes | covers reauthentication, which also replaces the session |
| `manualRetry` | `refresh` | no | yes | joins an in-flight round; honours Retry-After |

Coalescing, the only debounce, runs on the injected clock from the start of the latest round **that sent a request**: a `foreground` at most 2 s (inclusive) after it joins it (in flight) or takes its finished result; one later supersedes it. A superseded request may still be in flight (a slow server): a new round sends its own request, and the earlier reply is dropped with no state and no `lastKnown` write. Callers that had joined the superseded round are **completed as superseded** at that moment (`discarded`, `superseded`), never given the old or the new outcome; they read the snapshot.

- **Precedence (D1a).** A finished `failed(rateLimited)` round is never reused: only its Retry-After deadline governs. Before the deadline a trigger sends nothing and ends `failed(rateLimited)` at once; at or after it a foreground sends a fresh request even within 2 s of that round. Any other finished round is reused within 2 s, so a reused success offers only what it confirmed and a reused failure offers nothing new.
- **Held triggers (D1b).** A trigger that sent nothing (held) neither starts nor resets the window.
- **Shared results (D1c).** A joined or reused result is the shared round's result, flagged `shared`, never a fresh round of the caller. A joined round leaves the snapshot pending until it ends; a reused `succeeded` keeps its confirmation, whose round began at most 2 s before the foreground. A caller needing more reads `snapshot.confirmation`, never its future.

The window absorbs duplicate lifecycle events. A pending status always has a request in flight; if Retry-After forbids the request the round ends `failed` at once.

## Unbinding

Sign-out and a confirmed server switch call `unbind`. The snapshot becomes `idle` with no identity: every capability is `unknown` with `lastKnown` `unknown`, so nothing is offered and nothing is sent, the in-flight request is abandoned and its reply discarded. It stays unbound until the app binds a new identity, which for a confirmed switch is the account that signs in to the new origin (an account of the new origin that was already signed in binds at once). Only that `bind` starts a generation and a round: no discovery request goes out between `unbind` and the bind (other than the registry's own requests inside `confirmSwitch`), and the first refresh request is sent after it. The previous account's and origin's `lastKnown` stays keyed to its own (origin, account) and is unreadable while unbound, because reads come from the bound identity; `forgetAccount` drops an account's entries on sign-out.

## In flight, Retry-After and terminal states

- At most one applicable request is in flight per origin. A new generation sends its own request (its answer must postdate its bind) and abandons the older one; an abandoned request ends within the 15 s timeout.
- Retry-After is kept **per normalized origin, in memory**, from 429 or 503 (delay-seconds or HTTP-date, capped at 10 minutes), in a map that outlives account, session and generation changes, so a switch cannot bypass it. A missing or unparsable header sets no deadline.
- **Order on a reply (D3, D4).** (1) Record any Retry-After under the **round's key**, the normalized stored origin read before the request, whatever follows (superseded, identity changed, unbound or `storedServerChanged` replies included: it paces requests and carries no identity data). (2) Drop a superseded generation or request: no lookup, no unbind, no state, no `lastKnown`. (3) Only the current round's reply goes on: `fetchDiscovery` reads the stored server once, and the coordinator applies the result. If the server is absent or its origin no longer normalizes to the key, the reply is discarded (`storedServerChanged`): no state, no `lastKnown`, no Search, and the coordinator is `idle` and unbound, so no round stays pending without a request. Only this step may unbind.
- **After `storedServerChanged`** nothing from the old stored server is offered and the old key's `lastKnown` is never consulted for another key. `foreground` and `manualRetry` send nothing while unbound; the next `bind` (the app binds the registry's current server on launch, account selection, sign-in or session replacement) starts a fresh generation and round, subject to that origin's own Retry-After.
- Terminal states of a round: `succeeded`; `failed(reason)`; or superseded, which is never shown, since the generation is gone and its reply discarded. Nothing retries on its own inside a generation (no timer, no backoff loop), `unexpectedStatus` included; a Retry-After hold ends only when a trigger arrives after the deadline, never by a timer. Automatic rounds are exactly the identity triggers and `foreground`, each a new round; every failure, `serverIdentityChanged` included, can be retried by `manualRetry` and re-evaluated by the next automatic round.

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

## Needed in photos-online-search (not edited here)

#815 (read at origin head f5dcfe6a) already cites this change in its group 6 gate, uses these names, reads only the current round's own `supported`, drops the switch-prompt claim, uses the memory-only (origin, account) meaning and names the confirmed-switch tests. Still missing, for its own PR:

1. Its spec requirement "Search follows the active server's current capability" (`spec.md:313`) still says "each identity change": it should name `accountChange`, `confirmedSwitch` (an unbind, then a bind after sign-in) and `sessionReplacement`, with reauthentication one trigger.
2. Its foreground wording ("this foreground's refresh pending") should allow a foreground no more than 2 s after the latest round's start to join that round, and say that a later foreground supersedes a slow in-flight request.
3. Group 6 must not act on a `DiscoveryResult` with `discarded` set, which includes a joiner of a superseded round, and reads the snapshot instead; before any bind, and while unbound, it offers and sends nothing.

The `TODO-REQUIRES` line and its tests stay as #815 has them until this change is approved and landed.

## Walkthroughs

**(i) X to Y.** Round R1 (generation 1) for account A on server X is in flight. The app confirms a switch to Y: `unbind`, then, after sign-in, `bind(Y)` starts generation 2 and round R2 (in flight). X is gone from the registry. R1's reply arrives, 429 with `Retry-After: 60`. Step 1 records 60 s under X's key. Step 2 sees generation 1 is not current, so `fetchDiscovery` returns `DiscoveryFetchSuperseded` without calling `storedNow`: no lookup, no unbind, R2 untouched. R2's reply arrives, is current, reads Y once, compares and succeeds; Y is `supported` and offered. Nothing of X is offered, and X stays held for 60 s.

**(ii) A 1 s hold and a foreground at 1.5 s.** At t=0 a round sends its request (count 1) and gets 429 with `Retry-After: 1`: `failed(rateLimited, retryAt=1.0)`, nothing newly offered. A foreground at t=0.5 is held: no request (count 1), `failed(rateLimited)` at once, and no window starts. A foreground at t=1.5 finds the hold expired and the finished round `rateLimited`, which is never reused, so it sends a fresh request even though it is within 2 s of that round (count 2); the snapshot is pending (`unknown`, nothing newly offered). A 200 with the member then makes it `succeeded`, `supported` and offered. At t=0.999 instead of 1.5 it would be held, and at exactly t=1.0 it sends.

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
