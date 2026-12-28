# Design

## Context

Tasks keeps items and chores in `m_tasks.shopping_items` and `m_tasks.chores` and named lists in `m_tasks.lists`. Items and lists carry a `revision`. Chores guard completion with the displayed due date only. Lists are never deleted.

## Decisions

### Revisions

Chores gain `revision`. Completing, editing, deleting and restoring a chore move it with `core.next_version`, so a number from before a system restore conflicts. Editing and deleting need the revision the member saw; a stale one is `409 urn:stube:problem:conflict`. Completion keeps its `due_on` contract. A chore edit sends the whole chore (`title`, `due_on`, `assignee`), and the assignee must be able to edit the household. A mistaken **Complete** is corrected by editing the date back.

### Deletion and undo

Deleting marks the row with `deleted_at` and a fresh `deletion_id`. Every read, write, export, resolver and search source skips marked rows. The response is `{deletion_id, count}`. Clearing completed marks every checked item of one list under one `deletion_id`.

`POST /deletions/{id}/restore` clears the mark for that deletion's rows and returns `{restored}`. It checks household edit access before reading anything. A row keeps its `deletion_id` after restore, so a second undo returns `restored: 0`. An unknown or expired deletion, or one superseded by a later delete of the same row, is `404 urn:stube:problem:not-found`. Restored rows keep their IDs, so they return to their place in the list.

A deletion can be undone for 30 days. The per-household recurring job `tasks.purge-deleted` runs daily and removes rows marked longer ago than that. Turning Tasks off pauses the job with the rest of the module; removing the household or the module's data removes marked rows with everything else.

### What "empty" means

A list is empty when it has no open and no completed tasks. Completed items count, because a finished packing list may still matter to someone: clear it first. Recently deleted tasks don't count, so nobody waits 30 days to remove a list they emptied. Nothing is lost by that: the list itself is only marked deleted, and undoing one of its tasks within the window brings the list back with it.

The original Shopping and Chores lists can't be deleted, because apps that don't know about named lists still add to them. Deleting a list takes the list row lock that adding a task also takes, so a task can't land in a list that is being removed.

| Refusal | Problem |
| --- | --- |
| Tasks still in the list | `409 urn:stube:problem:tasks:list-not-empty` |
| Original list | `409 urn:stube:problem:tasks:default-list` |
| Stale revision | `409 urn:stube:problem:conflict` |

### Retries

Every new mutation replays with its `Idempotency-Key` or `idempotency_key` after checking access again, like the existing writes.

### Older servers

Chore `revision` and list `deletable` are optional in the response schemas. Hub offers editing, deleting, clearing and list deletion only when lists carry `deletable`, so a server without them shows today's screen.

### Search

Tasks contributes search sources for `tasks/list`, `tasks/item` and `tasks/chore` with permission `view`, which only members who can edit the household hold. A document is the list name, item label or chore title and nothing else. Each write that changes a name, or deletes or restores a row, indexes or removes its document in the same transaction. The core rebuilds a type that a household has rows of and no documents for, so existing tasks appear without an edit. Hits resolve to the list that holds them.

### Portability, events and contracts

Household exports keep their JSON files and omit deleted rows; account exports are unchanged. List deletion waits for a running export, so an exported task never names a missing list. Tasks emits and consumes no CloudEvents. `Module` and `ModuleCtx` don't change.

### Migration

Schema-only migrations add the columns above. Roll back by restoring the pre-upgrade backup and starting the previous binary; the previous binary doesn't know the marks and would show deleted rows again.

## Risks / Trade-offs

A member can undo only from the notice that follows a delete, or with the deletion ID over REST or MCP. A screen of recently deleted tasks is left out until someone needs it.
