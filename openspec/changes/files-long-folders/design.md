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

The window sorts a folder of one page by the person's language and by the numbers in names. It cannot do that for rows it does not have, so a longer folder keeps the server's order. The server compares names byte by byte, so `Scan 10` comes before `Scan 2` in a long folder. Task 4.1 removes that difference on the server.

## D3. One read at a time

`Listing` in the Files web folder holds the pages of one folder. A new first page, another sort or a refresh cancels the page that is loading, and a cancelled read ends with the read that replaced it. It stays in the Files folder because only Files uses it, in its own window and in the window of a view link. The behaviour at the end of a list is in the shared list.

The folder, its path and its first page are read together. The folder's name can then be older than the listing's state, so a rename in between shows after the next change.

## D4. Where a changed row belongs

`GET /folders/{id}/children/placed` takes up to 100 IDs and answers, in list order, each child that is in the folder and that the caller may view, with the ID of the child after it. Every other ID is left out without a reason, so a caller cannot tell a file they may not see from one that does not exist. Rights are checked for each row and for each `next`.

A view link is refused, because its page does not follow changes and so never asks where a row belongs.

The route has a `ParityExemption`: it exists to update a list on a screen, and `files_list` answers the same question for an assistant. The `name` filter is on `files_list` too.
