# Design

## D1. Notes is a view in Files, with its own entry

Notes is a place in Files at `/files/notes`, listed in its sidebar, with its own tile on Hub's Home. It is not a module.

- A note's bytes belong to Files. A module that owns no data has nothing of its own to authorize, export or purge.
- Modules never call each other and read other modules' content only. A notes module could show notes but could not save them without a second way to write files.
- Sharing, versions, trash, quota, WebDAV and desktop sync work for notes because they are files.

The appendix of `core-foundation` sketches a Notes module with its own table. That sketch only tested the module contract. This decision replaces it, because it would store notes twice or take them out of Files.

A module has one navigation entry. A second one would extend the SDK for a single user, so the web dock keeps one Files icon, and Hub adds its tile itself.

## D2. Reading safely

The text is parsed into a tree, and each kind of node becomes a fixed element of the page. No HTML string is ever built, so there is nothing to sanitize and no way for a note to add an element, style or handler.

- HTML in a note is shown as typed.
- Links work for `https`, `http`, `mailto` and `tel`. Another scheme is shown as text. A link opens outside the note without passing on where it came from.
- A picture from the internet is not loaded, because loading it would tell a stranger when the note is read. It is shown as a link.
- A block of properties at the top, as other services export it, is shown as plain text and never read.
- The limit stays 1 MiB. Nesting deeper than 100 levels or more than 20,000 parts is shown as source text.
- The parser runs in a worker and is stopped after five seconds, and the source is shown instead. Measured on 28 December 2026, 16 KiB of `*_` take it about two seconds and longer notes much more, which would hold up the whole window.
- A link says where it leads behind its words, unless the words are that address. An address with a name or password in it is shown as typed. A mail link names one person and carries no text.
- No part of a note is a control, a dialog or a layer above the page. The parts have no fill, shadow or position of their own, and the note is drawn inside its own box.

**Source** switches to the text as typed. The parser is loaded only when a note is opened. It adds 114 KB to the bundle, in a file of its own. A library that produces HTML with a second one that cleans it was rejected: safety would then depend on the cleaner's list.

The share page keeps its plain text.

## D3. The list uses search

The search index already holds each note's words, checks `view` on each result and answers without words in order of change. A note's search document gets the extra `media` value `text/markdown` when it is a managed file named `.md` or `.markdown`, the rule that decides which files keep every version. `media=text` still finds it.

The document version of Files rises by one, so the core rebuilds each household's Files documents once, by itself, while search keeps answering. If another change raises it in the meantime, take the next number. The document search thread changes the same file, so whoever lands second rebases.

A new or changed note reaches the list after the index job, usually seconds later. The window that made the change shows it at once. A new list route with its own query was rejected: it would be a second place that decides what a person may see.

Files on mounted disks cannot be read yet and are not in the list. A folder of program code brings its `README.md` files along; they sink down the list because it is ordered by change.

## D4. A new note in one step

**New note** in Notes opens an empty editor with a line that says where the note goes: **Notes** in the person's Home, private, with a button to choose another folder. The folder is created with the first note. In an open folder, **New note** uses that folder, as today.

The name comes from the first line with text: signs of Markdown and characters a file name cannot hold are removed, and it is cut to 80 characters. An empty first line gives `Note 2026-12-28`. A taken name gets a number, as today. The name does not follow later edits, because links and other apps use it.

## D5. Ticking a checkbox

The parser knows where each checkbox stands in the source. A tick changes the one character between the brackets and saves in place with the version that was read. Line endings and every other byte stay.

On `412` Files reads the note again. If the same line is still there exactly once, it ticks it there and saves; otherwise it shows the new text and says that the note changed. A tick never makes a separate file. A refusal takes the tick back and says why. Ticks made quickly are saved one after another, so the last state wins.

Each save is a version of the note. Ticks within two seconds are saved together.

## D6. Help with writing, not a second format

The editor keeps the source and adds buttons for a heading, a list, a checkbox, bold text and a link, **Read** to see the result, and the next list sign on Enter. That is cheap and never changes a line the person did not touch.

An editor that hides the source was rejected. It rewrites the whole file in its own style, which hides the real change from other household members and from other apps that use the same files.

## D7. Leaving saves

Unsaved text is lost today when the Files window closes or a phone stops the app. With group 6, closing the editor or leaving the app saves a changed note in place, and creates a new note that has text. The rules of **Save note** stay: another person's change is never overwritten. An empty new note leaves nothing behind.

It saves when leaving and not while typing, so an evening of writing makes a few versions instead of hundreds. Versions count toward storage.

A phone may stop the app before the save ends. The text is then still lost unless a locked copy exists; saving earlier by hand stays possible. A failed save keeps the draft as today.

This was approved on 28 December 2026. The rest of the change does not depend on it.

## D8. What works offline

| Without a connection | Works |
| --- | --- |
| Read and edit a note whose window is already open | yes |
| Keep the text while the window stays open | yes |
| Save, tick, create, share, list or search | no; Files says so, keeps the text and lets the person try again |
| Read a note not opened before, or the list | no |
| Close Files and come back to the text | only with a locked copy made before (**Keep on device**), one for each folder |
| Read and edit all notes of a folder | yes, on a computer with desktop sync, or from a downloaded ZIP |

This change adds no storage of readable notes on a device. `files-offline-notes` forbids it for good reasons, and lifting that needs a design of its own.

## D9. Pictures and links beside a note

A relative address is looked up in the folder of the note, one name at a time, through the listing routes the person can use already. Up to eight levels are followed, and never above what the person can see. A picture is shown through the viewer's own rules for pictures, up to 50 in one note, and loads when it comes into view. A name that is not found, or not visible, shows its description. The answer is the same for both.

A link to another note opens it in Files. HEIC pictures appear once `files-open-known-types` group 1 is in.

## D10. Notes shared on their own

A person who may edit a single note, but cannot see its folder, cannot edit it today. Group 2 offers **Edit note** there. When someone else changed the note, no separate file can be put beside it, so Files keeps the draft and offers to save a copy in the person's own **Notes** folder. The same holds when the person sees the folder but may not add files to it.

The page asks the core what the person may do, and shows no button when that question fails. The editor there has no list of uploads, so it saves a copy itself and says where it is.

## Data, events and portability

No table, migration or event is added. Notes stay `.md` files on every path out: Download, ZIP, WebDAV, desktop sync and the household export. Going back means starting the previous image. Its search does not know the value `text/markdown`, ignores it in the stored documents, and `media=text` works as before.

No SDK or contract changes.

## Work next door

- `files-open-known-types` also changes `Viewer.svelte`. Whichever lands second rebases.
- #2445 and #2449 are merged. This change does not touch the share page or streaming.

## Risks

- A note open in the viewer can be out of date. The viewer follows changes of its folder where it can see it and reads again before a tick.
