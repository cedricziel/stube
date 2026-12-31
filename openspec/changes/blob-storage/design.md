# Design: blob-storage

## Context

See proposal.md for motivation. Today `stube-sdk` has only `Module`/`Manifest`/`Registry`, and `stube` serves `/healthz` and `/.well-known/stube`. This is change 7, and it relies on changes 1–6:

- core-foundation:
  - `ModuleCtx` and capability declarations (R50; modules declare `blobs`).
  - `Problem` and the core problem registry, and global IDs.
  - The sectioned config loader (this crate registers `[blobs]`).
  - `TxScope`, `HouseholdTx` and `InstanceTx` (R21), and the RLS helpers (R22).
  - Forward-only migrations in schema `core` (R23).
  - The `core` pseudo-module through which core crates contribute (R26), and the export contract (R56).
- identity: `Principal` (R20) and `core.memberships`. It emits `dev.stube.core.household.deleted` and `dev.stube.core.membership.removed` (R13, R39, R40).
- authorization: `Authz::check` and `core/household#manage` (R8).
- api-gateway: `RouteSpec`/`RouteMeta { scope, extra_scopes, body_limit, streaming, idempotency, … }` (R28), the `Idempotency` trait (R29), OpenAPI and the Dart client.
- jobs-and-events: the `JobKind` and `RecurringJob` contributions, the `Events` outbox, and `EventSubscriber`.
- mcp-host: `ToolSpec` with `extra_scopes`, and `ParityCase` (R42).

## Goals / Non-Goals

**Goals:**

- One write path. Every blob enters through a staged, hashed and verified commit, whether it arrives as a REST upload or through `Blobs::put` from a job.
- Isolation by construction:
  - Every table uses the core-foundation RLS helpers.
  - Every object key starts with the household ID.
  - No unauthenticated path leads to bytes.
  - No household member can learn from any member-visible signal whether another member holds content they cannot view.
- An admin with `ls`, `jq` and `cp` can recover a household's files from the backend alone.

**Non-Goals:**

- Content-defined chunking or sub-file dedup. A blob is a whole file.
- S3 presigned URLs. All bytes go through Stube so that authorization applies.
- Multipart `multipart/byteranges` responses.

## Decisions

### 1. Contract types in `stube-sdk` (`blobs` module)

```rust
pub struct BlobHash([u8; 32]);            // FromStr/Display = 64 lowercase hex chars
#[non_exhaustive]
pub struct BlobMeta { pub hash: BlobHash, pub size: u64, pub sha256: [u8; 32],
                      pub media_type: Option<String>, pub created_at: OffsetDateTime }
#[non_exhaustive]
pub enum ByteRange { Full, StartingAt(u64), Bounded { first: u64, last: u64 }, Suffix(u64) }
#[non_exhaustive]
pub struct BlobRead { pub meta: BlobMeta, pub range: std::ops::Range<u64>, pub body: ByteStream }
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

/// Unforgeable proof that this handle just stored `hash` (no public constructor).
pub struct PutReceipt { hash: BlobHash, household: HouseholdId, module: &'static str } // not Clone

/// Why the caller may attach a blob it did not just `put`.
#[non_exhaustive]
pub enum Grant<'a> {
    Claim,                    // the principal's account holds an unexpired claim
    Via(&'a GlobalId),        // principal can `view` this object, which references the blob
    Receipt(&'a PutReceipt),  // returned by `put` on this handle
}

#[non_exhaustive]
pub enum BlobError { NotFound, ForeignOwner, RangeNotSatisfiable { size: u64 },
                     InsufficientStorage { scope: QuotaScope }, TooLarge { max: u64 },
                     DigestMismatch, Corrupted, Backend(String) }
// From<BlobError> for Problem maps to the table in "Problem types".

pub trait Blobs: Send + Sync {
    /// Server-side write (jobs, derivatives, exports). Same commit path as uploads.
    fn put<'a>(&'a self, scope: &'a TxScope, body: ByteStream, expect: Option<BlobHash>,
               media_type: Option<&'a str>) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>>;
    /// Read through an owner of the calling module that references `hash`.
    fn read<'a>(&'a self, scope: &'a TxScope, owner: &'a GlobalId, hash: &'a BlobHash,
                range: ByteRange) -> BoxFuture<'a, Result<BlobRead, BlobError>>;
    /// Attach in the caller's transaction.
    fn reference<'a>(&'a self, tx: &'a mut HouseholdTx, p: &'a Principal, hash: &'a BlobHash,
                     owner: &'a GlobalId, grant: Grant<'a>, hint: Option<&'a str>)
        -> BoxFuture<'a, Result<(), BlobError>>;
    /// Detach one blob (Some) or all of the owner's blobs (None); returns rows removed.
    fn release<'a>(&'a self, tx: &'a mut HouseholdTx, owner: &'a GlobalId,
                   hash: Option<&'a BlobHash>) -> BoxFuture<'a, Result<u64, BlobError>>;
}
```

`ModuleCtx::blobs()` returns `Result<&dyn Blobs, CapabilityError>`. It fails when the manifest does not declare `blobs` (R50). The handle is bound to the module's ID, and that binding is what enforces `ForeignOwner` and `PutReceipt` provenance. The module performs the authorization check on the owner (`view`) before it calls `read`.

Every grant is a constant-cost check. `Claim` is one primary-key lookup. `Via` is one `Authz::check(p, "view", via)` plus one primary-key lookup on `blob_refs`. `Receipt` is an in-memory comparison. There is no loop over a blob's owners, so timing does not reveal how many owners a blob has, or whether it has any (review finding 4).

WIT mapping (interface `stube:core/blobs@1.x`, versioned with `MODULE_CONTRACT_VERSION`, R49):

| Rust                                                   | WIT                            |
| ------------------------------------------------------ | ------------------------------ |
| `blob-hash`                                            | `string`                       |
| `byte-range`, `grant`, `blob-error`                    | `variant`                      |
| `put-receipt`, `household-tx`, `tx-scope`, `principal` | `resource`                     |
| `ByteStream`                                           | `stream<u8>`                   |
| `BoxFuture` methods                                    | WASI 0.3 async functions       |

### 2. Layout and portability

```
<root>/v1/README.txt                               layout + recovery recipe
<root>/v1/<household_uuid>/household.json          {"id", "name", "written_at"}
<root>/v1/<household_uuid>/manifest.jsonl          one line per blob
<root>/v1/<household_uuid>/<aa>/<bb>/<blake3hex>   raw bytes
<staging_dir>/<household_uuid>/<upload_uuid>.part  local disk only, never in the backend
```

`<root>` is `blobs.path` for the local backend, or `blobs.s3.prefix` inside the bucket. Two levels of 256-way fan-out keep each directory under about 1000 entries up to roughly 65 million blobs per household. The `v1` segment lets a later layout coexist with this one.

Modules pass a human path hint with `reference(…, hint)`. Files passes the folder path and name; Photos passes `<album>/<filename>`. Hints are user-controlled, so the manifest stores them sanitized (review finding 5):

- Split on `/`.
- Drop empty, `.` and `..` segments.
- Replace NUL, control characters and `\` with `_`.
- Strip leading `/` and drive prefixes.
- Truncate each segment to 255 bytes.
- An empty result becomes `_unnamed/<blake3>`.

The README recipe copies into `./recovered/` and re-checks each path with `realpath` before copying. One manifest line:

```json
{
  "blake3": "3fa9…",
  "size": 123,
  "sha256": "…",
  "media_type": "image/jpeg",
  "created": "2026-12-05T10:00:00Z",
  "refs": [
    { "owner": "stube:files:file:018f…", "path": "Documents/tax-2025.pdf" }
  ]
}
```

On the local backend the manifest is written to a temporary file and renamed. On S3 it is a single `put` of the whole object, which S3 applies atomically per object.

Encryption at rest is out of scope for v1, and Stube writes plaintext. Admins use LUKS, ZFS or FileVault, or S3 server-side encryption (`blobs.s3.server_side_encryption`). Encryption with client-side or server-held keys would defeat the recovery goal and needs its own key-management design.

### 3. Backends and config

`object_store` provides `LocalFileSystem::new_with_prefix` and `AmazonS3Builder`. The backend is chosen once at startup and validated with a probe write and delete, so a misconfiguration stops startup instead of failing the first upload.

Staging always happens on local disk, for two reasons:

- The draft allows appends of any size, while S3 multipart requires parts of at least 5 MiB.
- Re-hashing after a restart needs random access to the staged bytes.

To publish, the staged file is copied to the backend through `object_store`: one `put` up to 8 MiB, `put_multipart` in 8 MiB parts above that. The staging file stays until the finish step commits, so a crash during publish can resume from it. A local store syncs the published file and its folders before the publish returns: the finish step then deletes the staging file, which was the only synced copy. (A `rename` on the local backend would save the copy but lose that file; it is left for later.)

`[blobs]` is registered by this crate (R45), and unknown keys fail startup:

```toml
[blobs]
backend = "local"                 # "local" | "s3"
path = "/var/lib/stube/blobs"     # default <server.data_dir>/blobs
staging_dir = "/var/lib/stube/staging" # default <server.data_dir>/staging
max_upload_size = "64GiB"
upload_expiry = "24h"
claim_ttl = "24h"
gc_grace = "7d"
gc_delete = false                 # false: collection only reports what it would free
scrub_interval = "30d"            # "0" disables, with a warning
scrub_rate = "50MiB/s"
default_household_quota = "unlimited"
default_account_quota = "unlimited"
[blobs.s3]
bucket = "stube"; region = "us-east-1"; endpoint = "https://minio.lan:9000"; prefix = ""
access_key_id = "…"; secret_access_key = "…"; allow_http = false  # secrets, also STUBE_BLOBS__S3__<KEY>_FILE
server_side_encryption = ""       # "", "AES256", "aws:kms"
```

Sizes are integers or `<n><unit>` with `B`, `KiB`…`TiB` or `KB`…`TB`; durations are `0` or `<n>` with `s`, `m`, `h` or `d`. Secrets follow the core's `_FILE` convention for environment variables (R45). With `backend = "s3"` and no `blobs.s3.bucket`, startup fails naming that key.

**Marker.** An unmounted disk leaves an empty directory that takes writes, and the probe cannot tell it from the storage. So the storage carries `<root>/.stube-storage` with an id, and `core.blob_storage` (one row, instance scope, migration `0003_blob_storage.sql`) records the same id. It is outside `v1`, so the orphan search and the backup never see it. `BlobStore::check_storage` runs before the content is written, and after it is written but before the object is looked for, so content written below an absent disk is not found once the disk is back. Creating an upload and its last append check too, before bytes are sent in vain and while the upload is still `open`. The oldest blobs decide at the first start because newer ones may lie below an absent disk. The blobs also decide when the ids differ or the database has none, as after a restore of a database and a storage from different times: a wrong refusal would stop uploads on a healthy server. The database then takes the marker's id, never the other way round, so that a second server on the same storage is not cut off; the takeover of a different id is logged. An old copy of this server's own storage carries the same id and is not told apart; this is accepted. The error is `BlobError::Unavailable` (module contract 1.54), as for every other failure of the object store except a full disk. It is answered as 503 with `Retry-After: 60` and a sentence a person understands, and every client tries again. Known limit: an agent that reads a file as an MCP resource still gets the general "resource read failed", because that answer covers every server error. `Backend` stays for the database and for broken promises inside the store.

One case is not noticed: a server whose database knows no stored blob, with or without a recorded id, and whose disk is missing at the start. It has nothing to compare with, and refusing would block every new server.

### 4. Schema `core` (migration `stube-blobs/0001_blobs.sql`, forward-only)

```sql
CREATE TABLE core.blobs (
  household_id       uuid        NOT NULL,
  hash               bytea       NOT NULL CHECK (length(hash) = 32),
  size               bigint      NOT NULL CHECK (size >= 0),
  sha256             bytea       NOT NULL CHECK (length(sha256) = 32),
  media_type         text,
  state              text        NOT NULL CHECK (state IN ('pending','present','corrupt','missing')),
  pending_since      timestamptz,                         -- set while state = 'pending'
  created_at         timestamptz NOT NULL DEFAULT now(),
  unreferenced_since timestamptz DEFAULT now(),           -- NULL while referenced
  last_verified_at   timestamptz,
  PRIMARY KEY (household_id, hash),
  CHECK ((state = 'pending') = (pending_since IS NOT NULL))
);
CREATE INDEX blobs_gc ON core.blobs (unreferenced_since) WHERE unreferenced_since IS NOT NULL;
CREATE INDEX blobs_scrub ON core.blobs (last_verified_at NULLS FIRST);

CREATE TABLE core.blob_refs (
  household_id uuid  NOT NULL,
  hash         bytea NOT NULL,
  owner_module text  NOT NULL,
  owner_type   text  NOT NULL,
  owner_id     uuid  NOT NULL,
  account_id   uuid,                                      -- account that created the ref; NULL for service principals
  hint         text  CHECK (length(hint) <= 1024),
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, hash, owner_module, owner_type, owner_id),
  FOREIGN KEY (household_id, hash) REFERENCES core.blobs ON DELETE RESTRICT
);
CREATE INDEX blob_refs_owner ON core.blob_refs (household_id, owner_module, owner_type, owner_id);
CREATE INDEX blob_refs_account ON core.blob_refs (household_id, account_id, hash);

CREATE TABLE core.blob_claims (
  household_id uuid  NOT NULL,
  hash         bytea NOT NULL,
  account_id   uuid  NOT NULL,
  expires_at   timestamptz NOT NULL,
  PRIMARY KEY (household_id, hash, account_id),
  FOREIGN KEY (household_id, hash) REFERENCES core.blobs ON DELETE RESTRICT
);
CREATE INDEX blob_claims_expiry ON core.blob_claims (expires_at);
CREATE INDEX blob_claims_account ON core.blob_claims (household_id, account_id);

-- One row per (blob, account) that the account pays for: it holds a claim or created a reference.
CREATE TABLE core.blob_charges (
  household_id uuid  NOT NULL,
  hash         bytea NOT NULL,
  account_id   uuid  NOT NULL,
  PRIMARY KEY (household_id, account_id, hash),
  FOREIGN KEY (household_id, hash) REFERENCES core.blobs ON DELETE RESTRICT
);
-- Serves the foreign key and per-blob charge lookups (GC, release).
CREATE INDEX blob_charges_blob ON core.blob_charges (household_id, hash);

CREATE TABLE core.uploads (
  household_id     uuid   NOT NULL,
  id               uuid   NOT NULL,                       -- UUIDv7, stube:core:upload:<id>
  account_id       uuid   NOT NULL,
  client_id        text   NOT NULL,
  state            text   NOT NULL CHECK (state IN ('open','committing','complete','failed','cancelled','expired')),
  length           bigint CHECK (length >= 0),
  "offset"         bigint NOT NULL DEFAULT 0 CHECK ("offset" >= 0),
  reserved         bigint NOT NULL DEFAULT 0 CHECK (reserved >= 0),
  media_type       text,
  expect_blake3    bytea  CHECK (length(expect_blake3) = 32),
  expect_sha256    bytea  CHECK (length(expect_sha256) = 32),
  result_hash      bytea  CHECK (length(result_hash) = 32),
  create_idem_key  text,
  create_fp        bytea,
  last_idem_key    text,
  last_fp          bytea,
  last_response    jsonb,
  created_at       timestamptz NOT NULL DEFAULT now(),
  last_activity_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (household_id, id),
  UNIQUE (household_id, account_id, client_id, create_idem_key),
  CHECK (length IS NULL OR "offset" <= length)
);
CREATE INDEX uploads_expiry ON core.uploads (last_activity_at) WHERE state IN ('open','committing');

CREATE TABLE core.storage_quotas (
  household_id uuid   NOT NULL,
  account_id   uuid,                                      -- NULL = household quota
  limit_bytes  bigint NOT NULL CHECK (limit_bytes >= 0),
  updated_at   timestamptz NOT NULL DEFAULT now(),
  updated_by   uuid   NOT NULL,
  UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);

CREATE TABLE core.storage_usage (
  household_id   uuid   NOT NULL,
  account_id     uuid,                                    -- NULL = household (physical) total
  used_bytes     bigint NOT NULL DEFAULT 0 CHECK (used_bytes >= 0),
  reserved_bytes bigint NOT NULL DEFAULT 0 CHECK (reserved_bytes >= 0),
  UNIQUE NULLS NOT DISTINCT (household_id, account_id)
);

SELECT core.enable_tenant_isolation(t) FROM unnest(ARRAY[
  'core.blobs','core.blob_refs','core.blob_claims','core.blob_charges',
  'core.uploads','core.storage_quotas','core.storage_usage']::regclass[]) t;
SELECT core.enable_instance_scope(t, ARRAY['SELECT','UPDATE','DELETE']) FROM unnest(ARRAY[
  'core.blobs','core.blob_refs','core.blob_claims','core.blob_charges',
  'core.uploads','core.storage_quotas','core.storage_usage']::regclass[]) t;
```

Policies are declared only through the core-foundation helpers (R22), and the migration contains no `current_setting(...)` call. Request handlers and `Blobs` calls use `HouseholdTx`. The jobs and purge subscribers use `InstanceTx` (R4, R40), except that the module purge releases in `HouseholdTx` batches (section 11). No connection bypasses RLS.

Usage is kept at two levels:

- **Household usage is physical.** It sums `size` over distinct blobs, including `pending` ones.
- **Account usage is logical.** It sums `size` over the account's `blob_charges` rows.

Counters change in the same transaction as the rows they summarize. Every decrement is clamped (`greatest(x - n, 0)`), so a counter that drifted low never fails a release, GC or cancel on its non-negative check. Scrub reconciles both levels against `SUM` and logs any drift it corrects.

Instance scope may select, update and delete these rows but not insert them. Instance jobs that create rows (`expire-uploads` resuming a `committing` upload, scrub recreating a missing usage row) do those writes in a `HouseholdTx` for the row's household, as the commit path does.

Rollback follows R23: restore the pre-upgrade backup and run the previous binary. Blob objects are never rewritten in place, so a restored database finds its objects. Objects written after the backup become orphans, and orphan cleanup removes them (decision 6).

### 5. Write path: publish outside the lock

The upload path and `put` share one commit sequence. The bytes go to the backend outside both the advisory lock and any transaction (review finding 12).

1. **Stage.** Stream the body into the staging file, updating BLAKE3 and SHA-256 as bytes arrive. Each chunk is written before the next one is read, which gives backpressure. At most one 64 KiB frame and one write buffer are held in memory. Then `fsync`, and commit the new `offset`. After a restart, the staging file is truncated to `offset` on its next access and the hashers are rebuilt by re-reading the staged bytes.
2. **Verify.** On completion, compare digests (decision 8).
3. **Decide.** Take the per-blob advisory lock `pg_advisory_lock(k)`, where `k` is the first 8 bytes of `blake3(household_id ‖ hash)` read as an `i64`. In one `HouseholdTx`, `SELECT … FOR UPDATE` the blob row and act on what it shows:

   | Row state                               | Action                                                                                                                                                       |
   | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
   | none                                    | `INSERT` with `state='pending'` and `pending_since=now()`, and add `size` to household `used_bytes`. → publish                                               |
   | `present`                               | `head` the object. If it exists with the right size, this is a **dedup**: go to step 5 in the same transaction. Otherwise set `pending` (healing). → publish |
   | `corrupt` or `missing`                  | Set `pending` (healing). → publish                                                                                                                           |
   | `pending` (another commit is in flight) | → publish (idempotent)                                                                                                                                       |

   For every "→ publish" case, set the upload to `committing` with `result_hash`, commit, and release the advisory lock.

4. **Publish.** Without any lock, copy the staged file to the final key, then `head` it to confirm the size. Content-addressed writes are idempotent, so two concurrent publishers write the same bytes. If publishing fails, the commit gives up under the lock: it deletes the `pending` row it inserted, and the bytes it added to household usage, unless a reference, claim, charge or another `committing` upload holds the blob. A held blob goes back to `missing` for the next upload to heal. A failed multipart publish is aborted.
5. **Finish.** In one `HouseholdTx`:
   - `UPDATE blobs SET state='present', last_verified_at=now(), pending_since=NULL WHERE state IN ('pending','present')`.
   - Upsert the claim, and insert the `blob_charges` row (adding to account usage only if the row is new).
   - Release the reservation and mark the upload `complete`.
   - Write the `upload.completed` outbox row, then commit.
   - Delete the staging file.

   If this transaction fails, the upload is still `committing`, with its reservation and its staging file, and nothing is claimed or charged.

**Several contents in one transaction.** `reference` and `release` lock the content and then the counters of the account. A save does both, so two saves with the same contents, or of the same account, could each hold what the other needs, and the database ended one with an error. `Blobs::lock` (module contract 1.40) takes all of a transaction's contents first, once, in hash order and with the lock that `release` needs. It answers nothing: an unknown hash is left out, and `reference` still checks every grant. A second call with further contents brings the deadlock back. The cross-cutting reason: every module that replaces a stored content does both steps.

**Batches.** `Blobs::put_all` (module contract 1.39) stores up to 50 contents and 16 MiB together. The cross-cutting reason: each commit above waits for the disk while it holds the household's usage row, three times for each content, so one large change held up every other write in the household. A batch waits twice for all of its contents.

- The contents are in memory, so there is no staging file. One transaction takes the advisory locks in the order of their keys, then the blob rows, checks both limits for all bytes sent and inserts the `pending` rows with their household bytes. The bytes stay reserved for the account until they are charged to it, so nothing else can take their room and make a written batch fail. The objects are written without a lock, 16 at a time. One transaction marks them `present`, claims and charges them. A batch goes on when the request that asked for it ends, so what it writes is always charged or given up.
- All or none: after an error nothing is claimed or charged. Contents whose object was written stay `present` and unused, and the collection (decision 6) finds them. The others lose their row.
- The same content at the same time: a batch has no `committing` upload that keeps its `pending` rows. If another batch or a single `put` of the same content fails meanwhile, it removes the row, and the batch that still writes ends with an error. Nothing is claimed and no stored object is lost. The store does not try again by itself: the caller reports the error, and sending the contents again works.

| The machine stops | What is on disk | What puts it right |
| --- | --- | --- |
| before the first commit | nothing | |
| after it, while objects are written | `pending` rows, their household bytes, some objects, and the bytes reserved for the account | the clean-up below; the reservation with task 12.3 |
| before the second commit is durable | the same, with all objects | the same |
| after it | all stored and claimed; no module object refers to them yet | the claim expires, then the collection |
| the server runs on, but the answer to the second commit is lost | all stored and claimed; the reservation of the account is lowered twice, so for a short time another upload's room can look free | nothing to repair: the counter never goes below zero, and what is stored is counted |

No step leaves a module object that refers to missing content: a module refers to a content only after `put_all` has answered, which is after the second commit.

**Old `pending` rows.** The job `core.blobs.expire-uploads` gives up a `pending` row older than `upload_expiry` that no upload is committing: under the advisory lock it deletes the row and gives the household its bytes back. The object stays and is left to the orphan cleanup with its setting, grace and limit, because it can be a finished file: after an older database was restored, the row of an upload that finished since is `pending` again. Only with `gc_delete` do row and object go together, once both are older than `gc_grace`. A blob something refers to becomes `missing` instead. A commit that finds a `pending` row starts its time again, so an old row that is being written is never given up. This covers a single `put` too. The bytes such a `put` had reserved stay counted until the counters are repaired (task 12.3, #2633).

Every transaction on this path takes its locks in one order: the advisory lock, the blob row, the upload row, the household's usage row, then the account's usage row. Cancel and expiry follow it from the upload row on. Creation reserves first and then inserts its upload row, which no other transaction can hold yet.

GC (decision 6) never selects a `pending` row, so no object can be deleted between steps 3 and 5. Orphan cleanup skips any key that has a row. If the server crashes in step 4, the upload stays `committing`. The expiry job resumes the commit from the staging file if it still exists. If it does not, the job deletes the `pending` row, under the lock, when no other upload is `committing` with that hash, and fails the upload.

The job resumes only a file that holds the whole upload. A single-request upload is `committing` while its body arrives, so a crash can leave its file cut short, and that must never be stored as if it were complete. The file must hash to `result_hash`. If the crash came before that was recorded, the file must be exactly as long as the recorded `offset`, which must be above 0. In both cases it must also match a declared length and the digests the client sent. Any other file is deleted and the upload fails. A resume that fails is repeated by the next run until the upload is past `upload_expiry`; then the job gives the upload up and releases what it holds.

**The upload row holds what the upload has reserved.** An upload of unknown length, or a single-request upload, reserves up to 8 MiB more at a time as the bytes arrive, and each step adds to `uploads.reserved` in the transaction that adds to the counters. Whoever ends the upload (completion, failure, cancel or expiry) releases exactly that. A crash between reserving and recording the offset therefore leaves nothing that no row accounts for. A `put` has no upload row; scrub reconciles what a crash leaves there.

**Quota reservation** is atomic (review finding 8). One statement per level, household first and then account, in one transaction:

```sql
UPDATE core.storage_usage u SET reserved_bytes = reserved_bytes + $n
 WHERE u.household_id = $h AND u.account_id IS NOT DISTINCT FROM $a
   AND (q.limit_bytes IS NULL OR u.used_bytes + u.reserved_bytes + $n <= q.limit_bytes)
RETURNING …   -- joined with core.storage_quotas q; zero rows => 507 with that scope; roll back
```

An upload reserves its full known length at creation, or each chunk as it arrives when the length is unknown. `Blobs::put` does not know its length, so it reserves in 8 MiB steps as the bytes arrive (exactly what is missing when a quota has no room for a full step) and fails before staging past the quota. The finish step releases the whole reservation. A write that fails, or whose future is dropped, gives its reservation back and removes its staging file, from a background task if need be. The account level reserves the full length too, even when the content turns out to be a dedup.

**Charging** (review finding 3). An account pays the full size for every distinct blob it has a claim on or a reference to, whether or not another account also holds it. A deduplicated upload therefore raises the uploader's account usage exactly as a new blob would. The household total grows only for new bytes, and only principals with `core/household#manage` can see it (decision 10). Nothing visible to a member changes with another member's private content. References created by service principals (`account_id` NULL), such as Photos thumbnails or export ZIPs, are charged to the household only.

**Read verification** (review finding 10). A full-body read hashes the stream as it goes and holds back the final chunk. If the hash matches, the final chunk is sent. If it does not, the response is aborted (HTTP/2 `RST_STREAM`, or HTTP/1.1 connection close before the last byte), so the client never receives a complete corrupt body under the blob's ETag. The blob is then marked `corrupt` and `blob.corrupted` is emitted. Range reads are not verified; scrub covers them. A missing object means a lost blob only if the storage carries the marker (see **Marker**) and the object is still missing after that check; otherwise the read fails with `Unavailable`.

### 6. Reference, release, GC, scrub, and their races

**`reference`**: `SELECT state … FOR NO KEY UPDATE` on the blob row, taken before the grant is checked so a concurrent release or GC cannot pull the row away meanwhile. `NO KEY UPDATE` rather than `SHARE`, because two attaches that both clear `unreferenced_since` would otherwise deadlock upgrading their shared locks. The grant is evaluated whatever the row lookup found, so the query count does not depend on the blob. The state must be `present`, and the grant must hold:

- `Claim`: an unexpired claim for `p.account_id`.
- `Via`: `view` on `via`, plus a reference from `via` to this blob. An undeclared type or permission counts as a denial; any other authorization error is a backend error.
- `Receipt`: the receipt matches the hash, the household and this handle's module.

Then, in a savepoint:

- Upsert the reference. A new row records `hint` and `account_id = p.account_id`; an existing one updates only `hint`, so the account that made it keeps paying until it is released. The hint is stored with NUL replaced by `_` and cut to 1024 characters.
- For a new reference, if `p.account_id` is set, `INSERT … ON CONFLICT DO NOTHING RETURNING` into `blob_charges`; on a new row, add `size` to account usage and check the account quota. Over it, roll the savepoint back and return `InsufficientStorage { scope: account }`, so attaching shared content cannot grow an account past its quota.
- Set `unreferenced_since = NULL`.

Any grant failure returns `NotFound`.

**`release`** (review finding 1):

- First, `SELECT … FROM core.blobs WHERE pk IN (…) ORDER BY hash FOR UPDATE`. The fixed order prevents deadlocks.
- Then delete the references.
- Then, in a new statement that therefore sees every committed concurrent release:
  - `UPDATE … SET unreferenced_since = now() WHERE NOT EXISTS (refs)`.
  - Drop the account's `blob_charges` row (subtracting `size`) when the account has no remaining reference to that blob and no unexpired claim.

Two concurrent releases of the last two references now serialize on the row lock, so the second one sees no references and sets the hint. As a second line of defense, scrub sets `unreferenced_since` on any row that has neither references nor the hint.

**Claim expiry** (part of `core.blobs.expire-uploads`): in batches of 500 per household, each in its own `HouseholdTx`:

- Take expired claims with their blob rows, `FOR UPDATE SKIP LOCKED`. A blob that is being referenced, released or committed is left for the next run.
- Delete those claims.
- Then, in a new statement, drop the charges as `release` does. An account that still references the blob keeps paying, and other accounts' claims and charges stay.

Blob rows, references and objects are not touched: GC decides about them. The job waits for an account's usage row for at most 500 ms, less than PostgreSQL's deadlock check. If a request holds that row and waits for one of the batch's blobs, the job gives up and tries again, not the request.

A client that uploaded content but attaches it only after its claim has gone gets `NotFound`, and check reports the hash as absent, so it sends the bytes again.

**GC** (`core.blobs.gc`, hourly job on the server's upload queue). Unless `gc_delete` is set it only counts what the condition below matches, logs it and sets the gauges `stube_blobs_gc_reclaimable_objects` and `_bytes`. With it, one run takes at most 500 candidates and stops after two minutes, on cancellation or at the first object it cannot delete:

```
for hash in SELECT … WHERE collectable ORDER BY unreferenced_since LIMIT 500:
  BEGIN guard                                            -- instance transaction
    pg_try_advisory_xact_lock(k)                         -- busy: keep
    BEGIN                                                -- household transaction
      SELECT … FOR UPDATE SKIP LOCKED                    -- skip rows a reference holds locked
      SELECT … WHERE collectable                         -- again, under both locks; else keep
      DELETE claims, charges (subtract account usage), blob row (subtract household usage)
    COMMIT
    object_store.delete(key)                             -- still under the advisory lock
  END guard

collectable = state <> 'pending' AND unreferenced_since < now() - gc_grace AND no reference
              AND no unexpired claim AND no committing upload of this hash
```

The advisory lock is held by a second transaction rather than the session, so a crash, an error or a dropped request releases it and no pooled connection keeps it. A commit starts an unreferenced blob's grace again, also when the content was already stored, so that it cannot be collected between the upload and the reference to it.

A database backup older than `gc_grace` can refer to objects that are gone.

A blob is therefore collected only when it has had no reference for `gc_grace` and has no unexpired claim. That matches the spec (review finding 6). Claims are never extended on an unreferenced blob: check (decision 10) grants or extends a claim only for a blob the account already references, and only an upload completion creates a claim on an unreferenced blob. A client therefore cannot keep a blob alive by calling check repeatedly.

**Scrub** (`core.blobs.scrub`, continuous instance job):

- **Re-hash.** Read the object and hash it without holding a lock, remembering the `last_verified_at` value seen at the start. Then `UPDATE … SET state='corrupt' WHERE state='present' AND last_verified_at IS NOT DISTINCT FROM $seen`. A heal that finished during the read has set `last_verified_at = now()`, so the stale update matches nothing (review finding 10).
- **Counters.** Reconcile usage counters and `unreferenced_since`.

**Orphan cleanup** (`core.blobs.gc-orphans`, hourly instance job; a finished pass is followed by the next a day later). It shares `gc_delete` (report only by default) and `gc_grace` with GC, and does not wait for the re-hash scrub.

- **Objects** (review finding 2). List `v1/`, continuing after the last key a bounded run handled. For each `v1/<household>/<aa>/<bb>/<hash>` of a known household with no row: try the advisory lock (busy keeps it), re-check that there is no row and no `committing` upload, and delete only if its `last_modified` is older than `gc_grace`. A concurrent upload inserts its `pending` row under the same lock before it publishes, so cleanup either sees the row or deletes before the publish writes the object.
- **Count first, and a limit.** Removal needs a finished whole pass since the server started (the count is in memory), and that pass and the current one must each have seen at most 100 objects without a row. Objects of every age count, because the uploads a restored database lost would otherwise pass the grace a few at a time. A batch is counted before any of it is removed. Over the limit nothing is removed, a warning names a restored or copied database, and `stube_blobs_gc_orphan_removal_blocked` is 1. No setting overrides it.
- **Staging files.** `<staging_dir>/<household>/<upload>.part` of a known household, older than `gc_grace`, with no upload in state `open` or `committing`. A module put has no upload row. It locks its staging file before polling the stream and through publication. Cleanup tries a conflicting file lock without waiting and holds it through removal. A process exit releases the lock so abandoned files remain collectible.
- **Containment.** The local backend and the staging directory are walked without following links (the `object_store` local listing follows them). Anything that does not parse, or belongs to an unknown household, is counted and kept, so an empty or unrelated database removes nothing.

The race cases:

- **Reference against GC.** A reference holding its row lock makes GC skip the row. A reference arriving after GC's `FOR UPDATE` waits, then finds no row and returns `NotFound`; the foreign key forbids a dangling reference.
- **Upload against GC.** An upload waits on the advisory lock until GC has deleted the object, then inserts `pending` and publishes a fresh object.
- **Upload against orphan cleanup.** Covered above.
- **Release against release.** Serialized by `FOR UPDATE`.
- **Scrub against heal.** Guarded by `last_verified_at`.
- **Crash between GC's commit and its object delete.** Leaves an orphan, which orphan cleanup removes.

### 7. Upload state machine

```
           POST ?0                              PATCH ?1 + digests ok
  (none) ─────────► open ──────────────────────────────────────► committing ──► complete ──24h──► (purged)
     │  POST ?1 + digests ok   │  PATCH ?0 (offset += n)                ▲
     └─────────────────────────┼────────────────────────────────────────┘
                               ├── DELETE ───────────────► cancelled ──► (purged at once)
                               ├── idle > upload_expiry ─► expired   ──► (purged after 24h)
                               └── digest mismatch ──────► failed    ──► (purged after 24h)
```

`committing` is internal. HEAD reports `Upload-Complete: ?0` with the final offset, and appends get 409 `conflict` until `complete`. A request to an upload that is `cancelled`, `expired` or `failed`, or that does not exist, gets 404 `not-found`, so other accounts cannot tell these states apart.

Only one append runs per upload at a time. An in-process registry of per-upload `tokio::sync::Mutex` is acquired with `try_lock`, and a concurrent append gets 409 `conflict`. The body streams outside any transaction. The upload row is locked only for the short offset update after `fsync` and, while the length is unknown, for each reservation step. A single-request upload is `committing` while its body arrives, so it holds the same mutex until its request ends. The mutex holds no database connection. When the connection drops, the request ends and with it any chance that it completes the upload later.

The expiry job takes the same lock before it expires an upload and skips one that is in use: a body can take longer than `upload_expiry` to arrive, which `last_activity_at` does not show. It then re-checks the state and the idle time under the row lock, so a cancel and the job never both release a reservation. It deletes the staging file before it releases the reservation. If the file cannot be deleted, the upload stays `open`, its bytes stay accounted for, and the next run tries again.

The same job purges finished uploads. "At once" for a cancelled upload means the next run, at most 15 minutes later; it answers 404 either way. The 24 hours of the others count from the moment they finished. The purge first deletes a staging file that was left behind, and keeps the row if that fails. It skips an upload whose lock is held, because an append can still be writing when its upload is cancelled.

The job runs only in the server, on the queue `core-uploads`. `stube worker` is another process: it doesn't see the mutexes, so it could expire an upload that is still arriving, and its staging directory may be a different one. The server refuses `run_in = "worker"` for this queue, and a worker refuses to start with it.

The 104 interim response is not sent in v1, because hyper 1.x has no server API for arbitrary 1xx responses. The draft makes 104 a SHOULD (§6.2). Without 104, a single-request upload (`POST` with `Upload-Complete: ?1`) cannot be resumed: if it breaks off, the client starts over. The Dart client therefore always creates the upload with an empty body and then appends.

Responses carry `Upload-Draft-Interop-Version: 11`. The media type comes from the creation request's `Content-Type`.

### 8. Digests

`Stube-Blake3: <64 hex>` and `Repr-Digest: sha-256=:<b64>:` may arrive on any request of an upload. They are stored as `expect_*`, and a later value that conflicts gets 400 `blobs:digest-mismatch`. Other algorithms are ignored.

`Content-Digest` on a request is checked over that request's body before the offset is committed. On mismatch, the staged file is truncated back to the previous offset.

The completion response does **not** carry the upload's `Repr-Digest` (review finding 11). Under RFC 9530 §3, a response's `Repr-Digest` describes that response's own representation, which here is the JSON body. Instead, the uploaded content's digests appear as `blake3` and `sha256` (base64) in the completion JSON, and in the `Stube-Blake3` header. Blob reads (`GET /api/v1/blobs/…`) do send `Repr-Digest` when asked, because there the representation is the blob.

A 400 `inconsistent-upload-length` response carries `Upload-Complete: ?0` (draft §4.3).

### 9. Idempotency for streaming routes

Upload routes are registered with `RouteMeta { streaming: true, idempotency: None, body_limit: max_upload_size }` and implement idempotency natively. The scope is the one R29 sets: authenticated requests with a household, keyed by (household, account, client, key), kept for 24 h.

- **Creation.** `create_idem_key` and `create_fp` are stored. A retry with the same key returns the stored completion response if the upload is `complete` (review finding 12). Otherwise it returns 201 with the existing `Location` and the current offset. Either way the body is not read.
- **Append and cancel.** `last_idem_key`, `last_fp` and `last_response` are stored. A retry with the same key replays `last_response` without reading the body.
- **Fingerprint.** It covers method, path, `Upload-Offset`, `Upload-Complete`, `Upload-Length` and `Content-Type`, but not the body; digests protect the body. A fingerprint mismatch gets 422 `idempotency-key-reused`.

Check and the quota routes use the gateway's `Idempotency::Replay`. No blob response contains a secret, so `ReplaySealed` is not needed.

### 10. HTTP surface, authorization and check

| Route                                                             | `RouteMeta`                                                | Authorization in handler                                  |
| ----------------------------------------------------------------- | ---------------------------------------------------------- | --------------------------------------------------------- |
| uploads (all)                                                     | `scope: extra-only`, `streaming`; the handler requires `core:upload` | owning account only                                       |
| `POST /blobs/check`                                               | `extra-only`, `[core:upload]`                              | own claims, charges and references only                   |
| `GET/HEAD /blobs/{h}?via=`                                        | `read`, `[core:read]`, `streaming`                         | `Authz::check(p, "view", via)`, then the reference exists |
| `GET /storage/usage`                                              | `read`, `[core:read]`                                      | household block only with `core/household#manage`         |
| `GET /storage/quotas`, `PUT/DELETE /storage/quotas/accounts/{id}` | `read`/`write`, `[core:admin]`                             | `Authz::check(p, "manage", core/household:<h>)` (R46)     |
| `PUT/DELETE /admin/households/{id}/quota`                         | `write`, `[instance:admin]`, step-up (R34)                 | instance-admin flag                                       |

Tokens without a household (instance-admin tokens, R20) get 403 `household-required` on every route except the admin quota route. Upload routes therefore check `core:upload`, which `core:write` includes, in the handler, after the household extractor: the gateway's scope layer runs first, and with `scope: write` it would answer `forbidden` to a household-less token before the extractor could answer `household-required`. Link principals cannot hold `core:*` scopes, so they never reach these routes.

**Blob reads** always go through `via`. A claim does not allow reading (review finding 7), so revoking a share takes effect on the next request. If `via` belongs to a module that is disabled for the household (R51), the response is 404.

**Check** (review finding 4) reports a hash as `present` only if the caller's account has a `blob_charges` row for it. That means the account already references the blob or holds a claim on it, and the lookup is a single primary-key probe whose cost does not depend on other accounts' rows. For a present hash the account already references, the claim is extended. For a hash present only through a claim, the existing claim is returned unchanged. Blobs shared with the caller but never referenced by the caller are reported absent. The caller then uploads them, server-side dedup stores no second copy, and the module can attach without uploading by using `Grant::Via` on the shared object. This gives up skipping the upload for shared-but-not-mine content, which is the case that leaked.

**MCP.** `core_storage_usage` has `readOnlyHint: true`, `destructiveHint: false`, `idempotentHint: true` and `openWorldHint: false`, and its `ToolSpec` has `extra_scopes: [core:read]`. It calls the same `usage(principal)` function as REST, and a `ParityCase` (R42) compares the two outputs byte for byte.

### 11. Events, subscribers and jobs

Contributed through the `core` pseudo-module (R25, R26). The events below are emitted through the outbox with `source: /households/<id>/core` and are declared as `EventType`s.

- `dev.stube.core.upload.completed`: subject `stube:core:upload:<id>`, data `{blake3, size, media_type, account}`.
- `dev.stube.core.blob.corrupted`: subject `stube:core:household:<id>`, data `{blake3, size, state, owners[]}`.

Subscribers are idempotent by event `id`. The two purge subscribers run in the `DeliveryTx` and do one thing there: enqueue the instance job `core.blobs.purge-household` with dedup key `blobs-purge:<household_id>` for a deleted household and `blobs-purge:<household_id>:<module>:<event_id>` for a purged module (R69). They never delete anything inside the delivery. Like every instance-scope subscriber, they never dead-letter; they retry with capped backoff (R69).

- **`dev.stube.core.household.deleted`.** Enqueue `core.blobs.purge-household { household_id }`.
- **`dev.stube.core.membership.removed`** (one `HouseholdTx` from the delivered event's `TxScope`). Move the departed account's charges to the household owner, meaning the `owner` membership with the earliest `created_at`:
  - Insert the owner's charges with `ON CONFLICT DO NOTHING`, adding to the owner's usage only for new rows.
  - Delete the departed account's charges, claims, quota and usage rows.
  - Set `blob_refs.account_id` to the owner.
  - Cancel the departed account's open uploads.

  The owner's account quota does not block the move; it blocks only new growth.

- **`dev.stube.core.module.purged`** (R51). Enqueue `core.blobs.purge-household { household, module, before }`, where `before` is the `created_at` of the purge's `core.events` row, so the database clock that stamps `blob_refs.updated_at` also sets the cutoff. The key includes the event id because a later purge of the same module has a later cutoff and needs its own job.

The job `core.blobs.purge-household` is an instance job (R40). Each batch is its own transaction, and a rerun after a crash or retry is a no-op. Like its subscribers, the job is never dead-lettered (R69): its attempts are unlimited. Household mode uses `InstanceTx` and resumes from a cursor stored in its payload.

- **Household mode** (no `module`). Repeat until nothing is left:
  1. Take a batch of 1000 blobs. Under each blob's advisory lock, delete the object, then the rows (`blob_refs`, `blob_claims`, `blob_charges`, `blobs`), and commit.
  2. Delete the household's staging files, uploads, quotas and usage rows.
  3. Delete `manifest.jsonl`, `household.json` and the `v1/<household_id>/` prefix.
- **Module mode.** Release the module's references with `updated_at <= before`, in batches of 1000 blobs (`release` semantics: ordered `FOR UPDATE`, `unreferenced_since`, charge removal). Each batch commits on its own in a `HouseholdTx` of that household, and the references that are left are the cursor. The job runs after the purge has committed, so the owner may have turned the module on again; references written or renewed since then stay. `updated_at` is therefore the time of the write (`clock_timestamp()`), not the transaction's start, which can precede the purge. Accepted trade-off: the cutoff is the start of the purge transaction, so a write between that start and its commit counts as later and is kept. GC later deletes the bytes.

Jobs (`RecurringJob`, instance scope):

| Job                         | Schedule                                                                                                                                          |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `core.blobs.gc`             | hourly                                                                                                                                            |
| `core.blobs.gc-orphans`     | hourly; a new pass at most daily                                                                                                                  |
| `core.blobs.expire-uploads` | every 15 min. Also resumes or fails `committing` uploads, purges terminal uploads older than 24 h, and deletes expired claims (adjusting charges) |
| `core.blobs.scrub`          | continuous, token bucket `scrub_rate`                                                                                                             |
| `core.blobs.manifest`       | daily, plus a debounced enqueue (dedup key per household, 10 min delay) after reference changes                                                   |

### 12. Exports (R56 consumer)

Core-foundation's export job stores the export ZIP as an ordinary blob:

1. It streams the ZIP through `Blobs::put` with the job's `TxScope`.
2. It references the blob from the export object `stube:core:export:<uuidv7>` with `Grant::Receipt` and hint `exports/<yyyy-mm-dd>-<scope>.zip`. The reference has `account_id` NULL, so the ZIP is charged to the household and not to the requester's account quota.
3. The requester downloads it with `GET /api/v1/blobs/{hash}?via=stube:core:export:<id>`. The export type grants `view` to the requester only, so range and resume work as for any blob.
4. When the export expires (core-foundation sets the lifetime; 7 days by default), core-foundation calls `release(export, None)`. GC deletes the bytes `gc_grace` later.

If the household quota cannot fit the ZIP, `put` returns `InsufficientStorage { scope: household }`, and the export fails with that problem.

### 13. Alternatives rejected

- **Global (cross-household) dedup.** It turns any check into an existence oracle.
- **Check reveals any blob the caller can view.** Two problems: its cost grows with the number of owners checked (a timing oracle), and it hands out claims that outlive revocation.
- **Charging only the first uploader.** A dedup changes the uploader's own usage, which is an oracle (review finding 3).
- **A `refcount` integer column.** It drifts, and it cannot answer "who owns this?" for the manifest.
- **Publishing under the advisory lock.** It would hold a transaction and a lock for the duration of a 64 GiB S3 upload.
- **tus 1.0.** The IETF draft supersedes it.
- **Staging in S3 multipart.** S3 requires parts of at least 5 MiB and offers no random access for re-hashing.

## Risks / Trade-offs

- [Household managers can still see household physical usage, so they can probe whether a file exists by uploading it] → This is accepted and documented. Managers already control quotas and membership, the signal is noisy under concurrent use, and dedup savings depend on it. Members and guests have no such signal.
- [Logical account usage can add up to more than physical household usage] → This is intended: each account pays for what it holds. Household quotas cap physical bytes.
- [The staging disk can fill before the quota does] → `max_upload_size` is capped at the staging disk's free space at startup. Reservations beyond the free staging space get 507 with `scope: "instance"`.
- [Advisory-lock keys can collide (64-bit)] → A collision only causes false contention, never wrong results.
- [The per-upload mutex is in-process] → v1 runs on a single node.
- [Scrub causes S3 egress] → `scrub_rate` and `scrub_interval` are configurable.
- [Holding back the last chunk of a full read] → The added latency is one chunk (64 KiB).

## Migration Plan

- **Forward.** Migration `0001_blobs.sql` creates the seven tables in schema `core` and applies the RLS helpers. It touches no existing table. On first start, the backend probe writes `v1/README.txt`.
- **Rollback (R23).** Restore the pre-upgrade database backup and run the previous binary. The objects stay on disk and are recoverable through the manifest. Orphans left by the rollback are cleaned up by scrub once this change is deployed again. No down migration is shipped.
- **Ordering.** This is change 7 and lands after changes 1–6, so no task group needs a `Requires:` line.
- **Marker.** Migration `0003_blob_storage.sql` adds one small table. The first start after it writes the marker. To roll back, restore the backup from before the upgrade; the previous binary ignores the marker.

## Problem types

| Type                                                                                                                 | Status            | Defined by                                                                                      |
| -------------------------------------------------------------------------------------------------------------------- | ----------------- | ----------------------------------------------------------------------------------------------- |
| `https://iana.org/assignments/http-problem-types#mismatching-upload-offset`                                          | 409               | draft-ietf-httpbis-resumable-upload-16 (verbatim), members `expected-offset`, `provided-offset` |
| `https://iana.org/assignments/http-problem-types#inconsistent-upload-length`                                         | 400               | draft-ietf-httpbis-resumable-upload-16 (verbatim)                                               |
| `urn:stube:problem:blobs:upload-completed`                                                                           | 409               | this change                                                                                     |
| `urn:stube:problem:blobs:digest-mismatch`                                                                            | 400               | this change                                                                                     |
| `urn:stube:problem:blobs:range-not-satisfiable`                                                                      | 416               | this change                                                                                     |
| `urn:stube:problem:blobs:blob-corrupted`                                                                             | 500               | this change                                                                                     |
| `urn:stube:problem:blobs:storage-unavailable`                                                                        | 503               | this change, with `Retry-After`                                                                 |
| `urn:stube:problem:payload-too-large`                                                                                | 413               | core                                                                                            |
| `urn:stube:problem:insufficient-storage`                                                                             | 507               | core; this change adds member `scope`: `household`, `account` or `instance`                     |
| `urn:stube:problem:validation`, `not-found`, `conflict`, `forbidden`, `household-required`, `idempotency-key-reused` | per core registry | core                                                                                            |

## Review findings not adopted

- The fix for finding 3 is partial. The reviewer offered "charge every holder" or "document". This change does both: members get no signal, and the remaining signal for household managers is documented in Risks rather than removed, because removing it means giving up dedup or hiding usage from the people who set quotas.

## Open Questions

1. Multi-node append exclusion (an in-process mutex today; `pg_try_advisory_lock` when needed).
2. Sending 104 once hyper supports server-side informational responses.
