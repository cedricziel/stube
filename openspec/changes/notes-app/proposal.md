# Proposal

## Why

A person who keeps a personal collection of linked notes has no place for it in Stube ([#2477](https://github.com/cedricziel/stube/issues/2477)). Notes are single Markdown files inside Files: nothing on the desktop or in Hub is called Notes, there is no collection to open, a new note needs a folder and a name first, and a link such as `[[Packing list]]` stays plain text.

## What Changes

Who benefits: every household member who writes notes. The smallest usable outcome is group 2 and 3: an icon called Notes that opens a private notebook, with its folders beside the note, a new note in one step and any note a few keys away. The proof at the end is one person who makes a notebook from an existing folder of linked notes, follows links, sees what links to a note, shares one notebook of two with another member, and takes the folder out unchanged.

- **Notes** has its own icon on the web desktop and in Hub.
- **Notebooks.** One private notebook to start with, more on request, and any existing folder can become one. A notebook is shared like any folder.
- **Folders and notes beside the note**, one after the other on a phone. **Open note** finds a note by name.
- **New note** in one step.
- **Links** with `[[name]]`, `[[name#heading]]` and `[[name|text]]`, with suggestions while typing, and **Linked from**.
- **Tags** with `#tag`, pictures with `![[picture.png]]`, and a note for today.
- **Renaming or moving a note** in Notes keeps the links to it working.

Reading and editing Markdown in Files stays. A notebook is an ordinary folder of Markdown files: versions, search, WebDAV, desktop sync, downloads and export work as before, and nothing is converted.

## What this replaces in `notes-daily-use`

Its design D1 (Notes is a view in Files) and its non-goals about tags and links in double square brackets no longer hold. Its groups 3, 4, 7, 8 and 9 move here: 3 and 7 become group 3, 4 becomes group 4, 8 becomes group 9, and 9 becomes groups 5 and 7. Its other groups stay, because they serve notes in both places.

## REST and MCP

All routes are below `/api/files/v1`, all tools have the prefix `files_`, and each pair answers from one service.

| Outcome | REST | MCP |
| --- | --- | --- |
| List my notebooks | `GET /notebooks` | `files_list_notebooks` |
| Make a notebook, new or from a folder | `POST /notebooks` | `files_create_notebook` |
| Take a folder out of Notes; its files stay | `DELETE /notebooks/{id}` | `files_remove_notebook` |
| Folders and notes of a notebook | `GET /notebooks/{id}/notes` | `files_list_notes` |
| What a note links to, and what links to it | `GET /notes/{id}/links` | `files_note_links` |
| Tags of a notebook, and the notes with one | `GET /notebooks/{id}/tags` | `files_list_tags` |
| Rename a note and the links to it | `POST /files/{id}/note-rename` | `files_rename_note` |
| Move a note within its notebook, and undo it, with the links | `POST /files/{id}/note-move` | `files_move_note` |

Reading, writing, versions, search and sharing keep their routes and tools.

The format is Markdown (RFC 7763). No standard defines links in double square brackets or tags, so design D4 fixes the forms that many Markdown editors already read.

## Core or module

Everything belongs to Files, except one addition to the SDK: a module may offer further apps beside its own entry (design D1). It serves a cross-cutting concern, the navigation that the shell and Hub own and no module can extend by itself.

## Non-goals

- A second store for notes, a format of its own, or a second way to write files.
- A map of linked notes and templates. They come later.
- A full offline copy on the phone. `files-offline-notes` still decides what a device may keep.
- Writing together at the same time.
- Links between notebooks.
- Moving whole folders in Notes, and moving a note to another notebook with its links.
- Changing links when a file is renamed or moved in Files, over WebDAV or by desktop sync (design D6).
- Reading or changing the settings folders of other programs.

## Capabilities

### New Capabilities

- `notes-app`: notebooks, linked notes and tags in an app of their own.
- `module-apps`: a module offers more than one app.

### Modified Capabilities

None archived. The open change `notes-daily-use` is amended as described above.

## Impact

`stube-sdk` (one additive field), `stube-web`, the Files crate with two migrations and its web bundle, the shell's icon colour (exists), and Hub's navigation. No new dependency.
