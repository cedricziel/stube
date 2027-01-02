# Design

## D1. One job, by the clock

`core.household-purge` is a recurring instance job of the `stube` crate, next to the module purge. It runs once a day and works from `core.households`, not from an event. A missed run is made up by the next one, and no subscriber can hold it back.

A household is due 30 days after the later of `deleted_at` and `tracked_since`. The second is a new column, `timestamptz NOT NULL DEFAULT now()`. Rows that exist at the update get the time of the update, so their 30 days start there. A newer household gets the time of its creation, which is before its deletion.

30 days is a constant, because the dialog names the number. `[identity] household_purge_after_days` never did anything. The server still accepts it with any value, ignores it, and logs one warning at start that it has no effect and can be removed.

**Why the wait also makes the purge simple.** No request, upload or job of the household is still running after 30 days. The claim query and the scheduler skip a deleted household today. So nothing has to be stopped first.

## D2. What one purge does

1. **Claim.** In one transaction, lock the household's row, check again that it is deleted and due, and set the new column `purge_started_at`. From here on it cannot be restored.
2. **Modules.** Run the `PurgeHook` of each installed module that has one, for what it keeps outside the database.
3. **Files.** Delete the prefix `v1/<household>/` in the blob store and the folder `<household>/` in staging. Stored files lie in a folder per household, so the same content in another household is another file.
4. **Rows.** See D3.
5. **The household's row.** It goes last. Foreign keys without a cascade refuse it while access or MCP rows exist.

Every step can be repeated. After a crash the row is still there with `purge_started_at`, and the next run starts again from step 2. A failure of one household does not stop the others. The run then ends as failed, and the next day's run tries again; retrying at once as well would let the runs of several days pile up.

Mounted folders: only Stube's rows about them go. The purge never calls a file operation on a mount. The mount's own setting can still list the household's ID, which says nothing about its content.

## D3. Rows, by the catalog

The sweep reads every table with a column `household_id` in the schema `core` and in every schema `m_*`. Tables that refer to others come first. The transaction depends on the policies of the table:

- instance scope, when it may select and delete there. This includes the access audit, whose trigger refuses a household's own transaction;
- otherwise a transaction of that household. Module tables, settings and records have no instance policy.

Rows go in batches of 1,000, each with its own commit, because a long write holds back the events of the whole server (#1355). Tables that refer to themselves or to each other go in one statement, which may take ten minutes instead of the usual 30 seconds. Such a table needs an index on the column that refers to it, or the check of the foreign key reads the whole household for each row; `m_files.nodes` gets one. 200,000 files and folders then take about 8 seconds.

Deleting members and access rows writes new rows through triggers. So the sweep repeats until one pass finds every table empty. After ten passes it gives up, and the next run tries again.

A few jobs of the whole server name a household in their input, such as the one that replays events to a new subscriber. The hourly clean-up deletes them 7 days after they succeeded and 30 days after they failed, so the sweep leaves them alone.

## D4. Undo

Both commands run on the server's host, like `stube admin recovery-link`. `restore-household` clears `deleted_at`. It refuses in the first five minutes after the deletion: a request that is still running must be finished first, so that the undo ends what it saved. Members, roles, files and settings are as they were, and everybody signs in again. A household that is deleted again gets 30 days from then. Restoring refuses an unknown household, one that is not deleted and one whose purge has started.

Deletion revokes share links, app passwords, access tokens and open invitations in its own transaction, next to the sign-ins that it revokes today. Share links belong to the access crate, so a trigger on `core.households` revokes them, like the one for a member who leaves. Restoring revokes all of them again: a household that was deleted before this change still has them, and a link made in the same moment as the deletion could be missed.

| Way in | At deletion and at the undo |
| --- | --- |
| Apps and browsers that are signed in, connected assistants | Refresh families revoked; their access tokens stop at once |
| Sign-in codes, handoffs to a web view, approved device sign-ins | Every member is marked as signed out now, so only a later sign-in counts; device requests are deleted |
| Consent for an app or assistant | Deleted, so it asks again |
| App passwords, device setup links, access tokens | Deleted, also those of service accounts |
| Secret of a service account | Removed; an admin makes a new one |
| Invitations, share links | Revoked |

Mail and push are not built yet. They are jobs, and the claim query takes none of a deleted household.

## D5. Log

One line when the purge of a household starts and one when it ends, with the household's ID and counts of rows, tables and files. No name and no content. A failure names the step, the table and the kind of error, in every run.

## D6. Data

Two columns on `core.households` and one trigger, in schema-only migrations. To roll back, drop them; an older server works with them. Nothing lands on disk. The change emits and consumes no events.

Backups keep the data until they are replaced. Restoring an older backup brings the household back as it was in it.

## D7. What this replaces

| Change | Was | Now |
| --- | --- | --- |
| `identity` 28, `files` 17.3, `api-gateway` 20, `blob-storage` 15.1 | Own purge, in part after the event | This job |
| `authorization` 14.1, `jobs-and-events` 15.2 and 15.4 | Household half open | This job; the module halves are done |
| `mcp-host` 8.3, `client-architecture` 11.3, `notifications-and-outbound` 12.3, `storage-connectors` 5.3 | Subscriber | This job |
| `search-and-activity` 5.2, `notifications-and-outbound` 22.3 | Built, never triggered | Removed with task 5.3 |
