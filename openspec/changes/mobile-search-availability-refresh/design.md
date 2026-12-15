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

**Registry fetch (group 1).** `Future<DiscoveryFetch> ServerRegistry.fetchDiscovery(Server stored)`, a separate path that fails closed:

- It builds `http.Request('GET', url)..followRedirects = false`, sends it with `_http.send` and reads the body with the existing 15 s and 256 KiB bounds. It sends only `accept: application/json`.
- It never calls `add`, `confirmSwitch`, `_accept` or `_storage.save`, never mutates `_servers`, and never requests `openid-configuration`.
- A sealed result: `DiscoveryFetched(capabilities)` (the non-reserved top-level JSON objects, as an unmodifiable deep copy) or `DiscoveryFetchFailed(reason, retryAt)`.

**Coordinator (group 2).** `DiscoveryAvailability`, pure Dart, in a new file:

```dart
enum DiscoveryTrigger { launch, foreground, accountChange, confirmedSwitch, sessionReplacement, manualRetry }
final class DiscoveryIdentity { Uri origin; String accountKey; } // value equality, origin by the comparison rule below
Future<DiscoveryResult> bind(DiscoveryIdentity identity, {required DiscoveryTrigger trigger}); // launch, accountChange, confirmedSwitch, sessionReplacement
Future<DiscoveryResult> refresh(DiscoveryTrigger trigger); // foreground, manualRetry
void unbind({required DiscoveryUnbind reason}); // signOut, confirmedSwitch: nothing is offered until a new identity is bound
void forgetAccount(String accountKey); // on sign-out
DiscoverySnapshot get snapshot; Stream<DiscoverySnapshot> get snapshots;
```

**Generation ownership.** The coordinator alone issues the `generation` (an opaque, increasing int), increments it on every `bind` (each is an identity trigger, even for an equal identity, such as a session replacement), and is the only code that compares it. The app never supplies or compares one: it passes an identity and a trigger and reads `snapshot.generation` and `DiscoveryResult.generation` as opaque values.

`DiscoveryResult` is `{snapshot, generation, discarded}`; a discarded result belongs to a superseded generation and the caller must not act on it. A `DiscoverySnapshot` has `identity`, `generation`, `status` (`idle`, `pending`, `succeeded`, `failed`), `failure`, `retryAt`, `confirmation` (non-null only while `succeeded`; identity and generation) and `capability(name)`.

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

Coalescing, the only debounce, measured on the injected clock from the start of the generation's latest round: a `foreground` no more than 2 s after it joins that round (in flight) or takes its result (finished). A `foreground` later than 2 s **supersedes** it: even if the earlier request is still in flight (a slow server), a new round sends its own request, and the earlier reply, arriving late, is discarded with no state change and no `lastKnown` write (its `Retry-After` is still recorded). The window absorbs duplicate lifecycle events; a result older than it is never reused as a confirmation. A pending status always has a request in flight; if Retry-After forbids the request the round ends `failed` at once.

## Unbinding

Sign-out and a confirmed server switch call `unbind`. The snapshot becomes `idle` with no identity: every capability is `unknown` with `lastKnown` `unknown`, so nothing is offered and nothing is sent, the in-flight request is abandoned and its reply discarded. It stays unbound until the app binds a new identity, which for a confirmed switch is the account that signs in to the new origin (an account of the new origin that was already signed in binds at once). Only that `bind` starts a generation and a round. The previous account's and origin's `lastKnown` stays keyed to its own (origin, account) and is unreadable while unbound, because reads come from the bound identity; `forgetAccount` drops an account's entries on sign-out.

## In flight, Retry-After and terminal states

- At most one applicable request is in flight per origin. A new generation sends its own request (its answer must postdate its bind) and abandons the older one, whose reply is dropped on arrival; an abandoned request ends within the 15 s timeout.
- Retry-After is kept **per normalized origin, in memory**, from 429 or 503 (delay-seconds or HTTP-date, capped at 10 minutes), in a map that outlives account, session and generation changes, so a switch cannot bypass it. Until it passes, every trigger, `manualRetry` included, sends nothing and ends `failed(rateLimited, retryAt)` at once. It is recorded from any reply for that origin, including a discarded one, because it paces requests and carries no identity data. A missing or unparsable header sets no deadline.
- Terminal states of a round: `succeeded`; `failed(reason)`; or superseded, which is never shown, since the generation is gone and its reply discarded. Nothing retries on its own inside a generation (no timer, no backoff loop), `unexpectedStatus` included. Automatic rounds are exactly the identity triggers and `foreground`, each a new round; every failure, `serverIdentityChanged` included, can be retried by `manualRetry` and re-evaluated by the next automatic round.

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

#815 keeps its text until its own PR; to use this change it needs, in its own PR:

1. Design B5 (`design.md:72`), its table row and the group 6 gate (`tasks.md` :53 `TODO-REQUIRES` and :55) cite `mobile-search-availability-refresh` and become `Requires: mobile-search-availability-refresh groups 1–3`.
2. Group 6 adopts the names `DiscoveryAvailability`, `DiscoveryIdentity(origin, accountKey)`, the `DiscoveryTrigger` values, `DiscoveryResult.discarded` and `generation`, and `CapabilityAvailability.offered` and `confirmed`; its `refresh_status_is_observable_and_confirmation_is_bound_to_identity_and_cycle` maps to the group 2 confirmation tests.
3. Its gate test names already match this change's tasks (see the mapping table in tasks.md). `confirmed_switch_binds_the_new_server_and_fetches_again` keeps its name but, per "Unbinding", names the bind after sign-in on the new origin, not the switch itself. Its spec's "each identity change" means `accountChange`, `confirmedSwitch` and `sessionReplacement`, and the six triggers are authoritative. "Session replacement or reauthentication" stays one trigger.
4. It drops "the existing `ServerSwitchRequired` prompt is the only way on" (design row at :95 and the spec scenario "Refresh that would change the server or OpenID link", `spec.md:330`): a refresh only fails, never prompts, mutates or switches.
5. A foreground return never reuses an old result: Search is `supported` only from that foreground's own round, with at most 2 s of coalescing.
6. "Stored value" means the in-memory last known value per (origin, account); it is lost on restart.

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
