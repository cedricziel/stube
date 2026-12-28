# Design

## Context

Already there: `GET /assets/{id}/original` and `/motion` check `view` on the asset and read the file through `Content::read_for` with the asset as `via`; Files streams a folder as ZIP64 without temporary files (`stube-files/src/archive.rs`); a Live Photo is a still and a clip asset whose `motion_of` points to the still; a person who only sees an album gets `YYYY-MM-DD_HHMMSS.ext` for a name, not the owner's file name.

Missing: a way to take many originals at once, and one place for the ZIP plumbing that Photos can use, since modules never call each other.

## Decisions

### 1. Two steps, through the normal client

A download is a native browser download, and a native download is a GET. A selection can hold 500 photos, which no query string carries safely, and a form POST would meet the same-origin protections of the normal client only by weakening them. So:

1. `POST /api/photos/v1/downloads` through the normal client (idempotency off, read scope, as `assets/lookup`) with `{"assets": [...]}` (1 to 500 ids) or `{"album": "<id>"}`. It answers `201` with `{download, name, items, bytes}`.
2. The browser opens `download`, `GET /api/photos/v1/downloads/{token}`, which streams the ZIP.

The token is 32 random bytes, base64url. The server keeps it in memory with the account, the session, what to download, the name and a deadline of 60 seconds after it was made. Any `GET` of that account and session before the deadline starts a download, however many: some mobile browsers and download managers ask for the same address twice, and the address adds no protection by being used up, because it is bound to the account and session and every photo is checked as its bytes are read. The deadline counts only until a stream starts; a running download is never cut off. An unknown, expired or foreign token is the same `404`. At most 8 are kept for an account; the oldest goes first. A restart loses them all and the client says "try again". Nothing is stored in the database and nothing is logged with the token in it.

The browser opens the address with a native `GET`. That carries the web session as the media routes do: the session cookie is `__Host-stube_web` (`Secure`, `HttpOnly`, `SameSite=Lax`), and `GET` and `HEAD` are the safe methods the gateway authenticates from the cookie alone, with no CSRF header; the thumbnails and videos of Photos web already load through `ctx.api.mediaUrl` that way. Files' folder archive is not an example of this: Files web fetches it with `ctx.api.fetch` and saves the blob, which holds the whole ZIP in the page; a native `GET` does not. On a phone-size browser the request that makes the address is an `await` before the download starts, so the page starts the download by navigating to the address (or clicking a link with `download`) and not by opening a window, which a browser may block once the tap's gesture has passed. The web group checks that on a phone-size browser.

### 2. The address grants nothing

The token only says what was asked. When the bytes are read, each photo is checked as `original_source` checks it: `view` on the asset, not in the trash, not hidden. The principal of the `GET` must be the account and session that asked. Whatever the person may not read is not read.

### 3. What goes in, in what order, under what name

Selected photos go in the order of the request; an album's photos go in the order the album shows them. The name of an entry is what `original_source` gives the same person for the same photo: the file's name for a person who holds the photo in their library, `YYYY-MM-DD_HHMMSS.ext` otherwise. A name that is already taken gets ` (2)`, ` (3)` before the extension. The entry's time is the capture time. Entries are `Stored` (originals are compressed already) and the archive is ZIP64.

### 4. Live Photos

A still that has a paired clip, and that the caller may see with it (the rule of `/motion`), adds the clip next to it under the still's final name and the clip's plain extension (one to eight ASCII letters or digits, in lower case, else none), for everyone: a clip's file name may be one its reader does not hold, and a clip is a `.mov` or `.mp4` anyway. The two names are numbered together: the still and its clip take the first number, ` (2)`, ` (3)` and so on, for which both names are free (compared without regard to case), so that two Live Photos `IMG_1.heic` and `IMG_1.jpg` with the clips `IMG_1.mov` give `IMG_1.heic` with `IMG_1.mov` and `IMG_1 (2).jpg` with `IMG_1 (2).mov`, never `IMG_1.jpg` beside `IMG_1 (2).mov`. The names are taken when the still is added, before its clip is read. A clip the person may not read is left out without a word: it is not in `items` or `bytes`, not in the report, and its still looks like an ordinary photo, exactly as `has_motion` is false and `/motion` answers 404 for it, so that nothing tells the person a private clip exists. Whether a clip is part of a download is decided from the plan made when the stream starts, and only when the person may view the clip then. A clip that was in that plan and cannot be read when its turn comes is counted in the report as one unavailable photo, with no mention of a clip. A clip is never a photo of its own in a ZIP.

### 5. What is no longer there

The list is read when the stream starts, and each photo is checked just before its bytes are read. A photo that was trashed, hidden, taken out of the album or withdrawn since is left out. Left-out photos, and clips that were in the plan, are counted in one file at the end, `_stube-skipped.txt`, in plain words and without names or ids, because the person may not be allowed to know what they are; a clip is counted as a photo: "4 photos could not be added. They were removed or are no longer available to you." The file is named `_stube-skipped-1.txt` and so on if an entry already has that name. A read that fails half-way ends the stream with an error, so a truncated ZIP never looks complete.

### 6. What is coming

`items` is the number of photos and videos as the album counts them, so a Live Photo is one; `bytes` is the sum of their stored sizes with the clips of the Live Photos that the person may read. Both come from the same query that finds the photos and describe the moment of the `POST`. The web says "223 items, 1.8 GB" before it starts, and says "about" because things can change until the bytes are read. The ZIP holds more files than `items` when there are Live Photos, which is one file more for each.

### 7. The name of the ZIP

The album's title with path separators, control characters and leading dots removed, cut at 100 characters (`Album` when nothing is left), or `Photos 2026-12-26` for a selection (the day of the request, UTC), plus `.zip`. It is sent in `Content-Disposition` with an ASCII fallback and the RFC 8187 form, as single originals are.

### 8. Links, location, MCP

A share-link principal gets `403` on both routes, as for originals. The bytes are the originals as stored: the people who can download them today also see coordinates and place names in the photo's record, and the web already tells people that an original carries its location. The routes have no MCP tool; the streaming route is a REST-only exemption like Files' folder archive.

### 9. One shared ZIP helper

The streaming writer, the producer that stops when the client leaves, the entry builder, the numbering of equal names and the report of left-out items move into a helper crate with no service access. `stube-files` uses it with unchanged behaviour and tests; Photos uses it for this change. No behaviour of the Files archive changes.

## Risks

- A download that is still running when the deadline of its address passes is fine: the deadline counts only until a stream starts. A second request for the same address starts a second stream; the photos are read again and nobody is given more than they may read.
- A very large album streams for a long time. The routes add no cap beyond what the gateway applies to any streaming route, as for Files.
- The summary can be out of date by the time the bytes are read. The ZIP says what it left out.
