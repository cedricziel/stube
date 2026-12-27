# Design

## Context

Identity GET /api/v1/me/sessions lists account grants and browser sessions. DELETE /api/v1/me/sessions/{id} is first-party only. A grant can switch households. Mac Hub scopes its local binding to account and household, so losing a grant does not forget a pairing. Files sync_report.rs keys observations by household, folder and account. Neither record can safely identify a Mac binding.

## Goals / Non-Goals

Control one reported pairing while retaining edits. Leave all authentication, session revocation, Files permissions and the aggregate report intact. A member concerned about a lost Mac can separately end the relevant sign-in in Sessions and devices. Never guess a grant from its client or time or offer session deletion to MCP.

## Decisions

- Add one schema-only Files migration for m_files.sync_pairings keyed by household_id, folder_id, account_id and pairing_id with forced RLS, folder cascade as in 0012, constrained state and server received_at. No CloudEvents, SDK changes or change to portable documents. Roll back by disabling contact and transfer first, retaining rows until pending requests are reconciled, then dropping the table. Older Hub versions cannot enforce stops.
- Persist a fresh random UUIDv7 per explicit pairing in private Hub metadata bound to the exact local binding. Never send the native identity, path, bookmark, account key, machine name or free text. Display a suffix from the random part, expanding collisions to the full ID. The ID is neither a credential nor proof of a physical device.
- Reuse the live managed Home ownership, membership and view checks in sync_report.rs and require edit for writes. Separate the user-only observation check from stop so approved owner-delegated MCP can stop with Files write scope. Keep existing report writes user-only. Use global folder IDs in MCP, local folder UUIDs in REST and the opaque pairing UUID within that folder. Apply the same service checks before replay. Follow versions.rs for destructive tool approval and transactional replay, and ReplayAuthorized for keyed REST mutations.
- GET returns no-store items with pairing_id, received_at (RFC 3339), stale (age ≥ two minutes) and state. POST stop takes no selection beyond the path and returns 200 with the resulting state, moving reported to stop_requested only. Serialize updates on that row. A stopped row stays stopped. Re-read after mutation and on refresh. Age the displayed time even while the screen stays open.
- POST contact accepts only a fixed kind (register, check or stopped), returns 204 and advances contact time once per distinct observation. Only register creates a reported row. Unknown check or stopped gets the same 404 as an unknown stop. Late register or check never reverses stop_requested or stopped. Local Stop can report stopped directly. Document a ParityExemption for this user-only bearer sync protocol as with client observations. Agents cannot register or acknowledge. No device attestation is implied.
- Register once before first transfer, including when upgrading an existing binding. Persist registration intent before sending and retry the same ID and key on uncertain delivery. Never recreate a missing registration automatically after success. Contact on each pass, then require a fresh no-store GET matching reported before each file request including upload chunks and publication. Never treat a replayed contact as permission. Serialize with MacFolder's manual and automatic checks, cancel queued work on stop and discard late results after a binding change. Keep existing destination, authorization and local consent checks.
- Persist stop intent before recovery. Reuse local Stop's unsent-copy recovery, native detach and journal cleanup. Keep sufficient private metadata to retry acknowledgement after restart under the same account and household, independently of a new pairing. Failure to save a draft blocks transfer and detach until recovered. Preserve Finder documents and conflict copies. No poller while closed.

## Risks / Trade-offs

A request can race a transfer after its check. Updated Hub stops at its next check. General Files requests still work with valid credentials. A missing server feature blocks controlled sync and requires an update, with local files and local Stop still available. A Mac that never reconnects may remain pending indefinitely. Report times describe contact only.
