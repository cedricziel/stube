## Context

See proposal.md for the motivation and specs/blob-reference-transfer/spec.md for the behavior contract. The SDK currently exposes a scoped reference operation that accepts a put receipt; it cannot prove that a source object already owns a reference. Blob references and quota charges are household-scoped in `core.blob_refs` and `core.storage_usage`.

## Goals / Non-Goals

**Goals:**

- Keep the operation expressible in both the Rust SDK and WIT contract.
- Restrict it to same-module source and target IDs and a host-minted job or event scope for the transaction household.
- Reuse existing reference locking and attachment logic so retries remain idempotent and content bytes remain untouched.

**Non-Goals:**

- Adding a new user-facing endpoint, database schema, migration, or event.
- Allowing modules to transfer references across module or household boundaries.
- Changing the module's own authorization policy for its objects.

## Decisions

- Add one additive `Blobs` method that receives the hash, source ID, target ID, transaction scope, and recovery hint. A put receipt is not a suitable source proof because it records only that content was ingested, not that a persisted source object still references it.
- Validate both owner IDs against the calling module at the host handle, then require the transaction scope to be a job or event scope for the transaction household. Query the source reference in that same household transaction before attaching the target reference.
- Lock the blob row before checking the source and use the existing attachment helper with no account payer. This preserves current GC ordering, household charging, hint cleanup, and idempotent uniqueness behavior without involving the object-store backend.
- Bump the WIT package and Rust module contract from 1.2.0 to 1.3.0. The signature is additive and keeps the existing 1.x compatibility range.

## Risks / Trade-offs

- A module can transfer any source reference within its own namespace when running under a job or event scope → the module already owns those objects and their ACL rules; the API verifies existence, same-module ownership, and household scope, while the module remains responsible for authorization before scheduling the work.
- A release racing with transfer could otherwise leave a dangling or missing target reference → lock the blob row before checking and attaching, using the existing release/GC ordering.

## Migration Plan

No database migration is needed. Deploy the host and additive SDK together; existing modules continue using the 1.2 API. Roll back by reverting the SDK/host additions; there is no persisted format change.
