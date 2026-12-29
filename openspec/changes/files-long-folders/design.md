# Design

## D1. Measurements

One folder, a member with ordinary rights, 200 rows a page, debug build, `long_folder_timings` in `tests/folders.rs`:

| Rows | Sort | First page | Late page |
| --- | --- | --- | --- |
| 20,000 | name, modified, size | 370 to 400 ms | 320 to 440 ms |
| 100,000 | name | 244 ms | 190 ms |
| 100,000 | modified | 227 ms | 199 ms |

The size sort was not measured at 100,000 rows. With the rights of the rows already known, a page takes 5 to 20 ms in every sort, apart from one first page by date that took 131 ms. The time goes into the rights check of each row, not into the query, so this change adds no index and no migration.

## D2. Who sorts

The window sorts a folder of one page by the person's language and by the numbers in names. It cannot do that for rows it does not have, so a longer folder keeps the server's order. The server orders names with an ICU collation that reads numbers by their value and compares letters as Unicode does (`m_files.natural_names`, locale `und-u-kn`). On a mixed sample of 17 names it gave the same order as the browser. A language that orders letters in its own way, such as Swedish with `ä` after `z`, can still differ between a short and a long folder.

The collation has no index: on 100,000 bare rows a first page took 24 ms instead of 17 ms, far below the rights check. Without an index, a new ICU version in the database image cannot leave a stale one; PostgreSQL then only warns about the changed version. Cursors of the old order are refused, because they would skip or repeat rows.

## D3. One read at a time

`Listing` in the Files web folder holds the pages of one folder. A new first page, another sort or a refresh cancels the page that is loading, and a cancelled read ends with the read that replaced it. It stays in the Files folder because only Files uses it, in its own window and in the window of a view link. The behaviour at the end of a list is in the shared list.

The folder, its path and its first page are read together. The folder's name can then be older than the listing's state, so a rename in between shows after the next change.

## D4. Where a changed row belongs

`GET /folders/{id}/children/placed` takes up to 100 IDs and answers, in list order, each child that is in the folder and that the caller may view, with the ID of the child before it as `previous`. Every other ID is left out without a reason, so a caller cannot tell a file they may not see from one that does not exist. Rights are checked for each row and for each `previous`; one that the caller may not view is left out of the answer, and the window then reads its pages again.

`previous` and not the next child, because rows are known from the top: a new row right behind the last loaded one can be shown, and one further down is recognised by a `previous` that is not loaded.

`Listing.update` asks for the changed IDs, for the folders among the rows, whose counts may have changed, and for rows that could not be placed the last time. It removes every row that it asked for and puts back what was answered, in one pass. It takes the place of a page request, so it never runs beside one. When it would take more requests than there are pages loaded, the pages are read again.

A view link is refused, because its page does not follow changes and so never asks where a row belongs.

The route has a `ParityExemption`: it exists to update a list on a screen, and `files_list` answers the same question for an assistant. The `name` filter is on `files_list` too.

## D5. Rows of folders that were left

The window keeps the rows, the cursor and the change state of the last eight folders. On the way back it reads the folder and its path first, shows the rows only when both answered, and asks for the changes since that state. When the state expired or rights changed, the server answers 410 and the window reads the pages again. A folder whose space is not known cannot be followed, so its pages are read again before it shows. The rows are in memory only, and a window belongs to one account and household.

## D6. Questions about rows that are not loaded

What the window must know about a folder it asks the server, in place of looking at the loaded rows or reading every page:

- A folder with a certain name, a copied file and the note behind a link are found with the `name` filter.
- A folder picker reads pages up to the first file, because folders come first.
- Items dropped or pasted into the shown folder are first looked up by ID with `placed`. The server takes a move into the same folder as a change and gives the item a new date, so items that are there already are left out. When the lookup fails, nothing moves.
- A search hit is looked up by ID before pages are read for it. The list then scrolls to it.

Export reads every page, as it needs every file.
