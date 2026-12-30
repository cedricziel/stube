# Design

## Context

Files supports conditional replacement and permission-filtered listings. The web desktop cannot keep an ordinary laptop folder current when the browser is closed. This requires a desktop client with durable local state.

## Goals / Non-Goals

Prove that a person can finish editing one existing document on a train and see the result at home. Start with a Linux pilot in the Flutter workspace, a proposed test target before Windows and macOS packaging. Limit pairing to a folder directly accessible in the member's managed home. Explain excluded entries before setup and report new or moved items as outside the pairing. Never infer intent to delete.

## Decisions

- Use the existing browser sign-in and Files client. The standalone command uses stube_core for sign-in and Files and the stube_api runtime for authenticated streams and conditional requests. For this foreground Linux command in the Flutter workspace, sign in on each start via RFC 8252 loopback and dynamic client registration. Keep tokens only in memory and refresh only within the original household. No credentials survive exit. Keep ordinary files readable without Stube. Outside the folder, keep a private journal per server, account, household and folder with file identifiers, relative names, last agreed content hashes and validators, and pending write identities. FilesNode exposes managed origin, size and content version additively. No new database schema, server tables, migrations, CloudEvent producers or consumers or WIT impact.
- Recheck the authorized listing before every reconciliation and after a restart. Limit each in-memory document to 16 MiB and report larger items. A bounded folder permits re-listing rather than requiring access to an entire space. Compare both copies with their last agreed contents. If only the laptop changed, use the reviewed content ETag for `If-Match`. Files replacement checks `content_version`, while metadata operations use `version`. Compare the content hash to the baseline separately. Pause on a move or rename. On 412 refresh the listing before deciding whether drafts actually diverged.
- Before sending, durably save the exact snapshot bytes, serialized request body, content precondition and idempotency key together in private journal storage. If persistence fails, pause without sending. After restart retry only the original request from that snapshot, never the live file. Keep the snapshot until confirmed or explicitly abandoned on disconnect. Commit the verified baseline before reclaiming the snapshot. Compare the live file again and queue any later edit as a separate write.
- If only Files changed, download to a temporary file and verify its contents. Record recovery intent before exchange. Keep displaced files outside the pairing for manual cleanup because editors can still write through open handles. If safe replacement is unavailable or either copy diverges during transfer, retain both drafts and pause that item. Reject links, escaping paths and ambiguous filenames before writing.
- For conflicting drafts, keep the laptop file intact and offer a separately named download of the current server draft outside the pairing. Resume after the member saves a chosen or combined draft and confirms publication against that reviewed server version. A fresh remote edit reopens the conflict.
- Stop transfers when disconnected, signed out or denied. Clear the pairing journal on explicit disconnection. Never automatically attach another account to the same local files.

## Risks / Trade-offs

Offline copies remain on a lost or shared computer after revocation. Tell the member before pairing and on disconnect. An interrupted or full disk can leave the journal behind the files. Reconcile from verified contents and pause on uncertainty. Removing the client leaves ordinary documents on both sides.

## Linux window

Reuse the pilot's system browser PKCE login, in-memory credentials, private journal and exclusive lock. The callback returns to the same setup task. Only the server origin, subject and household that own a journal can resume it. Send results to the active window or terminal. Keep all folder choices, consent, checks and disconnect in the app. No new API, MCP tool or schema. Remote monitoring remains separate work.

On disconnect, save immutable pending upload bytes, including new documents, in separate private Unsent directories before removing the journal. If any save fails, leave the journal in place. Do not retry transfers after a failed disconnect without a new member action.

For the window, create a new private child directly inside the Linux home by recording the identity of a new private staging directory and publishing it with RENAME_NOREPLACE on a pinned parent. Keep the staging area and journal separate in the existing private directory. Record the new directory's device and inode in the journal and reject changed identity or widened permissions on subsequent checks. Old terminal journals continue to use their existing paths. No arbitrary tree is imported.

Compare the paired directory's identity on the same descriptor walk used for each local operation. A path check before staging cannot protect a later install. The uploader already handles expired resumable sessions internally. If it returns uploadGone, including a hidden presence check, stop the pass instead of proceeding to other documents.

The Linux window asks separately before enabling the pilot's existing two-way creation mode. Suspend automatic checks during that choice and resume with a fresh listing. A remote action cannot expand the pairing.

The command and window share one narrow temporary-failure rule for network interruptions while syncing with a valid token. Transport failures, TLS handshake breaks, timeouts and HTTP 408, 429 or 5xx retry on the next scheduled check. Access denial, certificate verification failure, account or household change, replaced folder, corrupt draft, and revoked or missing token stop automatic checks. Token refresh behavior and TokenManager stay unchanged; refresh recovery for timed-out, busy or refused answers is deferred to a separate design and is not covered by this rule. A retry reuses only a durable pending snapshot with its existing precondition and Idempotency-Key; writes are never replayed blindly. A download that does not match its listing waits for the next pass only when a fresh node read proves the same managed document at a higher known content version whose BLAKE3 equals the received digest; otherwise the mismatch stops checks.

The Linux app aborts non-upload Files requests after 60 seconds without progress by copying them into an abortable request and timing both headers and body chunks; requests with an uploader trigger pass through unchanged with their own deadlines. A stall closes the request through that trigger, keeps pending snapshots and keys for the next pass, and does not replay a write in the same pass. When response headers already report 401, 403 or 404, a stalled body stays that terminal denial instead of becoming a temporary abort. Sign-in, token refresh, the shared transport, response content headers and metadata stay unchanged; the transport is never closed on a stall. While connecting or in the TLS handshake the transport cannot abort yet, so the app stops waiting and the abandoned attempt ends when the connection opens or the operating system gives up. A peer that drips bytes before each deadline is not cut, downloads remain capped at 16 MiB, and recovery takes up to 60 seconds plus the 30 second wait.

## Mac Hub first pass (#1824)

Hub uses its existing account and household session. Share Home enumeration, filename and size exclusions and BLAKE3 verification with Linux through stube_core. A member must confirm a new folder in sandbox Documents. Store one binding per server, account and household in private sandbox preferences, outside the editable folder. Check the directory identity before use. Publish without replacing a destination. Existing different bytes stay local. Stopping forgets only the binding. Finder is for opening the retained documents. No new entitlements, automatic uploads, browser handoff or background service.

The existing Files report operation receives a bounded state and folder UUID only. A report failure cannot undo an offline copy. No new REST, MCP, events, database or SDK contract changes. The report remains visible via GET, files_sync_report, web and embedded Files. Upload, automatic reconciliation, remote control and physical evidence remain open under #1824.
