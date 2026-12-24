# Back up and restore a Compose household

Use a server image built from this revision for all commands. Run them in
`deploy/compose` on a host with Docker Compose. This procedure covers the
standard local blob store. It does not back up an S3 backend.

## Prepare a separate copy

1. Run `./init.sh`. In `.env` set `STUBE_SERVER__PUBLIC_URL` to your HTTPS
   origin, or `http://127.0.0.1:8080` for a local drill. Set `STUBE_IMAGE` to
   the tested image. Start with `docker compose up -d --wait`.
2. Read the one-time token privately with `docker compose exec -T stube cat
   /data/setup-token`. Open `/setup?token=TOKEN` on that origin, create the
   household and finish enrolling a sign-in method.
3. Save the master key separately on encrypted offline storage. The example
   refuses to overwrite an existing file. Check the command succeeded and
   the file is nonempty. Refresh the copy after key rotation. Keep the image
   reference, Compose files and configuration with your recovery notes.

   ```sh
   (umask 077; set -C; docker compose exec -T stube cat /keys/master.key > /media/safe/master.key)
   test -s /media/safe/master.key
   ```

4. Mount encrypted storage on a different device. Confirm the device with
   `findmnt -T /mnt/offsite` before creating anything. Create a dedicated
   private directory owned by the container user (default UID/GID 10001).
   The marker helps detect a missing mount. It cannot prove where a path lives.

   ```sh
   sudo install -d -o 10001 -g 10001 -m 0700 /mnt/offsite/stube
   sudo -u '#10001' touch /mnt/offsite/stube/.stube-backup
   ```

5. From **Admin → Invitations**, invite a second person. Add a private
   document, share a different file with them and put a photo in an album.
   Use synthetic files for a rehearsal.
6. Set `STUBE_BACKUP_PATH=/mnt/offsite/stube` in `.env`. Start the scheduler.
   It takes a full portable copy when due, by default every 24 hours, retaining
   seven scheduled sets. Set `STUBE_BACKUP_SCHEDULE` to whole hours such as
   `12h` or `off`, and `STUBE_BACKUP_KEEP` to a positive count.

   ```sh
   copies() { docker compose -f compose.yaml -f compose.backup.yaml --profile backup "$@"; }
   copies up -d --no-deps backup
   copies logs --tail 20 backup
   ```

Look for **verified scheduled backup** and a path. Confirm the same directory
exists on the other device. Substitute its name for SET below. A directory
without a complete manifest is unusable. The scheduler checks checksums and
archive readability. Only a separate restore proves that you can recover.

```sh
copies exec -T backup stube backup verify /backups/scheduled/SET
```

For an immediate
additional set run `copies exec -T backup stube backup create --with-blobs`.
It prints a path under `manual`. Manual sets are never pruned automatically.

## When the destination disappears

Check `copies ps` and `copies logs --tail 20 backup`. A missing marker or
storage error makes the scheduler unhealthy. The first retry is in 15 minutes
and subsequent delays double up to six hours. If the mount was absent at
startup, Compose may refuse to create the container. Remount the original
device, verify the path and marker, then run
`copies up -d --no-deps --force-recreate backup` to bind the device again.
A recent successful set suppresses another scheduled run until due. Use the
manual command to test immediately. Never recreate the marker on an empty
local directory to silence the error.

## Recover on an empty replacement

Use a **new host** and empty volumes. Keep the old host offline. Use only a
trusted backup because a dump contains executable SQL. Checksums cannot
authenticate a set whose manifest was also replaced.

1. Copy the Compose files to the replacement, run `./init.sh`, set the same
   public origin, tested image and backup path, and mount the saved sets.
   Leave optional profiles off. Set `STUBE_DB_VOLUME_NAME` to a new unused
   name. Start only PostgreSQL, then provision the application login.
2. Run deep verification and restore with the separate offline key. Replace
   SET with the verified directory name, or replace the whole `scheduled/SET` suffix with `manual/SET` for a manual copy.

   ```sh
   docker compose up -d --wait db
   docker compose run --rm --no-deps upgrade
   recover() { docker compose -f compose.yaml -f compose.recovery.yaml run --rm -T --no-deps --entrypoint stube upgrade "$@"; }
   recover backup verify /recovery/scheduled/SET --deep
   recover restore --from /recovery/scheduled/SET --key-file /dev/stdin < /media/safe/master.key
   ```

   Deep verification restores to a temporary database and checks isolation,
   row counts, key fingerprints and the object inventory. Restore refuses an
   occupied database, active application sessions or existing blob tree. On
   any failure keep the replacement offline. If the dump was committed before
   a later check failed, start again with new empty volumes.
3. Only after successful restore, run `docker compose up -d --wait`. Sign in as
   each person. Compare downloaded bytes with your originals, check the album
   contents and shared file, and confirm the private document remains hidden.
   Record the date and set you restored separately from the last backup time.

## Coverage

The dump includes accounts, access rules, albums, shares and embeddings.
Local objects include originals and stored derivatives such as thumbnails,
previews and transcodes. Back up external read-only media separately and
reconnect the same mount IDs. Model files, geographic datasets, staging and
scratch are excluded. Re-fetch models and geographic data when needed.
The separate master key is essential for sealed values.

On TrueNAS take recursive periodic snapshots of the common dataset containing
db, data and keys. PostgreSQL replays its WAL on startup for crash consistency.
Stop the app, roll all datasets back to the same snapshot and restart. Never
combine an older blob tree with a newer database. Immutable blobs allow a
newer blob snapshot within the database snapshot's GC grace period, with
extra objects left for cleanup. Use logical sets for another host or a
supported PostgreSQL major change.

Developers can repeat the synthetic local drill from the repository root
with `bash deploy/tests/recovery.sh` after building the server and Photos
sandbox, with PostgreSQL tools, pgvector and the server's media tools installed.
