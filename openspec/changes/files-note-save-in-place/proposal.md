## Why

Every edit of a Markdown note in Files makes another file, such as
`Trip (1).md`. A household ends up unable to tell which note is current
([#1827](https://github.com/cedricziel/stube/issues/1827)).

## What Changes

- **Save note** replaces the content of the note that was opened. It always
  sends the version the text was based on.
- A stale save overwrites nothing: the edit is kept as a separate file and
  Files says so. A save without a known version stays a copy, as today.
- **Save a copy** remains an explicit choice.
- MCP gains `files_replace`, which requires the expected version.
  `files_read` reports the version of the bytes it returns.
- `PUT /api/files/v1/files/{id}/content` reports the new version in `ETag`,
  and identical bytes create no new version.

Who benefits: a household sharing a note, and an assistant acting for one of
its members. Proof: two people edit one note; the first save updates it, the
second keeps both texts.

Non-goals: rendered Markdown, live co-editing, a notes list, encrypted bills,
search, more version history than `files-version-history` keeps.

## Capabilities

### Modified Capabilities

- `files-offline-notes`: save a note in place, keep both versions on conflict,
  and replace a note through MCP.
