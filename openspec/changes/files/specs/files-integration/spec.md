# Spec Delta: files-integration

## Purpose

Connects Files to the rest of Stube: unified search, the activity feed, object resolution for links and lists, the clients' navigation and settings, household export, module purge and what happens to a departed member's files.

## ADDED Requirements

### Requirement: Search source

Files SHALL index live files and folders outside request transactions, with the name as title, the first 256 KiB of text of managed text files up to the configured cap (at most 1 MiB) as body, and facets `kind`, `media`, `space` and `origin`, never indexing paths or ancestor IDs; it SHALL remove documents of trashed or deleted nodes and re-index restored ones. External files SHALL remain metadata-only until Files task 24.3 provides authorized safe reads.

#### Scenario: Find a file by content

- **WHEN** a member uploads `recipes.md` containing "Grandma's lasagne" and searches for "lasagne"
- **THEN** the result includes `recipes.md` once its index job has run

#### Scenario: Search does not reveal others' files

- **WHEN** member B searches for a word that appears only in a file in member A's private home
- **THEN** the result is empty

#### Scenario: Trashed files leave search

- **WHEN** a folder is trashed and its subtree job ran
- **THEN** searching for a file below it returns no result

#### Scenario: Nested folders follow their ancestor

- **WHEN** folder `a` containing folders `b` and `c` with files is trashed and later restored
- **THEN** `a`, `b`, `c` and their files leave search and come back, except nodes trashed on their own before `a`, which stay out

#### Scenario: Empty text file is found by name

- **WHEN** a member uploads a zero-byte text file named `quokka notes.md` and searches for "quokka"
- **THEN** the result includes the file

### Requirement: Search with lost content

When the stored content of a text file is lost for good, Files SHALL index the file with its name, facets and paperwork values and without text, and a rebuild SHALL go on with the other files. While storage only cannot be read, Files SHALL keep the documents as they are and try again. A run SHALL log how many such files it met, without their names.

#### Scenario: One lost file among several

- **WHEN** the content of one text file is missing or fails its check and the index is rebuilt
- **THEN** the rebuild ends, the lost file is found by its name by those who may view it and nobody else, and the other files are still found by their text

#### Scenario: Storage is away during a rebuild

- **WHEN** storage cannot be read while the index is rebuilt
- **THEN** every file is still found by its text, and the rebuild ends once storage is back

#### Scenario: A good version follows

- **WHEN** a new version is saved over a file whose content was lost
- **THEN** the file is found by the text of the new version

### Requirement: Search within Files

`GET /api/files/v1/search?q=&folder=&media=` and `files_search` SHALL query the core search restricted to Files types and, with `folder`, keep only that folder's descendants after checking `view` on it and that it is not trashed, scanning a bounded number of hits and marking a page cut short as `truncated`.

#### Scenario: Search below a folder without view

- **WHEN** member B searches with `folder` set to a folder of A's home
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Search below a trashed folder

- **WHEN** a member searches with `folder` set to a trashed folder, or to a folder below a trashed one, that they could view before it was trashed
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: REST and MCP search agree

- **WHEN** the same member calls `GET /api/files/v1/search?q=tax` and `files_search {"q": "tax"}`
- **THEN** both return the same items in the same order

#### Scenario: Search does not reveal ancestor names

- **WHEN** folder `A/Trips/2026` in member A's home is shared with member B and B searches for `Trips`
- **THEN** no result is returned for files inside `2026`, and no snippet, subtitle or facet value in B's results contains `Trips` or the global ID of `Trips`

### Requirement: Activities

Files SHALL record, in the transaction of each user action, an ActivityStreams activity with the acting account: `Create` for created, uploaded and copied nodes, `Update` for renames and content changes, `Move` with origin and target folders, `Delete` with the origin folder for trashing, and `Add` with the target folder for restoring. Scans and jobs SHALL record no activities.

#### Scenario: Upload appears in the feed

- **WHEN** member A uploads a file into the `Family` space
- **THEN** members who can view the file see a `Create` activity by A in `GET /api/v1/activity`

#### Scenario: Activity of an invisible file

- **WHEN** member A uploads into A's private home
- **THEN** member B's activity feed does not contain the activity

### Requirement: Object resolution

Files SHALL resolve `files/file`, `files/folder` and `files/mount` global IDs to summaries with the name as title, the space and the parent path truncated to the ancestors the caller can view as subtitle, an icon by media type, the media type, the update time, `deep_link` equal to the route `/files/file/{id}` or `/files/folder/{id}`, and `web_url` equal to `<public_url>/app` followed by the deep link; trashed nodes SHALL resolve as not found.

#### Scenario: Resolve a file

- **WHEN** a member resolves the global ID of a PDF they can view with `POST /api/v1/objects/resolve`
- **THEN** the result has `title` = the file name, `mime: "application/pdf"` and `deep_link: "/files/file/<id>"`

#### Scenario: Resolve an invisible file

- **WHEN** member B resolves the global ID of member A's private file
- **THEN** the ID is in `not_found`

#### Scenario: Resolve a nested shared file

- **WHEN** member B, to whom folder `A/Trips/2026` was shared, resolves a file inside `2026`
- **THEN** the subtitle names `2026` but not `Trips`

#### Scenario: Path of an own nested file

- **WHEN** a member resolves their own file at `Contracts/Flat/2026` in their home
- **THEN** the subtitle is `Home › Contracts › Flat › 2026`, without the file's own name

#### Scenario: Nothing above is visible

- **WHEN** member B, to whom a single file or a mounted folder was shared, resolves it
- **THEN** the summary has no subtitle, and for a mount not the name the host configured it under

### Requirement: The caller's own home is marked

Files SHALL set `in_own_space` in a summary when the path in its subtitle starts at the root of the caller's own home, and only then.

#### Scenario: An own file

- **WHEN** a member resolves their own file in a folder of their home
- **THEN** the summary carries `in_own_space`

#### Scenario: Somebody else's home

- **WHEN** member A shares their whole home with member B, and B resolves a file in it
- **THEN** the summary does not carry `in_own_space`, and the subtitle starts with A's name, or with `Shared files` when B may not see that name

#### Scenario: A shared space named Home

- **WHEN** a member resolves a file in a shared space whose name is `Home`
- **THEN** the summary does not carry `in_own_space`

### Requirement: Client surface and settings

Files SHALL declare a `ClientSurface` with the nav entry "Files", the deep-link routes of the module, an `open_with` fallback for `*/*` and a share target for `*/*` at `/files/save`, and a `SettingsSchema` with the household setting `trash_retention_days` (integer 1–365, default 30) and the account settings `default_view` (`list` or `grid`), `show_hidden` (boolean) and `sort` (`name`, `modified`, `size`).

#### Scenario: Household module listing carries the surface

- **WHEN** a member calls `GET /api/v1/household/modules`
- **THEN** the `files` item contains the nav entry "Files" and the `*/*` open-with route

#### Scenario: Invalid setting

- **WHEN** an admin patches `trash_retention_days` to 0
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and pointer `/trash_retention_days`

#### Scenario: Retried settings patch

- **WHEN** an admin repeats a settings patch with the same `Idempotency-Key`
- **THEN** the stored response is returned

### Requirement: Export as plain files

Files SHALL contribute an exporter that writes, for a household export, every live managed file under `files/<space directory>/<path>` with its original bytes and modification time, where the space directory is the shared space's name or `home-<account uuid>`, for an account export the account's home only, plus `files/index.json` listing exported nodes and attached mounts without host paths. Every entry SHALL stay under `files/`; external content and the trash SHALL NOT be exported.

#### Scenario: Household export

- **WHEN** a household owner exports the household and opens the ZIP
- **THEN** `files/Family/Holidays/beach.jpg` contains the original bytes and `files/index.json` lists it with its global ID and BLAKE3 hash

#### Scenario: Account export holds only the home

- **WHEN** a member exports their account
- **THEN** the ZIP contains the member's home files and nothing from shared spaces

#### Scenario: Export by a member for the household

- **WHEN** a household member requests a household export
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Username with path separators

- **WHEN** a member changed their username to `x/../../..` and the owner exports the household
- **THEN** every ZIP entry starts with `files/`, the member's home is under `files/home-<account uuid>/`, and `files/index.json` maps that directory to the username

### Requirement: Purge and member departure

Turning Files' data purge on for a household SHALL delete every `m_files` row of that household and never touch external mount directories. When a member leaves a household, Files SHALL hand their home space to the household owner as "Home of" the former member, keeping its content and shares, and delete the member's WebDAV locks.

#### Scenario: Member leaves

- **WHEN** member A is removed from the household
- **THEN** the household owner sees a space for A's former home with all its files, and A can no longer reach it

#### Scenario: Purge keeps the host directory

- **WHEN** a household with an attached mount purges Files' data
- **THEN** the mount's host directory is unchanged and no `m_files` row of the household remains

#### Scenario: Other members after departure

- **WHEN** member A is removed and member B, who never had access to A's home, lists spaces
- **THEN** B's listing does not contain A's former home

### Requirement: Web URLs open the desktop

Object summaries of Files SHALL carry a `web_url` under the web desktop's `/app` path, never a hash route.

#### Scenario: Web URL of a file

- **WHEN** a member resolves a file they can view on an instance whose public URL is `https://home.example.org`
- **THEN** `web_url` is `https://home.example.org/app/files/file/<id>`

### Requirement: Notifications

Files SHALL contribute the notification kind `files.mount-unavailable` (category `storage`) and send it once to each household owner and admin when an attachment becomes `unavailable` or holds removals. Files SHALL NOT send its own notification for shares; the core's share notification covers files and folders.

#### Scenario: Mount goes away

- **WHEN** an attached mount becomes unavailable
- **THEN** each owner and admin of the household gets one `files.mount-unavailable` notification naming the mount folder, and members get none

#### Scenario: Redelivered state change

- **WHEN** the job that marked the mount unavailable is retried after committing
- **THEN** each owner and admin still has exactly one notification for that change

#### Scenario: Folder shared with a person

- **WHEN** member A shares folder `Trips` with member B
- **THEN** B gets exactly one notification, `files.folder-shared`, as the notifications change specifies
