# Design

## Context

Files has a resumable upload queue, BLAKE3 hashing in a worker and an upload panel (`server/crates/stube-files/web/src`). Photos can look up content hashes and add assets to albums. Photos makes an asset from a new file in the background, so the asset does not exist yet when the upload ends.

The change owns no schema or table, has no migration, and adds no event. Files emits `file.created` as it does for any new file. The module contract is unchanged. Rollback is reverting the web client; uploaded files stay.

## Decisions

### D1: What is shared

- `@stube/upload` (`web/packages/upload`) holds the resumable transport, its resume loop and BLAKE3 hashing. Group 1 only moves code: the existing Files tests pass unchanged.
- Each module keeps its own queue. Files pauses its queue on a full quota and handles folder trees and claims. Photos needs lookup and album steps instead.
- `UploadPanel` moves to `@stube/ui`, now that a second module needs it. It takes a list of rows and callbacks, not a queue class. Pause is optional, because Photos does not offer it.

### D2: Steps per file

1. Refuse a file Photos does not index (D4).
2. Hash it in a worker. Files with the same hash in one batch share one upload.
3. `POST /api/photos/v1/assets/lookup`. A hit shows "Already in your library" and goes to step 6.
4. Upload through `/api/v1/uploads`.
5. `POST /api/files/v1/files` with `on_conflict: "rename"` and `modified_at` from the file's last-modified time.
6. For an album, wait for the asset by repeating the lookup with growing pauses, for at most 2 minutes. Then `POST /api/photos/v1/albums/{id}/assets`.

After a batch settles, the queue asks the lookup for all its newly created hashes in one call, with the pauses and the 2-minute limit of step 6. Each time new assets appear, the open timeline is read again, anchored on the first tile in view; at the very top it stays at the top. This runs behind the rows, which count as done and raise no leave warning. The web shell delivers no events yet (`client-architecture` task 22.1).

If the browser cannot hash, step 3 is skipped and step 6 uses the hash the finished upload returns.

A retry starts at the step that failed. The create and the album add each keep their `Idempotency-Key` when the answer was lost or may pass, by the rule in `retriesWithSameKey` (`albums.ts`). After any other refusal a retry takes a new key, because the server would replay the stored refusal.

The album add can answer 200 and still list the asset under `skipped`. `already-present` counts as done. Any other reason is a failed album step.

### D3: Destination

The check runs at the start of every batch, before any byte is sent:

1. Find the home space's root with `GET /api/files/v1/spaces`.
2. Read `GET /api/v1/shares?object=` and `GET /api/v1/share-links?object=` for the root. These list direct grants only, so root and folder are read separately.
3. Walk "Uploaded to Photos", "Uploaded to Photos (2)" and so on. Take the first name that is free or is a folder without a share or link. A file with that name counts as taken.

A later batch walks the same names, so it reuses the newer folder and makes no folder per upload.

A household switch in another tab keeps the session, so the page would go on in the household switched to. The page has one home space: the first one a Photos window reads, taken only if `/api/v1/me/households` still marks the page's own household as current. It lasts as long as the page, and a later read never replaces it. "No home space yet" is not kept, so a person who gets one later can upload without a reload. Every file is compared with it before a new destination check, after hashing, before its file is created, before its album add and after a refusal. A home space belongs to one account in one household, so it tells both apart. Another home space fails the file for good, and nothing more is sent. While the page's home space is unknown, chosen files are refused and can be retried. A switch made in the same tab reloads the page, which starts afresh.

A retry of a file that was not created yet runs the check again, because the folder or the root may have been shared since. A create that goes to another folder than before takes a new `Idempotency-Key`: the body differs. The lookup runs before it, so a create that did succeed is found and not repeated. A retry of only the album step needs no check.

| Result                      | What happens                                                                                    |
| --------------------------- | ----------------------------------------------------------------------------------------------- |
| Root and folder are private | Upload starts.                                                                                  |
| The folder has a grant      | The next name is tried.                                                                         |
| The root has a grant        | The batch waits: other people can see these uploads. The person picks "Upload anyway" or Cancel. |
| A read fails                | Nothing is sent. The reason is shown, without "Upload anyway".                                  |

Another name does not help when the root is shared, because access flows down to every folder below it.

`photos-share-import` D5 never reuses a folder by name, because it can remember folder ids. The browser keeps no such record, so here the check decides.

### D4: Accepted files

The list is the one in `media_kind` and `extension_kind` (`stube-photos/src/ingest.rs`). The browser's type decides. If it is empty or `application/octet-stream`, the extension does. An empty type is left out of the create, and Files derives it from the name.

### D5: Failures

| Answer                                         | Effect                                                                             |
| ---------------------------------------------- | ---------------------------------------------------------------------------------- |
| 413 `urn:stube:problem:payload-too-large`      | That file fails, named as too large. Others continue.                              |
| 507 `urn:stube:problem:insufficient-storage`   | That file and all still queued fail with this reason. Each can be retried.         |
| Create 404                                     | The server may no longer hold the blob. A retry sends the bytes again.            |
| Cancel while only the album step is left       | The row says "In your library, not in the album".                                  |
| Album add 403 or 404, or a skipped asset       | The file stays in the library. The row says so, and retry repeats only the add.    |
| No asset after 2 minutes                       | "Uploaded, not yet in the album". Retry repeats only step 6.                       |

### D6: Where it runs

The queue lives in module scope, so it goes on when the Photos window closes, and reports through `ctx.progress`. A `beforeunload` warning is set only while something is queued or running. The wait for the album step is running: leaving loses that step.

In an album, upload is part of the **Add photos** dialog, so the existing audience note is on screen first. Files dropped on the album open that dialog with the files staged. The control follows `offersAdding`, and so does the drop.

## Portability

Uploads are ordinary files with their original bytes in the member's home space.

## Risks

- A folder shared after the check is not noticed until the next batch.
- Lookup leaves out photos the person has hidden. Such a photo is uploaded again, and its album step ends in "Uploaded, not yet in the album".
