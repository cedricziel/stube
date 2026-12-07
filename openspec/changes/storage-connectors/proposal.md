# Proposal

## Why

Stube will usually run on a user's NAS, next to libraries that already exist on SMB shares, NFS exports, WebDAV endpoints or local datasets. Today an "external mount" is only a host path that must be bind-mounted into the container by editing the app's compose file. That is friction for the common case and impossible for a share that lives on another machine. Users end up fighting Docker instead of pointing Stube at their media.

## What Changes

- Add a read-only **storage connector** layer: one contract, several providers (local path, SMB, NFS, WebDAV), consumed by Files, Photos and Music without knowing the protocol.
- Introduce a separate connector worker process with its own network egress; the core server never links an SMB/NFS/WebDAV client and never gains network privileges.
- Providers declare **capabilities** (ranges, ETag, change notification), so missing protocol features degrade in a defined way instead of failing.
- Normalize paths at the boundary (`SourcePath`), define one error taxonomy and a stable `SourceId` that survives rescans and renames where the protocol allows it.
- Administer sources over REST: create/test/attach/rescan/remove, with credentials sealed at rest and sources attached per household read-only.
- Migrate the existing `modules.files.external_mounts` host-path mounts onto the `local` provider with config compatibility; no user-visible change for current installs.
- **No writable remote sources.** Remote connectors are read-only by contract; Files keeps writes to managed content.
- **BREAKING (internal):** `files` external mount scanning moves from a host-path-specific scanner to the connector contract. Existing TOML keeps working through a compatibility shim.

## Capabilities

### New Capabilities

- `storage-connectors`: the read-only provider contract — capabilities, normalized paths, range reads, error taxonomy, stable identity, change feed with scan fallback — and how Files, Photos and Music consume it.
- `storage-connector-sources`: instance-level source configuration and credentials, egress policy, per-household attachment, health and scanning, and the SMB/NFS/WebDAV/local provider matrix.

### Modified Capabilities

None: no archived capability exists yet. Files' `external-mounts` requirement is extended in the new capability and the Files change is amended where it is still in flight.

## Impact

- **Core/SDK:** new `stube-sdk` storage contract (additive, contract version minor), a `stube-connectors` worker binary, new `core.storage_sources` and `core.storage_source_attachments` tables, `Sealer`-backed credentials.
- **Modules:** Files uses the `local` provider for existing mounts and any remote source; Photos and Music consume the same `ContentSource` so their ingestion is protocol-agnostic.
- **REST (core admin):** `GET/POST /api/v1/storage/sources`, `GET/PATCH/DELETE /api/v1/storage/sources/{id}`, `POST /api/v1/storage/sources/{id}/test`, `POST /api/v1/storage/sources/{id}/attach`, `DELETE /api/v1/storage/sources/{id}/attach/{household}`, `POST /api/v1/storage/sources/{id}/rescan`, `GET /api/v1/storage/sources/{id}/status`.
- **MCP:** one read-only tool, `core_storage_sources`, listing non-secret source metadata for the caller's household (parity case with the REST listing). No MCP path creates, edits, attaches or reveals credentials.
- **Deployment:** one extra container in the compose stack (`stube-connectors`) with `CAP_SYS_ADMIN`/`CAP_DAC_READ_SEARCH` only for the kernel CIFS/NFS mounts, and no host port. The `stube` server stays `cap_drop: ALL` and read-only.
- **UI:** Admin → Storage gains a Sources section; Files' mount attach flow uses a source instead of only a configured host path.
- **Standards:** SMB 3.1.1 (MS-SMB2), NFSv4.1 (RFC 8881), WebDAV (RFC 4918) with byte ranges (RFC 9110), RFC 9457 problem details, CloudEvents for change notifications, UUIDv7 identifiers.
- **Non-goals:** writable remote filesystems, per-Stube-user SMB/ACL impersonation, rclone or cloud-drive OAuth connectors, SMB1, iSCSI/block devices, and any protocol-specific type leaking into the SDK.
