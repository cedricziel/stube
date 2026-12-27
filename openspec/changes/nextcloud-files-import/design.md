# One folder, two independent copies

## Context

Files already supports conflict refusal, modification times, resumable uploads and content hashes. A family can try the service without granting the Stube server access to its old installation.

## Goals / Non-Goals

Run the trial from the member’s computer. Keep both services independent after completion. No daemon, remote mount, background server fetch or continuous comparison.

## Decisions

1. Use a local client so the Nextcloud app password stays on the computer. Prompt again on restart. Never include secrets in logs, the receipt or the checkpoint. Use HTTPS WebDAV PROPFIND and GET only. Reject redirects, links outside the chosen origin or subtree, ambiguous paths and normalized name collisions.
2. Walk the selected folder and record paths, type, size, modification time and source validators. A preview is an estimate. Label unknown capacity explicitly. Create a fresh root only after confirmation, with the Files conflict policy `fail` throughout. Never merge by name. Recheck the destination and its ancestors before resume and each transfer. Require private_home_only on every create. REST and MCP hold the same authorization lock from the Files privacy check through creation and commit. Share, link, move and group membership changes affecting the destination must acquire that lock too. Treat missing proof as a refusal. Require a server advertising support before any copy, since an older server might ignore the condition. Existing callers omitting it are unaffected.
3. Keep a private local checkpoint per source account and folder, Stube server, account and household. Save operation keys before creation and returned IDs after it. Retry a lost creation with its original key. If replay has expired and ownership of the result is uncertain, report a conflict. On restart recheck permissions, source validators and destination IDs and hashes. Restart only unfinished files if partial transfer state is unavailable. Re-preview changed sources.
4. Stream bytes through BLAKE3 and compare against Files’ listing after upload. Check the source validator before and after transfer. Where unavailable, re-read and compare the source hash before claiming success. Record missing dates and inaccessible paths. Never mark a partial listing complete. Offer to discard the local record without deleting copies.

## Risks / Trade-offs

Verification can cost an extra read. The receipt covers the observed files at transfer time. It cannot certify hidden files or changes made later. Make this limit explicit before copying.

## Migration Plan

No schema, tables or new CloudEvents. Existing Files creates publish `dev.stube.files.folder.created` and `dev.stube.files.file.created`. The client consumes none. Files keeps ordinary managed originals in their original formats, downloadable without the importer. Removing the client leaves both libraries usable.

## Files integration

Use GET /nodes/{id}?private_home_only=true to check a saved node before sending
bytes. Require the affirmative Stube-Private-Home response header. Older servers
ignore unknown queries and cannot supply that proof. Recheck at creation even
after a successful read. Only fresh creates qualify, never ensure or replace.
Lock the destination path in move order first. An empty SDK Authz write serializes the transaction on the same household revision
as tuple, link and group changes before resolving readers and checking the Home root.
Require the owner as the sole expanded viewer. No new authorization API.

The planned Files MCP tools and host replay are not yet shipped. Deliver the
three tools needed here and reuse the gateway replay store for keyed tool calls.
Keep the client's checkpoint, WebDAV credentials and remote traffic off the server.

## Transactional MCP prerequisite

MCP host group 10 is still open. For this trial only tools that explicitly opt
into transactional replay accept keys. Existing tools keep their input and
approval contracts. Checking approval alone cannot authorize an old object,
and saving a reply after commit can duplicate a creation after a crash.

Additive module contract 1.17 exposes a ToolSpec flag and optional ToolCallCtx
replay state. In WIT this is a boolean, a stored JSON result and a completion
operation on the current transaction. The tool reauthorizes stored results
without writing. New mutations store the structured result sealed in the
gateway's existing household/account/client record before committing. The
host validates output and generates provenance and text on both paths.
Errors release uncommitted tickets. No new schema or web contract.

## REST recovery

Use ReplayAuthorized on both creation routes. Record guarded folder results and
the identity and content version of a guarded file in the transaction creating
the node. A retry resolves that node under the private path lock, never by
sibling name. Files needs a committed reference to read blob metadata. Recheck
privacy and the original version before filling in missing metadata and emitting
the creation event. An already settled file needs no second publication.
Ordinary requests keep their existing replay representation.

A nullable version on Files nodes separates unfinished guarded references
from ordinary recovery by name. Null denotes an ordinary or legacy row, zero
denotes an unfinished reference. Store the final row version with metadata and
publication. A later change must conflict instead of returning new metadata. Subtree sync can independently advance
the row version, so only this state establishes that publication is pending.
The stored global ID and content version also match existing full replies.
Reject a mismatched parent type before mutation and a replacement on retry.
The locked content-write check excludes unpublished guarded rows for REST and WebDAV. Only the original private publication transaction records the settled version.

## Browser source

The shell allows same-origin connections only. Keep that restriction and use the File System Access API with read permission for one user-picked, fully synced directory. List entries including empty directories and inspect file metadata locally. Do not follow up with a server fetch, ask for credentials, persist handles or enqueue ordinary uploads. Only the local snapshot is observable. A missing remote item or sync exclusion cannot be detected. Say so before selection. Discard results on close and stop scanning on session teardown. A denied root or partial root listing cannot yield a preview. Discard partial child listings and name those gaps.

The browser also leaves some names, such as `desktop.ini` or ones containing `:`, out of a listing without reporting them. The page cannot detect this, so a folder preview says so and offers the ZIP source beside the folder. List the desktop client's own journal and logs as excluded. The client never uploads them.

## Consent and recovery in Files web

Keep the selected directory and file snapshots in the dialog. Let the member review the source inventory, their signed-in Stube account and household, and a fresh destination name in Home. Only an explicit copy action starts writes. The Files web client uses the same keyed, private writes and BLAKE3 checks as the WebDAV client. The picker supplies local snapshots instead of WebDAV validators. Verify the source again against its handle and compare the created node and the parent listing to the expected identity, name, size, date and digest. Stop if a source changes, access is lost, or the private path can no longer be proved. Do not retry uploads through the ordinary Files queue, which allows renaming and shared folders.

First allow retry within the open dialog. Keep the key and hash for each pending write and each returned node ID for reconciliation. Follow with recovery after a browser restart. A closed dialog must never imply that partially created files have been removed.

## Resume from this browser

After consent, before any write, fingerprint the selected tree including each file’s BLAKE3. Key a browser-local record by account, household, Home and normalized destination. Keep only the fingerprint and per-item operation keys, creation times, content hashes and returned IDs. Use deterministic path order, and neither persist paths, source handles, bytes nor credentials. The origin scopes local storage to one Stube server. Require a private browser profile. A Web Lock prevents concurrent tabs changing the same trial. Storage denial or an invalid record stops the trial.

On a new visit pick the source again and enter the same destination. A record requires a matching fingerprint, explicit resume and fresh private access checks. An interrupted attempt reuses the saved upload and create keys. A completed trial discards its record. Forgetting the record is a separate action that never touches either library.

## A single exported folder on a phone

The hosted Files view has a system document picker but no reliable directory handles. Accept one ZIP with one top-level directory from the same local picker, also in browsers without directory access. Read locally in memory and never extract onto disk. Bound archive and expanded bytes to 64 MiB each and entries to 1,000 for this small trial. Reject encryption, links, traversal, ambiguous or duplicate paths and malformed data. Preserve available file dates and empty directories. Use ZIP checksums when reading and the same preview, explicit consent, BLAKE3 verification, private Home guard and restart record as a synced directory. The receipt concerns the selected snapshot only. The client never connects to Nextcloud.
