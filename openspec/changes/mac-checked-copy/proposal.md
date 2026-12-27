# Proposal

## Why

Hub members on Mac can save a ZIP but cannot tell whether the saved originals match Files. A member should be able to disconnect and open two independent checked copies of a Home folder.

## What Changes

Offer a one-time recursive export from Hub Settings for managed folders directly under Home. Warn about hidden items and identify incomplete copies.

## Capabilities

### New Capabilities

- `mac-checked-copy` adds a local destination to the Files workflow in [#1834](https://github.com/cedricziel/stube/issues/1834).

## Impact

Client only. Reuse authorized Files spaces, children and content GETs. No REST or MCP changes. Web keeps Details → Export folder. Local file selection uses AppKit because no network standard governs it. Exclude sync, ZIP changes and Nextcloud compatibility.
