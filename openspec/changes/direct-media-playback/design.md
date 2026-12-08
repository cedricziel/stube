## Context

Files owns original-file access. Photos and Music can authorize access through their own objects. Carry the original access context through each read so opening a shared album does not confer general Files access.

## Goals / Non-Goals

Open supported images, audio and video before indexing. Support local playback when no receiver is reachable. Library indexing and codec conversion are outside this change.

## Decisions

1. Give the web viewer an additive host-provided same-origin media URL for authorized Files content. Native media elements request bytes with session cookies and Range. Keep the existing safe image allowlist, image size limit and download fallback. Preserve narrower link-mode authority. Do not remove the media limit until the streaming path replaces Blob buffering.
2. Keep device selection in platform adapters. Use the system AirPlay picker on supported Apple clients and the Google Cast sender on supported clients. Expose controls only when available. Resolve the advertised Stube origin from the receiver network; localhost and browser-only URLs cannot be handed off.
3. For receivers that cannot reuse local credentials, issue an opaque random bearer token scoped to one household, principal, object, access context, and read method. Store only its digest and expiry in a new core.media_grants table. Recheck access on GET, HEAD and range requests; revoke on stop and expire abandoned sessions. Redact tokens from logs, traces and analytics. Never forward a user cookie or API credential. Route through existing object/content services. No module-to-module calls or new module trait methods.
The authenticated sender obtains the receive URL through REST. Register a documented MCP parity exemption for issuance, following share-link minting. Exclude the bearer and receive URL from every MCP tool result and resource. Revocation uses the non-secret grant ID and checks ownership.

4. Add the table via a forward migration. Deploy grant readers before sender controls. Roll back by disabling senders, revoking outstanding grants and removing the table after old readers retire. Grant rows are ephemeral; original formats and on-disk files stay unchanged. No new domain events.

## Risks / Trade-offs

Receiver codec support and reachability vary. Test actual devices and record the supported client/receiver combinations separately from simulator or mocked tests. Report connection failures and allow resuming locally.
