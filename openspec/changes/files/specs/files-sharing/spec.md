# Spec Delta: files-sharing

## Purpose

Declares how files and folders are authorized and shared, so members can share any file or folder with people, groups or the household through the core's sharing service, and anyone with a share link can browse and download exactly what the link grants.

## ADDED Requirements

### Requirement: Files authorization types

Files SHALL declare `files/folder` (`parent`, `owner`, `editor`, `viewer`, `uploader`), `files/file` (`parent`, `editor`, `viewer`) and `files/mount` (`folder`). `view` SHALL be granted by `viewer`, `edit` or the parent; `edit` and `delete` by `editor` or the parent; `share` by the home root's `owner`, the parent or `core/household#manage`. Member share roles SHALL be `viewer` (implies `view`) and `editor` (implies `edit`).

#### Scenario: Inherited access

- **WHEN** folder `Trips` in member A's home is shared with member B as `viewer`
- **THEN** B can view every file below `Trips` and cannot rename any of them

#### Scenario: Members cannot reshare in a shared space

- **WHEN** a member with `editor` on the `Family` space shares a file in it with another account through `POST /api/v1/shares`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Admin shares in a shared space

- **WHEN** a household admin shares a folder of the `Family` space with a group as `viewer`
- **THEN** the share is created with status 201 and the group's members can view the folder

### Requirement: Ownership and parent tuples

Only home space roots SHALL have an `owner` tuple. Every non-root node SHALL have exactly one `parent` tuple, written in the transaction that creates or moves it.

#### Scenario: Moving re-parents authorization

- **WHEN** a file moves from a folder shared with B into a folder not shared with B
- **THEN** B can no longer view the file, immediately after the move commits

### Requirement: Sharing goes through the core

Files SHALL NOT offer its own sharing endpoints: per-object shares and share links SHALL be created, listed and revoked with authorization's `/api/v1/shares` and `/api/v1/share-links` endpoints (and its MCP tools, which do not create links) using `stube:files:file:<uuid>` and `stube:files:folder:<uuid>` as objects. Deleting a node permanently SHALL remove its tuples and revoke its share links in the same transaction.

#### Scenario: Share a folder with a person

- **WHEN** member A posts `{"object": "stube:files:folder:F", "subject": "stube:core:account:B", "role": "editor"}` to `/api/v1/shares`
- **THEN** the response is 201 and B can upload into F

#### Scenario: Rebuild a private folder share after copying

- **GIVEN** A has copied a folder into Home and neither B nor C has access to the copy
- **WHEN** A grants B alone the editor role on the copied folder
- **THEN** B finds it in received shares, lists it, renames a copied file and replaces its contents, and A reads the edit while the source stays unchanged
- **AND** C cannot list the folder, read the file or replace its contents even with the IDs
- **WHEN** A revokes the only grant, B loses the received share and the same session cannot list, download or replace the file, even with a blob uploaded before revocation
- **THEN** denied requests return 404 with problem type `urn:stube:problem:not-found` and A still reads the last permitted edit

#### Scenario: Share an invisible file

- **WHEN** member B posts a share for a file in member A's private home
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Permanent delete revokes links

- **WHEN** a file with a live share link is deleted permanently
- **THEN** redeeming the link's token answers 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Trash keeps shares

- **WHEN** a shared folder is trashed and then restored
- **THEN** its shares are unchanged after the restore

### Requirement: Viewer and submission links

Files SHALL allow `viewer` links on files and folders with only `files:read`.
A folder also accepts `uploader` links with only `files:submit`, as defined in
`files-guest-requests`. Creating one requires both share and edit. Neither
permission is granted to the link.

#### Scenario: Editor link refused

- **WHEN** a member posts `/api/v1/share-links` for a folder with `role: "editor"`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Viewer link

- **WHEN** a member creates a viewer link for a folder and a visitor redeems it
- **THEN** the visitor's token has scope `files:read` only

### Requirement: Link principals browse and download

Viewer link principals SHALL be accepted on `GET /nodes/{id}`, `GET /nodes/{id}/path`, `POST /nodes/stat`, `GET /folders/{id}/children`, `GET /files/{id}/content` and `GET /folders/{id}/archive` for the linked node and its descendants, with breadcrumbs that stop at the linked node, and SHALL be refused with 403 and problem type `urn:stube:problem:forbidden` on every other Files route.

#### Scenario: Browse a linked folder

- **WHEN** a visitor with a link token for folder F lists F and downloads a file inside it
- **THEN** both succeed, and the path of the file starts at F

#### Scenario: Sibling of the linked folder

- **WHEN** the visitor stats a sibling folder G of F
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Link principal on a write route

- **WHEN** the visitor calls `POST /api/files/v1/folders` inside F
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Link principal lists spaces

- **WHEN** the visitor calls `GET /api/files/v1/spaces`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Revoked link with a valid token

- **WHEN** the link is revoked and the visitor's still unexpired token lists F
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`
