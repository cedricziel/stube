# Design

## Context

The public share page is specified but absent. Link redemption currently always
grants read scope. Unfiltered link listing is reserved for managers.

## Goals / Non-Goals

Collect files without granting normal write or read scope. Keep viewer browsing
and member roles independent. No new identity or storage system. Add ScopeLevel::Submit to the non-exhaustive
Rust route enum (contract 1.15, additive). This maps to an enum case in WIT.
No ModuleCtx or web contract change.

## Decisions

1. Allow a link-only relation implying submit. Files defines submit as
   edit OR uploader. An account can only satisfy this through edit. Issuance
   checks both share and submit, so a manager with only share cannot issue. Use one scope calculation in
   issuance and live verification. Keep normal share validation for all other
   relations. Limit gateway access to an explicitly submit-scoped module route.
2. Use core.share_links and existing tuples, expiry, revocation and idempotency.
   Filter by authenticated creator before pagination and bind cursors to that
   filter. Keep object resolution and authorization.
   A creator may revoke their own request by id even after losing share.
   This gives them no visibility into a folder they can no longer read. Never list secrets.
3. Check live submit permission before accepting bytes and again under the
   household write lock before committing. Use managed folders, normal Files
   name validation, automatic conflict renaming, locks, blob receipts, quota,
   m_files.nodes and the existing file-created event. Consume no events.
   No migrations. Ordinary files remain exportable in their original format.
4. Keep secrets in the fragment and page memory, clear the fragment, omit cookies
   and use no-referrer. Provide a focused guest form without loading a desktop.
   Treat token-bearing and binary routes as documented parity exemptions.
   Share the creator list service across REST and MCP. Revocation keeps the
   existing REST authorization until the host supports confirmed mutations.
5. The submission route alone takes 100 MiB, streamed (decision 7). Redemption returns
   a relative submission URL only for submit credentials. A module offering
   submit links handles POST /api/{module}/v1/submissions/{id}. The shell
   rejects redirects and destinations outside this route family.

6. A guest has no account quota, so m_files.link_budgets counts what each link
   received (500 files, 500 MiB, 60 a minute; constants). Check it, the folder's
   lock and the name before the bytes are stored, and check and count again in the
   publishing transaction under the row lock. Files received before this migration
   are not counted.

7. A streamed body cannot be fingerprinted or replayed by the gateway, so Files
   recognises retries itself. m_files.link_uploads holds one row per upload on the
   way (bytes held, lease) and per file delivered under a key (key, content hash).
   Admission, growth and publication take the link's budget row lock, always
   after the folder's row where they need both; bytes arrive
   outside any transaction. A declared length is held at once, an unknown one in
   8 MiB steps. The lease is renewed while the request lives; an expired hold is
   removed at the next admission and can no longer publish. The limit over all
   links is per server process, a constant. A share link is never deleted or given
   a new password, so delivered rows go with the folder or the household; there
   are at most 500 per link.

## Risks / Trade-offs

Limit body size, apply existing rate limits and bound each link (decision 6). No caller-supplied hash, overwrite
mode or conflict details. Failed submissions may leave unreferenced bytes for
normal garbage collection. Expiry or revocation before commit must prevent publication.
