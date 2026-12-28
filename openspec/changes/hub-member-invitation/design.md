## Context

The identity endpoint checks manage_members and stores a sealed idempotent response. Its generated method has neither a request body nor a return type for this operation.

## Goals / Non-Goals

Create one seven-day link with the member role and share it deliberately. List pending invitations and revoke them. Leave guest, owner and admin grants and acceptance outside this screen.

## Decisions

Gate the control on the current household role and rely on the server for authorization. Use StubeClient under AccountSessionAuthHandler. Bind one random key to the confirmed attempt including retries after an uncertain reply. Stop after 23 hours to leave a margin before gateway replay records expire at 24 hours. Only accept the expected role, use limit and a same-origin invitation URL. Keep the link in memory until dismissed or the route ends. Reuse the system share button with a non-secret widget key. No schema, events, disk writes or module contract change.

Managers see the server's pending list, without links. Revoking asks for confirmation on the row. The server also answers 204 for a used or revoked invitation, so Hub reads the list again just before deleting and never reports a vanished invitation as revoked. A use between that read and the delete still goes unnoticed. Rollback is the previous Hub build.

## Risks / Trade-offs

Anyone with the link can use it once. Warn before creation. Require a separate tap to share. Dismissing a link leaves it valid until use, revocation or expiry.

## Device verification

Use a synthetic household and two test accounts. On an owner or admin phone, open Settings → Household members. Cancel an invitation before creating one. Confirm a fresh one and use the system share sheet with a controlled recipient. Check that the recipient joins as a member, a second use fails and Reload shows the new member. A regular member must have no invite action. Repeat with a web-created invitation and check Hub's roster. Keep the link out of screenshots and reports. The widget tests substitute the platform channel and server, so live delivery and acceptance remain separate checks.
