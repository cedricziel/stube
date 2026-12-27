# Leave an album shared with the whole household

## Why

A member who gets an album through "Everyone in the household" cannot get rid of it. "Leave album" there only says so.

The proof: a member leaves such an album in the web app. It is gone from their lists, search and every read, and everyone else sees it as before.

## How leaving works today

- Leaving is the recipient deleting their own share (`DELETE /api/v1/shares/{id}`), which the core allows only for a share that names their account. The web app does that in `leave.ts`.
- A household share is one grant for the whole household. The core has no way to hold one member out of it, and the permission engine has no deny rule.
- If a named share and the household share both reach a member, leaving changes nothing today.
- Rows the leaver added are kept, and **others stop seeing those photos** until the album is shared with the leaver again. The dialog says so.
- A shared photo is never in the recipient's timeline ("All photos"), search or lookup. An album is found by its title and in "Shared with me".
- A left-behind album (its owner left the household) keeps its household share, and nobody can share it again.

## What Changes

- The core can record that a member left a household share of an object whose type allows it. That share then grants this member nothing, in every check, list, search and share listing.
- `photos/album` allows it. "Leave album" removes the member's named shares and leaves the household share.
- The record belongs to the share. A share by name still grants access. Stopping the household share drops the record, so a new one shows the album again. Changing the role of a share keeps it.
- The member's added photos behave as after leaving a named share.

Needs:

- A **migration**: one new core table, `core.share_declines` (share id with cascade delete, account id), under forced RLS. No existing row is rewritten or deleted. Rollback: drop the table.
- A **new route**: `POST /api/v1/shares/{id}/leave`, answering 204. `DELETE` is not reused, because from someone holding `share` it stops the share for everyone.
- An additive `stube-sdk` change (module contract 1.23): an object type opts in.
- No MCP tool, as for the rest of album sharing.

This is core work rather than a filter in Photos because album access is judged by the core engine: Photos reads, asset reads, core search, resolve and share listings. A filter would have to be repeated in each. Files folders shared with the household could opt in later; this change does not.

## Impact

`stube-authz`, `stube-db` (migration), `stube-sdk`, `stube-photos` and its web UI, OpenAPI and the Dart client. The phone app is later work.

## Out of scope

Leaving a Files share, a list of albums one has left, undoing a leave by oneself, and the phone app.

## Questions before building

1. **Added photos.** The request says they "stay, exactly as when leaving a personally shared album". Today those two differ: after leaving a named share the rows are kept but others no longer see the photos. The spec follows today's behaviour. Should they instead stay visible to others? That would change named leaving too.
2. **"All photos".** It never holds photos from a shared album, so there is nothing to remove there. The spec says only that it is unaffected. Is there another view you meant?
3. **Left-behind albums.** Nobody can share one again, so leaving it cannot be undone. The spec allows it and the dialog says so. Should it be refused instead?
4. **What the owner sees.** The share screen keeps saying "Everyone in the household" and nobody is told who left, so the owner learns it only by being told. The spec keeps that. Should the share screen name those who left?
5. **Leaving the household and coming back.** The spec forgets the record, so the album shows again, as for any new member. Is that right?
