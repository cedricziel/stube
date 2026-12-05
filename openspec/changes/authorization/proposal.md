# Proposal

## Why

The contract says every REST handler and MCP tool calls `check` and that there is no other path to data, but no `Authz` exists yet. Files needs folder inheritance and sharing, Photos needs album sharing and share links, and both need the same household roles. Without one relationship engine each module would invent its own ACLs, and sharing, revocation and "who can see this" would differ per module.

## What Changes

- New core crate `stube-authz` implementing the `Authz` trait (consuming the `LinkTokenIssuer` trait that identity implements, and implementing the `LinkLookup` trait identity's verifier calls) that this change adds to `stube-sdk`: Zanzibar-style relationship tuples in Postgres, written in the caller's transaction, under row-level security.
- New contribution type `AuthzTypeDef`: modules declare object types, relations and permissions as plain data (a Rust builder produces it; it maps 1:1 to WIT records). Rewrites: direct relation, union, computed userset, tuple-to-userset, and household permission terms. The server validates every declaration at startup.
- Built-in types: `core/household` (roles `owner`/`admin`/`member`/`guest` resolved virtually from identity's `core.memberships`, not mirrored as tuples; permissions `view`, `edit`, `manage`, `own` and the `manage_*`/`view_*` set other changes check), `core/group` (`member` with nested groups, `manager`), `core/account` and `core/link` (subject-only).
- `check`, `check_batch`, `access`, `list_objects` (sealed cursors), `list_subjects`, `write`, `remove_object`, `acl_epoch`; depth limit 32, cycle-safe evaluation, optional tuple expiry.
- Consistency: read-your-writes inside the request's transaction; a shared in-process cache keyed by a per-household revision so a committed revocation is never served stale.
- Not-found-vs-forbidden helper so every handler applies the contract's no-existence-leak rule the same way.
- Sharing: share an object with an account, a group or the whole household with a module-declared role; share links for people without accounts (hashed bearer token carried in the URL fragment, mandatory expiry, optional password with attempt limits, redeemed for a 10-minute link-bound access token signed by identity); revocation; an append-only audit log of permission changes.
- Groups: this change owns household groups (`core.groups`, members and nested groups as tuples) and their REST API.
- Per-household module enablement: tuples of disabled modules are kept and evaluated, but core endpoints treat their objects as not found.
- CloudEvents for share, link and group changes, household- and module-purge subscribers and a daily prune job (audit retention from `[authz] audit_retention_days`, default 365), landing once `jobs-and-events` is merged.
- Published performance target with a measuring test: p99 `check` at folder depth 20 on a defined 1M-tuple dataset.

Placement: core. Files (folders, files) and Photos (albums, photos) both need inheritance, sharing and share links; it also serves the cross-cutting rule that REST, MCP and SSE filter through one check.

REST endpoints added (all under `/api/v1`): `POST /authz/check` (explain mode for household admins), `GET /authz/audit`, `POST|GET /shares`, `DELETE /shares/{id}`, `POST|GET /share-links`, `DELETE /share-links/{id}`, `POST /share-links/redeem`, `POST|GET /groups`, `GET|PATCH|DELETE /groups/{id}`, `PUT|DELETE /groups/{id}/members/{member_id}`.

MCP tools added: `core_authz_check`, `core_list_shares` (read-only); `core_share`, `core_unshare`, `core_revoke_share_link` (destructive, confirmed). No MCP resources. Creating a share link is REST-only: the link token is an anonymous bearer that makes data reachable outside the household, and confirmation cannot stop a malicious MCP client from taking it (R43, the same carve-out core-foundation uses for exports and module toggling).

Dependencies (implementation order): core-foundation (1), api-gateway (2), identity (3); this change is 4. Its event group requires jobs-and-events (5) and its MCP group requires mcp-host (6).

Standards: the model follows Google's Zanzibar paper (USENIX ATC 2019) and the OpenFGA/SpiceDB modelling vocabulary; there is no IETF/W3C standard for relationship-based access control. Errors use RFC 9457; mutations honour draft-ietf-httpapi-idempotency-key-header; share-link tokens follow RFC 6750 bearer semantics; passwords are hashed with Argon2id (RFC 9106).

## Non-goals

- Intersection and exclusion rewrites, caveats/ABAC conditions, cross-household or cross-instance sharing (OCM).
- A policy language file format (no `.fga`/`.zed` DSL); declarations are data built in Rust.
- An external authz service (SpiceDB/OpenFGA) or a Zookie-style consistency token API.
- Mirroring household memberships into tuples.
- Any compatibility layer (no OCS share API, no WebDAV ACL, no Nextcloud share types).
- Share-link landing pages or any UI.

## Capabilities

### New Capabilities

- `relationship-model`: tuple storage and isolation, type/relation/permission declarations and their validation, built-in core types, tuple writes, expiry and the audit log.
- `permission-checks`: evaluation semantics, depth and cycle handling, consistency and caching guarantees, `check`/`list_objects`/`list_subjects`, the not-found-vs-forbidden rule, the check/explain endpoint and the performance target.
- `sharing`: shares with accounts, groups and the household, roles, share links and redemption, revocation, groups, and their REST and MCP surfaces.

### Modified Capabilities

None.

## Impact

- `server/crates/stube-sdk`: `Authz` and `LinkTokenIssuer` traits, `ObjectRef`, `SubjectRef`, the `AuthzTypeDef` contribution type and builder, `ModuleCtx::authz()` behind the `authz` capability.
- New `server/crates/stube-authz`: engine, Postgres store, cache, sharing service, routes, migrations in schema `core`; deps `moka`, `argon2`, `sha2`, `rand`.
- `server/crates/stube`: wires `stube-authz` into `ModuleCtx` and `CoreModule`, and hands it identity's `LinkTokenIssuer`.
- Forward-only migrations add `core.authz_tuples`, `core.authz_revisions`, `core.authz_type_revisions`, `core.share_links`, `core.authz_audit`, `core.groups` and triggers on identity's memberships table.
- OpenAPI document grows; the Dart client is regenerated.
- CI gains an `authz-perf` job.
