# Design

## D1. Notes has its own app

Replaced on 29 December 2026 by design D1 of the change `notes-app`: Notes is a second app of the Files module, with notebooks. The reasons against a module with its own store stay valid there. This change keeps what serves a note in both places: reading, editing, sharing, ticking and saving on leaving.

## D2. Reading safely

The text is parsed into a tree, and each kind of node becomes a fixed element of the page. No HTML string is ever built, so there is nothing to sanitize and no way for a note to add an element, style or handler.

- HTML in a note is shown as typed.
- Links work for `https`, `http`, `mailto` and `tel`. Another scheme is shown as text. A link opens outside the note without passing on where it came from.
- A picture from the internet is not loaded, because loading it would tell a stranger when the note is read. It is shown as a link.
- A block of properties at the top, as other services export it, is shown as plain text and never read.
- The limit stays 1 MiB. Nesting deeper than 100 levels or more than 20,000 parts is shown as source text.
- The parser runs in a worker and is stopped after five seconds, and the source is shown instead. Measured on 28 December 2026, 16 KiB of `*_` take it about two seconds and longer notes much more, which would hold up the whole window.
- A note is shown as source without parsing when a line opens more than 100 quotes and lists or the note has more than 40,000 characters that open or close a part. The parser needs seconds for such a note, and most end over a limit.
- The page stays usable while a large note appears. Source is laid out only near the window, in pieces of 200 lines, and formatted lists, tables and paragraphs are drawn 200 at a time.
- A link says where it leads behind its words, unless the words are that address. An address with a name or password in it is shown as typed. A mail link names one person and carries no text.
- No part of a note is a dialog or a layer above the page, and none is a control except the checkboxes of a person who may edit the note (D5). The parts have no fill, shadow or position of their own, and the note is drawn inside its own box.

For a person who may write in the note, D6 replaces this view.

**Source** switches to the text as typed. The parser is loaded only when a note is opened. It adds 114 KB to the bundle, in a file of its own. A library that produces HTML with a second one that cleans it was rejected: safety would then depend on the cleaner's list.

The share page keeps its plain text.

## D3 and D4. The list and the new note

Moved to `notes-app` (designs D3 and D7). The list of a notebook replaces the list from search, so the search value `text/markdown` is not added.

## D5. Ticking a checkbox

The parser knows where each checkbox stands in the source. A tick changes the one character between the brackets and saves in place with the version that was read. Line endings and every other byte stay.

The box is the shared `Checkbox`, named after the words of its item. Its place comes from the parser, so a sign in a code block is none. A guest and a member who may only view see whether it is done.

On `412` Files reads the note again. If the same line stood there exactly once in the text that was read and still does, it ticks it there and saves; otherwise it shows the new text and says that the note changed. A tick never makes a separate file. A refusal takes the tick back and says why. Ticks made quickly are saved one after another, so the last state wins. When the answer to a save is lost, Files sends it once more with the same `Idempotency-Key`.

Each save is a version of the note. Ticks within two seconds are saved together, and at once when the person leaves the note, starts to edit it, downloads it or switches to another app.

## D6. One page to read and write

Changed on 29 December 2026. The user asked for a note that is one calm page, with the Markdown and the finished text blended. Before, a note was read formatted and edited as source text.

Whoever may change a note can click or tap anywhere in it and write. Headings, bold, lists, checkboxes, links and code look finished while they write. The signs show only where the cursor or the selection is: in that part of a line, or in the whole line for a heading. In Notes there is no Edit, no Read and no Save. **Show Markdown** shows the source of the whole note.

**The text stays the only truth.** The editor is CodeMirror 6 with decorations. It holds the Markdown itself and only draws it differently, so text nobody touched keeps every byte. An editor with a document model of its own stays rejected: it rewrites the whole file in its own style, which hides the real change from other household members and from other apps that use the same files.

- The editor knows one kind of line end. A note with mixed ones keeps each of them, also after an undo, and a new line ends like most of the others. A byte order mark stays.
- D2 holds while writing: no HTML is built, HTML shows as typed, and no address in a note is loaded.
- While writing, a link shows its address beside the cursor and when the mouse rests on it, not behind its words. When the words name another address than the real one, the real one stands behind them. A click puts the cursor into a link. **Open** beside it, or Ctrl or Cmd with a click, follows it. A link whose words name another address follows only after **Open** has shown the real one.
- The parser runs in the page, in short steps. A paragraph with more than 1,000 signs is shown as typed, because the parser would hold the page up for it. Measured on 29 December 2026 with 26 hostile notes of up to 1 MB, the longest step takes about 0.4 seconds.
- A key press in a note of 200 KB is drawn in the next frame.
- A table stays a table while someone writes in it. Its signs never show; Tab goes to the next cell and Enter to the row below, and both add a row at the end. A picture of the notebook shows its source above it while the cursor is in it. A picture from the internet is a link.
- `/` at the beginning of a word offers a heading, a list, a checkbox, a table, a quote, code, a picture, a link to a note and the date of today. A bar for bold, italic and links stands over a selection. On a touch screen the bar stays at the bottom of the page while someone writes. On a phone held sideways the keyboard leaves room for a few lines only, so the header, that bar and the title bar of the window in the shell give theirs to the text until the keyboard goes. The list that `/` opens takes the room that is free above or below the line and scrolls; with room for fewer than two entries it does not open, and Enter begins a new line. What was not saved still shows above the text.
- On a touch screen each checkbox line is as high as a finger, so the areas of two boxes never overlap. No words lie in the area of a box.

**One title.** Agreed with pictures on 29 December 2026. The first heading, when the note begins with it, is the title of the page. The header shows the folders and the file name, and the title once it is scrolled away. The file name never changes by itself: when it differs from the title, **More** offers **Name the file "…"**, which is the present rename. A note without a first heading shows its file name above the text. That line is not a part of the text, and pressing it opens the rename. While the cursor is in the note, the room of that line stays when a heading takes its place, so nothing moves under the cursor. In a note whose first line gave the file its name, that line is the title.

**Files** shows the same page for a Markdown file, under its own line with the name, **Source**, **Share** and **Download**. There is no **Edit note** there. It knows no other notes, so it offers none after `[[` and has no **Rename** of its own. The formatted note shows until the editor is loaded, and stays if the editor cannot be loaded; its boxes can be ticked meanwhile. **Edit note** in the list of files keeps the dialog with **Save note**, copies on the device and uploads, because that one works without a connection.

People who may only read keep the formatted note of D2, where a click follows a link. They do not load the editor.

The rules of D5 stay for a tick. Moving parts of a note by dragging comes later.

## D7. Leaving saves

Unsaved text is lost today when the Files window closes or a phone stops the app. Group 6 saves a changed note in place when its editor closes, when its page, preview or window goes, and when the app goes to the background. A new note that has text is created in the same way once it can be started in one step. The rules of **Save note** stay: another person's change is never overwritten. An empty new note leaves nothing behind.

The dialog that the list of files opens saves when leaving and not while typing. The page of a Markdown file saves while writing, as Notes does. Versions count toward storage.

**Saving while writing.** Changed on 29 December 2026, by the decision of the user that every save stays a version for ever. Notes, and the page of a Markdown file in Files, also save five seconds after the last key, and after 30 seconds at the latest while somebody writes without a pause. One save of a note runs at a time, for the version that was read, so the rules of a conflict stay as they are. Text that is back as it was makes no version.

- The header says **Saving…**, **Saved** or **Not saved: no connection**. A screen reader is told only about a save the person asked for, a failure, and that saving works again.
- A save without an answer is sent again after 5, 10, 20 and then every 30 seconds, with the next pause in typing, and when the browser is online again. It keeps its `Idempotency-Key`, so a lost answer makes no second file. A refusal is said once and is not repeated by itself. Only a lack of space can end without the person doing anything to the note, so that save is tried again like one without an answer, and **Save note** tries it at once.
- A new note has no file while the cursor is in its first line, because that line gives the name. No "Untitled" file appears.
- A save while writing does not read the notebook again. The look every 30 seconds does.
- Text from another device replaces only what differs. The cursor stays in its words, and undo takes back only what was typed here.
- Text taken back while a plain save is on its way ends as taken back. Changes others made stay. No separate note is made for it. The saves already made stay as versions. A refused undo while Notes stays open, also after switching notes, says so once, drops its draft and its copy on the device, and shows the file as it is. A reload does not send it again. When the refusal comes as the window closes, whether or not the note is still open, the undo is kept and the first close is blocked. Notes says that a note could not be saved. The page does not try the undo again by itself, also not when the page is hidden. Leaving for another note tries once more. The person can choose Save note or type more. Closing again leaves without another try, but the text stays on the device for the next open, or for rescue if the note is gone or cannot be read. Only when the browser has no storage is the text lost. If the note is reopened while the refusal remains, the page tries once more, names the reason once, drops the undo and its copy on the device, and a later reload does not send it again.
- Text taken back after an unanswered save is sent after that save, which is tried again first with its own key, so one that never arrived can add two versions. An undo without an answer or space is tried again by itself. A definitive refusal of the replay retires that lost attempt before the undo is kept or dropped; the refused attempt itself is never retried. If the first save reached the file and Notes could not confirm it because the read failed or another edit intervened, the withdrawn words already in the file may remain or be joined into a later save like another writer's change. An uncertain answer keeps the replay for retry. If the replay is refused, the page reads once for the exact old bytes and version; only then is that version the base for the kept undo. If the read fails or the note moved on, no unseen version is adopted and an equal-base undo is not reported as saved. A copy already made before the undo remains. A retained close undo stays on the device even when its text equals the base, without the retired attempt.

**The pause.** Measured on 29 December 2026. The typing is simulated: three people from fluent to halting, 20 hours each. The bytes, times and queries come from 1,100 real saves on a throwaway server on a busy host.

| An hour of writing | 2 seconds | 5 seconds |
| --- | --- | --- |
| Versions | 169 to 206 | 114 to 117 |
| Counted storage, note of 5 KB | 1.5 to 1.8 MB | 0.8 to 1.2 MB |
| Counted storage, note of 100 KB | 17 to 21 MB | 12 MB |
| Counted storage, note of 200 KB | 34 to 41 MB | 23 to 24 MB |

Five seconds makes a third to almost a half fewer versions. Leaving a note, switching away and Ctrl or Cmd with S save at once, so nobody waits for the pause. Most saves then come from the limit of 30 seconds, so a longer pause gains little. One save took 0.23 seconds in the middle. A version of a small note takes about 34 KB on the disk of that host and 4 to 15 KB in the database, whatever its size. The first page of the history took 23 ms with 1,000 versions of a note, 42 ms with 11,000 and 60 ms with 51,000, so nothing changes there. Versions of large notes could be stored smaller later; none is dropped.

**Two people in one note.** When a save finds a newer version, Notes compares both texts with the one they began as, line by line. Changes with at least one unchanged line between them are joined and saved over the newest version, up to three times when it moves again. A table, a code block, a block of HTML and the properties at the top count as one piece each, also one that a change begins. Everything else keeps both texts as before: one separate note, in which the person goes on. When the beginning is not known, or a text is over the limit, both are kept too. The editor takes only what differs, so the cursor, the selection and the undo of the person stay. The versions of both people stay as they saved them.

**Sittings.** Every save stays a version for ever, by the decision of the user. The page groups them; the server sends the single saves as before, so nothing is counted twice and other clients see no change. Files reads pages of 200 until the newest sitting is whole. A later one that goes on in the next page is left out until **Show more versions** reads it. A sitting with more than 1,000 saves shows only when it ended. The list also answers `current`: the time, size and person of the present text. Without it the newest sitting would end one save early and restore another text than its last.

A phone may stop the app before the save ends. Until `files-notes-keep-unsaved` is built, the text is then lost unless a locked copy exists. That change keeps unsaved text on the device. A failed save keeps the draft as today.

The page stays until the save is answered. When it was refused, or takes longer than a second, Files asks: **Keep editing** returns to the text, **Leave without saving** gives it up. An emptied note is not saved, as with **Save note**, and asks as well. Closing the window uses the host's existing close guard. Hub closes by itself after five seconds without an answer, so Files says "stay" after four and closes the window later if the person chooses that. Reloading a browser tab cannot wait for a save, so the browser asks.

This was approved on 28 December 2026. The rest of the change does not depend on it.

## D8. What works offline

| Without a connection | Works |
| --- | --- |
| Read and edit a note whose window is already open | yes |
| Keep the text while the window stays open | yes |
| Save, tick, create, share or search | no; Files says so, keeps the text and lets the person try again |
| Read a note not opened before | no |
| Close Files and come back to the text | only with a locked copy made before (**Keep on device**), one for each folder |
| Read and edit all notes of a folder | yes, on a computer with desktop sync, or from a downloaded ZIP |

This change adds no storage of readable notes on a device. `files-offline-notes` forbids it for good reasons, and lifting that needs a design of its own.

## D9. Pictures and links beside a note

Moved to `notes-app` (design D4).

## D10. Notes shared on their own

A person who may edit a single note, but cannot see its folder, cannot edit it today. The page of the note lets them write there. When someone else changed the same place, no separate file can be put beside it, so Files keeps the text and offers to save a copy in the person's own **Notes** folder. The same holds when the person sees the folder but may not add files to it.

The page asks the core what the person may do, and only shows the note when that question fails.

## Data, events and portability

No table, migration or event is added. Notes stay `.md` files on every path out: Download, ZIP, WebDAV, desktop sync and the household export. Going back means starting the previous image.

No SDK or contract changes.

## Work next door

- `files-open-known-types` also changes `Viewer.svelte`. Whichever lands second rebases.
- #2445 and #2449 are merged. This change does not touch the share page or streaming.

## Risks

- A note open in the viewer can be out of date. It does not follow changes of the note; a tick is saved for the version that was read only, so it finds out then and reads the note again (D5).
