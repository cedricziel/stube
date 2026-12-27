## Why

A member who picks photos inside an album on the web can only remove them. To add a few of them to another album, or to download them, they must find the same photos again in the Library, and they cannot pick another member's photos at all.

## What Changes

- The album's selection bar offers **Add to album** and **Download** beside **Remove from album**, with the Library's picker, ZIP download and limits.
- Every photo of the album can be picked where the member may add or download. An action that does not apply to the choice is disabled and says why.
- After a partly failed add, from an album or from the Library, the photos that failed stay picked.
- The results of removing, favouriting and archiving picked photos are shown, not only spoken.
- Link visitors get nothing new. No new route, setting or migration.

## Capabilities

### New Capabilities

- `photos-album-selection`: what a member can do with photos picked inside an album on the web.

### Modified Capabilities

None.

## Impact

Photos web only (`server/crates/stube-photos/web`). It uses `POST /api/photos/v1/albums/{id}/assets` and `POST /api/photos/v1/downloads` as they are.
