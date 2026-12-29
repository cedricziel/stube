# Proposal

## Why

A folder with many files does not open in the Files window until every row was read, 200 at a time, one request after another. A folder with 18,000 files takes about 90 requests, and an upload, a rename or a change by someone else reads all of them again. People keep such folders: scans, camera uploads, an old disk copied as it was.

## What Changes

- The Files window shows a folder as soon as its first page is there. It loads the next page when the person scrolls near the end, one at a time.
- The server sorts a folder of more than one page. A folder of one page is sorted in the window as before. The server orders names by the numbers in them too, so `Scan 2` comes before `Scan 10` in both.
- A change updates its rows. When that is not possible, the window reads as many pages again as were loaded, never the whole folder.
- Going back to a folder shows its rows at once at the old place, however deep.
- **Select all** loads the rest first, shows how far it is and can be cancelled.
- The shared list has an incomplete state: it asks for more, says that it loads, and offers **Try again** after a failure.
- The folder listing takes a `name`, and a new route says where changed children belong in the list, so that a window can update single rows.
- A window opened from a view link loads folders the same way.

## Capabilities

### Modified Capabilities

- `files-web-ui`: ADDED requirements on `files` (the base spec is not archived yet).
- `files-tree`: ADDED requirements on `files`.

## Impact

- **Who benefits:** everyone with a long folder, in the browser and in Stube Hub on phone and Mac, which show the same window.
- **Smallest outcome:** open a folder with 20,000 files; its first rows show after one listing request.
- **Owner:** `stube-files`, and `ListView` and `GridView` in `@stube/ui`.
- **Rollback:** one migration adds a collation and changes no stored data; the previous binary runs with it.

## Non-goals

- Other lists that read everything first.
- Jumping to a name that is not loaded; typing a name looks in the loaded rows only.
