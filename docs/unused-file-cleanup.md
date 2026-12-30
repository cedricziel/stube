---
description: Free disk space that nothing uses any more.
slug: clean-up-unused-files
---

# Cleaning up unused files

Stube keeps the content of a file for as long as something uses it: a file or photo, including one in the trash, a thumbnail, an export. When nothing has used it for `blobs.gc_grace` (7 days by default), an hourly job can remove it.

## By default the job only reports

Nothing is removed until you turn removal on. The job logs how many stored objects and bytes it would free, and exposes them on the metrics listener as `stube_blobs_gc_reclaimable_objects` and `stube_blobs_gc_reclaimable_bytes`.

## Turn on removal

Check the report first. Then set `gc_delete = true` under `[blobs]`, or `STUBE_BLOBS__GC_DELETE=true`, and restart the server. Each run removes up to 500 blobs and gives the space back to the household's quota. Removal cannot be undone. If the store refuses a deletion, that run stops.

## Leftover files

A crash or a restored database can leave files that nothing accounts for: a stored object the database has no entry for, or a partly uploaded file in the staging folder with no upload. A second hourly job looks for them, at most once a day once it has been through the whole store. It follows the same rules: it only reports unless `gc_delete` is on, and it leaves anything younger than the grace period.

A crash can also leave a database entry for a file that was never stored completely. An hourly job removes the entry after a day and gives its space back to the household. The file itself stays while removal is off. With removal on, the entry and the file go together after the grace period.

With removal on, it is also careful about what it takes for a leftover:

- After a start, the first whole pass only counts. A later pass can remove files.
- A crash leaves few leftovers. If more than 100 stored objects have no database entry, whatever their age, the job removes nothing. It logs a warning and sets `stube_blobs_gc_orphan_removal_blocked` to 1. The usual cause is a restored or copied database. There is no setting that overrides this.

The number of objects with no database entry is in `stube_blobs_gc_unaccounted_objects`.

The job looks only inside the blob store and the staging folder, and does not follow symbolic links. It keeps any file it cannot place, such as one of a household the database does not know, and counts it in `stube_blobs_gc_unrecognized_files`. The orphans it finds are in `stube_blobs_gc_orphan_files` and `stube_blobs_gc_orphan_bytes`. It never counts or removes `.stube-storage`, and it does not run while [storage is missing](operations/storage.md). It does not remove unfinished multipart uploads in S3; use a bucket lifecycle rule for those.

## Backups

A database backup older than the grace period can refer to files that are gone. If you restore such a backup, those files cannot be opened unless your backup of the blob store still has them. Keep the grace period longer than the age of the backups you expect to restore, or back up the blob store together with the database.

**Turn `gc_delete` off before you restore an older database.** The files uploaded since that backup are leftover files to the restored database. The limit of 100 protects a larger number of them, but not 100 or fewer: with removal on, those are deleted once they are older than the grace period.

Do not point a second server, such as a test copy of your database, at the same blob store with removal on. It can remove files that only the first server knows.
