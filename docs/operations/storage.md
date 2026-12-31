---
description: What to do when uploads wait because the disk with your files is missing.
slug: storage-is-missing
---

# Uploads wait because storage is missing

Stube keeps the content of files and photos in one folder, or in one S3 bucket. If
that folder is on its own disk and the disk is not mounted, the folder is still
there, but empty. Stube notices this and does not store anything in it. Uploads
wait until storage is back. Phones keep their files and try again by themselves.
In the browser, a failed upload stays in the list with **Retry**. Whoever opens or
sends a file meanwhile reads: **Storage is not available right now. Try again
later.**

The server log says at the start: **uploads wait until storage is back**.

## Bring the disk back

1. Find the folder. It is `blobs.path` in the configuration, by default `blobs`
   in the data folder of the server.
2. Check that the right disk is mounted there, for example with
   `findmnt -T FOLDER`. The folder holds a `v1` folder with your files and a small
   file named `.stube-storage`.
3. Mount the disk. If Stube runs in a container, recreate the container so that it
   sees the disk: `docker compose up -d --force-recreate stube`.

Uploads go on by themselves. You do not have to do anything in the apps.

## The marker file

The server writes `.stube-storage` into its storage at the first start. It holds
an id that the database knows too, so Stube also notices the disk of another
server. Keep the file. A backup does not contain it, and does not need to: when
your files are there, the next start writes it again.

After you restore a database and files from different times, the two ids can
differ. When your files are there, the next start takes the id of the storage and
says so in the log. If uploads still wait after a restore, restart the server
once. If they wait after that too, the files in the folder are not the ones this
database knows: restore the files that belong to it.

## If the old storage is gone for good

First check that the right disk is mounted. If the old files can still come back,
from the disk or from a [backup](backup.md), bring them back first.

Only if the old storage is really gone, tell Stube to go on with the empty one.
Create an empty marker file in the folder, as the user that runs the server, and
restart the server:

```sh
touch FOLDER/.stube-storage
```

With S3, upload an empty object with this name next to `v1`. Files that were in
the old storage stay in the lists but cannot be opened. New uploads are stored in
the new storage.

Never do this only to make uploads work again: what is stored while the right disk
is missing is hidden as soon as the disk is back.
