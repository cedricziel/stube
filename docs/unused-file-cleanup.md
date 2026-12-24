# Cleaning up unused files

Stube keeps the content of a file for as long as something uses it: a file or photo, including one in the trash, a thumbnail, an export. When nothing has used it for `blobs.gc_grace` (7 days by default), an hourly job can remove it.

## By default the job only reports

Nothing is removed until you turn removal on. The job logs how many stored objects and bytes it would free, and exposes them on the metrics listener as `stube_blobs_gc_reclaimable_objects` and `stube_blobs_gc_reclaimable_bytes`.

## Turn on removal

Check the report first. Then set `gc_delete = true` under `[blobs]`, or `STUBE_BLOBS__GC_DELETE=true`, and restart the server. Each run removes up to 500 blobs and gives the space back to the household's quota. Removal cannot be undone. If the store refuses a deletion, that run stops.

## Backups

A database backup older than the grace period can refer to files that are gone. If you restore such a backup, those files cannot be opened unless your backup of the blob store still has them. Keep the grace period longer than the age of the backups you expect to restore, or back up the blob store together with the database.
