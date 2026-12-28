# Proposal

## Why

A member can write a note in Files, save it and get earlier versions back. Using notes every day is still hard. A note opens as source text with its signs in it, editing starts from the folder and not from the note, notes are scattered over folders, a new one needs a folder and a name first, and unsaved text is lost when the window closes. A person who keeps shopping lists, recipes and travel plans elsewhere cannot stop using the other service ([#1827](https://github.com/cedricziel/stube/issues/1827)).

## What Changes

Who benefits: every household member with notes. The smallest usable outcome is group 1: open a note and read it formatted, in the browser and in Hub. The proof at the end is one household member who moves a folder of Markdown notes in, finds one, ticks an item on a phone, shares it with another member and takes the folder out again as plain files.

- Read a note with headings, lists, checkboxes, tables and links. Nothing in it can run.
- Edit and share from the note itself, also when somebody shared only that note.
- **Notes**, one list of every note a person can open, newest first, in Files and from Hub's Home. Search in it.
- **New note** opens an empty note at once and takes its name from the first line.
- Tick a checkbox while reading.
- Leaving a note saves it.
- See the pictures beside a note, and follow links between notes.
- Buttons for headings, lists, checkboxes, bold text and links.
- A tested way in and out as Markdown files.

Notes stay ordinary Markdown files in Files. There is no new store and no new format.

### What exists and what is missing

| Need | Today | Missing |
| --- | --- | --- |
| Find all notes | Folder by folder; search finds the words in notes | a list of notes (3), search in it (7), an entry in Hub (8) |
| Make one | **New note** in an open folder, name first | one step, from anywhere (4) |
| Read it | source text | formatted (1), pictures beside it (9) |
| Edit | source text, saved in place, both texts kept on a conflict | from the note (2), help with the signs (10) |
| Tick a checkbox | edit the source | a tap (5) |
| Earlier versions | every save is kept, in **Details** | nothing |
| Share with members | **Details → Sharing**, for a file or a folder | from the note (2); editing a note shared on its own (2) |
| Move in | upload of files and folders, dates kept | proof and a guide (11) |
| Take out | Download, folder ZIP, WebDAV, folder export and desktop sync | proof and a guide (11) |
| Offline | an open window keeps its text; a locked copy per folder | saving when leaving (6); see design D8 |

## REST and MCP

No new route and no new tool.

| Outcome | REST | MCP |
| --- | --- | --- |
| List and search notes | `GET /api/files/v1/search?media=text/markdown`, with or without `q` | `core_search` with `type` `files/file` and the `media` filter `text/markdown` |
| Create | `POST /api/files/v1/files` | `files_write` |
| Read, edit, tick | `GET` and `PUT /api/files/v1/files/{id}/content` | `files_read`, `files_replace` |
| Share | the core sharing routes | `core_share`, `core_update_share`, `core_unshare` |

The `media` filter exists. It gains the value `text/markdown` for notes. The format is Markdown as registered in RFC 7763, read as CommonMark with tables, checkboxes and strikethrough. No RFC defines those three.

All of it belongs to the Files module and Hub. The core does not change.

## Non-goals

- A separate notes module or store (design D1).
- Writing together at the same time, and comments.
- An editor that hides the source (design D6).
- Reading the notes list or an unopened note without a connection.
- Tags, reminders and links in double square brackets. They stay visible as typed.
- Formatted notes for guests. The share page keeps showing the source text.
- Reading another service's own format. Only its Markdown export is supported.

## Capabilities

### New Capabilities

- `files-notes`: read, find, write, share and move Markdown notes in Files and in Hub.

### Modified Capabilities

None archived. Group 6 amends the open change `files-note-save-in-place`, whose rule is that nothing is sent until the member asks. Group 1 amends the viewer's rule in `files`.

## Impact

Files web, one value in the Files search documents, Hub's Home page. New web dependencies: `mdast-util-from-markdown`, `mdast-util-gfm` and `micromark-extension-gfm` (all MIT). No migration.
