# Proposal

## Why

A member can write a note in Files, save it and get earlier versions back. Using notes every day is still hard. A note opens as source text with its signs in it, editing starts from the folder and not from the note, notes are scattered over folders, a new one needs a folder and a name first, and unsaved text is lost when the window closes. A person who keeps shopping lists, recipes and travel plans elsewhere cannot stop using the other service ([#1827](https://github.com/cedricziel/stube/issues/1827)).

## What Changes

Who benefits: every household member with notes. The smallest usable outcome is group 1: open a note and read it formatted, in the browser and in Hub. The proof at the end is one household member who moves a folder of Markdown notes in, finds one, ticks an item on a phone, shares it with another member and takes the folder out again as plain files.

- Read a note with headings, lists, checkboxes, tables and links. Nothing in it can run.
- Read and write a note as one page: it looks finished while a person writes, and the Markdown signs show only at the cursor.
- Edit and share from the note itself, also when somebody shared only that note.
- Tick a checkbox while reading.
- Leaving a note saves it.
- A menu on `/` and a small bar on a selection, for those who do not know the signs.
- A tested way in and out as Markdown files.

Notes stay ordinary Markdown files in Files. There is no new store and no new format.

The list of notes, the new note in one step, the entry in Hub, pictures and links between notes moved to the change `notes-app` on 29 December 2026. That change gives Notes an app of its own with notebooks.

### What exists and what is missing

| Need | Today | Missing |
| --- | --- | --- |
| Find all notes | Folder by folder; search finds the words in notes | notebooks, in `notes-app` |
| Make one | **New note** in an open folder, name first | one step, in `notes-app` |
| Read it | source text | formatted (1), pictures beside it in `notes-app` |
| Edit | source text, saved in place, both texts kept on a conflict | from the note (2), one page to write in (10) |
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
| Create | `POST /api/files/v1/files` | `files_write` |
| Read, edit, tick | `GET` and `PUT /api/files/v1/files/{id}/content` | `files_read`, `files_replace` |
| Share | the core sharing routes | `core_share`, `core_update_share`, `core_unshare` |

The format is Markdown as registered in RFC 7763, read as CommonMark with tables, checkboxes and strikethrough. No RFC defines those three.

All of it belongs to the Files module and Hub. The core does not change.

## Non-goals

- A separate store for notes.
- Writing together at the same time, and comments.
- An editor with a format of its own. The note stays the Markdown it is (design D6).
- Moving parts of a note by dragging.
- Reading an unopened note without a connection.
- Reminders. Tags and links in double square brackets belong to `notes-app`.
- Writing in a note as a guest, and ticking its checkboxes. The share page only shows it.
- Reading another service's own format. Only its Markdown export is supported.

## Capabilities

### New Capabilities

- `files-notes`: read, find, write, share and move Markdown notes in Files and in Hub.

### Modified Capabilities

None archived. Group 6 amends the open change `files-note-save-in-place`, whose rule is that nothing is sent until the member asks. Group 1 amends the viewer's rule in `files`.

## Impact

Files web. New web dependencies: `mdast-util-from-markdown`, `mdast-util-gfm` and `micromark-extension-gfm`, CodeMirror 6 (`@codemirror/*`) and its parser (`@lezer/*`), all MIT. No migration.
