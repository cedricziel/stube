# Spec Delta: resumable-uploads

## Purpose

Lets clients upload blobs of any size over unreliable mobile networks and resume after interruption, following draft-ietf-httpbis-resumable-upload-16 with RFC 9530 digests and BLAKE3 verification.

## ADDED Requirements

### Requirement: Upload creation

`POST /api/v1/uploads` with `Upload-Complete: ?0` and scope `core:upload` SHALL create an upload owned by the caller's account in the caller's household, and SHALL respond 201 with `Location: /api/v1/uploads/{upload_id}`, `Upload-Complete: ?0`, `Upload-Offset` and `Upload-Limit`.

#### Scenario: Create an empty upload

- **WHEN** a member sends `POST /api/v1/uploads` with `Upload-Complete: ?0`, `Upload-Length: 52428800` and an empty body
- **THEN** the response is 201 with a `Location` for a new upload, `Upload-Offset: 0` and `Upload-Limit` including `max-age`

#### Scenario: Create without the upload scope

- **WHEN** a token without scope `core:upload` sends the same request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`, and no upload exists

#### Scenario: Token that may only upload

- **WHEN** a token with `core:upload` and without `core:write` creates, appends to, cancels or checks an upload
- **THEN** it works as with `core:write`, which includes `core:upload`
- **AND** changing the household, a share, a token or a sign-in with that token answers 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Token without a household

- **WHEN** an instance-admin token that is bound to no household sends `POST /api/v1/uploads`
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

#### Scenario: Retried creation with the same Idempotency-Key

- **WHEN** the client repeats the creation request with the same `Idempotency-Key` after losing the first response
- **THEN** it receives the stored 201 with the same `Location`, and only one upload exists

### Requirement: Single-request upload

A creation request with `Upload-Complete: ?1` and its whole content SHALL complete the upload in one request and return the completion result. Because v1 sends no 104 interim response, such a request is not resumable: if it breaks off, the client SHALL start a new upload.

#### Scenario: Retried single-request upload with the same Idempotency-Key
- **WHEN** a single-request upload completed, its response was lost, and the client repeats it with the same `Idempotency-Key`
- **THEN** it receives the stored 201 completion response without the body being read again

#### Scenario: Small photo in one request

- **WHEN** a member posts a 2 MiB JPEG with `Upload-Complete: ?1` and `Content-Type: image/jpeg`
- **THEN** the response is 201 with `Upload-Complete: ?1` and body `{"upload_id", "blake3", "sha256", "size": 2097152, "media_type": "image/jpeg", "claim_expires_at"}`, and no `Repr-Digest` header

### Requirement: Offset retrieval

`HEAD /api/v1/uploads/{upload_id}` SHALL return 204 with `Upload-Offset` (the number of bytes durably stored), `Upload-Complete`, `Upload-Length` if known, `Upload-Limit` and `Cache-Control: no-store`.

#### Scenario: Resume after connection loss

- **WHEN** an append broke off after the server durably stored 30 MiB of an upload, and the client sends HEAD
- **THEN** the response is 204 with `Upload-Offset: 31457280` and `Upload-Complete: ?0`

#### Scenario: Offset of another account's upload

- **WHEN** a different account in the same household sends HEAD for that upload
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Lost staged bytes end the upload

When the staged bytes of an open upload are gone or shorter than its recorded offset, as after a restore from a backup, HEAD and PATCH SHALL end the upload, release its reservation and answer 404.

#### Scenario: Upload half done at backup time

- **WHEN** a restored server has an open upload's row but not its staged bytes and the client asks for the offset or appends
- **THEN** the answer is 404 and the client can start a new upload

### Requirement: Durable offset

The reported `Upload-Offset` SHALL never exceed the bytes flushed to durable storage. After a server crash, the server SHALL discard any staged bytes beyond the last recorded offset before accepting the next append.

#### Scenario: Crash during append

- **WHEN** the server process is killed while receiving an append and restarts
- **THEN** HEAD reports an offset no greater than the bytes it acknowledged as durable, and appending from that offset completes an upload whose `blake3` matches the original file

### Requirement: Append

`PATCH /api/v1/uploads/{upload_id}` with `Content-Type: application/partial-upload` and an `Upload-Offset` equal to the current offset SHALL append the body and respond 204 with the new `Upload-Offset`. With `Upload-Complete: ?1` it SHALL complete the upload and return the completion result.

#### Scenario: Append the remaining bytes

- **WHEN** the client sends PATCH with `Upload-Offset: 31457280`, `Upload-Complete: ?1` and the remaining 20 MiB
- **THEN** the response is 201 with `Upload-Complete: ?1` and the completion body

#### Scenario: Wrong offset

- **WHEN** the client sends PATCH with `Upload-Offset: 0` while the server's offset is 31457280
- **THEN** the response is 409 with problem type `https://iana.org/assignments/http-problem-types#mismatching-upload-offset`, members `expected-offset: 31457280` and `provided-offset: 0`, and no bytes are appended

#### Scenario: Wrong media type

- **WHEN** the client sends PATCH with `Content-Type: application/octet-stream`
- **THEN** the response is 415 with problem type `urn:stube:problem:validation`

#### Scenario: Retried append with the same Idempotency-Key

- **WHEN** an append succeeded, its response was lost, and the client repeats it with the same `Idempotency-Key`
- **THEN** it receives the stored response, and the bytes are not appended twice

#### Scenario: Append to another account's upload

- **WHEN** a different account sends a PATCH for the upload
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, and the offset is unchanged

### Requirement: Consistent upload length

The server SHALL fix an upload's length the first time a request states `Upload-Length` or completes the upload. A request stating a different length, or appending past the known length, SHALL be rejected with 400, `Upload-Complete: ?0` and problem type `https://iana.org/assignments/http-problem-types#inconsistent-upload-length`.

#### Scenario: Append past the declared length

- **WHEN** an upload declared `Upload-Length: 100` and the client appends 150 bytes at offset 0
- **THEN** the response is 400 with `Upload-Complete: ?0` and problem type `https://iana.org/assignments/http-problem-types#inconsistent-upload-length`, and the offset stays 0

### Requirement: Upload limits

The server SHALL advertise `Upload-Limit` with `max-size` (configured `max_upload_size`) and `max-age` (seconds until expiry) on OPTIONS, creation and HEAD. A known or reached length above `max-size` SHALL be rejected with 413 and problem type `urn:stube:problem:payload-too-large`.

#### Scenario: Discover limits

- **WHEN** a client sends `OPTIONS /api/v1/uploads`
- **THEN** the response carries `Upload-Limit: max-size=<max_upload_size>, max-age=<upload_expiry seconds>`

#### Scenario: File larger than allowed

- **WHEN** `max_upload_size` is 64 GiB and a client creates an upload with `Upload-Length` of 70 GiB
- **THEN** the response is 413 with problem type `urn:stube:problem:payload-too-large`, and no upload exists

### Requirement: Digest verification on completion

On completion the server SHALL compute BLAKE3 and sha-256 over the whole content and compare them to `Stube-Blake3` and to `Repr-Digest` (sha-256) if the client sent either on any request of the upload. On mismatch, the upload SHALL fail and no blob is created.

#### Scenario: Matching digests

- **WHEN** the client sent `Stube-Blake3: <B>` and `Repr-Digest: sha-256=:<S>:` at creation, and the content hashes to B and S
- **THEN** the upload completes as blob B

#### Scenario: Corrupted in transit

- **WHEN** the content's BLAKE3 differs from the `Stube-Blake3` the client sent
- **THEN** the response is 400 with problem type `urn:stube:problem:blobs:digest-mismatch`, the upload is in state `failed`, its staged bytes and reservation are released, and later requests to it return 404

#### Scenario: Unsupported digest algorithm only

- **WHEN** the client sends only `Repr-Digest: md5=:…:`
- **THEN** the digest is ignored, the upload completes, and the completion body carries the content's `sha256`

### Requirement: Per-request content digest

When an append or creation request carries `Content-Digest` with sha-256, the server SHALL verify it over that request's body before advancing the offset. On mismatch it SHALL respond 400 with problem type `urn:stube:problem:blobs:digest-mismatch` and keep the previous offset.

#### Scenario: Damaged chunk

- **WHEN** a PATCH carries a `Content-Digest` that does not match its body
- **THEN** the response is 400 with problem type `urn:stube:problem:blobs:digest-mismatch`, and HEAD still reports the offset from before that PATCH

### Requirement: Completion stores the blob and grants a claim

Completing an upload SHALL store the content as a blob in the caller's household, deduplicating against existing blobs, grant the caller a claim, release the upload's reservation and emit `dev.stube.core.upload.completed` with subject `stube:core:upload:<upload_id>`.

#### Scenario: Content already stored

- **WHEN** an upload completes whose content hash B already exists in the household
- **THEN** no second object is written, household physical usage is unchanged, the caller's account is charged B's size, the caller holds a claim on B, and the response reports B

### Requirement: Completed uploads answer repeated completion

For 24 hours after completion, HEAD SHALL report `Upload-Complete: ?1` with the final offset. A repeated completing PATCH at the final offset with an empty body SHALL replay the completion response. Any other append SHALL be rejected with 409 and problem type `urn:stube:problem:blobs:upload-completed`.

#### Scenario: Client lost the completion response

- **WHEN** the client re-sends PATCH with `Upload-Offset` equal to the final length, an empty body and `Upload-Complete: ?1`
- **THEN** it receives the same 201 completion body as before

#### Scenario: Appending more bytes after completion

- **WHEN** the client sends a PATCH with a non-empty body to a completed upload
- **THEN** the response is 409 with problem type `urn:stube:problem:blobs:upload-completed`

### Requirement: Upload cancellation

`DELETE /api/v1/uploads/{upload_id}` by the owning account SHALL cancel an incomplete upload, discard its staged bytes, release its reservation and respond 204. Later requests to it SHALL return 404.

#### Scenario: User cancels

- **WHEN** the owner sends DELETE for an incomplete upload
- **THEN** the response is 204, the staged bytes are removed, and HEAD returns 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Retried cancellation with the same Idempotency-Key

- **WHEN** the owner repeats the DELETE with the same `Idempotency-Key`
- **THEN** it receives the stored 204

#### Scenario: Cancellation by another account

- **WHEN** another member sends DELETE for the upload
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, and the upload is unaffected

### Requirement: Expiry of incomplete uploads

An incomplete upload with no successful request for `upload_expiry` (default 24 hours) SHALL expire. The server SHALL discard its staged bytes and release its reservation, and later requests to it SHALL return 404. `max-age` in `Upload-Limit` SHALL count down to that moment.

#### Scenario: Abandoned upload

- **WHEN** an upload received its last append 25 hours ago and the expiry job runs
- **THEN** its staged file is deleted, the household's `reserved_bytes` drops by its reservation, and HEAD returns 404

### Requirement: Quota reservation during upload

The server SHALL reserve an upload's known length at creation, or each appended chunk when the length is unknown, against household and account quotas. A request that would exceed a quota SHALL fail with 507 and problem type `urn:stube:problem:insufficient-storage`, keeping the previous offset.

#### Scenario: Staging disk nearly full
- **WHEN** the staging directory has 1 GiB free and a member creates an upload with `Upload-Length` of 2 GiB, within all quotas
- **THEN** the response is 507 with problem type `urn:stube:problem:insufficient-storage` and `scope: "instance"`, and no upload is created

#### Scenario: Unknown length grows past the quota

- **WHEN** an upload without `Upload-Length` has 900 MiB stored, the account quota leaves 100 MiB, and the client appends 200 MiB
- **THEN** the response is 507 with problem type `urn:stube:problem:insufficient-storage` and `scope: "account"`, and HEAD reports 900 MiB

### Requirement: Uploads are REST-only

The system SHALL NOT expose upload creation, append or cancellation as MCP tools. MCP clients SHALL create content through module tools that accept content already uploaded over REST.

#### Scenario: MCP tool list

- **WHEN** an MCP client lists tools on `/mcp`
- **THEN** no tool for creating, appending to or cancelling uploads is listed
