## Why

A member looks for a picture by what it shows and by the day. The web timeline cuts every photo to a square and names only months, and it does not show which items are videos or favourites.

## What Changes

- A wide window lays photos out in rows of about 176 px, each in its own proportions; a narrow one keeps squares.
- Each day has its own heading, which stays in view while its photos scroll.
- A video shows a play mark and its length, a favourite a heart, and a chosen photo a frame and a check.

## Capabilities

### New Capabilities

- `photos-web-grid`: how the Photos web timeline lays out and marks its items.

### Modified Capabilities

None.

## Impact

`server/crates/stube-photos/web` only. No server route, setting or migration.
