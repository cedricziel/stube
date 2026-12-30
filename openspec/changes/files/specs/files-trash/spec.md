# Spec Delta: files-trash

## Purpose

Makes deletion recoverable: deleting moves a node to its space's trash, from which it can be restored until it is deleted permanently, emptied, or purged after the household's retention period.

## ADDED Requirements

### Requirement: Delete moves to trash

`DELETE /api/files/v1/nodes/{id}` SHALL move a live managed file or folder to its space's trash when the caller holds `delete` on it, honouring `If-Match`, and SHALL make the node and its descendants unreachable through every non-trash endpoint. Space roots and mount folders SHALL NOT be trashable (409, `urn:stube:problem:files:not-trashable`); external nodes SHALL fail with 403 and `urn:stube:problem:files:read-only`. `files_trash` SHALL behave the same.

#### Scenario: Trash a folder

- **WHEN** a member deletes folder `Old` holding 300 files
- **THEN** the response is 204, `Old` appears in the space's trash, and `GET /nodes/{id}` of any file inside answers 404

#### Scenario: Trash without delete permission

- **WHEN** a viewer of a shared folder deletes a file in it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the file stays

#### Scenario: Trash a space root

- **WHEN** a member deletes their home root
- **THEN** the response is 409 with problem type `urn:stube:problem:files:not-trashable`

#### Scenario: Retried trash

- **WHEN** the client repeats the delete with the same `Idempotency-Key`
- **THEN** the stored 204 is returned and the node is in the trash once

#### Scenario: REST and MCP trash alike

- **WHEN** the same member trashes one file with `DELETE /nodes/{id}` and another with `files_trash`
- **THEN** both files appear in the trash listing with the same fields apart from `id`, name and time

### Requirement: Trash listing

`GET /api/files/v1/spaces/{space_id}/trash` SHALL list the space's explicitly trashed nodes that the caller can view, newest first, with sealed cursors, each with `original_path`, `original_ancestor_ids`, `trashed_at`, `trashed_by` and `purge_at`, and SHALL omit nodes whose permanent deletion was accepted. `files_list_trash` SHALL return the same items.

#### Scenario: Member sees only visible trash

- **WHEN** an admin trashed a file in a folder of a shared space that a member cannot view, and the member lists the space's trash
- **THEN** the listing does not contain that file

#### Scenario: Trash of a space without view

- **WHEN** a member lists the trash of another member's home space
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: REST and MCP list the same trash

- **WHEN** the same member calls the REST listing and `files_list_trash` for one space
- **THEN** both return the same items in the same order

### Requirement: Trash listing Home default

`files_list_trash` SHALL list the caller's own Home trash when `space` is omitted, including when Home holds only a trashed file, and SHALL never widen to another space. With `space` it SHALL list that space's trash.

#### Scenario: List own Home without a space

- **WHEN** a member's Home holds only a trashed file and the member calls `files_list_trash` without `space`
- **THEN** the tool lists that file, without needing another file to name the space, and does not list another member's Home

### Requirement: Trash original ancestry

Each trash item SHALL carry `original_ancestor_ids`: visible folder ancestors of its original parent, root first, as global folder IDs including the immediate parent, from the same filtered chain as `original_path`. It SHALL contain no hidden IDs, be `[]` when the immediate parent is missing or not visible even if a higher folder is visible, and cut at a hidden intervening folder. The OpenAPI field SHALL be optional for older servers; this server always emits it.

#### Scenario: Same-name ancestors stay distinct

- **WHEN** two trashed folders share a name and visible path, and a trashed item lies below one of them through an intermediate subfolder and a trashed ancestor
- **THEN** the item's `original_ancestor_ids` lists its own visible chain of global folder IDs, root first, including the intermediate subfolder and the trashed ancestor, distinct from its same-name twin

#### Scenario: Hidden ancestors are omitted from IDs

- **WHEN** some or all of a trashed item's original ancestors are invisible to the caller
- **THEN** `original_ancestor_ids` follows the same filtered chain as `original_path`, holding only its consecutive visible suffix including the visible immediate parent and no hidden IDs, and is `[]` when the immediate parent is missing or not visible even when a higher folder is visible

### Requirement: Restore

`POST /api/files/v1/trash/{id}/restore {parent?, on_conflict?}` SHALL restore a trashed node when the caller holds `delete` on it and `edit` on the target, into `parent`, else its original parent when that is live, else the space root, resolving name conflicts by `on_conflict` (default `rename`). Descendants SHALL become reachable again. A file may restore into another space; a folder may not (409 `urn:stube:problem:files:cross-space-move`). `files_restore` SHALL behave the same.

#### Scenario: Restore to the original folder

- **WHEN** a member restores a trashed file whose original folder still exists
- **THEN** the file is back in that folder with its original name, and event `dev.stube.files.file.restored` is published

#### Scenario: Original folder gone

- **WHEN** the original folder was itself deleted permanently
- **THEN** the file is restored into the space root

#### Scenario: Name taken meanwhile

- **WHEN** a new `report.pdf` was created where the trashed `report.pdf` lived
- **THEN** the restored file is named `report (1).pdf`

#### Scenario: Restore without permission

- **WHEN** a viewer of a shared space restores an item from its trash
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried restore

- **WHEN** the client repeats the restore with the same `Idempotency-Key`
- **THEN** the stored response is returned and the node was restored once

#### Scenario: REST and MCP restore alike

- **WHEN** the same member restores one item with REST and another with `files_restore`
- **THEN** both results show the restored node with the same fields apart from `id` and name

#### Scenario: Restore across spaces

- **WHEN** a member restores a trashed folder into a folder of another space
- **THEN** the response is 409 with problem type `urn:stube:problem:files:cross-space-move` and the folder stays in the trash

### Requirement: Restore approval

`files_restore` SHALL require confirmation for every call, also with unattended-write approval. A client that cannot elicit SHALL fail with `urn:stube:problem:mcp:confirmation-required` without restoring. A declined confirmation SHALL leave the node in the trash, and an accepted call SHALL run the restore with current authorization.

#### Scenario: Declined restore stays trashed

- **WHEN** a person declines the `files_restore` confirmation question
- **THEN** the result is `urn:stube:problem:mcp:confirmation-declined` and the node remains in the trash

#### Scenario: Non-eliciting client cannot restore

- **WHEN** a client that cannot elicit calls `files_restore`
- **THEN** the result is `urn:stube:problem:mcp:confirmation-required` and nothing changes

### Requirement: Restore approval names

`files_restore` SHALL name the visible item and bound displayed names independently; a hidden or missing item uses one fixed generic label before destination lookup. Its prompt follows Restore approval privacy, preserves the destination visibility warning, and never reveals a hidden name.

#### Scenario: Approval names item and destination

- **WHEN** an approval question names a `files_restore` call for a trashed file with an explicit visible parent or a fully visible original chain
- **THEN** it shows that item's name and the allowed destination folder's name, saying when the main folder is the fallback and that anyone who can view the destination folder can see the item

#### Scenario: Approval hides invisible names

- **WHEN** the caller cannot view the trashed item or its destination folder
- **THEN** a hidden or missing item gets the same fixed generic label with or without an explicit parent, no hidden folder name appears, and current authorization is still checked before the restore runs

#### Scenario: Known trashed explicit destination stays generic

- **WHEN** an explicit parent is a trashed folder whose whole chain the caller can view
- **THEN** the prompt uses the generic folder wording rather than its name

#### Scenario: Long names keep destination visible

- **WHEN** the item and destination names are long Unicode strings above the host target limit
- **THEN** both names are bounded independently and the question still shows the destination and that the restore is visible there

### Requirement: Restore approval hidden original folder

Without explicit `parent`, `files_restore` SHALL check the original folder's visibility before liveness. A hidden or missing original folder SHALL use invariant wording `"{item} into its original folder, or the main folder if that folder is gone."` A visible original folder below a hidden ancestor SHALL keep its name in neutral wording `"{item} into {folder}, or the main folder if that folder is gone."` in every state. Neither branch SHALL name the space root.

#### Scenario: Hidden original folder prompt is invariant

- **WHEN** a directly shared trashed item's hidden non-root original folder is live and then trashed
- **THEN** the whole approval text is identical before and after, names the item, uses original-or-main wording, names no hidden folder or root, and keeps the visibility warning

#### Scenario: Hidden main folder shares the item filename

- **WHEN** a directly shared trashed item sits in the hidden main folder, which cannot itself be trashed, and shares its filename
- **THEN** its prompt is identical to one in a hidden non-root folder with the same filename apart from the item ID, uses original-or-main wording, names no root, and keeps the visibility warning

#### Scenario: Visible folder below hidden ancestor keeps its name

- **WHEN** a visible original folder below a hidden ancestor is live and then hidden ancestor or folder state changes
- **THEN** the whole approval text is identical, keeps that visible folder's name with neutral main-folder wording, names no hidden or root folder, and keeps the visibility warning

### Requirement: Restore approval liveness privacy

Only a fully visible original chain MAY use liveness to select the detailed destination wording. Explicit visible folder names SHALL not vary with hidden ancestor liveness, and every branch preserves the destination visibility warning without bypassing confirmation or authorization.

#### Scenario: Explicit visible folder below hidden ancestor

- **WHEN** an explicit visible destination folder has a hidden ancestor that is live and then trashed
- **THEN** the Files approval target text is identical and keeps the explicit folder's name; the host may add its own named-object line for the explicit parent

### Requirement: Permanent deletion and emptying

`DELETE /api/files/v1/trash/{id}` and `DELETE /api/files/v1/spaces/{space_id}/trash` SHALL delete trashed nodes and their subtrees permanently for callers holding `delete` on each node: release blob references, remove authorization tuples and share links, remove search documents, publish `deleted` events and delete the rows. Subtrees of at most 500 nodes SHALL be deleted in the request (204); larger ones and emptying SHALL answer 202 with a job.

#### Scenario: Delete one item permanently

- **WHEN** a member deletes a trashed file permanently
- **THEN** the response is 204, the file is gone from the trash, its share links stop working and event `dev.stube.files.file.deleted` is published

#### Scenario: Empty a large trash

- **WHEN** a member empties a trash holding 20 000 nodes
- **THEN** the response is 202 with a job, the listing is empty at once, and when the job is done no row of those nodes remains

#### Scenario: Permanent delete without permission

- **WHEN** a member deletes permanently an item they can view but not delete
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried emptying

- **WHEN** the client repeats emptying with the same `Idempotency-Key`
- **THEN** the stored 202 with the same job is returned

### Requirement: Permanent deletion over MCP

`files_delete_permanently` and `files_empty_trash` SHALL behave as the REST endpoints and SHALL be destructive tools that require confirmation.

#### Scenario: MCP requires confirmation

- **WHEN** an agent calls `files_empty_trash` through a client that cannot elicit and holds no unattended-write approval
- **THEN** the tool fails with problem type `urn:stube:problem:mcp:confirmation-required`

#### Scenario: REST and MCP delete alike

- **WHEN** a confirmed `files_delete_permanently` and a REST `DELETE /trash/{id}` each delete one trashed file
- **THEN** both files are gone and both published `dev.stube.files.file.deleted`

### Requirement: Trash retention

Trashed nodes SHALL be deleted permanently once they have been in the trash longer than the household setting `trash_retention_days` (1–365, default 30), by a daily job per household.

#### Scenario: Retention elapsed

- **WHEN** a file has been in the trash for 31 days in a household with the default setting
- **THEN** the next daily run deletes it permanently and publishes `dev.stube.files.file.deleted`

#### Scenario: Retention setting by a member

- **WHEN** a household member patches `trash_retention_days`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`
