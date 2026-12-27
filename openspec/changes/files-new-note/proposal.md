## Why

A member who wants to write a note must first have a Markdown file on the
device. Let them start one in the open folder.

## What Changes

- Add **New note** beside **New folder** in the Files web module, including
  its Hub host. It asks for a name and opens the existing note editor, blank.
- Module change. No new or changed REST endpoint or MCP tool: the note is
  created by `POST /api/files/v1/files`; MCP `files_write` already creates files.
- Standard: RFC 7763 Markdown over the existing resumable upload.

Who benefits: a member without a Markdown editor. Proof: they create
`Shopping.md` in a folder from a browser or Hub. Physical device evidence
stays tracked in [#1827](https://github.com/cedricziel/stube/issues/1827).

Non-goals: overwriting a note in place, a Notes list, rendered Markdown.

## Capabilities

### Modified Capabilities

- `files-offline-notes`: start a note without a local file.
