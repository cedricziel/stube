# Spec Delta: blob-store

## Purpose

Stores binary content for all modules once per household, addressed by its BLAKE3 hash, readable only through objects the caller may view, bounded by quotas and recoverable from disk without Stube.

## ADDED Requirements

### Requirement: A full disk refuses uploads and keeps the server working

Blob writes SHALL check the free space of the staging directory and of a local blob store as they write, and SHALL leave a built-in reserve free: 1 GiB, or 5% of a volume under 20 GiB. A write that would enter the reserve SHALL fail with 507, problem type `urn:stube:problem:insufficient-storage` and `scope: "instance"`.

#### Scenario: Disk fills while the server runs

- **WHEN** something else fills the volume after the server started and a client uploads
- **THEN** the response is 507 with `scope: "instance"`, and uploads work again once space is freed, without a restart

#### Scenario: Resumable upload with a declared length

- **WHEN** space runs out before or during an append to an upload whose quota was reserved at creation
- **THEN** the append fails with 507, the upload keeps the offset it had, and it continues from there once there is room

#### Scenario: Last append that could not be published

- **WHEN** the last append would leave no room for the local store's copy
- **THEN** it fails with 507 and the upload stays open at the offset it had

#### Scenario: Disk refuses a write

- **WHEN** writing staged or stored bytes fails with "no space left" or a disk quota error
- **THEN** the response is 507 with `scope: "instance"`, not 500

#### Scenario: The server stays usable

- **WHEN** free space is down to the reserve and a person signs in or downloads a file
- **THEN** the request succeeds

#### Scenario: Local store needs room twice

- **WHEN** publishing to a local blob store would copy a staged file into the reserve
- **THEN** the upload fails with 507 and the staged file is removed

### Requirement: Uploads wait until storage is back

The storage SHALL carry a marker file, `.stube-storage` beside `v1`, with a random id that the database records too. A blob SHALL NOT be marked `present` unless that marker is there both before its content is written and after. Otherwise the write SHALL answer 503 `blobs:storage-unavailable`, so that clients keep the file and send it again. This holds for every way content is stored and for every backend.

#### Scenario: Disk not mounted

- **WHEN** the directory of the local backend is empty because its disk is not mounted, and a client uploads
- **THEN** the upload fails with 503 and nothing is marked `present`; once the disk is back it works again without a restart

#### Scenario: Disk goes away during an upload

- **WHEN** the marker disappears after the upload began and before its blob is marked `present`
- **THEN** the upload fails with 503 and its staged content stays

#### Scenario: Resumable upload

- **WHEN** the last append arrives while the marker is missing
- **THEN** it fails with 503, the upload stays open, and the client completes it once the marker is there, without sending its content again

#### Scenario: Another server's storage

- **WHEN** the marker holds another id than the one the database records, and none of the oldest blobs is there
- **THEN** uploads are refused

#### Scenario: Clean-up

- **WHEN** a clean-up job runs while the marker is missing
- **THEN** it removes nothing; with the marker there, it neither counts nor removes the marker

### Requirement: The server recognizes its storage

A server that starts on storage whose marker is missing or holds another id than the database SHALL take the storage as its own if the database knows no `present` blob or if one of the 20 oldest is there. Otherwise it SHALL start, change no marker, log one line for the operator and refuse uploads. An empty marker made by hand SHALL make the storage this server's; `docs/operations/storage.md` SHALL say to check the mounted disk first.

#### Scenario: First start after the update

- **WHEN** a server with stored blobs and no marker starts for the first time with this version
- **THEN** it writes the marker and takes uploads, without any action by the operator

#### Scenario: Start without the disk

- **WHEN** the server starts on an empty directory and the database knows blobs, once or several times
- **THEN** it starts, writes no marker, logs that uploads wait, and refuses uploads

#### Scenario: Restore

- **WHEN** a backup, which holds no marker, is restored and the server starts
- **THEN** it writes the marker with the id the restored database records

#### Scenario: Database and storage from different times

- **WHEN** the database records no id or another one than the marker, and one of its oldest blobs is in the storage
- **THEN** the server records the marker's id, logs it if it replaced one, and takes uploads

#### Scenario: Old storage is gone

- **WHEN** an operator makes an empty marker on a new, empty disk and restarts the server
- **THEN** uploads work, and files of the old storage answer as damaged

### Requirement: Free space told to a caller

Only a principal with `core/household#manage` SHALL be told the household's usage and quota; others are told their own account's. Free disk space SHALL be rounded down to whole GiB (0 below 1 GiB) for a principal without it.

#### Scenario: Probe with a copy of another member's file

- **WHEN** a member stores bytes another member already holds, or the same number of new bytes
- **THEN** their used and quota figures change in the same way

#### Scenario: Member and manager

- **WHEN** 5 GiB and 123 bytes are free
- **THEN** a manager is told exactly that and another member 5 GiB

#### Scenario: Nobody acting

- **WHEN** a job asks
- **THEN** it is told no figures

### Requirement: Content addressing by BLAKE3

The system SHALL identify every blob by the lowercase hex BLAKE3 hash (64 characters) of its exact bytes. Within one household, identical bytes SHALL be stored once, however many uploads or owners they have.

#### Scenario: Same bytes uploaded twice in one household

- **WHEN** two members of household H each complete an upload of the same 10 MiB file
- **THEN** both uploads report the same `blake3` value
- **AND** the backend holds exactly one object for that hash under H, and H's physical `used_bytes` grows by 10 MiB once

#### Scenario: Malformed hash in a path

- **WHEN** a client requests `GET /api/v1/blobs/XYZ`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: No cross-household dedup or existence oracle

The system SHALL store and account blobs separately per household. No API response, status code, header or timing difference that the system controls SHALL depend on whether another household holds a given hash.

#### Scenario: Same bytes in two households

- **WHEN** household H1 and household H2 each upload the same file
- **THEN** the backend holds two objects, one under each household's prefix, and each household is charged for it

#### Scenario: Check for a hash only another household has

- **WHEN** a member of H2 checks a hash that exists only in H1
- **THEN** the hash is reported absent, exactly as for a hash no household has

### Requirement: No existence oracle between members

No response visible to a principal without `core/household#manage` SHALL depend on whether another account in the household holds content that the principal cannot view. This covers check results, the principal's own usage, error statuses and grant failures. The free disk space below is the one named exception.

#### Scenario: Member uploads a file another member holds privately

- **WHEN** member M2 uploads a file that member M1 holds privately, and M2 lacks `manage`
- **THEN** M2's account `used_bytes` grows by the file's size, exactly as for new content, and M2's usage response contains no household totals

#### Scenario: Module attach with a guessed hash

- **WHEN** M2 asks a module to attach hash B, which only M1's private file references, without a claim and without `view` on that file
- **THEN** the module receives `BlobError::NotFound`, the same error as for a hash that does not exist, after a constant number of checks

#### Scenario: Named exception for free disk space

- **WHEN** a network drive asks for free space, which it cannot work without
- **THEN** the disk figure may move differently for bytes the household already has than for new ones, since those take no disk; rounding to whole GiB makes such a probe coarse but does not remove it


### Requirement: Portable on-disk layout

The system SHALL store each blob unmodified, with no compression, encryption or framing, at key `v1/<household_id>/<aa>/<bb>/<blake3>`, where `aa` and `bb` are the first and second byte pairs of the hash. With the local backend this key is a path under the configured directory.

#### Scenario: Blob is a plain file

- **WHEN** a JPEG with hash `3fa9c1…` is uploaded to household H with the local backend at `/srv/blobs`
- **THEN** `/srv/blobs/v1/<H>/3f/a9/3fa9c1…` exists and is byte-identical to the uploaded JPEG

### Requirement: Per-household recovery manifest

The system SHALL keep `v1/<household_id>/manifest.jsonl`, with one JSON object per blob holding `blake3`, `size`, `sha256`, `media_type`, `created` and `refs` (each with the owner global ID and a sanitized relative path hint), and `v1/README.txt` explaining the layout. The manifest SHALL be replaced atomically within 24 hours of any reference change.

#### Scenario: Admin maps blobs back to files

- **WHEN** a module referenced blob B with owner `stube:files:file:018f…` and hint `Documents/tax-2025.pdf`, and the manifest job has run
- **THEN** the manifest has a line for B whose `refs` contain that owner and hint, and the README recipe recovers the document to `recovered/Documents/tax-2025.pdf`

#### Scenario: Hostile path hint

- **WHEN** a module referenced blob B with hint `../../etc/cron.d/x`
- **THEN** the manifest path is `etc/cron.d/x`, and the README recipe writes only inside `recovered/`

#### Scenario: Manifest write interrupted

- **WHEN** the server stops while writing a new manifest
- **THEN** the previous `manifest.jsonl` is still complete and parseable

### Requirement: Admin-configured storage backend

The system SHALL store blobs in exactly one backend per instance, either a local filesystem or an S3-compatible bucket, chosen in the `[blobs]` section of `stube.toml`. With an invalid or unreachable backend, or an unknown key in `[blobs]`, the server SHALL fail to start with an error naming the setting.

#### Scenario: S3 backend without a bucket

- **WHEN** the server starts with `backend = "s3"` and no `bucket`
- **THEN** startup fails with an error naming `blobs.s3.bucket`, and `/readyz` never reports ready

#### Scenario: Local directory not writable

- **WHEN** the server starts with `backend = "local"` and a `path` the process cannot write
- **THEN** startup fails with an error naming `blobs.path`

### Requirement: Authorized blob read through an owner

The system SHALL serve `GET` and `HEAD /api/v1/blobs/{blake3}?via=<owner global id>` only when the caller holds `view` on the owner, the owner's module is enabled for the household, and the owner references the blob. Claims SHALL NOT allow reading. In every other case the response is 404.

#### Scenario: Member reads a file's content

- **WHEN** a member with `view` on `stube:files:file:A` requests blob B, which A references, with `via=stube:files:file:A`
- **THEN** the response is 200 with B's bytes, `Content-Length`, a strong `ETag` and the header `Stube-Blake3: <B>`

#### Scenario: Read denied by authorization

- **WHEN** a member without `view` on file A requests blob B with `via=stube:files:file:A`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, identical to the response for a hash that does not exist

#### Scenario: Share revoked

- **WHEN** a member's `view` on file A is revoked while they still hold a claim on blob B, and they request B via A
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Owner does not reference the blob

- **WHEN** a member with `view` on file A requests blob C, which A does not reference, with `via` set to A
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Owner's module disabled for the household

- **WHEN** the Files module is disabled for household H and a member requests blob B via `stube:files:file:A`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Range reads

The system SHALL honor a single byte range in `Range` per RFC 9110 with 206 and `Content-Range`, including suffix and open-ended ranges, and SHALL honor `If-Range` with the blob's ETag. A request with several ranges SHALL get a 200 with the full content.

#### Scenario: Middle of a video

- **WHEN** an authorized client sends `Range: bytes=1000-1999` for a 5000-byte blob
- **THEN** the response is 206 with `Content-Range: bytes 1000-1999/5000` and exactly those 1000 bytes

#### Scenario: Unsatisfiable range

- **WHEN** an authorized client sends `Range: bytes=6000-` for a 5000-byte blob
- **THEN** the response is 416 with `Content-Range: bytes */5000` and problem type `urn:stube:problem:blobs:range-not-satisfiable`

#### Scenario: Range request denied

- **WHEN** an unauthorized client sends a valid `Range` for blob B
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, and no `Content-Range` is sent

### Requirement: Immutable caching and digests on read

Blob responses SHALL carry `ETag: "<blake3>"`, `Cache-Control: private, max-age=31536000, immutable` and `Stube-Blake3`. They SHALL carry `Repr-Digest` with sha-256 when the request sends `Want-Repr-Digest`, and SHALL answer a matching `If-None-Match` with 304.

#### Scenario: Revalidation

- **WHEN** an authorized client sends `If-None-Match: "<B>"` for blob B
- **THEN** the response is 304 with no body

#### Scenario: Digest requested

- **WHEN** an authorized client sends `Want-Repr-Digest: sha-256=10` for blob B
- **THEN** the response carries `Repr-Digest: sha-256=:<base64 sha-256 of B>:`

### Requirement: Verified full reads

A full-body read SHALL verify the BLAKE3 hash while streaming and SHALL NOT complete the response when the hash does not match. It SHALL abort the response before the last byte, mark the blob corrupt and emit `dev.stube.core.blob.corrupted`.

#### Scenario: Corruption found on download

- **WHEN** blob B's object was altered on disk since the last scrub and an authorized client downloads B in full
- **THEN** the client receives an incomplete response that ends in a transport error, B is marked corrupt, and the next request returns 500 with problem type `urn:stube:problem:blobs:blob-corrupted`

### Requirement: Storage that is away is not a damaged file

A read whose object is missing SHALL answer `blob-corrupted` only if the storage carries this server's marker. Without the marker it SHALL answer 503 `blobs:storage-unavailable`, and no blob SHALL be marked corrupt because its object is missing. The marker SHALL be looked up only when an object is missing, never on a normal read.

#### Scenario: Disk not mounted

- **WHEN** a member opens a file while the disk is not mounted
- **THEN** the answer is 503, the blob stays `present`, and the file opens again once the disk is back

#### Scenario: One lost object

- **WHEN** the marker is there and the object of one blob is missing
- **THEN** reads of that blob answer `blob-corrupted` and other blobs are read as before

### Requirement: Storage that is away is said plainly

When the storage cannot be read or written now, a request that needs it SHALL answer 503 `urn:stube:problem:blobs:storage-unavailable` with `Retry-After` and the detail "Storage is not available right now. Try again later.", and SHALL log the cause. A failed database SHALL stay an internal error. Clients SHALL say it in the person's language. A guest's page SHALL say it instead of blaming their connection, and SHALL keep the chosen files.

#### Scenario: Member

- **WHEN** a member opens, downloads or uploads a file, or opens a photo, while the disk is not mounted
- **THEN** each request answers 503 with the sentence, and works again once the disk is back

#### Scenario: Guest

- **WHEN** a guest sends a file through an upload link while the disk is not mounted
- **THEN** the page says that storage is not available, and sending again works once the disk is back

### Requirement: Streaming with bounded memory

The system SHALL stream blob reads and upload bodies, holding at most 1 MiB of body data in memory per request, and SHALL stop reading from the backend or the client while the other side is not consuming (backpressure).

#### Scenario: Large download to a slow client

- **WHEN** a client downloads a 4 GiB blob and reads at 1 MiB/s
- **THEN** the server's resident memory for that request stays below 2 MiB throughout

### Requirement: Check before upload reveals only the caller's own blobs

`POST /api/v1/blobs/check` with up to 1000 hashes SHALL report a hash as `present` only if the caller's account already references it or holds an unexpired claim on it. Every other hash SHALL be reported `absent`, whoever else holds it.

#### Scenario: Re-syncing one's own library

- **WHEN** a member checks hash B, and a file the member created references B
- **THEN** B is listed in `present` with a claim `expires_at` of now plus `claim_ttl`

#### Scenario: Content shared with the caller

- **WHEN** member M2 checks hash B, and B is referenced only by M1's file, which M2 can view
- **THEN** B is listed in `absent`

#### Scenario: Another member's private file

- **WHEN** member M2 checks hash B, and B is referenced only by a file private to member M1
- **THEN** B is listed in `absent`, and the response is indistinguishable from one for an unknown hash

#### Scenario: Check without the write scope

- **WHEN** a token without scope `core:upload` calls check
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Batch too large

- **WHEN** a client checks 1001 hashes
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Retried check with the same Idempotency-Key

- **WHEN** a client repeats a check with the same `Idempotency-Key` and body within 24 hours
- **THEN** it receives the stored response, and no claim is extended a second time

### Requirement: Claims allow attaching, not reading

The system SHALL grant an account a claim for `claim_ttl` (default 24 hours) when it completes an upload producing a blob. Check SHALL extend a claim only for blobs the account already references. A claim SHALL only allow `reference`, and SHALL protect an unreferenced blob from collection until it expires.

#### Scenario: Upload grants a claim

- **WHEN** account A completes an upload producing blob B
- **THEN** A holds a claim on B until `claim_ttl` elapses

#### Scenario: Repeated check cannot keep a blob alive

- **WHEN** account A uploaded blob B, never referenced it, and calls check for B every hour
- **THEN** A's claim keeps its original `expires_at`, and B becomes collectable once the claim has expired and B has been unreferenced for `gc_grace`

### Requirement: Module references require a grant

`Blobs::reference(blob, owner, grant)` SHALL succeed only with one of these grants: the acting account's unexpired claim, `view` on a `via` object that references the blob, or a receipt from `put` on the same module handle. The owner SHALL belong to the calling module. Otherwise the call fails as not found.

#### Scenario: File created from an upload

- **WHEN** account A completes an upload producing B, and the Files module creates `stube:files:file:F` with content B and `Grant::Claim` in A's request
- **THEN** the reference (B, F) is stored in the same transaction as F, recording A as the referencing account

#### Scenario: Copy of a shared file

- **WHEN** member M2, with `view` on M1's file F1 (content B), asks Files to copy F1 into M2's folder as F2
- **THEN** Files calls `reference(B, F2, Grant::Via(F1))`, it succeeds without an upload, and M2's account is charged B's size

#### Scenario: Grant denied

- **WHEN** a module calls `reference` with `Grant::Via(F1)`, and the acting principal has no `view` on F1
- **THEN** the call fails with `BlobError::NotFound`, and nothing is stored

#### Scenario: Owner from another module

- **WHEN** the Photos module calls `reference` with owner `stube:files:file:F`
- **THEN** the call fails with `BlobError::ForeignOwner`, and nothing is stored

### Requirement: Idempotent references and release

A reference SHALL be unique per (blob, owner): repeating it SHALL update only its path hint. `release(owner, blob)` SHALL remove one reference, and `release(owner, None)` SHALL remove all of the owner's references, both in the caller's transaction.

#### Scenario: Reference repeated with a new hint

- **WHEN** Files references (B, F) with hint `a.txt` and later with hint `b.txt`
- **THEN** exactly one reference row exists for (B, F), with hint `b.txt`

#### Scenario: Owner deleted

- **WHEN** Files deletes file F, which references B and a preview blob P, and calls `release(F, None)` in the same transaction
- **THEN** both references are gone, and both blobs are recorded as unreferenced at commit time

#### Scenario: Two saves exchange their contents

- **WHEN** one transaction replaces content X with Y while another replaces Y with X, and each locked both contents in one `lock` call before its first `reference`
- **THEN** one waits for the other and both commit

#### Scenario: Last two references released concurrently

- **WHEN** two transactions each release a different one of the last two references to blob B, and both commit
- **THEN** B is recorded as unreferenced, and the GC job collects it once `gc_grace` has passed

### Requirement: Garbage collection after a grace period

The system SHALL delete a blob's object and metadata only after it has had no references for at least `gc_grace` (default 7 days) and has no unexpired claim. Freed bytes SHALL be credited to the household and to every charged account. It SHALL delete only when `blobs.gc_delete` is set; otherwise it SHALL only report how many objects and bytes it would free.

#### Scenario: Deleted file is collected

- **WHEN** blob B has been unreferenced for 7 days and 1 hour, has no unexpired claim, and the GC job runs
- **THEN** B's object and its rows are deleted, and household usage drops by B's size

#### Scenario: Deletion is off by default

- **WHEN** `blobs.gc_delete` is not set, blob B is collectable and the GC job runs
- **THEN** B and its rows are kept, household usage is unchanged, and the job reports one object and B's size as reclaimable

#### Scenario: Content sent again

- **WHEN** an unreferenced blob B past its grace is uploaded again
- **THEN** its grace starts over

#### Scenario: Within the grace period

- **WHEN** blob B has been unreferenced for 6 days and the GC job runs
- **THEN** B is kept

### Requirement: Collection never races a new reference or upload

If a reference or upload of a blob commits while the GC job or orphan cleanup processes it, the blob's object and row SHALL survive. If GC deletes the blob first, a later `reference` SHALL fail as not found and SHALL NOT leave a dangling reference.

#### Scenario: Reference arrives during collection

- **WHEN** the GC job has selected blob B and a module concurrently commits a reference to B
- **THEN** after both finish, either B exists with the reference, or B is absent and the reference call failed; never a reference without an object

#### Scenario: Upload of a blob being collected

- **WHEN** an upload producing B completes while the GC job is deleting B
- **THEN** after both finish, B's object and row exist, and the upload's claim is valid

#### Scenario: Upload of an orphaned object

- **WHEN** orphan cleanup has listed an orphan object for hash B with no row, and an upload producing B completes before the cleanup deletes it
- **THEN** after both finish, B's object and row exist

### Requirement: Orphan cleanup

The system SHALL find stored objects that have no blob row and staging files that have neither an open or committing upload nor a live module put, once they are older than `gc_grace`. It SHALL remove them only when `gc_delete` is set, and otherwise SHALL only report them. It SHALL look only inside the blob store and the staging directory, SHALL NOT follow links, and SHALL keep and count any file it cannot place in a known household.

#### Scenario: A module write pauses beyond the grace period

- **WHEN** a module pauses during `Blobs::put` and another worker scans its staging file and an abandoned file, both older than the grace, with deletion enabled after a clean pass
- **THEN** only the abandoned file is reported and removed, and the module can resume and publish its bytes

#### Scenario: Orphaned object

- **WHEN** an object without a row is older than the grace, `gc_delete` is set and a whole pass has counted few orphans
- **THEN** the next pass removes it

#### Scenario: Unknown household

- **WHEN** the store holds an object under a household the database does not know
- **THEN** it is kept and counted as unrecognized

#### Scenario: Link out of the store

- **WHEN** a directory in the store or staging is a link to a directory elsewhere
- **THEN** nothing behind the link is read or removed

### Requirement: Orphan removal waits for a count

Removing orphans SHALL require that a whole pass has finished since the server started, and that neither it nor the current pass saw more than 100 objects without a row, of any age.

#### Scenario: Restored database

- **WHEN** the database is restored to before 101 uploads and `gc_delete` is set
- **THEN** none of their objects is removed, after several passes or a restart

### Requirement: Periodic integrity scrubbing

The system SHALL re-hash every stored blob at least once per `scrub_interval` (default 30 days), rate-limited by `scrub_rate`. A blob whose bytes do not match its hash, or whose object is missing, SHALL be marked unavailable, and `dev.stube.core.blob.corrupted` SHALL be emitted.

#### Scenario: Bit rot detected

- **WHEN** a byte of blob B's file is flipped on disk and the scrub job reaches B
- **THEN** B is marked corrupt, `dev.stube.core.blob.corrupted` is emitted for the household with B's hash and owners, and reads of B return 500 with problem type `urn:stube:problem:blobs:blob-corrupted`

#### Scenario: Scrub overlaps a heal

- **WHEN** scrub reads a corrupt copy of B, and a re-upload heals B before scrub records its result
- **THEN** B stays present and readable

### Requirement: Re-upload heals a corrupt blob

When an upload in a household completes with the hash of a blob that is marked corrupt or missing, or whose object is absent or has the wrong size, the system SHALL rewrite the object from the verified upload and mark the blob present.

#### Scenario: Owner re-uploads the original

- **WHEN** blob B is marked corrupt and a member completes an upload whose bytes hash to B
- **THEN** B's object is rewritten, B is readable again, and household physical usage is unchanged

#### Scenario: Object vanished without a scrub

- **WHEN** B's row says present, its object was deleted out of band, and a member uploads B again
- **THEN** the object is rewritten from the upload instead of the upload being discarded as a duplicate

### Requirement: Household storage quota

When a household quota is set, the system SHALL reject an upload creation or append that would make the household's physical used plus reserved bytes exceed it. The response is 507 with problem type `urn:stube:problem:insufficient-storage` and `scope: "household"`. The check and the reservation SHALL be one atomic step.

#### Scenario: Household full

- **WHEN** household H has a 10 GiB quota, uses 9.5 GiB, and a member creates an upload with `Upload-Length` of 1 GiB
- **THEN** the response is 507 with problem type `urn:stube:problem:insufficient-storage` and `scope: "household"`, and no upload is created

#### Scenario: Parallel creations at the limit

- **WHEN** 600 MiB remain in H's quota and two members concurrently create 400 MiB uploads
- **THEN** exactly one creation succeeds, and the other gets 507 with problem type `urn:stube:problem:insufficient-storage`

### Requirement: Account storage quota within a household

When a member has an account quota, the system SHALL reject their upload creations and appends that would make their account usage plus reservations exceed it, with 507 and `scope: "account"`. Account usage SHALL be the total size of distinct blobs the account references or holds an unexpired claim on.

#### Scenario: Member over their own quota

- **WHEN** member M has a 1 GiB account quota with 900 MiB used, and appends 200 MiB to an upload
- **THEN** the response is 507 with problem type `urn:stube:problem:insufficient-storage` and `scope: "account"`, and the upload offset is unchanged

#### Scenario: Deduplicated upload is charged to the uploader

- **WHEN** member M, below their quota, completes an upload of 50 MiB of bytes already stored in the household
- **THEN** M's account usage grows by 50 MiB, and household physical usage is unchanged

#### Scenario: Shared blob stops costing the departed referrer

- **WHEN** member M1 deletes their file referencing blob B, while a guest's file still references B
- **THEN** M1's account usage drops by B's size, and the guest's account usage still includes it

### Requirement: Quota administration

Instance admins SHALL set and clear household quotas with scope `instance:admin` and recent step-up authentication. Principals with `core/household#manage` and scope `core:admin` SHALL set and clear account quotas for members of their household. A quota below current usage SHALL be allowed and SHALL block only new growth.

#### Scenario: Instance admin sets a household quota

- **WHEN** an instance admin with `instance:admin` and step-up within 10 minutes sends `PUT /api/v1/admin/households/{H}/quota` with `{"limit_bytes": 107374182400}`
- **THEN** the response is 200 with the stored quota, and later uploads in H are checked against it

#### Scenario: Instance admin without the scope

- **WHEN** an instance admin's token lacks `instance:admin` and sends the same request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried household quota change with the same Idempotency-Key

- **WHEN** the instance admin repeats the `PUT` or a `DELETE` of the household quota with the same `Idempotency-Key`
- **THEN** the stored response is returned, and the quota's `updated_at` is unchanged

#### Scenario: Member tries to raise their own quota

- **WHEN** a household `member` without `manage` sends `PUT /api/v1/storage/quotas/accounts/{self}`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, and the quota is unchanged

#### Scenario: Retried account quota change with the same Idempotency-Key

- **WHEN** a household owner repeats `PUT` or `DELETE /api/v1/storage/quotas/accounts/{M}` with the same `Idempotency-Key`
- **THEN** the stored response is returned, and the quota's `updated_at` is unchanged

#### Scenario: Account outside the household

- **WHEN** a household owner sets a quota for an account that is not a member of the household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Storage usage over REST and MCP

`GET /api/v1/storage/usage` and the MCP tool `core_storage_usage` (read-only) SHALL return the same document for the caller's household: the caller's account `used_bytes`, `reserved_bytes` and `limit_bytes` (null when unlimited). The household figures SHALL be included only for principals with `core/household#manage`, and SHALL be `null` otherwise.

#### Scenario: Same answer on both paths

- **WHEN** member M calls `GET /api/v1/storage/usage`, and then, with an agent token for the same account and household, calls the MCP tool `core_storage_usage`
- **THEN** both return identical JSON

#### Scenario: Member sees no household totals

- **WHEN** a member without `manage` calls either path
- **THEN** `household` is `null` on both paths

#### Scenario: Usage without the read scope

- **WHEN** a token without scope `core:read` calls either path
- **THEN** REST returns 403 with problem type `urn:stube:problem:forbidden`, and MCP returns a tool error carrying the same problem type

### Requirement: Module reads limited to the module's own owners

`Blobs::read` SHALL take the owner that justifies the read, and SHALL return content only if that owner belongs to the calling module and references the blob. A module SHALL NOT read blobs referenced only by other modules' objects.

#### Scenario: Photos reads a Files blob

- **WHEN** the Photos module calls `read` for blob B with owner `stube:files:file:F`
- **THEN** the call fails with `BlobError::ForeignOwner`, and no bytes are returned

### Requirement: Departed member's usage moves to the household owner

When an account's membership in a household is removed, the system SHALL move the account's charges in that household to the household owner, and SHALL cancel the account's open uploads and delete its claims and account quota there. Household physical usage SHALL stay unchanged.

#### Scenario: Member leaves

- **WHEN** member M, charged 3 GiB in household H, is removed and `dev.stube.core.membership.removed` is delivered
- **THEN** H's owner is charged for those blobs (each once), M has no usage, claims, quota or open uploads in H, and H's physical `used_bytes` is unchanged

#### Scenario: Event delivered twice

- **WHEN** the same `dev.stube.core.membership.removed` event is delivered again
- **THEN** usage and charges are unchanged by the second delivery

#### Scenario: Owner already at their account quota

- **WHEN** the move puts the owner above their account quota
- **THEN** the move still happens, and only the owner's later uploads are rejected with 507 and problem type `urn:stube:problem:insufficient-storage`

### Requirement: Household deletion purges its blobs

When `dev.stube.core.household.deleted` is delivered, the system SHALL delete every object under `v1/<household_id>/`, the household's staging files, and all of its blob, reference, claim, charge, upload, quota and usage rows. Rerunning the purge SHALL succeed and change nothing.

#### Scenario: Household deleted

- **WHEN** household H, with 500 blobs and two open uploads, is deleted and the purge runs
- **THEN** no object remains under `v1/<H>/`, no staging file for H remains, and no blob rows for H exist

#### Scenario: Other households untouched

- **WHEN** household H1 is purged and household H2 holds the same content
- **THEN** H2's objects, rows and usage are unchanged

### Requirement: Module data purge releases its references

When `dev.stube.core.module.purged` is delivered for a module and household, the system SHALL remove every reference owned by that module's objects in that household that was last written up to the purge, as if each owner had been released.

#### Scenario: Household purges the Photos module

- **WHEN** household H purges Photos data, and blob B is referenced only by a Photos object
- **THEN** B is recorded as unreferenced and is collected after `gc_grace`, while blobs that Files objects also reference are kept

#### Scenario: Photos is turned on again before the cleanup runs

- **WHEN** household H purges Photos data, turns Photos on again and adds a photo before the cleanup runs
- **THEN** the new photo's blob stays referenced
