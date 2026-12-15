# Design

The rules live once, in `specs/mobile-discovery-refresh/spec.md`; this file records the seams, the interfaces and the open decisions. Everything is client-side Dart. Line numbers are from `fce9f9c5` and are re-checked before implementation.

## Seams read from the code

- `ServerRegistry` (`server_registry.dart`): `_discovery(origin)` (:305) is its only discovery fetch; it goes through `_fetchJson` (:330: 15 s timeout, 256 KiB cap, no `Retry-After` handling, every non-2xx but 404/410 is "unreachable"). `_accept` (:243) is the only writer: it fetches OpenID metadata and saves. `ServerInfo` and the generated `Discovery` model keep only `name`, `version`, `public_url`, `modules` and `links`; a stored server therefore holds no capability members.
- The server flattens capabilities into the document's top level (`discovery.rs:57`, reserved names `name`, `version`, `public_url`, `modules`, `links`, :16), so `search` and `mcp` are top-level objects. The generated `Discovery` has `mcp` but no `search` (`models.dart:1040`); the refresh therefore reads the raw JSON object and does not wait for any generated member.
- `AccountSession.server` is a snapshot taken at sign-in; the refresh result is separate and never written into it.
- `OwnerAlbumContentsClient` (`owner_album_contents_client.dart:154-176`) is the existing session pattern: a captured session, an `isCurrent` predicate, and a scoped reauthentication callback. The coordinator copies the "result applies only to its own identity" rule, not the class.
- `app_root.dart` builds the registry and `_Services` (:24, :393-402) once; only the library screen observes the app lifecycle today.

## Interfaces (proposed, unapproved; names may change in review)

**Registry fetch (group 1).** `Future<DiscoveryFetch> ServerRegistry.fetchDiscovery(Server stored)`. A sealed result: `DiscoveryFetched(capabilities)`, the top-level members that are JSON objects and not reserved, as an unmodifiable deep copy; or `DiscoveryFetchFailed(reason, retryAt)`. It reads `_servers` but never writes it, never calls `_accept` or `_storage.save`, and never requests `openid-configuration`. It sends only the existing `accept` header.

**Coordinator (group 2).** `DiscoveryAvailability` (new file, pure Dart, no Flutter):

```dart
enum DiscoveryTrigger { launch, foreground, accountChange, confirmedSwitch, sessionReplacement, manualRetry }
final class DiscoveryIdentity { Uri origin; String accountKey; int sessionGeneration; /* value equality */ }
Future<DiscoveryResult> bind(DiscoveryIdentity? identity, {required DiscoveryTrigger trigger}); // identity change starts a cycle and its fetch
Future<DiscoveryResult> refresh(DiscoveryTrigger trigger); // launch, foreground, manualRetry on the bound identity
DiscoverySnapshot get snapshot; Stream<DiscoverySnapshot> get snapshots;
```

`DiscoveryResult` is `{snapshot, discarded}`: a discarded result belongs to a superseded identity or cycle and the caller must not act on it. A `DiscoverySnapshot` has `identity`, `cycle` (a counter that moves on every identity change), `status` (`idle`, `pending`, `succeeded`, `failed`), `failure`, `retryAt`, `confirmation` (non-null only while `succeeded`; it carries the identity and cycle) and `capability(name)`.

`capability(name)` returns a `CapabilityAvailability` with a `kind`, a `lastKnown` kind and the member (a read-only copy) when known:

| kind | When | Offer the capability? | Send a request that needs it? |
| --- | --- | --- | --- |
| `supported` | status `succeeded` for this cycle and the member is present | yes | yes |
| `unsupported` | `succeeded` and the member is absent | no | no |
| `unknown` | `idle` or `pending`, with no failure this cycle | only if `lastKnown` is `supported` | no |
| `failed` | the latest refresh of this cycle failed | only if `lastKnown` is `supported`; never newly | no |

`lastKnown` (`supported`, `unsupported` or `unknown`) is the last successful answer for this origin, in memory only. It never turns a state into `supported`; it only lets an app keep showing what it already showed. Two getters spell this out: `offered` (the Offer column) and `confirmed` (the Send column). A consumer that needs more than presence, such as #815's `source_types` containing `photos/asset`, reads the member and applies its own predicate to both columns.

## The six triggers

Every trigger runs one contract: trigger, fetch of the active server, terminal status, identity- and cycle-bound confirmation, and nothing sent for another identity.

| Trigger | Entry | New cycle | Debounced | Notes |
| --- | --- | --- | --- | --- |
| `launch` | `bind` after the first restore, or `refresh` | first bind | no | no identity bound (signed out, nothing restored) means no refresh |
| `foreground` | `refresh` | no | yes | a debounced one returns the existing terminal snapshot and sends nothing |
| `accountChange` | `bind` with another `accountKey` | yes | no | old results and confirmation are gone before the fetch starts |
| `confirmedSwitch` | `bind` with another `origin` | yes | no | `confirmSwitch`'s own fetch (:216) does not confirm the new identity; this cycle fetches again |
| `sessionReplacement` | `bind` with a new `sessionGeneration` | yes | no | covers reauthentication, which also replaces the session |
| `manualRetry` | `refresh` | no | no | joins an in-flight request; honours `Retry-After` |

A `bind` equal to the current identity is a no-op that returns the current result, so a rebuild cannot start a cycle. Invariant: a status of `pending` always has a request in flight, so a cycle never waits without a fetch. If `Retry-After` forbids the request, the cycle ends `failed` at once.

## In flight, coalescing and debounce

- At most one request is outstanding per origin that can be applied. `launch`, `foreground` and `manualRetry` during a request of the same cycle join its future. A new cycle always sends its own request (its answer must postdate its own bind) and abandons the older one: that reply is dropped on arrival and cannot be applied. An abandoned request ends within the 15 s timeout.
- Debounce: `launch` and `foreground` send nothing within 15 s of the last terminal result of the same cycle, success or failure, and return that result. Identity triggers and `manualRetry` are never debounced.
- Retry-After: on 429 or 503 the fetch reads `Retry-After` (delay-seconds or HTTP-date), capped at 10 minutes. Until `retryAt`, every trigger, `manualRetry` included, sends nothing and ends `failed` with the same `retryAt`, so a consumer can say when to try again. A missing or unparsable header sets no deadline.

## Identity binding and stale replies

Each fetch captures `(identity, cycle, requestId)`. On arrival it is applied only if the bound identity, the cycle and the request id all still match; otherwise it is discarded: no state change, no event, no `lastKnown` write, and its future resolves with `discarded: true`. `bind(null)` (sign-out or no account) discards the in-flight request and resets status to `idle`. Confirmation, status, failure and cycle belong to the binding and are never readable under another identity. The refresh sends no `Authorization` header and no cookies, so a token cannot leak into it. Only the document, which is identical for every caller, is shared as `lastKnown`, keyed by origin, so no value crosses servers.

## Failure handling

| Condition | Result | Stored server, links, pin | `lastKnown` | Offered when it was not before |
| --- | --- | --- | --- | --- |
| transport error, timeout | `failed(unreachable)` | unchanged | kept | never |
| non-2xx other than 429/503, non-JSON, over 256 KiB, not a Stube document | `failed(notAStubeDocument)` | unchanged | kept | never |
| 429 or 503 | `failed(rateLimited, retryAt)` | unchanged | kept | never |
| normalized `public_url` differs from the stored origin, or is missing where the stored document had one; `openid-configuration` link differs or is missing; final URL on another origin | `failed(serverIdentityChanged)` | unchanged; no metadata fetched | kept | never |
| 2xx, valid, same identity | `succeeded`, `lastKnown` replaced | unchanged | replaced | only if the member is present |

Discovery has no `issuer` field, so a refresh detects no issuer drift. After `serverIdentityChanged` the consumer routes the person to the existing `ServerSwitchRequired` prompt (`registry.add`, then `confirmSwitch`), which validates the issuer (5.2); the refresh never starts it and never changes the server itself. These are client-side outcomes, not server problems, so no RFC 9457 type is added; the HTTP statuses above are the only protocol facts used.

## Portability, rollback, SDK

Nothing is written to disk or exported; there is no schema, event or CloudEvent, so no migration. The change is additive Dart API in `stube_core` and `ServerRegistry.fetchDiscovery`; no Rust SDK, module contract or web contract moves, and no WIT mapping applies. Rollback removes the coordinator and its wiring; stored servers are untouched.

## Open decisions (proposed, not approved)

1. **Home of the API**: a separate `DiscoveryAvailability` over a read-only `ServerRegistry.fetchDiscovery` (proposed), against putting state on `ServerRegistry`, which assumes one add or switch at a time (`_accept` doc comment).
2. **Raw JSON**: read top-level members directly (proposed, works for any capability), against waiting for a generated `Discovery.search` from #815 task 1.3.
3. **Last known in memory only** (proposed). It is lost on restart, so a launch that cannot reach the server shows `unknown`, never `supported`. Persisting it needs a new file and a stored-server compatibility rule; it would also make #815's "stored value" literal.
4. **Debounce 15 s and Retry-After cap 10 min** are placeholders. A debounced foreground can reuse a result up to 15 s old.
5. **A response that omits `public_url` where the stored document had one** counts as failed (proposed, conservative). Servers that never had one stay accepted.
6. **Abandoned requests** may briefly run beside the new cycle's request; "one in flight" counts only the applicable one.

Risks: `package:http` clients only *may* return a `BaseResponseWithUrl` (http 1.7.0, `base_response.dart:92`); where one does not, the redirect check degrades to the `public_url` check. The raw capability copy is bounded by the 256 KiB cap.
