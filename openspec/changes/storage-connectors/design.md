# Design

## Context

Files already has read-only external mounts, but they are a single implemention: a host path bind-mounted into the container and scanned by the Files module (`modules.files.external_mounts`, `files` change group 25/26/27). The mount contract is already read-only, and Photos and Music are designed to consume Files' `ContentSource` rather than touch the filesystem themselves.

Two constraints shape this design. The server container is deliberately unprivileged (`cap_drop: ALL`, read-only root, uid 10001) and must stay that way. The ML worker already establishes the pattern of a separate process with its own privileges and network policy. See `proposal.md` for why this is needed now.

## Goals / Non-Goals

**Goals:**

- One contract for local, SMB, NFS and WebDAV sources, with module-visible behaviour identical.
- Keep the server process free of protocol client libraries and network egress.
- Make remote sources read-only, per-household and observable.
- Keep existing `external_mounts` installations working unchanged.

**Non-Goals:**

- Writable remote sources, POSIX semantics over SMB/WebDAV, per-user protocol ACL impersonation.
- A generic cloud-drive connector, rclone, iSCSI.
- Changing how Files stores managed content or how Photos/Music consume it.

## Decisions

### A separate connector worker, not libraries in the server

The core server keeps no SMB/NFS/WebDAV dependency and no outbound network. A new `stube-connectors` binary owns protocol clients and egress, and the server talks to it over a local Unix socket with a small versioned wire contract (`v1`). This mirrors the ML worker and means a hung SMB read cannot stall the API.

Alternatives: link `libsmbclient`/`libnfs` into the server (rejected: privileges, blocking, blast radius); run connectors as WASM modules (rejected: filesystem/network access and maturity).

### Kernel CIFS/NFS mounts in the worker, userspace WebDAV

For SMB and NFS the worker mounts the remote filesystem read-only (`ro,nodev,nosuid,noexec`) into a per-source directory and exposes normal file reads. Kernel mounts have mature POSIX range/stat semantics; a userspace SMB client does not. WebDAV needs no mount: the worker uses an HTTP client and implements listing, stat and ranges.

The worker is the only container with `CAP_SYS_ADMIN` and `CAP_DAC_READ_SEARCH`; it has no published ports and mounts only the source directories it is configured for. It is not `privileged`.

### Capabilities instead of a lowest common denominator

Providers return a capability set (`ranges`, `etag`, `changes`, `rename_detection`). Missing features are handled explicitly: the connector caches whole objects to serve ranges, falls back to a synthesized weak ETag, and polls instead of notifying. Modules branch on capabilities, never on protocol names.

### `SourcePath`, `SourceId` and generations

Paths cross the boundary as validated UTF-8 segments; protocol syntax never leaves the worker. `SourceId` is derived from a protocol file identifier where one exists (NFS file handle, SMB file ID), else from path+size+mtime; `generation` increments when content changes in place so derived data invalidates.

### Change feed first, scan as the floor

`changed_since(cursor)` is the contract. SMB change notify and NFS directory notifications feed it; otherwise the scanner walks and diffs. The cursor is opaque, bound to source and generation, and a stale cursor is 410. Renames are reported as renames only where the provider gives stable identity.

### Schema

New core migration `0006_storage_sources`:

```sql
CREATE TABLE core.storage_sources (
  id uuid PRIMARY KEY,
  kind text NOT NULL CHECK (kind IN ('local','smb','nfs','webdav')),
  name text NOT NULL,
  config jsonb NOT NULL,          -- non-secret parameters
  secret bytea,                   -- Sealer-sealed credentials, NULL for local
  status text NOT NULL,           -- ready|scanning|unavailable|forbidden|tls|secret-required
  last_error text,
  scan_interval interval NOT NULL DEFAULT '1 hour',
  generation bigint NOT NULL DEFAULT 0,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE core.storage_source_attachments (
  household_id uuid NOT NULL REFERENCES core.households(id) ON DELETE CASCADE,
  source_id uuid NOT NULL REFERENCES core.storage_sources(id) ON DELETE CASCADE,
  folder_id uuid,                 -- the Files folder representing the source
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, source_id)
);
```

Attachments carry `household_id` and use `core.enable_tenant_isolation`; sources are instance-scoped and readable only through the admin routes or the attachment join. No remote content is copied into Postgres.

### CloudEvents

Emits `dev.stube.core.storage-source.created`, `.updated`, `.attached`, `.detached`, `.ready`, `.unavailable`, each with the source id and, where relevant, household id. Consumes `dev.stube.core.household.deleted` to purge attachments; no module event is required.

### Credentials and egress

Secrets are sealed with `Sealer` under `storage-source/<id>`; the API returns `has_secret` only. The worker resolves connect targets through a small policy: private ranges allowed, cloud metadata blocked, no redirects, TLS verified unless a pinned CA is configured. Credentials are passed to the worker over the Unix socket, never via environment or argv.

### Step-up is part of every mutation, including test

Source mutation is an instance-admin operation, so it uses the gateway's existing `require_instance_admin` check: a first-party client and `auth_time` within ten minutes, otherwise 401 `step-up-required`. This applies to create, edit, delete, test, attach, detach, rescan and rotation — `test` especially, because it is the path that presents a stored credential to a network target.

A request that changes the target (host, export, URL) without a new secret is rejected with `storage:secret-required`; the source becomes `secret-required`, and the worker will not authenticate until a fresh secret is verified under step-up. Without that rule, a stolen long-lived admin refresh family could retarget the host and use `test` to exfiltrate the sealed share password to an attacker-controlled IP. Alternative considered: moving the routes under `/api/v1/admin`; rejected because the existing step-up middleware keys on the operation, not the path prefix, and duplicating the router would risk a route escaping the check.

### Caching

Metadata stays in Files' tables as today. The worker keeps a bounded local range cache per source; Photos keeps derivatives in managed blobs; Music keeps a small read-through range cache. No module gets its own protocol cache.

### Files compatibility

`external_mounts` config is read into an implicit `local` source with the same id, so existing installs keep working without editing TOML. Attaching uses the existing mount flow, now keyed by source id. Removing the legacy key is an explicit admin action.

### SDK and WIT

The storage contract is additive to `stube-sdk` (new types and a worker client) and does not change the `Module` trait or `ModuleCtx`, so the WIT module contract version does not move. The worker wire protocol has its own `CONNECTORS_API_VERSION`. If a future change exposes sources directly to modules, that becomes a `ModuleCtx` capability and a WIT bump.

## Risks / Trade-offs

- **Privileged worker increases blast radius** → one narrow capability set, read-only mounts, no ports, per-source directories, seccomp/AppArmor where available; the server stays unprivileged.
- **Kernel CIFS/NFS may be unavailable in a restricted runtime** → the source reports `unavailable` with the reason; users can still use the local provider.
- **Remote latency makes Photos slow** → derivatives are computed once into managed blobs; listings page and cache metadata.
- **No stable identity on some providers** → renames degrade to delete+create, documented per capability; users see a rescan, not corruption.
- **Credential scope** → Stube sees the whole share; this is stated in the UI and the docs, and attachment is the security boundary.
- **Two deployables** → one more container, but no host port and no new persistent volume beyond the cache.

## Migration Plan

1. Add the SDK contract and worker behind a `storage-connectors` Cargo feature; no behaviour change when off.
2. Add the migration and the legacy `external_mounts` shim; existing mounts keep working.
3. Deploy the connector container; local sources work first, then SMB, then NFS, then WebDAV.
4. Rollback: disable the feature; the server ignores the tables and keeps the legacy path. Tables are left in place (no destructive down migration); a later change may drop them.
5. Removing a source deletes attachments and indexed rows but never touches remote data.

## Open Questions

None that change the specs or task order. Protocol-specific tuning (notify windows, cache sizes) lives in configuration and can be adjusted after rollout.
