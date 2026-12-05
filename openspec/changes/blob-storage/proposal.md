# Proposal: blob-storage

## Why

Files and Photos both store large binary content, and Photos derives more (thumbnails, previews) in background jobs. If each module stored bytes its own way, every module would re-solve dedup, quotas, resumable uploads, integrity and garbage collection, and household isolation would depend on each module getting it right. This change gives the core one content-addressed blob store with resumable uploads, so modules keep only metadata and references.

## What Changes

- New core crate `stube-blobs` implementing the `Blobs` trait declared in `stube-core`; `ModuleCtx` gains `blobs()`.
- Blobs are addressed by BLAKE3 (hex) and deduplicated per household only. They are stored as raw bytes via `object_store` (local filesystem or S3-compatible), which the instance admin configures in `stube.toml`.
- On-disk layout `v1/<household_id>/<aa>/<bb>/<blake3>`, with a per-household `manifest.jsonl` that maps each blob to its owners and path hints. An admin can recover files without Stube.
- Modules attach blobs to their objects with `reference(blob, owner, grant)` and detach them with `release`. A grant is the caller's claim from an upload, `view` on an object that already references the blob, or a receipt from a server-side `put`. This closes the guess-the-hash oracle. Unreferenced blobs are garbage collected after a grace period.
- Resumable uploads follow draft-ietf-httpbis-resumable-upload-16: creation, offset retrieval, append, cancellation, expiry and `Upload-Limit`. Digests are verified with `Repr-Digest`/`Content-Digest` (RFC 9530, sha-256) and `Stube-Blake3`.
- A "check before upload" endpoint reports a hash as present only when the caller's own account already references or claims it. Nothing about other members' content is revealed, and each account is charged for every blob it holds, so dedup leaves no trace in a member's own usage.
- Range and conditional reads (RFC 9110), streaming with backpressure, periodic integrity scrubbing, and self-healing when a corrupt blob is uploaded again.
- Storage quotas per household (set by the instance admin) and per account within a household (set by household owners and admins). Exceeding a quota returns 507; exceeding the size limit returns 413.
- Background jobs for GC, upload expiry, scrubbing and manifest writing. Event subscribers purge a deleted household's blobs and move a departed member's charged usage to the household owner.

## Capabilities

### New Capabilities

- `blob-store`: content addressing, household isolation, on-disk layout and manifest, backends, authorized reads with ranges, check before upload, claims, references, garbage collection, scrubbing, quotas and usage.
- `resumable-uploads`: the IETF resumable upload protocol for creating blobs, including digests, limits, expiry and quota reservation.

### Modified Capabilities

None.

## Placement

This change belongs in the core. Files (file content) and Photos (originals, thumbnails, previews) both need it. It also serves the cross-cutting concerns of quotas, household isolation and data portability.

## Dependencies

This is change 7 in the implementation order. It depends on 1 `core-foundation`, 2 `api-gateway`, 3 `identity`, 4 `authorization`, 5 `jobs-and-events` (GC, expiry, scrub, manifest and purge jobs; event subscribers) and 6 `mcp-host` (the `core_storage_usage` tool). Change 8 `search-and-activity` may consume its events.

## REST endpoints and MCP surface

| Method      | Path                                                    | Purpose                                                       |
| ----------- | ------------------------------------------------------- | ------------------------------------------------------------- |
| OPTIONS     | `/api/v1/uploads`                                       | Advertise `Upload-Limit`                                      |
| POST        | `/api/v1/uploads`                                       | Create an upload, optionally with all of its content          |
| HEAD        | `/api/v1/uploads/{upload_id}`                           | Retrieve the offset                                           |
| PATCH       | `/api/v1/uploads/{upload_id}`                           | Append (`application/partial-upload`)                         |
| DELETE      | `/api/v1/uploads/{upload_id}`                           | Cancel                                                        |
| POST        | `/api/v1/blobs/check`                                   | Check before upload (batch)                                   |
| GET, HEAD   | `/api/v1/blobs/{blake3}?via=<owner global id>`          | Read a blob, with range and conditional support               |
| GET         | `/api/v1/storage/usage`                                 | The caller's account and household usage and limits           |
| GET         | `/api/v1/storage/quotas`                                | Per-account quotas (household owner/admin)                    |
| PUT, DELETE | `/api/v1/storage/quotas/accounts/{account_id}`          | Set or clear an account quota (household owner/admin)         |
| PUT, DELETE | `/api/v1/admin/households/{household_id}/quota` | Set or clear a household quota (instance admin, `instance:admin`, step-up) |

MCP adds one tool, `core_storage_usage` (read-only), which returns the same document as `GET /api/v1/storage/usage`. No MCP tools or resources carry blob content or uploads: binary content does not fit JSON-RPC, and modules expose content through their own MCP resources (for example `stube:files:file:…`), which read via `Blobs::read`.

## Standards

- draft-ietf-httpbis-resumable-upload-16, 23 November 2026, interop version 11 (`Upload-Offset`, `Upload-Complete`, `Upload-Length`, `Upload-Limit`, `application/partial-upload`).
- RFC 9530 Digest Fields (`Repr-Digest`, `Content-Digest`, `Want-Repr-Digest`), sha-256.
- RFC 9110 range requests, conditional requests and status 507/413/416.
- RFC 9457 problem details, draft-ietf-httpapi-idempotency-key-header (via api-gateway).
- BLAKE3, which has no IETF standard. It is chosen by the contract for speed and tree hashing and is carried in the vendor header `Stube-Blake3`.

## Non-goals

- Encryption at rest by Stube. v1 relies on disk or volume encryption, or on the S3 bucket's server-side encryption.
- Cross-household dedup, and dedup across instances.
- Multiple backends per instance, or migrating blobs between backends at runtime.
- Redundancy or repair beyond re-upload (no erasure coding or replicas). Backups are the admin's job.
- The 104 (Upload Resumption Supported) interim response in v1 (see design.md).
- The tus 1.0 protocol, WebDAV, S3-API emulation and Nextcloud chunked-upload compatibility. These belong in separate adapter modules if ever needed.
- Thumbnail or derivative generation (Photos module).

## Impact

- New crate `server/crates/stube-blobs`. New items in `stube-core` (`Blobs`, `BlobHash`, `BlobMeta`, `ByteRange`, `BlobError`, `ModuleCtx::blobs`).
- New tables in schema `core`: `blobs`, `blob_refs`, `blob_claims`, `blob_charges`, `uploads`, `storage_quotas`, `storage_usage`. Event subscribers for `household.deleted`, `membership.removed` and `module.purged`. Export ZIPs (R56) are stored as ordinary blobs.
- New `[blobs]` section in `stube.toml`. New dependencies: `object_store` (features `aws`), `blake3`, `sha2`.
- The OpenAPI document gains the endpoints above. The Dart client is regenerated and `stube_core` (Dart) gains a resumable upload client.
