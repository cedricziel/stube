# Design

## D1. Notes is a second app of Files

A module has one navigation entry today, so three ways were compared.

| Way | For | Against |
| --- | --- | --- |
| A view inside Files | nothing to build | no icon of its own, which is the request |
| A Notes module | own switch for the household | it owns no data; modules cannot write each other's content, so saving would need a new write contract in the SDK with its own authorization, conflicts, quota and versions; a rename across notes could not share a transaction with the files |
| **Files offers a second app** | one owner, one write path, one access check; a small SDK addition | Notes is on whenever Files is on |

`ClientSurface` gains the field `apps: Vec<AppEntry>`, filled with `ClientSurface::app(entry)`. An `AppEntry` is an id, a name, an icon and the deep-link routes below `/<id>`. A third-party module can use it in the same way.

- The UI manifest lists each app as an entry of `modules` with the app's id, the owner's version, `authorized` from the owner's read scope, the owner's bundle and `app_of: "<owner>"`. The shell opens it like any module: dock, launcher, windows, saved desktops and `/app/notes/…` work without a special case.
- `GET /api/v1/household/modules` publishes `surface.apps`, so Hub learns of it there. A Hub that does not know the field shows Files as before.
- The bundle's `mount` reads `ctx.module.id` to know which app to show. Each app is loaded on demand, so neither makes the other slower to open.
- An app is on exactly when its owner is on. It has no scope, no settings and no data of its own.
- Startup refuses an app id that another app or module uses or that is reserved, an unknown icon, and a route outside `/<id>`.

Module contract: additive, one minor version. In WIT it is a list of a plain record of strings, like the rest of the client surface. The web contract does not change.

## D2. A notebook is a marked folder

`m_files.notebooks` holds `household_id`, `folder_id`, `created_by` and `created_at`, with forced row-level security. A row says that a folder is a notebook, and nothing else. The name, the place and the people are those of the folder.

- `GET /notebooks` answers the marked folders that are not in the trash and that the caller may view. Sharing the folder therefore shares the notebook, and taking access away removes it.
- Making one needs `edit` on an existing folder. A new one is a folder in the caller's Home. The caller must be a member; a view link has no notebooks.
- Removing the mark needs `edit` and leaves every file. Moving the folder keeps it, deleting it for good removes the row.
- A notebook inside a notebook is allowed. A note belongs to the nearest one above it.
- Folders on mounted disks cannot become notebooks yet, because Files cannot write there.
- A person without a notebook of their own gets the folder **Notes** in their Home the first time they open Notes. An existing folder of that name is used. The person can see who has access before writing. The app sends `POST /notebooks` for it with `ensure: true`, which answers the notebook that is already there; `GET /notebooks` never makes anything.

Everyone who may view the folder sees the mark, since it says something about the folder and not about a person.

Rollback: restore the backup made before the update with the previous image. Nothing in the files depends on the table.

## D3. One request for the whole tree

`GET /notebooks/{id}/notes` answers folders and Markdown files as one flat list with `id`, `parent`, `name`, `kind` and `modified_at`, in pages of up to 2,000. The window builds the tree from it, and **Open note** and the suggestions search in it without asking again, so they answer while typing.

- Access is checked once on the notebook, because everything below a folder can be viewed by whoever may view the folder. A test compares the list, and later the tags and links, with what the same person gets for each item alone. Its notebook has a deeper note with a share of its own, a note put in the trash before the notebook was shared, a note below a trashed folder and a nested notebook.
- **Only live items.** `view` stays true for something in the trash, so it is not enough. An item counts only when neither it nor any folder above it is in the trash, the rule of `Chain::is_live`. That holds for every list, count, link, tag, picture and suggestion, and for a rename. A note below a trashed folder has no mark of its own, so the folders above it decide. A notebook in the trash, or inside a trashed folder, is not listed and its address answers `404`.
- Names that start with a dot are left out, with everything below them. Those are the settings folders of other programs. They are never read, listed or changed.
- The answer has an `ETag` for the whole list, whichever page is asked for. The window asks at most every 30 seconds, not while it is hidden and at once when it shows again, with `If-None-Match`, and reads the list again only when it changed. The `/changes` of the space cannot serve here: a person with one shared folder may not read the changes of the Home around it.

## D3a. Searching in the text

**Open note** also searches the text of the notebook, with the search that exists: `GET /search` with the notebook as `folder` and `media=text`. There is one box. The names answer at once from the list of D3. Once typing rests for 250 ms, the notes with the words in their text follow below, under **In the text**, with an excerpt.

- A note that its name found already is not repeated. A match that is not in the list of D3 is left out: a text file that is no note, or something below a name with a dot.
- An answer to earlier words is dropped. When the search fails, the names stay and the box offers to try again.
- The core shows the 200 best matches of a query over everything the person may view, and gives no cursor after them. Files keeps those in the folder and sets `truncated` when it saw 200. There is nothing further to ask for, so the box says that there may be more and to add a word, also when none of the 200 is in this notebook. `media=text` keeps pictures and PDFs out of the 200.
- The 200 are counted after access is checked. So `truncated` says nothing about notes the person may not view.
- A match opens the note at the top: the answer has an excerpt but no place in the text.
- The box is loaded once the notebook shows, not with the start of Files.
- **Known gap.** An assistant can search only the whole household, not one notebook. The search of the core over MCP takes no folder.

## D4. Links and tags

The forms, everywhere outside code:

| Written | Meaning |
| --- | --- |
| `[[Packing list]]` | the note with this name |
| `[[Trips/Packing list]]` | the same, with the end of its path |
| `[[Packing list#Shoes]]` | a heading in it |
| `[[Packing list\|what to pack]]` | shown with other words |
| `![[map.png]]` | the picture with this name |
| `#garden`, `#house/roof` | a tag: letters, digits, `-`, `_` and `/`, not only digits, after a space or at the start of a line |

- A name is compared as Files compares names: without regard to case, and without `.md`.
- If several notes have the name, the one in the folder of the linking note wins, then the shortest path, then the first by path.
- A link looks only inside its notebook, or, for a note in no notebook, in its folder. It looks only at what the reader may view. A link that finds nothing shows its words and the offer to make the note; it is the same for a missing and for a hidden note.
- In Files, a link works within the folders the reader can see. That holds for a member with one shared folder and for a guest with a share link; for them the visible part of the path is all there is.
- A link to a missing note in a missing folder, such as `[[Trips/New]]`, makes the folder together with the note when it is first saved, so the link works afterwards. A link to a name that begins with a dot makes no note, because the list would hide it.
- An ordinary link, `[the recipe](../Recipes/Bread.md#Oven)`, leads to what its address names from the folder of the note, read as a rename and a move read it (D6). So it needs the ending, and `[x](Bread)` opens nothing: a rename would not keep such a link. A note opens in Notes, and another file the reader may view opens in Files. An address that leads out of the notebook, or begins with `/`, opens nothing and says so. The same words stand for a missing and a hidden file. It starts no new note, and it does not look different, because only the server knows the files that are no notes.
- A link to a heading may name it as it reads or as other programs write it: `#My boats`, `#My%20boats` or `#my-boats`.
- A name that no link can hold, with `#`, `|`, `[` or `]` in it, is not suggested.
- Pictures by name show in Notes only. The list of notes names them on request (`show=pictures`), so a window without such a picture never asks. Files shows `![[map.png]]` as its words.
- A picture that somebody adds goes into the folder of the note. There is no setting for another folder. Its place while it uploads is only drawn over the text, so no save can hold a link to a file that is not there. `notes/adding.svelte.ts` keeps it for the window, so it outlives the pane: a note left meanwhile is read again, joined and saved with the link.
- A name that no link can hold gets a relative address in place of `![[name]]`.
- The web reader (`note-tree.ts`) and the server use the same table of cases, a JSON file both test suites read, so they cannot drift apart.

## D5. The index lives in Files and follows its events

`m_files.note_marks` holds one row for each distinct link and tag: `household_id`, `note_id`, `kind` (`link`, `embed`, `tag` or `address`), `key` (the compared form) and `text` (as written). `m_files.note_index` holds the content version that was read for each note. Both have forced row-level security and are deleted with the file.

- It is derived from the files and can be rebuilt. It is in no export.
- The job `files.note-index` reads a note after `file.created`, `file.updated` and `file.restored`, usually within seconds. It compares the content version, so a repeated or late event changes nothing. The same job, on a schedule, reads notes that have no current row. That covers notes from before the update. A note that cannot be read is noted and tried again an hour later, and the job goes on with the next one.
- It covers managed Markdown files up to 1 MiB outside dot folders, whether they are in a notebook or not, so a folder that becomes a notebook works at once.
- The index stores the written name and not the target. The target is found when someone asks, so a new, moved or renamed note needs no second pass.

**Access.** Each answer about links and tags starts from rows, resolves names among live notes (D3) the caller may view, and drops every note that is not live or that the caller may not view before anything is counted. The index may still hold rows of a note in the trash, so that a restored note needs no new reading; no answer uses them. Counts and the truncation mark are taken after that. A person who sees one note of a notebook but not the notebook gets no list, no tags, and in **Linked from** only notes shared with them. Rows are never in events, activity or logs.

## D6. What a rename does

Renaming in Notes, or with `files_rename_note`, renames the file. If the person may view the whole notebook of the note, the same request replaces the old name in the links of the other notes in that notebook. Only the name changes: the heading, the other words and every other byte stay.

If the person sees only single notes of the notebook, or the note is in no notebook, only the file is renamed. A link that others read as a nearer note of the same name, hidden from this person, would otherwise be sent to the wrong note. With this rule the rename never meets a note that is hidden from the person.

- The texts are read and rewritten first. One transaction then renames the file and saves each changed note, so either everything has the new name or nothing changed. It changes only live notes (D3) that this person may edit at that moment, each through the ordinary save, so each change is an earlier version that can be restored and names who made it.
- One request changes at most 200 notes. When the person may edit more notes that link here, the rename is refused before anything changes (`409 files:too-many-links`, with the number). `dry_run` gives the number and says so, and the window then offers to rename only the note, before the person confirms. The new texts are stored in groups of 50, so on a slow disk 200 notes take about 7 of the 30 seconds a request has. With `change_links: false` only the note is renamed, so the person decides whether links keep the old name.
- **Known limit.** Each saved file moves the household's change counter, so the last transaction of a rename holds it until it commits, and other saves of files in the household wait that long. With 200 notes on a slow disk they waited up to 1 second. Who saves one of the changed notes itself waits for the whole transaction, up to 5 seconds. With 500 notes that was 10 seconds, as long as an app waits, so the limit is 200. Storing the texts before it holds nothing for long.
- One request reads and writes at most 16 MiB of text. The rest stays as it is and is counted as not changed. The bytes read and written count, not the size in the file's row, which is 0 until an upload is settled.
- It stores new content, so it needs `core:write` besides `files:write`, as the other ways to save do. That holds for `dry_run` too.
- **Other people's notes.** In a shared notebook their notes change too when the person may edit them, since a shared notebook is one collection. Notes the person may only view stay as they are, and the answer says how many. When only the file is renamed, `links_checked` is `false` and the window says that links did not change. The answer is the same whether the note is in no notebook or in one that this person cannot see, and it never says that a link exists.
- A note that somebody saved after it was read stays as it is and is counted. A repeated request with the same key changes nothing twice.
- A link that meant another note of the same name is left alone.
- `dry_run` answers how many notes would change, for the question before a rename that touches notes of others.
- `files_rename_note` can change many notes, so it is marked destructive: an app asks the person first, as for `files_replace`.

A rename in Files, over WebDAV or by desktop sync changes no other file, as today. An editor on a synced copy changes its links itself, and two programs doing it would conflict.

**Ordinary links too.** `[the recipe](Recipes/Bread.md)` leads to a note as `[[Bread]]` does, so a rename and a move change its address. An address counts when it is relative and names an existing `.md` or `.markdown` file from the folder of the linking note, compared as Files compares names. The words, the title, a `#heading` and the form (`<...>`, `%20` or a reference at the end of the note) stay. The index keeps these addresses as a fourth kind, `address`. After the update the job of D5 reads every note once more, in the background: at most 200 notes in a run, each noted as read when it is done, so a restart goes on where it stopped. Until it has read a note, a rename or a move does not know the ordinary links in it, leaves them as they are and does not count them. The guide says so.

## D6a. What a move does

`POST /files/{id}/note-move` and `files_move_note` put a note into another folder of its notebook. They use the code of the rename: the same access, limits, `dry_run`, `change_links`, counts, locks and order of writing. The rule is one sentence: **every link that led somewhere before leads to the same place after, and nothing else changes.** Tried on a real server, today's plain move breaks this in three ways: `[[Recipes/Bread]]` finds nothing and following it starts an empty note, `[[Bread]]` can lead to another Bread that is now nearer, and `![x](Map.png)` in the moved note finds nothing.

| Link | After Bread moves from `Recipes` to `Baking` |
| --- | --- |
| `[[Bread]]` that still leads to it | stays as written |
| `[[Bread]]` that would now lead to another Bread | `[[Baking/Bread]]` |
| `[[Bread]]` that meant another Bread, in `Cakes`, and would now lead to the moved one | `[[Cakes/Bread]]` |
| `[[Recipes/Bread#Oven\|bake]]` | `[[Baking/Bread#Oven\|bake]]` |
| `[x](Recipes/Bread.md)` in another note | `[x](Baking/Bread.md)` |
| `[[Yeast]]`, `![[Map.png]]` in the moved note, when they would now lead to another file | the folder is added |
| `[x](Yeast.md)`, `![x](Map.png)` in the moved note | `[x](../Recipes/Yeast.md)`, `![x](../Recipes/Map.png)` |

- A link that found nothing before stays as written. It may find the note at its new place.
- Relative addresses in the moved note are worked out from the two folders alone, whether or not a file is there. So the answer never tells that a file is missing or hidden. Pictures and other files stay where they are.
- A note directly in the notebook has no folder that a link could name. When a link would need one, it stays as written, and its note is counted as not changed.
- The answer, also for `dry_run`, names the notes that are not changed (`kept`: ID and name, at most 200, by name), so the person sees before the move whose links may break. As in every answer, only notes the person may view are named.
- **Only within the notebook.** A folder outside is refused with `409 files:other-notebook` before anything changes. A move to another notebook stays possible in Files. Links look only inside their notebook, so such a move would end them all.
- As for a rename, a person who may not view the whole notebook, or whose note is in none, moves only the file, and `links_checked` is `false`. The answer does not tell these two apart, nor that other notes exist. Relative addresses in the note then stay too.
- The moved note itself does not count towards the 200.
- **Undo** is a move back with `undo`, the list `changes` of the first answer: for each saved note its ID and the content version `version` that the move gave it. In one transaction the note goes back, and each listed note that still has this version gets the text it had before as a new version. The server finds that text in the earlier versions, so the list carries no second version. The list comes from the caller and proves nothing. So the earlier text comes back only when the note is a live note of the same notebook and the two texts differ in nothing but what links and pictures lead to. Otherwise the note counts as edited since. This also holds when the last save before the move is one the person is not shown: an older text never comes back. A note somebody saved meanwhile keeps their text; its links are corrected as in any move. The list gives no right: every note is checked again, and one that the person may not edit now is only counted. When the old folder is gone or the name is taken there, nothing changes.
- `files_move_note` is marked destructive like the rename, so an app asks the person first.

A move in Files, over WebDAV or by desktop sync changes no other file, as today. Folders are not moved in Notes yet.

## D7. Writing

Notes uses the save rules of Files (`note-save.ts`): in place for the version that was read, never over another person's change. The first line names a new note, as `notes-daily-use` D4 described; that decision moves here, with the notebook as the place. The note for today is `Daily/2026-12-29.md` in the open notebook, made when it is first written in. The date is the person's local one.

Leaving a note saves it. An empty new note leaves nothing behind.

## D8. Portability

On disk there are only the person's folders and `.md` files. Links and tags are in the text. A notebook that leaves as a ZIP, over WebDAV, by desktop sync or in an export is byte-identical, and coming back it only needs to be chosen as a notebook again.

## Risks

- The list of a very large notebook is long. It is paged, and 10,000 notes are the measured target of group 3.
- An index that is seconds behind shows a link late. The window that saved the note reads its links from the text at once.
- Saved desktops keep their pinned apps, so for people who changed their dock Notes appears in the launcher first.
