# Directions without reception

## Why

A family needs the last turn to a cabin and a map after mobile coverage ends
([#1612](https://github.com/cedricziel/stube/issues/1612)). A signed-in member
can upload Markdown to Files, but folder download lives in the share-link view.
After an offline edit, the upload panel repeats the local name even when Files
saved the edit under another name.

## What Changes

- Offer Download ZIP from signed-in Files details on browsers without a directory picker. Extract the ZIP and open
  the note and map on a phone without contacting Stube.
- Upload the edited note on reconnect. Show the saved name so the family can
  find both the other person's directions and the returned edit.
- Document and test that round trip with plain UTF-8 Markdown (RFC 7763),
  relative attachment paths and ZIP (PKWARE APPNOTE).

## Capabilities

### New Capabilities

- `files-offline-notes` covers taking a shared note out and returning an edit.

## Impact

Files web UI and guidance only in production. No core, REST, MCP, SDK or
compatibility changes. A local text editor handles editing. Automatic sync,
rich text, in-browser offline storage and automatic merging are out of scope.
