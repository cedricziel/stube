# Proposal

## Why

A signed-in app never learns that its server gained a capability. `/.well-known/stube` is fetched only by `ServerRegistry._discovery` (`server_registry.dart:305`), reached from `add()` (:164, call at :181) and `confirmSwitch()` (:209, call at :216). `load()` (:150) reads the stored value and fetches nothing, and `app_root.dart:402` calls only `load()` at launch. After a server upgrade that adds a discovery member, the app keeps its old view until the person adds the server again.

The Photos online search change (`photos-online-search`, #815, unapproved) needs this for its group 6: its Search action must follow the active server's current `search` capability without a new sign-in. Its design (B5) and its group 6 gate propose the missing refresh as a mobile-apps amendment owned by the group 5 server-registry lane and edit neither mobile-apps nor the registry. This change is that amendment. It is generic: it refreshes any top-level discovery capability member and tells the app whether a member is present, absent, not yet known or could not be checked. It knows nothing about Photos or `search.source_types`.

## What Changes

- **Registry fetch** (`stube_core`): a read-only fetch of the active server's discovery document that returns its capability members or a typed failure. It writes nothing: no stored server, `public_url`, link, OIDC pin or metadata changes, and no OpenID metadata is fetched. A response that names another normalized `public_url` or `openid-configuration` link, or that arrives from another origin, is a failure.
- **`DiscoveryAvailability`** (`stube_core`, pure Dart): a coordinator bound to one active identity (origin, account key, session generation). It runs the refresh on six triggers, keeps one request in flight, debounces automatic triggers, discards any reply whose identity or cycle is no longer current, honours `Retry-After`, and exposes a snapshot per capability: `supported`, `unsupported`, `unknown` or `failed`, with the last known value, a failure reason and a retry time.
- **Photos app wiring** (`clients/apps/photos`): bind the coordinator at launch, foreground, account selection, confirmed switch, session replacement or reauthentication, and the retry a consumer calls. No new screen.
- Add no route, MCP tool, migration, event or persisted file, and no change to `ServerInfo`, `Server`, the generated client or the server.

REST endpoints and MCP tools: this change adds none. It reads the existing public `GET /.well-known/stube`, with no credentials.

## Standards

- RFC 9110 §10.2.3 (`Retry-After`, delay-seconds or HTTP-date) and RFC 8615 (well-known URIs, as `/.well-known/stube` already is). The document is the same for every caller (core-foundation D12), which is why a refresh needs no token.
- OpenID Connect Discovery 1.0 and RFC 8414 are unchanged and not used by a refresh: issuer validation stays in the confirmed `add` and `confirmSwitch` path (mobile-apps 5.1, 5.2).

## Non-Goals

- Interpreting any capability. `source_types`, `search`, `mcp` and the rest are read by their consumers; #815's task 1.3 (`search.source_types`) is a proposed, unapproved input and not a dependency.
- Refreshing OpenID metadata, `links`, `public_url` or the module list, or changing the stored server in any way. Only the confirmed switch (5.2) may do that.
- Persisting the last known value, background or periodic polling, push, and refreshing inactive servers.
- Any search, Library or Photos behavior; those stay with #815 and photos-online-library.
- Editing `mobile-apps`, `photos-online-search` (#815), `search-ranked-refill` (#817) or any shipped task.

## Relationship to existing changes

mobile-apps 5.1 and 5.2 (both ticked) stay as written; this change adds beside them and edits no mobile-apps file. #815 reads the snapshot for its Search action and gates its group 6 on this change; it is not edited here, and it must adopt this change's trigger names and `DiscoveryIdentity` in its own PR. Wording reconciled: #815's spec says refresh happens on "launch, foreground, each identity change and manual retry", while its design and tasks gate list six triggers (launch, foreground, account change, confirmed server switch, session replacement or reauthentication, manual Retry). The six are authoritative; "session replacement or reauthentication" is one trigger because both replace the session generation, and "each identity change" in the spec means the middle three.

## Spec amendments

None to shipped tasks. This change adds the capability `mobile-discovery-refresh`; implementation PRs list their amendments under "Spec amendments" if reality disagrees. Open decisions in design.md are proposed and **not approved**.

## Capabilities

### New Capabilities

- `mobile-discovery-refresh`: read-only refresh of the active server's discovery capabilities, six triggers, availability states, identity-bound results and failure handling.

### Modified Capabilities

None (mobile-auth is not yet a main spec).

## Impact

- Client-only: `clients/packages/stube_core` (additive public API) and `clients/apps/photos` wiring. Core crates, modules and the server are untouched; the core-addition rule does not apply.
- Commit scopes: `sdk` for groups 1-2, `app-photos` for group 3, `ui` for the skill update in group 4, `openspec` for this proposal.
- No visible change: availability is an internal flag, so no screenshot or guide changes are needed. The `ServerSwitchRequired` prompt that a changed server identity leads to already ships (mobile-apps 35.4); search copy is #815's.
