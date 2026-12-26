# Proposal

## Why

The Files window has no search. A person who remembers part of a name has to open folders one by one, although the server already searches names and text (`GET /api/files/v1/search`) and the launcher uses the same index. Files is where people look for files.

## What Changes

- A search field in the Files window. Typing part of a name or of a file's text shows matching files and folders, each with where it is, and opens the file or its folder.
- It searches all of the person's files by default, with a switch to limit it to the current folder.
- It searches while typing (200 ms after the last keystroke, from two characters), drops answers that arrive late, and shows clear hint, empty and error states.
- The query and the scope are part of the window's route (`/search?q=…&in=…`), so going back from an opened file or folder returns to the same search.
- A hit whose name does not hold the typed words shows the text found, as text.
- Where a hit is: `Home / Trips / 2026`, the space's name for a shared space, and `Shared with me / … / Docs` where the person cannot see the folders above. A name the person may not see is never shown.
- No server change: the Files search route and `GET /nodes/{id}/path` exist.

## Capabilities

### Modified Capabilities

- `files-web-ui`: ADDED requirements on `files` (the base spec is not archived yet).

## Impact

- **Who benefits:** everyone who uses Files on the web, on a desktop or a phone.
- **Smallest outcome:** type `mietver`, see `Mietvertrag.txt` with `Home / Wohnung` under it, press Enter, the file opens; go back, the search is still there.
- **Owner:** `stube-files` web UI only.
- **Two PRs:** group 1 (the search logic and its route, no UI) and group 2 (the field, the list, the layout).
- **Privacy:** the query is in the URL and goes to the search route; the web code logs nothing of it and adds no telemetry.

## Non-goals

- Filters besides the scope, saved searches, highlighting of the matched part of a name, search inside the Photos or Music windows, and a server field for the location (a follow-up if one request per hit proves too slow).
