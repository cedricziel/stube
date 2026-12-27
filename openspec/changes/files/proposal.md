# Proposal: files

## Why

Files is the first MVP must-have and the source of truth for bytes (MVP brief, decision 2): Photos and Music build their libraries from Files' events, and the Photos app backs the camera roll up into Files. Families need to browse, upload large files resumably by drag and drop, download, rename, move, delete with a safety net, share by link or with other members, mount the household folder in Finder or Explorer, and see their existing media library on the NAS without copying it (decision 3). None of this exists yet: the core changes give blobs, authorization, jobs, events, search, activity, the gateway and MCP, but no module uses them.

## What Changes

- New module crate `server/crates/stube-files` (`kind = "module"`, id `files`) that uses only `stube-sdk` and two pure helper crates, and a new helper crate `server/crates/stube-dav` (`kind = "helper"`, RFC 4918 XML, `Depth`, `If` and `Destination` parsing) that CalDAV and CardDAV can reuse later (core-foundation D1, R58).
- **Spaces.** Every member has a private home space per household; household admins create named shared spaces. A space is a root folder plus metadata.
- **Tree.** Folders and files are metadata rows in `m_files`; a managed file points at a blob in blob storage, an external file at a path inside an external mount. Names are unique per folder (case-insensitive, NFC). Object types `files/file`, `files/folder` and `files/mount` with global IDs `stube:files:<type>:<uuidv7>` (decision 1).
- **REST API** under `/api/files/v1`: spaces, listing with sealed cursors and sorting, stat (single and batch), breadcrumbs, create folder (also `mkdir -p`), create a file from a completed resumable upload, replace content, download with ranges and conditional requests, streamed ZIP of a folder, rename, move and copy (large copies as jobs), delete to trash, list trash, restore, delete permanently, empty trash, and per-space `/changes`.
- **Sync.** JMAP-style `/changes` per space through the gateway's `Changes` service; CloudEvents carry the collection state for the SSE `StateChange` stream; the events themselves are server-side only, so clients never see ancestor paths they cannot view.
- **Events.** `dev.stube.files.file.{created,updated,moved,trashed,restored,deleted}` and the same verbs for `folder`, plus `dev.stube.files.mount.{created,updated,deleted}`. A `SnapshotSource` for `dev.stube.files.file` lets Photos and Music subscribe with `backfill: true` (R67, decision 2).
- **Sharing.** `AuthzTypeDef`s for folder, file and mount with `viewer` and `editor` share roles; sharing uses authorization's `/api/v1/shares` and `/api/v1/share-links` unchanged. Link principals can browse and download what a link grants, nothing else. Share links are view-only in the MVP.
- **WebDAV** `ProtocolMount` at `/dav/files/` (RFC 4918 class 1 and 2: PROPFIND, PROPPATCH with stored dead properties, GET with ranges, PUT, MKCOL, DELETE to trash, COPY, MOVE, LOCK, UNLOCK), authenticated with app passwords or bearer tokens, for Finder, Windows Explorer, GNOME Files, Dolphin and rclone.
- **MCP tools** with REST parity: `files_list_spaces`, `files_list`, `files_stat`, `files_search`, `files_read`, `files_create_folder`, `files_write`, `files_move`, `files_copy`, `files_trash`, `files_list_trash`, `files_restore`, `files_delete_permanently`, `files_empty_trash`; resource `stube:files:file:<id>`.
- **Search and activity.** `SearchSource`s for files and folders (name and text content of small text files; facets for type, media, space and origin) and activity entries for user actions.
- **Portability.** An `Exporter` writing the household's or account's managed files as plain files under `files/<space>/…` with a `files/index.json`; external mounts are listed, not copied.
- **External storage mounts** exactly as decision 3 describes: the instance admin configures `[modules.files.external_mounts.<id>]` (host path, read-only, allowed households); a household admin attaches an allowed mount as a folder; a scan job (periodic plus inotify where available) creates rows that point at paths, not blobs, and emits the same `files.file.*` events. Read-only. Opens go through a beneath-only, no-symlink resolver; the scan never follows symlinks or crosses filesystems; a mount that disappears becomes `unavailable` instead of deleting its rows, and a scan that would remove most entries waits for an admin.
- **SDK addition (core).** A new contribution kind `ContentSource` and a `ctx.content()` service so a module can read the bytes of another module's object by global ID without calling it. Files contributes the source for `files/file`; Photos and Music need it to read every file, including external files, which have no blob. Reads require an explicit `content_reads` manifest declaration shown to household admins, and `read_for` serves a principal through a related object of the reading module (Photos' album viewers). Amends core-foundation and blob-storage; additive, next contract minor.
- **Writes from job and event scopes (core).** `Authz::write_scoped`, `Authz::remove_object_scoped` and `Blobs::reference_scoped` (receipt only) let module jobs and subscribers write tuples for their own types and attach blobs they stored; Files, Photos and Music need them (amends authorization and blob-storage).
- **Instance-admin routes and instance settings (core).** Modules can serve `instance:admin` routes under `/api/v1/admin/<module>/` and keep one instance-wide settings document; Files uses them so an instance admin can allow households to use a mount from the Admin app (amends api-gateway and core-foundation).
- **Notifications.** Kind `files.mount-unavailable` (to household owners and admins); a notice for a shared folder is Files' `files.folder-shared` (notifications-and-outbound D13 and group 33).
- **Web UI bundle** (`/ui/modules/files/<hash>.js`) behind client-architecture's module UI contract: space sidebar, list and grid views, breadcrumbs, details panel, trash, shared with me, mount administration; drag-and-drop upload of files and folders with a resumable upload queue that outlives the window; drag between windows with `application/x-stube-object`; a complete keyboard model; open-with by MIME type.

## Capabilities

### New Capabilities

- `object-content`: the SDK contract and core service for reading another module's object content by global ID (core addition).
- `scoped-writes`: authorization tuple writes and blob references from job and event scopes (core addition).
- `instance-admin-routes`: module routes for instance admins and module instance settings (core addition).
- `files-tree`: spaces, folders, files, names, listing, stat, create folder, rename, move and copy, REST and MCP.
- `files-content`: creating and replacing file content from resumable uploads or MCP, downloads with ranges, folder archives, the MCP resource.
- `files-trash`: delete to trash, trash listing, restore, permanent deletion, emptying and retention.
- `files-sync`: per-space `/changes`, CloudEvents, the snapshot source and the SSE contract.
- `files-sharing`: authorization types, per-object sharing, share links and link principals.
- `files-webdav`: the WebDAV protocol mount.
- `external-mounts`: configuration, attachment, scanning, read-only access, path defences and mount loss.
- `files-integration`: search source, activity, object resolution, client surface, settings, export, purge and membership hand-over.
- `files-web-ui`: behaviour of the Files web UI bundle.

### Modified Capabilities

None. Amendments to other changes are listed in design.md under "Amends" and "Cross-change needs".

## Placement

Files is a module (`stube-files`). Two parts are not: `stube-dav` is a pure helper crate with no service access (R58), and three core additions: `object-content`, needed by Photos and Music, which must read the bytes of files that live on external mounts and have no blob (decision 3); `scoped-writes`, needed by Files, Photos and Music, whose jobs and subscribers write tuples and attach blobs; and `instance-admin-routes`, which serves the cross-cutting concern of instance administration (brief decision 10) and is first used by Files' mount allow list.

## REST endpoints and MCP surface

All paths are relative to `/api/files/v1` unless absolute.

| Method          | Path                                   | Purpose                                                           | MCP tool                                   |
| --------------- | -------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------ |
| GET             | `/spaces`                              | Spaces the caller can see (creates the home space on first call)  | `files_list_spaces`                        |
| POST            | `/spaces`                              | Create a shared space (household admin)                           | REST only (administration)                 |
| PATCH, DELETE   | `/spaces/{space_id}`                   | Rename, or delete an empty shared space                           | REST only (administration)                 |
| GET             | `/folders/{id}/children`               | List a folder, sealed cursor, sort                                | `files_list`                               |
| GET             | `/nodes/{id}`                          | Stat a file or folder (ETag)                                      | `files_stat`                               |
| POST            | `/nodes/stat`                          | Stat up to 100 nodes (read-only POST)                             | `files_stat` with `ids`                    |
| GET             | `/nodes/{id}/path`                     | Visible ancestors (breadcrumbs)                                   | included in `files_stat`                   |
| POST            | `/folders`                             | Create a folder, or ensure a path of folders                      | `files_create_folder`                      |
| POST            | `/files`                               | Create a file from a completed upload                             | `files_write`                              |
| PUT             | `/files/{id}/content`                  | Replace content from a completed upload                           | `files_write` with `id`                    |
| GET, HEAD       | `/files/{id}/content`                  | Download with ranges and conditional requests                     | `files_read`, resource                     |
| GET             | `/folders/{id}/archive`                | Streamed ZIP of a folder                                          | REST only (binary stream)                  |
| PATCH           | `/nodes/{id}`                          | Rename and/or move                                                | `files_move`                               |
| POST            | `/nodes/{id}/copy`                     | Copy (201, or 202 with a job for large folders)                   | `files_copy`                               |
| DELETE          | `/nodes/{id}`                          | Move to trash                                                     | `files_trash`                              |
| GET             | `/spaces/{space_id}/trash`             | List trashed items                                                | `files_list_trash`                         |
| POST            | `/trash/{id}/restore`                  | Restore                                                           | `files_restore`                            |
| DELETE          | `/trash/{id}`                          | Delete permanently                                                | `files_delete_permanently`                 |
| DELETE          | `/spaces/{space_id}/trash`             | Empty trash (202, job)                                            | `files_empty_trash`                        |
| GET             | `/spaces/{space_id}/changes`           | JMAP-style changes                                                | REST only (client sync)                    |
| GET             | `/search`                              | Search names and text within Files, optionally below a folder     | `files_search`                             |
| GET             | `/api/v1/admin/files/mounts` (absolute) | Configured mounts with households (instance admin)             | REST only (administration)                 |
| PUT             | `/api/v1/admin/files/mounts/{id}/households` (absolute) | Set the admin-allowed households (instance admin, step-up) | REST only (administration) |
| GET             | `/mounts/available`                    | Configured mounts this household may attach (household admin)     | REST only (administration)                 |
| GET, POST       | `/mounts`                              | List or attach mounts (household admin)                           | REST only (administration)                 |
| GET, DELETE     | `/mounts/{id}`                         | Mount status, or detach (household admin)                         | REST only (administration)                 |
| POST            | `/mounts/{id}/scan`                    | Rescan now, or confirm a held mass removal (household admin)      | REST only (administration)                 |
| any WebDAV      | `/dav/files/…`                         | WebDAV protocol mount (not in OpenAPI)                            | —                                          |

Sharing and share links use authorization's existing `/api/v1/shares` and `/api/v1/share-links` endpoints and its MCP tools (`core_share`, `core_unshare`, `core_list_shares`, `core_revoke_share_link`); share links are created over REST only, as authorization decides. Uploads use blob-storage's `/api/v1/uploads`. MCP resource: `stube:files:file:<uuid>` (`ResourceSpec`, content up to 4 MiB).

## Standards

- RFC 4918 (WebDAV, classes 1 and 2), RFC 4331 not implemented (see non-goals).
- RFC 9110 (ranges, conditional requests, `ETag`, `If-Match`, `If-None-Match`, `If-Range`), RFC 6266 (`Content-Disposition` with `filename*`), RFC 8620 §5.2 (changes semantics through the gateway).
- draft-ietf-httpbis-resumable-upload-16 through blob-storage, RFC 9530 digests.
- CloudEvents 1.0 through jobs-and-events; ActivityStreams 2.0 through search-and-activity.
- RFC 9457 problem details; draft-ietf-httpapi-idempotency-key-header through the gateway.
- Unicode NFC (UAX #15) and default case folding for name comparison.
- PKWARE APPNOTE 6.3 (ZIP, ZIP64, stored entries, UTF-8 flag) for folder archives.
- Linux `openat2(2)` `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV` and `inotify(7)` for external mounts.
- WAI-ARIA 1.2 `grid` and `tree` patterns for the web UI keyboard model.

## Non-goals

- Longer version histories. The files-version-history change keeps one displaced save in Home.
- Writable external mounts, external mounts over SMB/NFS/S3 clients inside Stube (the host mounts them), and indexing external file content hashes.
- Editable share links (upload into a shared folder by link), link passwords beyond what authorization provides, and per-link download limits.
- WebDAV sync (RFC 6578), quota properties (RFC 4331), ACL (RFC 3744) and depth-infinity PROPFIND; "shared with me" is not exposed over WebDAV.
- Nextcloud/ownCloud OCS, the Nextcloud chunked-upload protocol, tus 1.0 and S3-API emulation. They would be separate, removable adapter modules.
- Thumbnails and previews (Photos and other deriving modules own derived data, decision 2); the Files UI shows type icons and hands images to Photos through open-with.
- Office document editing, desktop sync clients and end-to-end encryption.

## Impact

- New crates `stube-files` (module) and `stube-dav` (helper); `stube` gains the `files` Cargo feature (default on) and wires the `ContentSource` service.
- `stube-sdk` gains `ContentSource`, `ContentRead`, `ContentMeta`, the `Content` service trait and `ModuleCtx::content()`, `Manifest.content_reads`, `Authz::write_scoped`/`remove_object_scoped`, `Blobs::reference_scoped`, `RouteSpec.instance_admin`, `InstanceSettingsSchema` and `ctx.instance_settings()` (all additive; next minor of `MODULE_CONTRACT_VERSION`). Schema `core` gains `module_instance_settings`.
- New schema `m_files` (spaces, nodes, mounts, mount scan state, WebDAV locks and dead properties).
- New configuration `[modules.files]` with `external_mounts`.
- The OpenAPI document gains the endpoints above; the Dart client is regenerated.
- New web bundle `clients/web/modules/files` (location per client-architecture), embedded in the crate.
- The `stube-module` skill gains the `ContentSource` contribution and the `ctx.content()` service.
