# Design

## Context

The public share page is specified but absent. Link redemption currently always
grants read scope. Unfiltered link listing is reserved for managers.

## Goals / Non-Goals

Collect files without granting normal write or read scope. Keep viewer browsing
and member roles independent. No new identity, storage system or SDK contract.

## Decisions

1. Allow a link-only relation implying submit. Use one scope calculation in
   issuance and live verification. Keep normal share validation for all other
   relations. Limit gateway access to an explicitly submit-scoped module route.
2. Use core.share_links and existing tuples, expiry, revocation and idempotency.
   Filter by authenticated creator before pagination and bind cursors to that
   filter. Keep object resolution and authorization. Never list secrets.
3. Check live submit permission before accepting bytes and again under the
   household write lock before committing. Use managed folders, normal Files
   name validation, automatic conflict renaming, locks, blob receipts, quota,
   m_files.nodes and the existing file-created event. Consume no events.
   No migrations. Ordinary files remain exportable in their original format.
4. Keep secrets in the fragment and page memory, clear the fragment, omit cookies
   and use no-referrer. Provide a focused guest form without loading a desktop.
   Treat token-bearing and binary routes as documented parity exemptions.
   Owner list and revoke must share authorization across REST and MCP.

## Risks / Trade-offs

Limit body size and apply existing rate limits. No caller-supplied hash, overwrite
mode or conflict details. Failed submissions may leave unreferenced bytes for
normal garbage collection. Expiry or revocation before commit must prevent publication.
