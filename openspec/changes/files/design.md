# Design: files

## Context

The eight core changes are specified; Files is the first module built on them and the source of truth for bytes (MVP brief, decision 2). From the core it uses: the module contract, `ModuleCtx`, `TxScope`, `HouseholdTx`, RLS helpers, migrations, `ObjectResolver`, `ClientSurface`, `SettingsSchema`, `Exporter`, `SnapshotSource` (core-foundation); `RouteSpec`, `ProtocolSpec`, `RouteMeta`, ETags, sealed cursors, `Changes`, idempotency (api-gateway); `AppPasswordVerifier` (identity); `Authz`, `AuthzTypeDef`, shares and share links (authorization); `JobKind`, `RecurringJob`, `EventType`, `EventSubscriber`, the outbox and backfill (jobs-and-events); `ToolSpec`, `ResourceSpec`, `ParityCase`, confirmation (mcp-host); `Blobs`, resumable uploads (blob-storage); `SearchSource`, `Activity` (search-and-activity). The core-foundation appendix "Module walkthroughs" sketches Files; this design follows it and lists the differences under "Amends". Motivation: proposal.md.

## Goals / Non-Goals

**Goals:**

- Everything a family needs from a file manager, over REST, MCP, WebDAV and the web desktop, with one service layer and one authorization check per operation.
- Photos and Music can rely on `dev.stube.files.file.*` (with backfill) for every file, managed or external, and can read the bytes of managed ones without calling Files. Those of external files are served to people, and to jobs unless the switch of the mount is off (D29, #2824).
- External storage that can never expose anything outside its configured root, never writes, and never mass-deletes derived libraries because a disk was unmounted.
- Data stays readable without Stube: managed bytes are blobs with path hints in blob storage's manifest, and the export writes plain files.

**Non-Goals:** see proposal.md (longer histories, writable mounts, editable links, WebDAV sync, compatibility dialects, thumbnails).

## Decisions

### D1. Crates and manifest

| crate         | kind     | owns                                                                                                                                                                   |
| ------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `stube-files` | `module` | manifest, migrations, service layer (`service::*`), REST routes, WebDAV handlers, MCP tools, jobs, subscribers, external mount opener and scanner, embedded web bundle |
| `stube-dav`   | `helper` | RFC 4918 XML (quick-xml): PROPFIND/PROPPATCH/LOCK request parsing, multistatus writer, `Depth`, `Destination`, `Overwrite`, `If` header grammar, `Timeout`            |

`stube-files` depends on `stube-sdk`, `stube-dav`, and pure crates (`quick-xml`, `unicode-normalization`, `caseless`, `async_zip`, `mime_guess`, `rustix` for `openat2`/`fstat`, `notify` for inotify). It never enables `core-mint`. The web bundle is built by the client workspace and embedded with `include_bytes!` from a build artifact path that client-architecture defines.

```rust
Manifest::new("files", env!("CARGO_PKG_VERSION"))
    .contract("^1.N")                      // N = the minor that ships D15, D24 and D25 (next minor, F25)
    .capabilities(&[Db, Blobs, Search, Activity, Jobs, Events, Mcp, Authz, Notify])
    .protocols(&["webdav"])
    .default_enabled(true)
    .secret_keys(&[])
```

The registry refuses a declared capability the server does not provide, and discovery would advertise a protocol nobody serves, so the manifest declares each capability and protocol in the task group that first uses it (`db` and `authz` with the scaffold, `webdav` with group 21) and reaches the list above as the core services land. The `contract` range stays `^1` while `MODULE_CONTRACT_VERSION` is 1.0.0 (files task 1.3). Until the core hands modules its own host paths (Cross-change needs, core-foundation), `validate_config` checks mounts against `/proc`, `/sys` and `/dev` only; the check against `server.data_dir`, `blobs.path`, `blobs.staging_dir` and the master key's directory is implemented (`FilesConfig::validate`) and must be wired before mounts can be attached (group 25). Warnings (a missing mount path) are logged from `Module::start`, because logging is not set up yet while `validate_config` runs.

### D2. Schema `m_files` (migration `0001_files.sql`, forward-only)

```sql
CREATE TABLE spaces (
  household_id uuid NOT NULL, id uuid NOT NULL,
  kind text NOT NULL CHECK (kind IN ('home','shared')),
  account_id uuid,                                   -- home owner; NULL for shared
  name text NOT NULL, name_key text NOT NULL,        -- shared: display name; home: '' (rendered per viewer)
  root_id uuid NOT NULL,
  orphaned_from uuid,                                -- home of a removed member, handed to the owner (D20)
  created_at timestamptz NOT NULL DEFAULT now(), created_by uuid,
  PRIMARY KEY (household_id, id),
  CONSTRAINT spaces_home_owner CHECK ((kind = 'home') = (account_id IS NOT NULL OR orphaned_from IS NOT NULL)));
CREATE UNIQUE INDEX spaces_home ON spaces (household_id, account_id) WHERE kind = 'home' AND account_id IS NOT NULL;
CREATE UNIQUE INDEX spaces_shared_name ON spaces (household_id, name_key) WHERE kind = 'shared';

CREATE TABLE nodes (
  household_id uuid NOT NULL, id uuid NOT NULL,
  kind text NOT NULL CHECK (kind IN ('folder','file')),
  space_id uuid NOT NULL,
  parent_id uuid,                                    -- NULL only for space roots
  name text NOT NULL,                                -- external rows keep the host's exact name
  name_key text NOT NULL,                            -- NFC + default case fold (D4)
  origin text NOT NULL CHECK (origin IN ('managed','external')),
  mount_id uuid,                                     -- external rows and the mount folder
  ext_path text,                                     -- relative path inside the mount, '/'-joined; '' for the mount folder
  ext_dev bigint, ext_ino bigint, ext_mtime_ns bigint, ext_seen_scan bigint,
  blob_hash bytea CHECK (blob_hash IS NULL OR octet_length(blob_hash) = 32),
  size bigint NOT NULL DEFAULT 0 CHECK (size >= 0),
  media_type text,
  version bigint NOT NULL DEFAULT 1,                 -- bumped on every change of the row; ETag and subjectversion
  content_version bigint NOT NULL DEFAULT 1,         -- bumped on content change; content ETag
  created_at timestamptz NOT NULL DEFAULT now(), created_by uuid,
  modified_at timestamptz NOT NULL DEFAULT now(), modified_by uuid,
  trashed_at timestamptz, trashed_by uuid, trash_parent_id uuid, trash_name text,
  purging boolean NOT NULL DEFAULT false,            -- set when a permanent delete was accepted (D9)
  PRIMARY KEY (household_id, id),
  FOREIGN KEY (household_id, parent_id) REFERENCES nodes (household_id, id),
  FOREIGN KEY (household_id, space_id) REFERENCES spaces (household_id, id),
  CONSTRAINT nodes_managed_file_blob CHECK (kind = 'folder' OR origin = 'external' OR blob_hash IS NOT NULL),
  CONSTRAINT nodes_folder_no_blob CHECK (kind = 'file' OR blob_hash IS NULL),
  CONSTRAINT nodes_external_path CHECK ((origin = 'external') = (ext_path IS NOT NULL)),
  CONSTRAINT nodes_external_mount CHECK ((origin = 'external') = (mount_id IS NOT NULL)),
  CONSTRAINT nodes_external_not_trashed CHECK (trashed_at IS NULL OR origin = 'managed'),
  CONSTRAINT nodes_name_length CHECK (origin = 'external' OR octet_length(name) BETWEEN 1 AND 255));
CREATE UNIQUE INDEX nodes_name ON nodes (household_id, parent_id, name_key)
  WHERE trashed_at IS NULL AND (origin = 'managed' OR ext_path = '');  -- mount folders live in managed space
CREATE UNIQUE INDEX nodes_ext ON nodes (household_id, mount_id, ext_path) WHERE origin = 'external';
CREATE INDEX nodes_children ON nodes (household_id, parent_id, kind DESC, name_key, id) WHERE trashed_at IS NULL;
CREATE INDEX nodes_trash ON nodes (household_id, space_id, trashed_at) WHERE trashed_at IS NOT NULL;
CREATE INDEX nodes_blob ON nodes (household_id, blob_hash) WHERE blob_hash IS NOT NULL;

CREATE TABLE mounts (
  household_id uuid NOT NULL, id uuid NOT NULL,      -- stube:files:mount:<id>
  config_id text NOT NULL,                           -- key of [modules.files.external_mounts.<id>]
  folder_id uuid NOT NULL,                           -- the node that represents the mount
  state text NOT NULL CHECK (state IN ('scanning','ready','unavailable','removal_held','detaching')),
  root_dev bigint, root_ino bigint,                  -- identity of the root directory at attach
  scan_generation bigint NOT NULL DEFAULT 0,
  held_removals bigint, last_scan_at timestamptz, last_scan jsonb, unavailable_since timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(), created_by uuid NOT NULL,
  PRIMARY KEY (household_id, id), UNIQUE (household_id, config_id));

CREATE TABLE dav_props (
  household_id uuid NOT NULL, node_id uuid NOT NULL, namespace text NOT NULL, name text NOT NULL,
  value text NOT NULL CHECK (octet_length(value) <= 4096),
  PRIMARY KEY (household_id, node_id, namespace, name),
  FOREIGN KEY (household_id, node_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE);

CREATE TABLE dav_locks (
  household_id uuid NOT NULL, token uuid NOT NULL, node_id uuid NOT NULL,
  depth_infinity boolean NOT NULL, account_id uuid NOT NULL, owner_xml text,
  expires_at timestamptz NOT NULL,
  PRIMARY KEY (household_id, token),
  FOREIGN KEY (household_id, node_id) REFERENCES nodes (household_id, id) ON DELETE CASCADE);
CREATE INDEX dav_locks_node ON dav_locks (household_id, node_id);

SELECT core.enable_tenant_isolation(t) FROM unnest(ARRAY[
  'spaces','nodes','mounts','dav_props','dav_locks']::regclass[]) t;
```

The `FOREIGN KEY (household_id, parent_id)` self-reference and the RLS policy keep a node inside one household. Rows never cross households: every write uses the request's `HouseholdTx`. No `enable_instance_scope`: Files has no instance-scope work (D20). Rollback: restore the pre-upgrade backup and start the previous binary (R23); a later migration is expand/contract across two releases.

### D3. Spaces

- **Home.** `GET /spaces` (and the WebDAV root, and the MCP tool) creates the caller's home space in the request's transaction if missing (`INSERT … ON CONFLICT DO NOTHING` on `spaces_home`), with a root folder and the tuple `(root, owner, core/account:<id>)`. Only `User` and `Agent` principals of a member get a home; `Link` and `Service` principals get none. A home has no name; clients render "Home".
- **Shared.** `POST /spaces {name, audience: members|everyone, role: editor|viewer}` needs `core/household#manage`. It writes the root folder and the tuple `(root, <role>, core/household:H#edit)` for `members` or `#view` for `everyone`. Admins change access afterwards with ordinary shares on the root. `PATCH` renames (`manage`); `DELETE` needs `manage` and an empty root (no live children and an empty trash), else 409 `files:space-not-empty`.
- **Visibility.** `GET /spaces` returns the caller's home, every shared space whose root the caller can `view` (`check_batch` over all shared roots of the household, at most a few dozen), and orphaned homes the caller can view. Spaces are not an authorization type; access is always the root folder's.
- **State.** The `state` of a space comes with the changes sync (group 13), which owns the per-space collection; until then the listing returns `id`, `kind`, `name` and `root`.

### D4. Names

Input names are normalized to NFC and validated: 1–255 bytes of UTF-8; no `/`, `\`, NUL or C0/C1 control characters; not `.` or `..`; no leading or trailing whitespace. `name_key` = NFC(default case fold(NFC(name))). Managed siblings are unique by `name_key` (index `nodes_name`), which keeps case-insensitive WebDAV clients (Finder, Explorer) consistent. External rows keep the host's exact names and are unique by `ext_path`; two host entries that differ only in case are both shown. Names that are not valid UTF-8 on the host are skipped by the scanner and counted in `last_scan.skipped_names`.

Conflict policy on create, copy, move and restore: `on_conflict` = `fail` (default; 409 `files:name-conflict` with extension `existing` = the sibling's global ID), `rename` (append ` (n)` before the extension, smallest free n ≥ 1, at most 1000 tries then 409), `replace` (files only, only for create/upload; the existing file gets new content and keeps its ID), or `skip_if_same` (files only, only for create/upload; when the sibling is a managed file with the same BLAKE3 hash, the request returns that file with 200 and changes nothing; otherwise it behaves like `fail`). `skip_if_same` lets the Photos app's backup retry a file without creating `IMG_1 (1).jpg`; clients that use `fail` get the same information from the `existing` extension and can stat it. File items in listings and stat carry `blake3` (null for external files), so a client can compare without downloading.

### D5. Tree operations and concurrency

- **Ancestors.** One recursive CTE over the primary key returns a node's chain to its root; maximum depth 32 (create or move beyond it: 409 `files:too-deep`). The bound is authorization's inherited-access walk, which stops after 32 steps ("Evaluation depth is limited"); a deeper node could never reach the grant on its space root. It also answers "is this node live" (no trashed ancestor) and builds breadcrumbs and paths.
- **Liveness.** A node is live when neither it nor any ancestor has `trashed_at`. Every endpoint except the trash endpoints treats a non-live node as 404 `not-found`.
- **Locking.** Trash locks the parent before its child and rechecks parentage. Moves lock the source and destination space roots by UUID, then both paths from root to leaf, breaking ties at each depth by UUID. A move first checks that the destination is not the node or one of its descendants by walking the destination's ancestors inside the locked transaction (409 `files:cycle`).
- **Versions.** Every write to a row increments `version` (metadata ETag, `subjectversion`). Content changes also increment `content_version` (content ETag). `If-Match` on PATCH, PUT and DELETE compares against `version`; the gateway's `IfMatch::check` runs after authorization (404 before 412).
- **Moves are metadata only.** Moving or renaming a folder changes one row; descendants keep their `parent_id`. Paths are computed, never stored (except `ext_path` for host lookups, which a managed move never touches because external subtrees cannot be moved, D14).
- **Managed and external.** Writing into, moving into or renaming inside an external subtree, and moving an external node out, fail with 403 `files:read-only`. Copying out of an external subtree into managed space is allowed (D8). The mount folder itself can be renamed or moved by a household admin within managed space: it is the mount's attachment point, not a host entry.

### D6. Authorization types

```rust
c.add(AuthzTypeDef::new("folder")
    .relation("parent", [S::type_("files/folder")])
    .relation("owner", [S::ACCOUNT])
    .relation("editor", S::SHAREES)                      // account, group#member, household#edit, household#view
    .relation("viewer", S::SHAREES_AND_LINK)
    .permission("edit",   ["owner", "editor", "parent->edit"])
    .permission("view",   ["viewer", "edit", "parent->view"])
    .permission("delete", ["edit", "parent->delete"])
    .permission("share",  ["owner", "parent->share", "household:manage"])
    .visibility("view").share_role("viewer", "view").share_role("editor", "edit"));
c.add(AuthzTypeDef::new("file")                           // same relations without owner
    .relation("parent", [S::type_("files/folder")])
    .relation("editor", S::SHAREES).relation("viewer", S::SHAREES_AND_LINK)
    .permission("edit",   ["editor", "parent->edit"])
    .permission("view",   ["viewer", "edit", "parent->view"])
    .permission("delete", ["edit", "parent->delete"])
    .permission("share",  ["parent->share", "household:manage"])
    .visibility("view").share_role("viewer", "view").share_role("editor", "edit"));
c.add(AuthzTypeDef::new("mount")
    .relation("folder", [S::type_("files/folder")])
    .permission("view", ["household:manage"]).permission("manage", ["household:manage"])
    .visibility("view"));
```

- Every node except a space root has exactly one `parent` tuple, written in the transaction that creates or moves it (`Authz::write` with add and remove). Only home roots have `owner`; nothing else writes `owner`, so in shared spaces only household admins can share (`household:manage`), and a member's uploads into a shared space do not make them its sharer.
- `delete` equals `edit` today; it is a separate permission so a later "upload-only" role can differ.
- Operation table (all checks on the current tuples, inside the request's transaction):

| operation                                 | permission                                                          |
| ----------------------------------------- | ------------------------------------------------------------------- |
| list, stat, path, download, archive       | `view` on the node (archive entries filtered by `check_batch`)      |
| create folder or file, upload into        | `edit` on the parent                                                |
| replace content, rename                   | `edit` on the node                                                  |
| move                                      | `delete` on the node and `edit` on the destination                  |
| copy                                      | `view` on the source and `edit` on the destination                  |
| trash                                     | `delete` on the node                                                |
| list trash                                | `view` on the space root; items filtered by `view`                  |
| restore                                   | `delete` on the item and `edit` on the restore target               |
| delete permanently, empty trash           | `delete` on each item                                               |
| `/changes`                                | `view` on the space root                                            |
| attach, detach, rescan, list mounts       | `core/household#manage` (`manage` on `files/mount` for one mount)   |
| create, rename, delete shared space       | `core/household#manage`                                             |

- Denials use `Authz::access`: invisible → 404 `not-found`, visible but not permitted → 403 `forbidden`.
- Deleting a node permanently calls `Authz::remove_object` for it (authorization D11), which also revokes its share links.

### D7. Content: create, replace, download, archive

**Create from an upload (REST).** The client uploads with blob-storage's resumable upload API (`/api/v1/uploads`, scope `core:upload`, which `core:write` includes) and then calls `POST /files {parent, name, blob: <blake3>, media_type?, on_conflict?, modified_at?}` (scopes `files:write` + `core:upload`). In one `HouseholdTx`: check `edit` on the parent, validate the name, lock the parent, insert the node, write the `parent` tuple, call `Blobs::reference(tx, principal, hash, file_gid, Grant::Claim, hint)`, record the change, publish `file.created`, record the activity and enqueue indexing. The change and the event are written in the settlement transaction that stores the size and media type, so the event carries both; a settlement that fails leaves the file unrecorded until the retry settles it, which is the recoverable `500` below. `Grant::Claim` fails with `NotFound` unless the caller's account holds a claim on that blob, so a client cannot attach a hash it never uploaded (blob-storage review finding 4). The blob's `media_type` is used when the request has none; otherwise `mime_guess` from the name; otherwise `application/octet-stream`. The reference hint is `<space name or "home-<account uuid>">/<path>`; it is refreshed by a debounced job after renames and moves (D10).

**Replace.** `PUT /files/{id}/content {blob}` with optional `If-Match`; references the new blob, releases the old one (`Blobs::release(tx, file_gid, Some(old))` unless equal), bumps `content_version`, publishes `file.updated` with `changed: ["content"]`. On a distinct Home overwrite, Files first references the displaced bytes on a separate private history object (files-version-history).

**Server-side writes** (MCP `files_write`, WebDAV `PUT`, copy from external) stream into `Blobs::put(scope, body, None, media_type)` outside any transaction and attach with `Grant::Receipt`. Quotas apply through `put`'s reservation (507 `insufficient-storage`).

**Download.** `GET /files/{id}/content` (`streaming: true`): check `view`, then managed files read with `Blobs::read(scope, file_gid, hash, range)`, external files through the mount opener (D14). Headers:

- `ETag` strong, from `content_version` (managed) or, for an external file, `content_version` too while size and mtime are what the scan recorded, so it equals the listing's `content_etag`; until a change is scanned it is a tag of its own from version, mtime and size. `Last-Modified` (the disk's for an external file); `Accept-Ranges: bytes`; single ranges and `If-Range` per RFC 9110; 416 maps to blob-storage's `blobs:range-not-satisfiable`.
- `Content-Disposition`: `attachment; filename="<ascii fallback>"; filename*=UTF-8''<pct-encoded>` (RFC 6266). `?disposition=inline` is honoured only for an allow list (`image/png|jpeg|gif|webp|avif`, `audio/*`, `video/*`, `application/pdf`, `text/plain`); `text/html`, `image/svg+xml`, XML and anything else are always `attachment`.
- Always `X-Content-Type-Options: nosniff`, `Content-Security-Policy: sandbox; default-src 'none'; img-src 'self'; media-src 'self'`, `Cross-Origin-Resource-Policy: same-origin`, `Cache-Control: private, no-cache`. The shell shares the origin, so a stored file must never run script there.

**Archive.** `GET /folders/{id}/archive` streams a ZIP (stored entries, UTF-8 names, data descriptors, ZIP64 only where a field needs it as change `zip-unpack-compat` specifies) built while walking the subtree in batches of 500 with `check_batch(view)`; entries the caller cannot view are left out silently, external entries that fail to open are left out and listed in a trailing `_stube-skipped.txt` (with the first free numeric suffix when that name already exists). Managed names retain their validated UTF-8 spelling. External files are read through the safe opener as they are on the disk now; a share link gets none of them, and they are listed as left out. A disk that fails in the middle of a file breaks the archive. OpenAPI describes the successful body as `application/zip` binary, and the generated Dart client exposes it as a byte stream. Disposition `attachment; filename="<folder>.zip"`. No `Content-Length`, no ranges.

### D8. Copy

`POST /nodes/{id}/copy {parent, name?, on_conflict?}`:

- **Managed file** → new node, same blob, `Blobs::reference(…, Grant::Via(source_gid))` (no bytes move; the acting account is charged as blob-storage decides). 201.
- **External file** → its bytes go through the safe opener into `Blobs::put` between two transactions, then `Grant::Receipt`; both transactions check the caller. The external source remains unchanged. 503 `files:mount-unavailable` when it cannot be read. A share link copies none.
- **Folder** with ≤ 500 live descendants (counted with a bounded recursive query) → copied in the request transaction, 201. Larger, or holding an external descendant → the top folder is created in the request transaction and a `files.copy-tree` job (dedup key `copy:<new folder id>`) copies the rest in batches of 500 nodes per transaction; response 202 `{folder, job}`. The copy is visible while it fills; each batch records changes and publishes `created` events. The request records the IDs of the live descendants and checks the caller’s view permission on each before enqueueing. Each batch resumes from that set, checks current household membership, source view and destination edit, and commits its new nodes, parent tuples, blob references and events together. Revocation stops further copying and retains completed batches. Jobs queued before authorization snapshots existed terminate without further writes. The worker attaches existing source references with `Blobs::reference_from_scoped` after selecting accepted IDs. Scoped references are charged to the household. External files of a batch are read before its transaction, after the same authorization check, until 1 GiB is read. A file that cannot be read or does not fit is left out, and the finished copy names it in `_stube-skipped.txt`, as an archive does. When the store has no room for that list either, the job ends without it and logs only the number of files, because the rest of the copy is complete; a WebDAV copy, whose caller still waits, answers 207 with 507 for the folder. A name on the disk that Files does not take is adapted, and one that is taken gets a number.

Copies never carry shares: the new nodes inherit from their new parent only.

### D9. Trash

- **Trash** (`DELETE /nodes/{id}`, `If-Match` optional): sets `trashed_at`, `trashed_by`, `trash_parent_id = parent_id`, `trash_name = name` on that one row. The `parent` tuple stays, so authorization still evaluates the trashed subtree and the original sharers keep seeing their trash. Space roots and mount folders cannot be trashed (409 `files:not-trashable`; a mount is detached instead). External nodes cannot be trashed (403 `files:read-only`).
- **List** (`GET /spaces/{space_id}/trash`): explicitly trashed nodes of the space, newest first, sealed cursor, filtered by `view`; each item has `original_path` (computed from `trash_parent_id`, "…/" for invisible ancestors), `original_ancestor_ids` (global folder IDs from that same filtered chain, root first including the visible immediate parent; empty when the immediate parent is missing or not visible, even when a higher folder is visible) and `purge_at`.
- **Restore** (`POST /trash/{id}/restore {parent?, on_conflict?}`): target is `parent`, else `trash_parent_id` if it is live, else the space root. An MCP confirmation's displayed destination is not binding: the confirmed transaction resolves it again and rechecks authorization, so an original folder that disappears while the question is open falls back to the space root, and a trashed original folder restored before acceptance sends the item back to that original folder. Name conflicts follow D4 (`rename` is the default here). Clears the trash columns.
- **Delete permanently** (`DELETE /trash/{id}`) and **empty** (`DELETE /spaces/{space_id}/trash`): a `files.purge` job deletes the subtree bottom-up in batches of 500 per transaction: for each node `Authz::remove_object`, `Blobs::release(owner, None)`, `Search::remove`, publish `deleted`, delete the row. Single files and folders with ≤ 500 descendants are purged in the request (204); larger ones answer 202 `{job}` and are hidden from the trash listing at once: the request sets `purging = true` on the trashed root, and the listing excludes such rows.
- **Retention.** Household setting `trash_retention_days` (1–365, default 30). A per-household `RecurringJob` `files.trash-retention` (daily) enqueues `files.purge` for items with `trashed_at` older than the retention.
- **Subtree effects.** Trashing or restoring a folder enqueues `files.subtree-sync` (D10) so files below it get per-file events and search updates.

### D10. Events and the snapshot source

Declared `EventType`s, all `client_visible: false` and therefore without a `read_permission` (the SDK refuses one on a type no client may receive). Their data carries the full space-relative `path` and the `parent` ID, which server-side subscribers (Photos, Music) need, but a member who can view one nested node must not learn the names or IDs of ancestors they cannot view, and the SSE hub forwards stored data unchanged. Clients therefore get only `StateChange` (driven by `collection`, which does not need `client_visible`) and read the node through `/changes` and stat, which apply the visible-ancestor rule (D27):

| type                                                 | when                                                       |
| ---------------------------------------------------- | ---------------------------------------------------------- |
| `dev.stube.files.file.created` / `folder.created`    | create, upload, copy, a scan found a new entry             |
| `dev.stube.files.file.updated` / `folder.updated`    | rename (`changed: ["name"]`), content replace or external change (`["content"]`), media type |
| `dev.stube.files.file.moved` / `folder.moved`        | parent or space changed                                    |
| `dev.stube.files.file.trashed` / `folder.trashed`    | node trashed, or file below a trashed folder (subtree sync) |
| `dev.stube.files.file.restored` / `folder.restored`  | node restored, or file below a restored folder             |
| `dev.stube.files.file.deleted` / `folder.deleted`    | permanent deletion, external entry gone, mount detached    |
| `dev.stube.files.mount.created` / `updated` / `deleted` | attach; state change (`ready`, `unavailable`, `removal_held`), or the switch for reading in the background changed (`background_reading`, D29); detach |

`created` for a restore is never emitted; restore is `restored`. File event `data`:

```json
{ "id": "stube:files:file:0190…", "space": "0190…", "parent": "stube:files:folder:0190…",
  "name": "IMG_0042.HEIC", "path": "Photos/Pixel 9/IMG_0042.HEIC",
  "media_type": "image/heic", "size": 2345678, "modified_at": "2026-12-05T10:00:00Z",
  "origin": "managed", "blake3": "3fa9…", "mount": null,
  "content_version": 3, "live": true, "changed": ["content"], "account": null,
  "written_by": "stube:core:account:0190…" }
```

`account` (additive, `photos-family-albums` 2.3) is `stube:core:account:<uuid>` for a node in a home space and `null` otherwise, in file and folder data alike, so a module can tell whose home a file is in without asking.

`written_by` (additive, `photos-library-import` D7) is in file data only: the global ID of the account or the upload link that wrote the content, or `null` where that is unknown (files from before the column, and on mounts). It is `nodes.written_by` (migration 17), set when content is stored. A copy, a move and a restore keep it, and so does an earlier save (`previous_versions`, `note_versions`).

- `origin: "external"` rows have `blake3: null` and `mount` set. Other modules read the bytes of managed files through `ctx.content()` (D15; external ones with #2824, D14) and key derived data on `content_version` or `ContentRead.meta.etag`; they never reference Files' blobs themselves.
- `path` is informative at event time; an ancestor's rename or move emits no per-file event. Subscribers key on `id`, and keep folder-derived data (such as a stored folder path) current from folder events.

Folder event `data`, for every folder verb:

```json
{ "id": "stube:files:folder:0190…", "space": "0190…", "parent": "stube:files:folder:0190…",
  "name": "2026", "path": "Photos/Pixel 9/2026", "origin": "managed", "mount": null, "live": true,
  "old_path": "Photos/2026", "old_parent": "stube:files:folder:0190…", "changed": ["parent"] }
```

`name` and `path` always hold the values after the change, so a rename's `updated` event carries the new name and path. `old_path` and `old_parent` are present on `moved` (and `old_path` on a rename, which is `updated` with `changed: ["name"]`); a subscriber rewrites every stored path that starts with `old_path + "/"`. File events carry both fields in the same cases; after a move between spaces, `old_path` is relative to the space the file left. Folder events carry no descendants; that rewrite rule is what keeps Photos' and Music's folder paths current after a rename or move of an ancestor.
- Events from before 38.1 have neither field. A subscriber accepts them and goes on: a household's events are delivered in order, so one refusal would hold up everything after it.
- `restored` carries no `old_path`. Another folder may have taken the old path while this one was in the trash, so a rewrite by prefix would hit that folder's files. The `restored` event of each file has its new path.
- A permanent deletion, a detached mount and a scan publish `file.deleted` for every file, before the `deleted` of the folder above it. A subscriber deletes by the file's `id`, never by the folder's `path`, which may name another folder in what it stored. The event has the version the subscriber already knows if nothing changed since.
- A move between spaces changes two collections, so it publishes its event once per collection and both spaces' streams wake.
- `subject_version` = the row's `version`; `collection` = `files/folder:<space root uuid>` and `collection_state` = the new `/changes` state (D11), so SSE `StateChange` works. A state is sealed for one principal, so a request transaction names both and a job (scan, subtree sync, purge) has no principal and names neither; the SSE hub reads the collection from the event and seals its own state per client.
- **Subtree sync job** `files.subtree-sync {folder}` (dedup `subtree:<folder>`) walks the subtree in batches of 500 files per transaction, bumps each file's `version`, and publishes `trashed` or `restored` according to the file's current liveness (`live` in data), plus search removal or reindex. Because it reads current state, a trash quickly followed by a restore converges. Events are delivered in the order of their transactions' IDs, so each batch first waits until every transaction with a lower ID has ended; it holds no row lock meanwhile. It then sees also a restore that was still open when the job started and that enqueued no job because this one was queued. The wait delays no event: delivery waits for the same transactions. A permanent delete locks a file before it reads the version for its `deleted` event, so a running sync cannot leave subscribers with a newer one. Ancestor moves enqueue it only for search reindex (no events), and a debounced `files.blob-hints` job refreshes blob reference hints.
- **Snapshot source** for prefix `dev.stube.files.file`: pages live files (managed and external) in `(id)` order with an opaque `after` = last UUID, 500 per page; record data equals the `created` data above. Folder events have no snapshot source (no subscriber needs one).
- **Recovery of stored paths.** Subscriber `files.place-recovery.v1` is a backfill over the snapshot source: 500 files per transaction, the cursor stored with each page, one run per household. For every live file below a folder whose `version` is above 1 it publishes `file.moved` with the current path, an empty `changed` and no `old_path`, so that a subscriber whose stored paths are out of date can correct them.
  - It is `moved`, not `restored`, because the file is the same and only its path is told; `restored` would also show what a subscriber hides.
  - It writes nothing to the file. The version, and with it the `ETag`, the dates, `written_by`, sharing and the history stay the same, so no sync client downloads anything. The event repeats a version, so a subscriber compares the path and not only the version. It adds no activity and no notification, and Files' own search subscriber skips it.
  - Events are delivered in the order of their transactions' IDs, not of commits or locks, so a lock would not decide which event comes last. Before it reads a file, a page therefore waits up to 2 seconds until every transaction with a lower ID has ended. If one has not, the page answers `not-settled` and is read again in a new transaction, which uses no attempt of the job (jobs-and-events D12). Between two tries it holds no lock, so Files can be turned off meanwhile. What it then reads includes every change whose event is delivered earlier; the event of any other change is delivered later and has the last word. The page locks no node and no mount, so it holds up no writer and cannot block a scan, which works in two transactions at once.
  - A page can read a change whose own event is delivered after it. Its event then carries that change's version, so a subscriber takes the path only and leaves everything else to the change's own event. A path can stay wrong if, while one page runs, a folder is renamed and another folder takes its name. If that other folder went to the trash in the same moment, a photo of a trashed file can also be shown, or one of a live file hidden. A move of the file or another run of the pass corrects the path and shows a live file's photo; the next trash or restore of the file itself also settles whether its photo is shown.
  - Limits until the pass has run. They concern only installs that passed over a folder rename or move without `old_path`; new installs and installs without such an event are not affected. Photos then still has the old path for the files of that folder, and another folder can get this path.
    - If that other folder goes to the trash, Photos hides the photos of the renamed folder and hands their album places, flags and covers to identical copies in the same space. The pass shows the photos again with their own places and flags. The copies keep what they were given, and a cover keeps naming the copy.
    - If the renamed folder gets its old name back and a file in it goes to the trash, the restore of the other folder can show that file's photo until the file is restored or deleted. The pass passes over a file in the trash.
    - If that other folder is renamed or moved with an `old_path`, the stored paths of the renamed folder's files follow it. While paths are shared, a photo can be paired with a clip, or take the metadata of a sidecar, from the other folder. The pass corrects the paths and plans the pairs again. It does not read metadata again and does not choose a sidecar's photo again; new content of the photo or the sidecar does.
  - Files on a mount are covered when a folder above them changed. The scan of a mount publishes each moved entry with its `old_path`, so a rename on the mount itself never needed it.
  - Turning Files off and on again in a household starts its backfills again, this one included. The repeated events then change nothing.
  - A household where Photos or Music is off while the pass runs gets nothing from it for that module: its events are not delivered later. Turning Files off and on again runs the pass again.
  - Other failures use up the job's attempts, and the pass then stops at the page it reached. An instance admin continues it from there by retrying the failed `core.event-backfill` job (`POST /api/v1/admin/jobs/{id}/retry`). Turning Files off and on again in the household starts it from the first page.
  - The event log grows by one event for each file below a changed folder.
- **Consumed:** `dev.stube.core.membership.removed` (D20), `dev.stube.core.module.enabled` for `files` (re-arm watchers, D14).

### D11. Changes (sync)

One collection per space: `files/folder:<root uuid>`. Every transaction that creates, updates, moves, trashes, restores or deletes nodes calls `Changes::record(tx, collection, [(gid, kind)])` once per affected space: create and restore → `created` (folding gives `created` for a node the client never saw), rename/move within the space/content → `updated`, trash, permanent delete of a live node and move out of the space → `destroyed`, move into the space → `created`. Only the node itself is recorded; a client that receives `created` for a folder it does not hold lists that folder, and on `destroyed` drops the local subtree. That rule is in the spec so large moves and trashes stay one entry.

`GET /spaces/{space_id}/changes?since=&max_changes=` checks `view` on the root (404 otherwise) and delegates to `Changes::since` with Files' own `ChangeFilter`. The gateway's `AuthzChangeFilter` answers `was_visible` only from tuples of removed objects, but a trashed node and a node moved to another space keep their live tuples, so that filter would drop their `destroyed` entries and clients would keep stale nodes. `FilesChangeFilter` therefore answers `visible` with `Authz::check(view)` and `was_visible` as follows: a node that still exists (trashed or moved out) was visible, because every node of a space inherits `view` from the root the handler just checked, and nothing in Files can deny an inherited permission; a permanently deleted node is checked with `Authz::check_removed(view)`, as the core filter does; list responses of folders in a space carry the space's current `state`. Large copies, purges and scans write at most 500 entries per transaction, below the typical `max_changes`. A client that receives 410 `cannot-calculate-changes` re-lists. The household ACL epoch inside the state forces that after any visibility change (R31, R70), while a node's `parent` tuple is a structural relation that does not move it, so an upload or a move arrives as a change rather than a resync.

Shared items outside one's own spaces ("shared with me") have no `/changes` collection in the MVP; clients list them live (Open Questions).

### D12. Sharing and link principals

- Shares and links use authorization's endpoints and tools unchanged (link creation is REST-only there, so no MCP path ever returns a link token) with object IDs `stube:files:file:…` and `stube:files:folder:…`. Space roots are shareable; mount folders too (their content is read-only anyway).
- Files' read routes (`GET /nodes/{id}`, `/nodes/{id}/path`, `/folders/{id}/children`, `/files/{id}/content`, `/folders/{id}/archive`, `POST /nodes/stat`) accept `Link` principals; `/spaces`, `/changes`, `/search`, trash, mounts and every write route refuse them with 403 `forbidden`. Breadcrumbs for a link stop at the linked object.
- Link roles: Files declares `viewer` on `core/link`; `editor` does not accept `core/link`, so every link is view-only and its token carries `files:read` only.
- The public share page at `/s/#<token>` is rendered by client-architecture's shell, which redeems the token and mounts the Files bundle in link mode (Cross-change needs).

### D13. WebDAV (`ProtocolSpec`s under `/dav/files/`)

Layout: `/dav/files/` (collection of spaces) → `home/`, `spaces/<shared space name>/`, `spaces/<orphaned home label>/`. Space names are percent-encoded path segments; names containing `/` cannot exist (D4).

- **Auth.** `RouteMeta.auth = Bearer | AppPassword`; Basic with the account username and an app password scoped `files:read` (and `files:write` to write). Link principals and tokens without a household are refused by the gateway or with 403.
- **Methods.** `OPTIONS` (`DAV: 1, 2`, `Allow`, `MS-Author-Via: DAV`), `PROPFIND` (Depth 0 and 1; `infinity` → 403 with `<DAV:propfind-finite-depth/>`; `allprop`, `propname`, `prop`; live properties `resourcetype`, `displayname`, `getcontentlength`, `getcontenttype`, `getetag`, `getlastmodified`, `creationdate`, `supportedlock`, `lockdiscovery`, plus `stube:id` (`https://stube.dev/ns`) with the global ID), `PROPPATCH` (dead properties stored in `dav_props`, ≤ 64 per resource, ≤ 4 KiB each; live properties → 403 per property), `GET`/`HEAD` (same handler as REST download, ranges included), `PUT` (streams into `Blobs::put`; creates or replaces; `If-Match`/`If-None-Match: *`), `MKCOL`, `DELETE` (to trash), `COPY` and `MOVE` (`Destination` must be under `/dav/files/` on the same host, else 502; `Overwrite: F` → 412 when the target exists; `Overwrite: T` trashes the existing target first), `LOCK`/`UNLOCK`.
- **Errors** are raw WebDAV responses (`ErrorFormat::Raw`): 207 multistatus for partial failures, 403 (permission visible, read-only mount), 404 (invisible), 409 (missing parent), 412, 423 Locked, 507 (quota), 502 (foreign destination), each with an RFC 4918 `DAV:error` body where one is defined.
- **Locks.** Exclusive write locks only (Finder and Explorer need them to write). `Timeout` capped at 3600 s, default 600 s; tokens `urn:uuid:<uuid>`; stored in `dav_locks`; expired rows swept by an hourly `files.dav-lock-sweep`. A lock on an unmapped URL creates an empty file (RFC 4918 §7.3). Collection locks require explicit depth zero. DAV writes to a locked resource require its creator and submission of its token in the `If` header. At least one of the header’s state lists must match. The service evaluates resource tags and ETags in the mutation transaction. Only the creator can unlock. Creating a lock-null file and recording its lock commit together. Renames check the containing collection’s lock, and moves check the locks of both collections. Other membership changes check the parent; removals check and release locks throughout the removed subtree in the same transaction. COPY checks its destination and preserves source state. REST and MCP writes to a node locked by another account fail with 409 `files:locked`; the lock owner's REST writes pass.
- **Copy and move.** MOVE is the metadata move of D5. COPY of a folder runs D8's copy synchronously in batches of 500 (each batch commits); above 10 000 nodes it answers 403 with `<stube:copy-too-large/>` before copying anything, so a client never sees a partial copy reported as success. Partial failures report 207.
- **Hidden files.** `.DS_Store`, `._*`, `Thumbs.db` and `desktop.ini` are stored like any file; the web UI hides dot-files unless the account setting `show_hidden` is on.
- **Discovery.** Manifest `protocols: ["webdav"]`. No `WellKnownClaim` (there is no well-known name for plain WebDAV).

### D14. External mounts

**Configuration** (`[modules.files.external_mounts.<id>]`, validated in `validate_config` before any listener binds):

```toml
[modules.files.external_mounts.media]
path = "/mnt/tank/media"          # absolute host path, as seen by the stube process
read_only = true                  # required; false fails startup ("writable mounts are not supported")
households = ["0190…", "0191…"]   # optional; household UUIDs, or ["*"]; default [] (deny); unioned with the instance-admin list (D25)
scan_interval = "6h"              # 15m … 7d, default 6h
watch = true                      # inotify where available
one_filesystem = true             # do not descend into other filesystems
```

Validation: `id` matches `^[a-z0-9][a-z0-9-]{0,23}$` (the same rule as distribution); `path` is absolute and canonical (no `..`, no symlink components at startup, checked with `realpath` equality); it must not equal, contain or be inside `server.data_dir`, `blobs.path`, `blobs.staging_dir` or the directory of `server.master_key_file` (which Files reads from the configuration it can see; see Cross-change needs) or `/proc`, `/sys`, `/dev`; a path missing at startup only warns (the mount starts `unavailable`).

**Attach** (`POST /mounts {config_id, parent, name}`, `core/household#manage` and `edit` on `parent`, `Idempotency-Key`): the household must be among the mount's allowed households, i.e. the configured `households` unioned with the list an instance admin set through D25 (else 404 `not-found`, so other households cannot learn its id); one attachment per (household, config id) (409 `files:already-attached`). Creates the mount row (`scanning` when its root is present, `unavailable` otherwise), a managed-tree folder node with `origin = 'external'`, `ext_path = ''`, `mount_id`, its `parent` tuple, the `files/mount` tuple `(mount, folder, folder)`, records `root_dev`/`root_ino`, publishes `folder.created` and `mount.created`, and enqueues `files.mount-scan` when the root is present. `GET /mounts/available` lists configured ids the household may attach (with `attached` and a sanitized label, never the host path). Mount objects and the host path are visible only to household admins; members just see a folder.

**Opener** (`ExternalFs`, whose `O_PATH | O_DIRECTORY` fd of the root is opened for each read, without following a symlink in the configured path, and must have the recorded `root_dev`/`root_ino`; else the read answers 503 `files:mount-unavailable`. A root held open would keep its disk busy, so nobody could disconnect it while Stube runs, and after a remount it would still show the old one):

- Linux: `openat2(root_fd, rel, {flags: O_RDONLY|O_NOFOLLOW|O_CLOEXEC, resolve: RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | (one_filesystem ? RESOLVE_NO_XDEV : 0)})`. `EXDEV`, `ELOOP` and escapes refused by `RESOLVE_BENEATH` become `NotFound`.
- Other platforms, and a Linux where `openat2` is missing or refused by a container's filter: component-by-component `openat` with `O_NOFOLLOW | O_DIRECTORY` and an `fstat` device check per component; `..` and `.` components are rejected before any syscall.
- `rel` comes only from `nodes.ext_path`, which only the scanner writes from `readdir` names; API input never contains host paths. Each component is re-validated (D4 rules plus "no `/`") before use.
- Before open, `fstatat` without following links must show the recorded regular file, because opening a device can already do something. `O_NONBLOCK` keeps a pipe swapped in after that from holding the read.
- After open, `fstat` must show a regular file (or directory for listing); its `(dev, ino)` must equal the row's (all 64 bits of each number count; a row holds them as a signed number. Earlier versions cut a number above `i64::MAX` to that value: a mount's root and a scan accept such a row for any number that was cut, and the next full scan records the exact one without a change event; the opener refuses a file until then), else the read fails with 404 and enqueues a rescan of the parent directory. Size and mtime differences are served (current bytes) but trigger the same targeted rescan.
- A disk may hang. Each read first uses the shared look at the root (`manage-mounts` D2), so a dead disk is refused at once and holds one thread. Every open and every read runs off the async threads and waits at most ten seconds. A call that never returns keeps its thread and its turn, also when nobody waits for it any more; a disk has eight turns, so it holds at most eight threads and never a turn of another disk. The first step of a request waits two seconds for a turn, so the ninth reader of a dead disk gets 503 soon.
- An opened file is read at offsets in pieces of at most 256 KiB, and never beyond the size it had when opened. The first piece is read before the answer starts, so a disk that does not answer is a 503 and not a broken download. A file that got shorter breaks the response, so it cannot pass for a whole one. A file rewritten in place during one response can arrive mixed: only a full copy before each answer would prevent that, and a large video would not start until it was made. The validator changes, so the next range starts again with the new file.
- Each request, so each range of a video, checks the permission, the household's right to the folder and the attachment again. Detaching ends a video at its next range.
- Nothing reads the content of a mounted disk in the background: the scan reads names, sizes and times only, text extraction and thumbnails cover managed files, and `ctx.content` answers `not-found` for a mounted file to a share link; a person who may see the file gets it, and a job does unless the switch of the mount is off (D29). A scan announces every file, and Photos and Music would read each one, a film up to 4 GiB for one preview; their queues limit how many they read at once, not how much. So such reads have fewer turns than people, an order behind uploads and a way to stop (#2824). Music reads mounted songs in this way; Photos skips mounted files until its own step.
- The opener checks no permission. REST, WebDAV and MCP check `view` before it. A share link reads no external file (`client-architecture`, public share page).
- All reads are `O_RDONLY`; the process never opens external paths for writing, and no API maps to a host write.

**Scan job** `files.mount-scan {mount, dir?}` (dedup `scan:<mount>:full` or `scan:<mount>:dir:<dir>`): opens the configured root once and lists every folder through the opener, with per-entry metadata from the opened folder. A folder that is no longer the one listed (swapped for a link or another folder) fails the scan, and nothing is removed. It skips and counts symlinks, skips non-regular, non-directory entries (FIFOs, sockets, devices) and, with `one_filesystem`, directories on another filesystem; a folder of the same disk that is bound to a place inside the mount counts as one. It compares each entry with the rows by `ext_path`: new → insert (`file.created`/`folder.created`); changed `(dev, size, mtime_ns, ino)` → `content_version += 1`, `file.updated` (`changed: ["content"]`); a move preserves a row ID only when device, inode and kind match, and files additionally have the same size and modification time; rows not seen in this generation → candidates for removal. A device change at the same path is new content, not a move. It writes at most 500 rows per transaction, records changes, publishes events, and stamps every row it reconciles with the attempt's generation, so a retry re-walks, matches the rows a stopped attempt committed by path (no duplicate row or event) and deletes those whose host entry vanished in between; indexing waits for `files.index` (task 15.1). Media type comes from `mime_guess` of the name; the 512-byte magic sniff for files without an extension arrives with 24.3.

**Removal and loss.** Before deleting the unseen rows of a full scan the job checks:

1. **Root present**: the root fd is still valid, `fstat` of the configured path equals `root_dev`/`root_ino`, and the root lists at least one entry when the last scan had entries. If not, the mount becomes `unavailable` (`unavailable_since`, `mount.updated`), nothing is deleted, reads answer 503 `files:mount-unavailable` with `Retry-After: 300`, listing works from rows (marked `available: false`), and a recovery check runs every 5 minutes; when the root reappears with the same `(dev, ino)` a full scan runs. A different `(dev, ino)` keeps the mount `unavailable` until a household admin confirms with `POST /mounts/{id}/scan {accept_new_root: true}`.
2. **Mass-removal guard**: if the scan would remove more than 25 % of the mount's rows and more than 100 rows, the mount becomes `removal_held` with `held_removals = n`, nothing is deleted, `mount.updated` is published and admins see it in the mount status (the web UI shows a banner). `POST /mounts/{id}/scan {confirm_removals: n}` (the exact count from the status, 409 `files:removal-count-changed` if it differs) applies them.
3. Otherwise unseen rows leave in batches, deepest first, and wait. Each moves from `nodes` to `missing_nodes` with a higher version, and other modules hear `trashed` with `live: false`; its tuples stay.

**Missing items.** A separate table, not a flag on `nodes`: every reader (lists, trash, search, links, WebDAV, counts, snapshot) then leaves them out without a condition that one of them could forget. A scan that finds an entry of the same kind at the same path moves the row back with its ID, corrects its `parent` tuple if the folder there is another one, and publishes `restored`, then `updated` when size, mtime or inode differ. A rename that the scan recognises comes first. It does not look for a missing item at another path: an inode number is used again after a delete. `ContentSource::presence` answers `Trashed`, so catching up deletes nothing. The daily retention job deletes what has been missing for 30 days (`deleted`, `remove_object`); the time is fixed and not the household's setting for the trash, because nobody can look at these items or restore them. It takes the mount's row and passes over a mount that is `scanning`, so a scan never brings back an ID that was already deleted.

**Watching.** With `watch = true`, a watcher per attachment (armed in the household that owns it, by attach, by the periodic tick and by the household's `module.enabled`, and stopped by `module.disabled`) watches the configured root recursively (`IN_CREATE|IN_DELETE|IN_MOVED_*|IN_CLOSE_WRITE|IN_ATTRIB|IN_DELETE_SELF|IN_UNMOUNT` on Linux; the platform's equivalent elsewhere), debounces 2 s per directory and records the directory; the household's `files.mount-periodic` tick is what enqueues a targeted `files.mount-scan {dir}` in the household's queue — the module cannot mint the household scope a job queue needs, so the watcher cannot enqueue directly. The two seconds are a quiet period: a directory becomes eligible once it has been quiet that long, and a tick queues it subject to that tick's shared 16-scan budget and to job retries. Queueing is best-effort with no strict latency guarantee: sustained writes postpone a directory until they pause, a directory the budget deferred waits for a later tick, and the mount's `scan_interval` full scan is the fallback. The tick runs every minute. A module cannot enumerate other households' attachments, so one configured mount attached by two households has two watchers. When the watch limit (`ENOSPC`) or any other watch failure is hit, it logs once, sets `stube_files_mount_watch_degraded{mount}`, and relies on the periodic scan. A rename event that names both paths is coalesced to their common ancestor, and an attachment with changes in more than one directory is scanned once at their common ancestor, so one scan sees both ends and keeps the row's identity and its `moved` event; if the two ends land in separate ticks so only one directory is pending, the scan that covers one end may surface a delete and a create, and a deleted ID is not restored by a later full scan. `IN_UNMOUNT`/`IN_DELETE_SELF` on the root trigger the root check. Changes made by other hosts (NFS, SMB servers) are only seen by periodic scans.

**Detach** (`DELETE /mounts/{id}`, `manage`, `Idempotency-Key`): state `detaching`, 202 `{job}`; `files.mount-detach` deletes the missing items and the rows in batches (events `deleted`, `remove_object`), then the folder node and the mount row, and publishes `mount.deleted`. The host directory is untouched.

**Quotas.** External files consume no blob storage and count against no quota.

**Instance changes.** A mount removed from the configuration, or a household removed from its `households`, makes existing attachments `unavailable` at startup (data kept; reads 503); the admin detaches them. Rows are never deleted because of a configuration change.

### D15. Object content (SDK addition, amends core-foundation and blob-storage)

Photos and Music build their libraries from `files.file.*` events and must read the bytes of every file, including external files, which have no blob, without calling Files. The SDK grows one contribution kind, one service and one manifest field:

```rust
// stube-sdk::content
#[non_exhaustive] pub struct ContentMeta { pub size: u64, pub media_type: Option<String>,
    pub etag: String, pub modified_at: OffsetDateTime }
#[non_exhaustive] pub struct ContentRead { pub meta: ContentMeta, pub range: Range<u64>, pub body: ByteStream }
pub trait ContentSource: Send + Sync {                       // Contribution, key = object type
    fn object_type(&self) -> &'static str;                   // "files/file"
    fn open<'a>(&'a self, ctx: &'a ModuleCtx, scope: &'a TxScope, id: &'a GlobalId, range: ByteRange)
        -> BoxFuture<'a, Result<ContentRead, Problem>>;      // must not check authz; the service did
}
pub trait Content: Send + Sync {                             // ctx.content(); capability `blobs`
    fn read<'a>(&'a self, scope: &'a TxScope, object: &'a GlobalId, range: ByteRange)
        -> BoxFuture<'a, Result<ContentRead, Problem>>;
    /// Principal scope only: the principal needs `view` on `via`, an object of the calling module
    /// that holds a relation to `object` (e.g. `photos/asset#source@files/file`), not on `object`.
    fn read_for<'a>(&'a self, scope: &'a TxScope, object: &'a GlobalId, via: &'a GlobalId, range: ByteRange)
        -> BoxFuture<'a, Result<ContentRead, Problem>>;
}
// Manifest gains (additive, default empty):
//   pub content_reads: &'static [&'static str]   // e.g. ["files/file"]; shown in the household Apps admin
```

The core service (in `stube-blobs`, next to `Blobs`) does, in order: find the source for the object's type (unknown → 404); refuse when the owning module is disabled for the scope's household (404); refuse with 403 `forbidden` unless the calling module lists the type in `Manifest.content_reads` (a module reading its own type needs no declaration); authorize — for `read`, a `Principal` actor needs `Authz::check(view)` on the object, and a `Job` or `Event` actor additionally needs a declared `EventSubscriber` whose patterns match the type's events (`dev.stube.<module>.<type>.*`), else 403; for `read_for`, the actor must be a principal, `via` must be an object type of the calling module, the principal needs `view` on `via` (404 otherwise), and `via` must hold a direct tuple whose subject is `object` (checked with one tuple probe through `Authz`, 404 otherwise); then call `open` with a fresh scope of the same household. `read_for` serves Photos' originals and motion video to album viewers and link visitors who cannot view the source file; every `read_for` is logged with module, `via` and object at `info` and counted in `stube_content_read_for_total{module}`. The `content_reads` list is part of the household modules listing (`GET /api/v1/household/modules`), so the Apps admin can show which modules read other modules' content. The source runs in its own module's `ModuleCtx`, so Files' opener and RLS apply. Errors other than `not-found`, `range-not-satisfiable` and `files:mount-unavailable` map to `internal`.

`ContentMeta.etag` is a strong validator that changes exactly when the content changes (Files: `"c<content_version>-<first 16 lowercase hex digits of BLAKE3>"` for managed files, the hashed `(dev, ino, size, mtime_ns)` for external ones); Photos and Music key derived data on it. The decimal version in the managed validator is the event data’s `content_version`. The event envelope’s `subjectversion` also advances on metadata edits. The source reads the content timestamp, version and immutable blob hash from the same household-scoped file row. For managed files, `ContentMeta.modified_at` starts at the stored file mtime. For existing files, that mtime is the last available estimate. Renames and moves preserve it. Replacing the bytes records the server time, at least one microsecond after the previous content timestamp even if the client supplied a future mtime.

Contract: additive (new contribution kind, new service accessor, new `Manifest` field, new types) → the next minor of `MODULE_CONTRACT_VERSION` (whichever MVP change lands first takes 1.1.0; this change does not assume a number, F25). No release exists yet, and `stube-sdk` keeps the contract at 1.0.0 until the first one, so group 1 adds the types without a bump; the WIT documents carry `stube:core@1.0.0`. The guest export is the interface `content-source` (`open-content`), and the calling module and scope are implicit in the host call, as in `authz.wit`. WIT (`manifest` gains `content-reads: list<string>`):

```wit
interface content-types {                             // the package also holds authz-types
  use wasi:io/streams@0.2.0.{input-stream};
  use authz-types.{timestamp};
  variant byte-range { full, starting-at(u64), bounded(tuple<u64, u64>), suffix(u64) }
  record content-meta { size: u64, media-type: option<string>, etag: string, modified-at: timestamp }
  record content-read { meta: content-meta, first: u64, last-exclusive: u64, body: input-stream }
  record problem { type-uri: string, status: u16, detail: option<string> }
  record content-source { object-type: string }       // contribution record
}
interface content {                                   // host import; scope and caller implicit
  use content-types.{byte-range, content-read, problem};
  read: func(object: string, range: byte-range) -> result<content-read, problem>;
  read-for: func(object: string, via: string, range: byte-range) -> result<content-read, problem>;
}
interface content-source {                            // guest export
  use content-types.{byte-range, content-read, problem};
  open-content: func(object: string, range: byte-range) -> result<content-read, problem>;
}
```

**Readers** (module contract 1.48). The core opens a source in one scope of its own, so a source could not tell a person from a job. `ContentSource::open_for(…, reader)` names the reader: `account` (a person, or an agent or service that acts for one), `link` or `background` (job or event). It says how to serve a read the core has already authorized, not whether the reader may see the object. The default calls `open`, so an existing source compiles and works as before. Files (D29), Photos and Music need the difference: a job may use fewer turns on a disk than people do. The enum is `#[non_exhaustive]`; a source that refuses some readers refuses an unknown one too. WIT: `enum content-reader` and `open-content-for` in `content-source`.

**Presence** (module contract 1.45). A module that keeps data about other modules' objects misses their events while a household has it off, and `read` answers `not-found` for a missing, a trashed and a turned-off object alike. `Content::presence(scope, objects)` therefore answers `present`, `trashed`, `gone` or `unknown` for up to a batch of objects of one type, in their order. The core lets only a `Job` or `Event` actor of a module ask that declares the type in `content_reads` and subscribes to its events, which would have told it the same; a principal gets `forbidden`. It answers `unknown` while the owner is off and for a type without a source, passes an error of the source on, and treats a wrong number of answers as `internal`. The default of a source is `unknown`. A caller may delete its data on `gone` only. Files answers from its rows, so an offline mount changes nothing: no row is `gone`, a row in the trash or below a trashed folder is `trashed`, any other is `present`. The steps of catching up are shared by every module that needs them, as `stube_sdk::catch_up` (module contract 1.46, no WIT change: a component compiles it in). A module gives it a page of its objects and the code that hides, shows or deletes what depends on one. WIT: `enum presence` with `object-presence` in `content` and `source-presence` in `content-source`.

### D16. Search and activity

- `SearchSource`s `files/file` and `files/folder` (permission `view`, no embedding spaces). `IndexDocument`: `title` = name; `body` = for managed `text/*`, `application/json`, Markdown and CSV files up to the configured cap (at most 1 MiB), the first 256 KiB of UTF-8 text (invalid UTF-8 dropped), otherwise empty (a zero-byte file is indexed by title without reading its blob). External files are indexed by metadata only until task 24.3 provides safe reads. No path and no ancestor IDs are indexed, because snippets and facet values reach every caller who can view the document (D27); `revision` = `version`; facets `kind` (`file|folder`), `media` (major type), `space` (space UUID), `origin`. Indexing runs in a `files.index` job (dedup per node) so text extraction never runs in a request. Trashed nodes are removed; restored ones re-indexed (subtree sync): for files it publishes the per-file events, and for each folder below the changed one it bumps the version and enqueues `files.index` directly, because a removal tombstones the revision and a restore needs a higher one. Folders below get no event, so subscribers of `folder.trashed` and `folder.restored` see only the folder the user acted on. `DocumentSource` pages live nodes for reindex.
- **Lost content.** A text file whose blob or blob reference is gone, or whose content fails its check, is indexed without text, so that one lost file cannot stop a rebuild. The whole content is read (at most 1 MiB), because only then the store checks it. Every other error is temporary: the job or the rebuild fails and tries again, and no document loses its text. The cursor of the `DocumentSource` carries the number of lost files, so a rebuild writes one log line. A new version brings the text back; the same content stored again does so with the next rebuild.
- `GET /search?q=&folder=&media=&cursor=` and `files_search` call `ctx.search().query` with types `files/*`, so results stay authz-filtered by the core. With `folder` (after `view` on it; a trashed folder, or one below a trashed ancestor, answers `not-found` like an invisible one, because trashing keeps its tuples), Files keeps only hits whose ancestor chain contains the folder, scanning at most 200 core hits per request in total, however short the core's pages are, for ranked queries and browse (empty `q`) alike. One budget serves both because it bounds the ancestor lookups one request may spend, and a ranked query has nothing beyond it: the core serves at most 200 ranked hits per query, while a browse can go on. A scan that reaches the budget answers `truncated: true`, which means the page *may be incomplete*, not that more matches exist: the core cannot tell exactly 200 hits from more. The response carries the core's cursor only when the core has one (a browse does, a ranked query ends at its 200 hits), so clients must not expect a cursor with `truncated`. Result titles and subtitles come from Files' resolver, so paths are truncated to what the caller can view.
- Activities (actor = the principal's account; none for scans and jobs): create → `Create`; content replace and rename → `Update`; move → `Move` (origin old parent, target new parent); trash → `Delete` (origin parent); restore → `Add` (target parent); copy → `Create` of the new node. Folder uploads of many files aggregate at read time (search-and-activity D7).

### D17. Resolver, client surface, settings

- `ObjectResolver`s for `files/file`, `files/folder`, `files/mount`: `title` = name (the caller's own home root: "Home"; somebody else's: their name, see `object-resolution`), `subtitle` = space name and the parent path truncated to the caller's visible ancestors (D27), `icon` from the `stube_ui` file-type icon set by media type, `mime`, `deep_link` = the module-qualified route itself, `/files/file/{id}` or `/files/folder/{id}`; `web_url` = `<public_url>/app<deep_link>` (F6). Trashed nodes resolve as not found.
- `ClientSurface`: nav `{name: "Files", icon: "folder"}`; routes `/files`, `/files/space/{id}`, `/files/folder/{id}`, `/files/file/{id}`, `/files/trash/{space}`, `/files/shared`, `/files/mounts`, `/files/save`; `open_with: [{mime: "*/*", route: "/files/file/{id}"}]` (fallback viewer); `share_targets: [{mime: "*/*", route: "/files/save"}]`.
- `SettingsSchema`: household `{trash_retention_days: integer 1–365 = 30}`; account `{default_view: "list"|"grid" = "list", show_hidden: boolean = false, sort: "name"|"modified"|"size" = "name"}`.

### D18. MCP tools

All tools are `ToolSpec`s with `rest_counterpart` and a `ParityCase`; outputs are `UserControlled` (names are user text). Read-only tools: `readOnlyHint`, idempotent.

| tool                       | annotations / exposure                        | REST counterpart                       |
| -------------------------- | --------------------------------------------- | -------------------------------------- |
| `files_list_spaces`        | read-only                                     | `GET /spaces`                          |
| `files_list`               | read-only                                     | `GET /folders/{id}/children`           |
| `files_stat`               | read-only (`id` or `ids`, includes `path`)    | `GET /nodes/{id}`, `POST /nodes/stat`  |
| `files_search`             | read-only                                     | `GET /search`                          |
| `files_read`               | read-only; text ≤ 1 MiB as text, else base64 ≤ 1 MiB, larger → 413 `payload-too-large` with `detail` pointing at the REST URL | `GET /files/{id}/content` |
| `files_create_folder`      | idempotent                                    | `POST /folders`                        |
| `files_write`              | `content` text or `content_base64` ≤ 3 MiB decoded; create (`parent`, `name`) or replace (`id`, `if_match`) | `POST /files`, `PUT /files/{id}/content` |
| `files_move`               | rename and/or move                            | `PATCH /nodes/{id}`                    |
| `files_copy`               |                                               | `POST /nodes/{id}/copy`                |
| `files_trash`              | not destructive (reversible), idempotent      | `DELETE /nodes/{id}`                   |
| `files_list_trash`         | read-only                                     | `GET /spaces/{id}/trash`               |
| `files_restore`            |                                               | `POST /trash/{id}/restore`             |
| `files_delete_permanently` | destructive, `DeletesData`                    | `DELETE /trash/{id}`                   |
| `files_empty_trash`        | destructive, `DeletesData`                    | `DELETE /spaces/{id}/trash`            |

`files_list_trash` takes a space UUID or, when omitted, lists the caller's own Home. `files_restore` always asks approval; its approval target names the visible item, bounds displayed names independently, uses one fixed generic label for a hidden or missing item before resolving a destination, and preserves the destination visibility warning. Without `parent` it checks the original folder's visibility before liveness: a hidden or missing original folder gets invariant original-or-main wording, a visible folder below a hidden ancestor keeps its name with neutral main-folder wording in every state, and neither branch names the root; only a fully visible chain may use liveness for detailed wording. Explicit visible folder names do not vary with hidden ancestor liveness, while a fully visible trashed explicit destination keeps the generic folder wording. The confirmed transaction re-resolves the destination (explicit parent, else live original parent, else space root) and rechecks authorization, with no SDK extension. `files_write` and `files_copy` with external sources go through `Blobs::put`; the MCP request size limit (`max_request_bytes`, 4 MiB) bounds `files_write`. Parity for `files_write` compares the resulting node (REST side: upload then `POST /files`). The `ResourceSpec` `files/file` (`listable: false`) returns text or blob contents up to 4 MiB, else `-32602` with a `payload-too-large` problem. REST-only by design: spaces administration, the server admin's mount routes (step-up; the household's mount tools are in change `manage-mounts`), `/changes` (client sync), archive (binary stream). Sharing uses the core tools; share-link creation has no MCP tool at all (authorization).

### D19. Portability (`Exporter`)

Format `{name: "files", standard: "plain files", ext: "*"}`. Household export writes, for every space, `files/<space dir>/<path>` with original bytes (managed only), where `<space dir>` is the shared space's name or `home-<account uuid>` (the same form as the D7 blob hint; usernames are not D4-validated and a member can change theirs, so a username must never become a path segment); account export writes the account's home only. Shared space names and node names are D4-validated, and the exporter re-checks every segment of every entry path (non-empty, no `/`, `\`, NUL or control characters, not `.` or `..`) before `ExportSink::file`, failing the export with `internal` if one fails, so no entry can leave `files/`. `files/index.json` maps each `home-<account uuid>` directory to the account's username at export time for readability. collisions after export path sanitising (case-insensitive file systems are not assumed) cannot occur because siblings are unique by `name_key`. `files/index.json` lists every exported node `{id, path, media_type, size, blake3, created_at, modified_at}` and every external mount `{id, config_id, folder_path}` without host paths; external content is not exported (it already is a plain directory on the host). Trash is not exported. Modification times are set in the ZIP entries. Blob storage's per-household `manifest.jsonl` keeps working as the no-Stube recovery path because every reference carries a path hint (D7).

### D20. Purge, membership hand-over, household deletion

- **Module purge** (R51): Files uses the default purge (all `m_files` tables in reverse FK order). Blob references, tuples, search documents and activities are purged by their owners' `module.purged` subscribers. Host directories of mounts are never touched.
- **Member leaves** (`dev.stube.core.membership.removed`, household subscriber `files.member-removed`): the departed account's home space is handed to the household owners (`Authz::list_subjects(core/household:H, "own")` in the delivery transaction): `account_id = NULL`, `orphaned_from = <account>`, the root's `owner` tuple replaced by one `owner` tuple per current owner, written with `Authz::write_scoped` (D24). The space appears to household owners as "Home of <former member>"; they can move content out or delete it. The departed account's WebDAV locks are deleted. Blob charges move to the owner by blob-storage's own subscriber.
- **Household deletion** (amends identity's hard delete, F34; implemented in group 17): before identity's recurring job hard-deletes a `core.households` row, it runs, for every compiled-in module, the module's `PurgeHook` or the default purge in a host-minted `HouseholdTx` for that household (module tables have no instance scope, so `InstanceTx` cannot see them), batch by batch; the row is deleted only when every module schema is empty for the household.

### D21. Web UI bundle

Behaviour is specified in `files-web-ui`; implementation follows client-architecture's module UI contract (ES module `mount(el, ctx) -> { unmount() }`, served at `/ui/modules/files/<hash>.js`, framework-neutral; Files uses Svelte 5 through the import map). Key choices:

- **Views:** sidebar (Home, shared spaces, Shared with me, Trash per space, Mounts for admins), main pane (list or grid, sortable columns name/modified/size/kind, virtualised for 10 000+ rows, paging with the sealed cursor), breadcrumb bar, details panel (metadata, sharing, activity for the node), upload queue.
- **Live updates:** subscribes to `StateChange` through the shell and calls `/changes` for the displayed space. Until the shell delivers the shared event stream (client-architecture group 22), the same follower checks the displayed space ten seconds after a successful catch-up in a visible tab and on return to the tab. It uses the same opaque state, single in-flight request and retry backoff. An empty delta never triggers a listing. A denied space check rechecks the folder itself, which may have a separate grant. This covers folders under a visible space root. Per-share collections remain an open question.
- **Upload:** drag-and-drop of files and folders from the OS (DataTransfer items, `webkitGetAsEntry` directory traversal, created as `POST /folders` ensure-path then uploads), the picker, and paste; resumable through the shell SDK's upload client (or a Files-local client implementing blob-storage's protocol if the SDK has none); 3 parallel uploads, BLAKE3 computed in a worker for `Stube-Blake3`. The queue lives in module scope, which the shell keeps because it imports each bundle once per page, so it keeps running when every Files window is closed; it reports through `ctx.progress(taskId, {label, done, total})`, which the shell renders in the tray (F7). It does not use a background surface, so it never displaces the music mini-player.
- **Drag between windows:** dragging nodes sets `application/x-stube-object` with global IDs; dropping onto a folder moves (copy with Ctrl/Option); dropping `stube:files:file:*` IDs from other windows works the same; other object types are refused with a visible hint.
- **Move without dragging:** a "Move to…" button (shown while items are selected) and an action-sheet row open `MoveDialog`, a folder browser built from the listing, path and spaces calls the window already makes, with a "Move here" button for the folder shown. It reuses `moveNode` and gives each item one `Idempotency-Key` for the attempt, kept for "Try again" and dropped when the destination or the items change; a retry sends only the items not yet moved. It checks `delete` on the items when it opens and `edit` on the destination it shows through `POST /api/v1/authz/check`, only to disable the button early; the server's answer to the `PATCH` stays authoritative. No endpoint, SDK member or contract version changes (A8 in `mobile-apps`).
- **Keyboard:** WAI-ARIA grid for the list, tree for the sidebar; the full key map is in the spec.
- **Open with:** Enter or double click opens a folder in place and a file through the shell's open-object, which chooses the module whose `open_with` matches the media type (Photos for images, Music for audio); Files' own viewer shows text, images, audio and video natively with the download endpoint, draws PDFs itself (`files-open-known-types` design D8), and otherwise offers download.
- **Link mode:** mounted by the shell's share page with a link principal: read-only, no sidebar, the linked node as root, download and folder ZIP.
- **Phone collapse:** single pane with a back stack, long press to select, an action sheet instead of context menus.
- **Save shared files:** the share target `/save` picks a folder with the folder browser shared with "Move to…" and queues the shared `File`s on the same upload queue (D28).

### D28. Save shared files (`/files/save`)

`Files` declares the share target `*/*` at `/files/save` (D17); this decision defines what the route does. It is a Files-only change: no endpoint, authorization type or core contract changes. Claims (below) are the one input that depends on the web contract: Files declares `^1.3` in its bundle manifest (`web/vite.config.ts`), the range that starts where `Intent.uploads` was added.

- **Input.** The route reads `ctx.intent` once at mount. A `share` intent carries `files: File[]` (`@stube/sdk` `Intent`), so a host that delivers an operating-system share must hand the bundle `File` objects. Files does not read `objects`. It also reads an optional `uploads: UploadClaim[]` (`@stube/sdk` from contract 1.3.0, owned by mobile-apps A17): the files the host already uploaded. Files validates every entry again, since the host is another bundle's code, skipping and counting those that are not a claim. `files` come first, then `uploads`.
- **Screen.** `SaveToFiles` shows the shared names and sizes and a `FolderPicker` (the folder browser extracted from `MoveDialog`: spaces, folders, Up, destination line with a reason, the `edit` check per folder; `MoveDialog` and `SaveToFiles` are its two consumers). `SaveToFiles` adds its own refusals: an external disk is read-only, as for drops (`canReceive`).
- **Saving.** "Save here" first reads the folder (`getNode`) and checks `edit` (`allowed`), then queues one `UploadRequest` per file with the folder as parent on the module-scope `UploadQueue`, which already uploads resumably and consumes the upload's claim with `POST /files {blob}`. The queue reports through `ctx.progress`, so the tray shows the upload and it keeps running when the window closes, as for any upload. `add` answers the ids of the items it queued so the screen can show only its own.
- **Retry without duplicates.** `on_conflict` stays `rename`: a clash keeps both files and replaces nothing. Each queue item holds one `Idempotency-Key` for its create across manual retries, so a create whose answer was lost (a broken connection or a 5xx, which the server does not store) is answered again from the stored 201 instead of making `name (1)`. Once the server answered definitively (it stores every other status), the item takes a fresh key, so "Try again" after a 403 is a new request and not a replay of the refusal. A double activation is ignored: the screen leaves its picking state at the first.
- **Failures.** A refused or failed item stays in the list with the problem title, "Try again" (`UploadQueue.retry`, resuming at the server's offset) and, for the whole set of failed items, "Choose another folder" (cancel them, pick again, queue new requests for the same `File`s).
- **Cancel.** Before saving, Cancel closes the window without a request. After saving started, each item can be cancelled, which releases its staged upload.
- **Claimed files.** `UploadQueue.add` also takes a `ClaimRequest {claim: {name, type, blake3, size, claimExpiresAt}, parent}`, for a file the host already uploaded (mobile-apps 26.2). Such an item sends no bytes and is not counted in the tray: it only creates the file with `POST /files {parent, name, blob: <blake3>, media_type?, on_conflict: "rename"}` (no `modified_at`, which the claim does not carry) and the item's one `Idempotency-Key`, so a lost answer is retried without `name (1)` and a refusal such as 403 is retried with a fresh key like any create. A claim whose `claimExpiresAt` has passed, or cannot be read, fails at once without a request. A 404 on the create (the server cannot tell an ended or unknown claim from a hidden folder) fails the same way. Both are final: `UploadItem.retryable` is false, `retry` does nothing, and the item says to share the file to Files again. The server stays the authority on the claim and on `edit` of the parent.

**Claims (mobile-apps 26.2).** `mobile-apps` D10 says the app uploads shared files "before the module sees them as upload claims". Files takes those as `uploads` and saves them through the queue's `ClaimRequest` ("Claimed files"), with no second upload and no fake `File`. A claim that ended before "Save here" is not offered and is said to need a new share; if every shared item ended or was unreadable the route says "Nothing left to save". A claim that ends later fails for good (see "Claimed files"): the row says to share again, has no "Try again", and "Choose another folder" leaves it behind with a line saying so. Other refusals, partial failures, double activation and lost answers behave as for files. **Contract range (amends the earlier "no contract change").** The bundle declares `^1.3`, so the mobile host can tell before it uploads anything that Files takes claims (`ModuleHostRegistry.acceptsUploads`), and a host that speaks 1.2.0 or older answers `needs-newer-app` instead of running a bundle that would never receive claims. The web shell implements 1.3.0, so Files on the web is unchanged; a mobile app older than the 1.3.0 host page cannot open Files until it is updated.

### D29. Mounted files for Photos and Music (#2824)

Files knows the files of a mount from its scan; Photos and Music list them but cannot read them. They are served in steps: the reader (D15); mounted files for people through other modules; the switch and the turn for jobs together with Music; then Photos. Music comes first because it reads only parts of a file. No step writes to the disk.

- **Readers.** An `account` reads a mounted file as in Files. A `link` gets `not-found`, also through an album, whose previews it may see because the person who shared the album chose the photos. A Files link shows no preview of a mounted file. A `background` reader is served since the step of Music, unless the switch of the mount is off. Files serves the jobs of every module, because a source does not learn whose job reads; so the jobs of a single asset in Photos pass over mounted files. A file passed over gets no failed job and no mark that it was seen, so the run for mounted files finds all of them, also in folders attached long before. Refused as well is a reader Files does not know, and `open`, which names none.
- **Turns.** A job may hold one of the eight turns of a disk, so seven stay for people.
- **Switch.** Each mount has a switch for this reading. It comes with the first step in which jobs read, and names only the modules that do: "Read for Music" first, "Read for Photos and Music" once Photos reads. One stored setting covers both, so whoever turned it off keeps it off for Photos. It is on by default and also for mounts that exist already; the release notes say so, because their disks are read after the update. The admins who manage the mount can turn it off on the Mounts page, over REST and MCP. Off means `files:mount-unavailable` for background readers from their next read on. A song is read in parts, so one that is being read may stop between two parts; it then waits like the others and has not failed. A change of the switch publishes `mount.updated` in the same transaction, so a module that subscribes to it reads at once and does not wait for its schedule. Setting the value it has already publishes nothing.
- **One list, one file at a time.** Mounted files get no job each. The rows in Photos and Music are the list, so files scanned or failed before this change are included. One job per household and module takes the next file that is not done. It has its own queue with one file at a time, because priority alone does not keep it behind uploads: the queues share turns between priorities. After a bounded number of files or minutes it queues itself again, so a restart loses little and a second household does not wait for a whole library. A higher number needs a measurement first.
- **Waiting is not failing.** A disk that is away, hangs or is switched off uses up no attempt of a file. The run goes on with the folder that waits longest, so it reaches the files of every other disk. The same holds for a film whose copy does not fit into the free scratch space, which the run asks before it reads the film; films come after all photos. Only a file that cannot be read as a photo, film or song is marked failed, until it changes.
- **Room.** Previews of mounted photos go to Stube's own disk. Uploads never lose their room to them: a job is told that less is free, by 10 GiB or a tenth of the disk, whichever is less, on top of the reserve, and the same of the household's quota. The run asks before each photo and stops when a photo's previews would not fit. Nothing counts as failed, and the five-minute schedule goes on when there is room.
- **Leaving.** When a file is gone or its mount is detached, its previews, tags and place in the timeline go too. A member whose access ends no longer sees them.
- **Progress.** Photos and Music each show the admins who manage mounts how many files are done and how many there are. Counts only, no names. Photos also says when its photos wait for room on the server's disk. Files does not know these numbers, and the core gets no addition for them.

### D22. Problem types

| type                                          | status | when                                                                 |
| --------------------------------------------- | ------ | -------------------------------------------------------------------- |
| `urn:stube:problem:files:name-conflict`       | 409    | sibling with the same `name_key` and `on_conflict: fail`; extension `existing` |
| `urn:stube:problem:files:cycle`               | 409    | move into itself or a descendant                                      |
| `urn:stube:problem:files:too-deep`            | 409    | resulting depth > 32                                                  |
| `urn:stube:problem:files:not-a-folder`        | 409    | parent, destination or listing target is a file                       |
| `urn:stube:problem:files:not-trashable`       | 409    | space root or mount folder                                            |
| `urn:stube:problem:files:cross-space-move`    | 409    | a folder moved into another space (space is derived from the chain)   |
| `urn:stube:problem:files:space-not-empty`     | 409    | deleting a shared space with content or trash                         |
| `urn:stube:problem:files:locked`              | 409    | REST/MCP write to a node WebDAV-locked by another account             |
| `urn:stube:problem:files:read-only`           | 403    | write into, rename in, trash in or move out of an external subtree    |
| `urn:stube:problem:files:mount-unavailable`   | 503    | reading from a mount that is `unavailable`; `Retry-After: 300`        |
| `urn:stube:problem:files:mount-not-ready`     | 409    | `POST /mounts/{id}/scan` for an `unavailable` or `removal_held` attachment before 27.2/27.3 add the recovery and removal-confirmation bodies |
| `urn:stube:problem:files:already-attached`    | 409    | second attachment of one configured mount in a household              |
| `urn:stube:problem:files:removal-count-changed` | 409  | `confirm_removals` differs from the held count                        |
| `urn:stube:problem:validation`                | 400    | invalid name, missing fields, bad `on_conflict`, bad cursor           |
| `urn:stube:problem:not-found`                 | 404    | invisible, missing, trashed (outside trash routes), unknown blob claim |
| `urn:stube:problem:forbidden`                 | 403    | visible but not permitted; link principal on a refused route          |
| `urn:stube:problem:precondition-failed`       | 412    | `If-Match` mismatch                                                   |
| `urn:stube:problem:payload-too-large`         | 413    | MCP content limits                                                    |
| `urn:stube:problem:insufficient-storage`      | 507    | quota on server-side writes (`scope` from blob-storage)               |
| `urn:stube:problem:cannot-calculate-changes`  | 410    | `/changes` state too old or from another epoch                        |
| `urn:stube:problem:idempotency-key-reused`    | 422    | same key, different request                                           |
| `urn:stube:problem:blobs:range-not-satisfiable` | 416  | download range outside the content                                    |

### D23. Owned data, events, configuration, spec rules

- **Owned:** schema `m_files` with tables `spaces`, `nodes`, `mounts`, `dav_props`, `dav_locks`.
- **Emitted:** D10 table. **Consumed:** `dev.stube.core.membership.removed`, `dev.stube.core.module.enabled` (files only).
- **Jobs:** `files.index`, `files.copy-tree`, `files.purge`, `files.subtree-sync`, `files.blob-hints`, `files.mount-scan`, `files.mount-detach`, `files.mount-recover` (recurring 5 min, fanned out to every household with the module; the handler no-ops where nothing changed, since `RecurringJob` cannot filter on state), `files.mount-periodic` (recurring every minute, enqueues scans whose `scan_interval` has elapsed and the directories its watchers recorded), `files.trash-retention` (daily, per household), `files.dav-lock-sweep` (hourly, per household).
- **Configuration:** `[modules.files]` `enabled`, `external_mounts.<id>.*` (D14), `max_text_index_bytes` (default 1 MiB), `copy_sync_limit` (default 500).
- **Metrics:** `stube_files_mount_state{mount,state}`, `stube_files_mount_scan_duration_seconds`, `stube_files_mount_entries{mount}`, `stube_files_mount_watch_degraded{mount}`, `stube_files_dav_requests_total{method,status}`.
- **Spec rules:** every read and write requirement has an authorization-denied scenario; each MCP tool has a parity scenario; each mutation has an `Idempotency-Key` retry scenario (REST through the gateway's `Replay` mode, MCP through `idempotency_key`); WebDAV routes carry no idempotency (protocol routes, api-gateway) and rely on `If-Match`/locks.
- **OpenAPI:** every REST route is documented; the Dart client is regenerated (tasks group 31).

### D24. Writes from job and event scopes (core amendment, F3)

Jobs and event deliveries run with a host-minted `TxScope` whose actor is `Job` or `Event`, but `Authz::write`, `Authz::remove_object` and `Blobs::reference` take a `&Principal`. Files (scan, copy-tree, purge, detach, member hand-over), Photos (ingestion) and Music (library) all write tuples or attach blobs from such scopes, so this change amends authorization and blob-storage with additive methods (next minor of the contract):

```rust
// stube_sdk::authz::Authz (additive)
fn write_scoped<'a>(&'a self, tx: &'a mut HouseholdTx, scope: &'a TxScope,
    add: &'a [TupleWrite], remove: &'a [TupleKey]) -> BoxFuture<'a, Result<(), AuthzError>>;
fn remove_object_scoped<'a>(&'a self, tx: &'a mut HouseholdTx, scope: &'a TxScope,
    object: &'a ObjectRef) -> BoxFuture<'a, Result<(), AuthzError>>;
// stube_sdk::blobs::Blobs (additive)
fn reference_scoped<'a>(&'a self, tx: &'a mut HouseholdTx, scope: &'a TxScope, hash: &'a BlobHash,
    owner: &'a GlobalId, receipt: &'a PutReceipt, hint: Option<&'a str>) -> BoxFuture<'a, Result<(), BlobError>>;
```

- The scope's actor must be `Job` or `Event` (a request scope keeps using the principal methods; otherwise `AuthzError::Forbidden` / `BlobError::NotFound`), and the scope's household must equal the transaction's.
- `ctx.authz()` becomes bound to the calling module like `ctx.blobs()`. A scoped write is refused unless every written or removed tuple's **object** type belongs to the calling module (`files/*` for Files); subjects may be any valid subject, validated as for `write` (share-role subjects must still be members).
- Audit rows get `actor_type = 'system'`, `actor_id` NULL and `client_id = "module:<id>"`; `acl_epoch` and revisions move exactly as for principal writes.
- `reference_scoped` accepts only a `PutReceipt` (its provenance already binds module and household); the reference gets `account_id` NULL, so it is charged to the household. `Grant::Source` is not added.
- WIT: `authz.write` and `authz.remove-object` already take the actor from the host call context, so a guest job's call maps to the scoped variant; `blobs.reference-scoped` is a new function taking the receipt resource.

### D25. Instance-admin routes and instance settings for modules (core amendment, F14)

Brief decision 3 says an instance admin decides which households may use a mount, and on TrueNAS the configuration file is not edited by hand. Instance-admin tokens have no household, and modules can neither mount routes outside `/api/<id>/v<major>/` nor touch instance-scoped rows, so the core grows two additive pieces (serving the cross-cutting concern "instance administration", brief decision 10):

- **Instance-admin module routes** (api-gateway): `RouteSpec` gains `instance_admin: bool` (default false). Such routes mount under `/api/v1/admin/<module>/…`, require scope `instance:admin` (and step-up for unsafe methods, as identity's admin routes), skip household binding and the household module check (the instance-level enablement still applies), and appear in OpenAPI with the `admin` tag. The gateway ignores `Idempotency-Key` there (no household, R29), so such routes must be full-state sets.
- **Instance settings** (core-foundation): table `core.module_instance_settings (module_id text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now(), updated_by uuid NOT NULL)` with `core.enable_instance_scope(…, '{SELECT,INSERT,UPDATE}')`; SDK service `ctx.instance_settings()` with `get() -> Value` (the calling module's own document only, from any scope, cached 5 s), `put(principal, value)` (only for a principal holding `instance:admin`, validated against the module's `InstanceSettingsSchema` contribution) and `patch(principal, merge_patch)` (RFC 7396, applied in the store's transaction under a row lock, so two writers of one document never lose each other's member).

Files uses them for two routes (REST only; mount administration is not an agent task, R43):

- `GET /api/v1/admin/files/mounts`: every configured mount with `id`, `path` (instance admins may see host paths), `read_only`, `configured_households`, `admin_households`, `effective_households`, `state_at_startup` (`present`, `missing` or `unreadable`).
- `PUT /api/v1/admin/files/mounts/{id}/households {households: [uuid…] | ["*"]}`: replaces the admin list for one configured mount (404 for an unknown id). Effective households = configured ∪ admin list. Removing a household makes its attachment `unavailable` within five minutes (`files.mount-recover` re-reads the effective list), never deletes rows.

Client-architecture's instance Admin app renders an "External storage" section from these routes; distribution may set `households` in the configuration as well.

### D26. Notifications (Part C)

Files declares the `notify` capability and contributes the `NotificationKind` `files.mount-unavailable` here. The second kind, `files.folder-shared`, is specified and built by notifications-and-outbound (D13 and group 33); the core derives no share notice.

| kind                        | category (title)          | defaults (in-app / push / email) | urgency | sent when                                                                                       | recipients                                                                     |
| --------------------------- | ------------------------- | -------------------------------- | ------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `files.mount-unavailable`   | `storage` ("Storage")     | on / on / off                    | High    | an attachment becomes `unavailable` or `removal_held` (D14)                                      | household owners and admins (`list_subjects(core/household:H, "manage")`)      |

- `files.mount-unavailable` is sent by the job that changes the state, in its transaction, with `subject` = the mount folder, `dedup_key` = `mount:<id>:<state>:<since>`, and a fixed text naming the folder and the state (no host path).

### D27. Visible-ancestor rule (security review)

A member who can view a nested node (for example `2026` shared from `A/Trips/2026`) must not learn the names or IDs of ancestors they cannot view. Every user-visible path and parent reference goes through one helper, `visible_path(principal, node)`: walk the ancestor chain (D5), `check_batch(view)` on it, and keep the suffix that starts at the highest consecutive visible ancestor. It is used by:

- `GET /nodes/{id}/path`, stat and batch stat (`parent` is null when the caller cannot view the parent), listings (the listed folder is visible, so children's `parent` is too), `files_stat`;
- the trash listing's `original_path` ("…/" prefix for the cut part), `original_ancestor_ids` (global folder IDs of that same filtered chain, root first and never hidden IDs; empty when the immediate parent is missing or not visible, even when a higher folder is visible) and `parent`; a hidden intervening folder cuts the chain there, so a client cannot order items across the gap and an item may return to the space's main folder;
- the resolver subtitle, and therefore search results, activity rendering and notification subjects;
- `/changes` (IDs only) and the web UI, which only use the endpoints above.

Server-side event data and snapshot records keep the full path and parent for trusted subscribers; those events are not client-visible (D10). Search documents contain no paths or ancestor IDs (D16).

## Amends

- **core-foundation, appendix "Module walkthroughs", Files:**
  - "`JobKind` thumbnailing" is dropped: derived data belongs to the deriving module (brief decision 2); Files has no thumbnails in the MVP.
  - Events are `created|updated|moved|trashed|restored|deleted` for `file` and `folder` (not only `created|updated|deleted`), plus `mount` events.
  - "WebDAV sync tokens embed `acl_epoch`" is not needed: the MVP implements no RFC 6578 sync; `/changes` states carry the epoch through the gateway.
  - Tools are the D18 set; `files_search` and `files_read` keep their names.
  - `Exporter` writes the tree under `files/<space>/` (not the bare original tree) because spaces can share names with paths.
  - The contract range is the next minor that contains D15, D24 and D25 (F25).
  - `deep_link` is the module-qualified route and `web_url` is `<public_url>/app<deep_link>` (F6).
- **core-foundation D3, D2 and blob-storage D1:** new contribution kind `ContentSource`, service `Content` with `read` and `read_for`, and the `Manifest.content_reads` declaration (D15), next minor; implemented in groups 1–2 and 33.
- **authorization D1 and blob-storage D1:** `Authz::write_scoped`, `Authz::remove_object_scoped`, module-bound `ctx.authz()`, and `Blobs::reference_scoped` with `Grant::Receipt` (D24); group 34. Photos and Music cite that group.
- **api-gateway D2 and core-foundation:** instance-admin module routes under `/api/v1/admin/<module>/` and `core.module_instance_settings` (D25); group 35.
- **identity, household hard delete:** module schemas are purged before the household row is deleted (D20, F34); group 17.

## Cross-change needs

- **photos, music:** subscribe to `dev.stube.files.file.*` (and `folder.*` for folder paths) with `backfill: true`, treat `trashed` and `deleted` as removal and `restored` as (re)appearance, honour `subjectversion`, declare `content_reads: ["files/file"]`, and read every file's bytes through `ctx.content()` (Photos' originals for album viewers and link visitors through `read_for` with the asset as `via`); they cite group 34 for tuple writes and receipts from job and event scopes. Drags of photos or tracks should also carry the underlying `stube:files:file:*` ID so dropping on Files works.
- **mobile-apps:** the Photos app's backup uses `POST /api/files/v1/folders {space: "home", path: "Photos/<device name>", ensure: true}` (one flat device folder, F31), then uploads and `POST /files` with `on_conflict: "fail"`, treating a 409 whose `existing` file has the same `blake3` as already backed up (`skip_if_same` does the same in one call); listings carry `blake3`; it needs `files:write` and `core:write` scopes.
- **client-architecture:** the module UI contract members Files relies on (window title and badge setters, open other objects by global ID with open-with dispatch by MIME type, `application/x-stube-object` drag and drop, `ctx.progress` for the upload queue, `StateChange` subscription), the public share page `/s/#<token>` that mounts the Files bundle in link mode, the household Apps admin showing `content_reads`, and an "External storage" section in the instance Admin app on the D25 routes.
- **distribution:** the TrueNAS app maps each external mount's host dataset read-only into the container at the configured `path`, may map an optional `households` list, uses the id rule `^[a-z0-9][a-z0-9-]{0,23}$`, and documents raising `fs.inotify.max_user_watches`.
- **notifications-and-outbound:** the `files.mount-unavailable` kind (category `storage`); the `files.folder-shared` kind (category `sharing`) is its group 33.
- **core-foundation:** a module needs read access to `server.data_dir`, `blobs.path`, `blobs.staging_dir` and `server.master_key_file` to refuse overlapping mount paths (D14); either `validate_config` receives them or the core performs this check for any module-declared host path.

## Risks / Trade-offs

- [Recursive ancestor queries on every request] → bounded at depth 32 by primary-key probes, the same bound authorization's walk uses; authorization walks the chain and caches it.
- [Subtree events after trash are asynchronous] → Photos may show a trashed photo for seconds; the subtree job is deduplicated and resumable, and current-state events converge after a fast restore.
- [Copies via `Grant::Via` are charged without a quota reservation] → blob-storage charges the account but `reference` does not check the quota; a member can exceed their account quota by copying shared files. Accepted for the MVP; noted for blob-storage.
- [Mass-removal guard can hold legitimate large deletions] → admins confirm with one call; the threshold (25 % and > 100 rows) is documented.
- [`(dev, ino)` of a ZFS dataset root may change across pool imports] → the mount goes `unavailable` until an admin accepts the new root; no data is deleted.
- [inotify does not see changes made on other hosts] → periodic scans (default 6 h) cover them.
- [WebDAV clients differ (Finder needs locks, Explorer needs `MS-Author-Via`, some send `Depth: infinity`)] → interop tests per client against checked-in representative request fixtures.
- [Download same-origin with the shell] → strict disposition allow list, sandbox CSP and `nosniff` on every content response.
- [Case-insensitive uniqueness rejects names a case-sensitive user expects] → consistent behaviour across Finder, Explorer and Linux clients is worth more; external mounts keep host names.

## Migration Plan

- Forward: migration `m_files/0001_files.sql` creates the schema. Enabling the `files` feature (default) and the module (default enabled per household) needs no data migration.
- Rollback: restore the pre-upgrade database backup and start the previous binary (R23). Blobs written after the backup become orphans and blob-storage's scrub removes them. External directories are never modified, so they need no rollback.
- Ordering: groups 1–2 (SDK addition) land first; module groups carry `Requires:` lines on the core change groups they use; web UI groups also need client-architecture (stated in tasks.md).

## Open Questions

- `/changes` for "shared with me" subtrees (per-share collections) after the MVP.
- Editable share links (file drop) need link principals with `core:write` for uploads, which authorization and blob-storage currently refuse.
- File versions: cheap to add later by keeping released blobs referenced from a `versions` table.
