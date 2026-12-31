---
title: Set up Stube, back it up and restore it
description: Start with Compose, schedule backups and practise a restore.
slug: set-up-and-back-up
---

# Back up and restore a Compose household

Use a server image built from this revision for all commands. Run them in
`deploy/compose` on a host with Docker Compose. This procedure covers the
standard local blob store. It does not back up an S3 backend. Host commands such
as `findmnt` and `sudo install` are written for a Linux host.

## Prepare a separate copy

1. Run `./init.sh`. In `.env` set `STUBE_SERVER__PUBLIC_URL` to your HTTPS
   origin, or `http://127.0.0.1:8080` for a local drill. Set `STUBE_IMAGE` to
   the tested image. Start with `docker compose up -d --wait`.
2. Read the one-time token privately with `docker compose exec -T stube cat
   /data/setup-token`. Open `/setup?token=TOKEN` on that origin, create the
   household and finish enrolling a sign-in method.
3. Save the master key separately on encrypted offline storage. The example
   refuses to overwrite an existing file. Check the command succeeded and
   the file is nonempty. Refresh the copy after key rotation. Never store it
   with the backup sets: the key unlocks the sealed values in them, so one
   lost or stolen drive would hand over both.

   A backup set does not contain your settings. Keep `.env` (public URL, image
   and backup path), the Compose files and any configuration of your own with
   your recovery notes.

   ```sh
   (umask 077; set -C; docker compose exec -T stube cat /keys/master.key > /media/safe/master.key)
   test -s /media/safe/master.key
   ```

4. Mount encrypted storage on a different device. Stube does not encrypt a
   backup set; it only restricts file permissions (0600 and 0700). Anyone who
   can read a set can read your household's files and database. Confirm the device with
   `findmnt -T /mnt/offsite` before creating anything. Create a dedicated
   private directory owned by the container user (default UID/GID 10001).
   The marker helps detect a missing mount. It cannot prove where a path lives.

   ```sh
   sudo install -d -o 10001 -g 10001 -m 0700 /mnt/offsite/stube
   sudo touch /mnt/offsite/stube/.stube-backup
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

The first copy starts at once and takes seconds for a small library; run
`copies logs` again if it is not there yet.
Look for **verified scheduled backup** and a path. Confirm the same directory
exists on the other device. Substitute its name for SET below. A directory
without a complete manifest is unusable. Both manual and scheduled runs check file hashes and
archive readability before publishing the manifest. Only a separate restore proves that you can recover.

```sh
copies exec -T backup stube backup verify /backups/scheduled/SET
```

On success it prints only the set's path and exits with status 0.
Before you unmount or unplug the drive, stop the scheduler with
`copies stop backup`. After you reconnect it, run `copies up -d --no-deps backup`.

For an immediate
additional set run `copies exec -T backup stube backup create --with-blobs`.
It prints a path under `manual`. Manual sets are never pruned automatically.

## When was the last good backup?

As an instance admin, open **Admin → Backups** on the web or **Settings → Backups** in Stube Hub.
You do not need to manage the household.

![Admin, Backups: the last good backup was 3 hours ago](../images/admin/backups.png)

Select **Check again** after a repair.
Look for a new successful backup. A failed attempt can leave an older success on screen.
Choose **How to recover** to review the offline steps before asking the host operator to proceed.
A recorded success tells you when the backup was made. Only verification can tell you whether the set is still usable.
If PostgreSQL was down, the attempt may appear only in `copies logs backup`.
After PostgreSQL returns, check those logs for a new verified run and refresh
the last good backup in Admin or Hub. For the last recorded attempt time,
read `backup.last_attempt_at` from `GET /api/v1/system/backup` or MCP
`core_backup_status` when `backup` is present.
The web app also tells instance admins unasked when the destination is full or no good backup is recent.

## When the destination is full

The log and a manual run say that the backup destination is full. No backup was
made and no earlier one was removed. Free space there, or set
`STUBE_BACKUP_PATH` to another destination that holds a `.stube-backup` marker.
Lowering `STUBE_BACKUP_KEEP` alone does not help: old sets are pruned only after
a successful run. The destination keeps an empty `.stube-backup-full` file, dated
when it happened, until a backup attempt ends otherwise.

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

Restore with the server image that made the backup, or a newer one. If a newer
server wrote the database in the set, an older server refuses it before writing
anything and tells you to update.

A restore takes the server back to the moment of the backup. Everything done
later is lost on the server, and things deleted later come back. Security
changes are undone too: removed members, ended shares, signed-out sessions,
deleted app passwords and changed sign-in methods are as they were then. Review
and redo those changes before you let others in.

1. Copy the Compose files to the replacement, run `./init.sh`, set the same
   public origin, tested image and backup path, and mount the saved sets.
   Leave optional profiles off. Set `STUBE_DB_VOLUME_NAME` to a new unused
   name. Start only PostgreSQL, then provision the application login.

   Set the other values as in the saved `.env`, including `STUBE_PORT` if the
   public origin contains a port, except three for now: leave
   `COMPOSE_PROFILES` empty and leave out the `COMPOSE_FILE` line, so that no
   scheduler starts, and keep `STUBE_BIND` at `127.0.0.1`, so that the port is
   not open to your network. The container user (UID/GID 10001 by default)
   must be able to read the set, or verify and restore refuse it. Moving the
   drive keeps the owners. If you copy the set instead, use `sudo cp -a`, or
   afterwards run `sudo chown -R 10001:10001 /mnt/offsite/stube`.
2. Run deep verification and restore with the separate offline key. Replace
   SET with the verified directory name, or replace the whole `scheduled/SET` suffix with `manual/SET` for a manual copy.
   Set names are timestamps, newest last: `sudo ls /mnt/offsite/stube/scheduled`.
   `verify` and `restore` each print the set's path and exit with status 0 on success.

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
   any failure keep the replacement offline.

   A restore that failed after it loaded the database, placed files or wrote the
   key cannot simply be run again. The next try says that this server already
   holds data; your saved key is not the problem. The backup set is untouched:
   restore only reads it, through a read-only mount. If the server is still
   running, restore refuses earlier, tells you to stop Stube and its workers, and
   changes nothing.

   To start over with empty volumes, run this in `deploy/compose` **on the
   replacement host only, never on the host that holds your live data**:

   ```sh
   docker compose down --volumes
   ```

   It deletes every named volume of this Compose project, including the
   database (also under the name in `STUBE_DB_VOLUME_NAME`), data and keys. The
   backup directory is a host directory, not a volume, so it stays. Then repeat
   the commands above from `docker compose up -d --wait db`. Do not delete
   anything in the backup directory, and keep your offline master key.
3. A restore brings back access that you ended after the backup. Before you
   start the server, make sure that only your own device can reach it: if a
   reverse proxy or DNS name leads to this host, block everyone else there. Keep
   it that way until you have finished the first list below.

   Only after successful restore, run `docker compose up -d --wait`. Sign in as
   each person. Compare downloaded bytes with your originals, check the album
   contents and shared file, and confirm the private document remains hidden.
   Record the date and set you restored separately from the last backup time.

   Web sign-ins that were live at the backup work again unless they have
   expired, even ones signed out later; newer ones do not. Apps may ask you to
   sign in again. Removed members, ended shares, lowered roles, revoked
   invitations, and changed passwords and passkeys are as they were at the
   backup.

   Before you let others in:

   - For yourself, open **Settings → Sessions and devices** on the web and choose
     **Sign out everywhere**.
   - For each other person, choose **Sign out** under **Admin → Members**. An
     owner can do this for everyone else, an admin only for members and guests.
     It covers that household only.
   - In both dialogs, tick the box that also revokes app passwords and access
     tokens if any were deleted after the backup: those work again too.
   - Remove members, end shares, lower roles and revoke invitations again.

   If someone changed a password because another person knew it, have them
   change it again from your device first. Then let the others in: set
   `STUBE_BIND` back to its saved value, run `docker compose up -d --wait` and
   remove the block in the proxy. Ask each person to choose **Sign out
   everywhere** and to change passwords or remove passkeys again where they had
   done so.

4. Turn backups back on. Nothing backs up the replacement until you do. Set up
   the marked destination as in step 4 of [Prepare a separate
   copy](#prepare-a-separate-copy); the same drive works. Define `copies` and
   run `copies up -d --no-deps backup` as in step 6 there. On the same destination
   a recent scheduled set, such as the one you restored from, counts: the
   scheduler makes no copy and logs nothing until that set is as old as the
   schedule, 24 hours by default. So take one now. The command prints a path under
   `manual`. On a new destination the scheduler starts a copy at once instead, so
   wait for that one. On the old destination its later runs remove old scheduled
   sets beyond `STUBE_BACKUP_KEEP`, including the old server's: copy elsewhere any
   set you want to keep.

   ```sh
   copies exec -T backup stube backup create --with-blobs
   ```

   Then put `COMPOSE_FILE` and `COMPOSE_PROFILES` back as in the saved `.env`,
   so that [updates](#what-an-update-does) make their copy again.

## Going back to an older version

An older server refuses to start on a database that a newer one has already
changed. It stops before it writes anything, and its log says that the database
was migrated by a newer version of Stube. This is deliberate: the older server
cannot know what the newer one changed, so it does not guess. Do not edit the
database to make it start.

The way back is a copy made **before** the update, together with the older
image. With a backup destination, the update makes that copy for you.

### What an update does

Update like this, with the Compose files of the new version in place:

```sh
docker compose pull &&
docker compose run --rm --no-deps upgrade &&
docker compose up -d
```

Keep the `&&`: a block pasted without it runs `up -d` even when the step failed.

The second command is the `upgrade` step on its own. It looks at the database
before anything else changes. If the new version changes the database, it writes
a copy of the database only (no files) to `pre-upgrade/` in the backup
destination and reads it back to check it. A new install, or an update that
changes nothing in the database, makes no copy. Only after it succeeded does
`up -d` replace the server. **Admin → Backups** says whether the last update had
a copy. **Settings → Backups** in Stube Hub says the same.

The copy takes time: about 40 seconds for a library of 200,000 photos, and
proportionally more for a larger one. The old server answers all that time, so
let it finish. `up -d` runs the step a second time, which makes a second copy of
the same state and replaces the first; the server is replaced during that second
run, so plan for that time as well.

Plain `docker compose up -d` works too, but if the copy fails it can leave the
server stopped: Compose replaces the old server's container before it knows that
the step failed. Running the step first avoids that.

The Compose commands above stop the old server before the new one starts. In a
manually managed or multi-process install, stop every old server and worker
before the new server starts migrations. Do not let old and new writers run at
the same time once core/jobs migration 7 is applied: it changes the `jobs_dedup`
index, and the old binary's shared `INSERT` still names the three-column
`ON CONFLICT (household_id, kind, dedup_key)`, which can no longer be inferred,
so every old-binary job enqueue fails, including requests without a dedup key.
To roll back, restore the pre-upgrade copy with the older version as in
[Go back](#go-back).

`--no-deps` leaves the database service alone, so the step uses the database
that already runs, whatever image it has. A new database image of the same
PostgreSQL major version is then replaced by `up -d` as usual. A new
PostgreSQL major version is not an update of this kind: the release notes say so
and name the steps (a restore into a new volume, see `STUBE_DB_IMAGE` in
`.env.example`).

- **The destination must be applied to the update too.** Put the backup overlay
  in `.env`, so that the commands above see it as well: set `STUBE_BACKUP_PATH`
  and `COMPOSE_FILE=compose.yaml:compose.backup.yaml` (and
  `COMPOSE_PROFILES=backup` if you also run the scheduled backups).
- **No destination:** the update goes on without a copy and says so in the log of
  the `upgrade` service. **Admin → Backups** says that the last update ran without
  one.
- **A destination that cannot take the copy** (the marker file is missing, the
  disk is full or not mounted): the step stops with a message before the database
  or the files are changed, and the old server keeps running. Fix the destination
  and run the commands again. To update anyway, without a copy, set
  `STUBE_UPGRADE__WITHOUT_COPY=true` in `.env`; **Admin → Backups** then shows a
  warning.
- **You need the new Compose files.** Take the `deploy/compose` folder of the
  version you update to, not only its image. If you change `STUBE_IMAGE` and keep
  your old `compose.yaml`, the update goes on as before and makes no copy.
  **Admin → Backups** then says that the last update ran without the copy step.
  The same holds for a single container that you update by hand.

The copy holds the database, not the files. An update does not touch your
files, and blob clean-up deletes nothing unless you set `blobs.gc_delete`. If
you set it, a file deleted after the copy may be gone from the file store when
you go back; the restore lists such files.

The step run on its own makes its copy while the old server still runs, so what
people add during it is not in that copy. The copy that counts is the one `up -d`
makes: when the image changes, Compose stopped the old server before it started
the step (in a real update it stopped 0.7 s after `up -d` began, and the step
started at 1.0 s), so that copy holds what people added since the first one. A change made after the server
stopped is not in either.

### Go back

You need the set name (see `pre-upgrade/` in the destination; the newest one of
the state you want), the older image **and the Compose files of that older
version**. Compose files of a newer version run `stube upgrade`, which an older
image does not have: the `upgrade` step then fails with the message
"unknown argument `upgrade`", and the server does not start (one that already runs
keeps running).

1. Stop the newer stack: `docker compose down` (without `--volumes`).
2. Restore with the **newer** image, because only it can read a copy made before
   an update. Leave the files and keys in place and restore into a new, empty
   database volume: set `STUBE_DB_VOLUME_NAME` in `.env` to a new unused name,
   keep `STUBE_IMAGE` on the newer image, and run:

   ```sh
   recover() { docker compose -f compose.yaml -f compose.recovery.yaml run --rm -T --no-deps --entrypoint stube upgrade "$@"; }
   docker compose up -d --wait db &&
   docker compose run --rm --no-deps upgrade &&
   recover backup verify /recovery/pre-upgrade/SET --deep &&
   recover restore --from /recovery/pre-upgrade/SET --keep-files
   ```

   `--keep-files` restores the database and leaves the file store alone. If the
   content of a file in the restored database is missing from the store, the
   restore lists the first ten by household and hash and exits with status 3.
   The database is restored in that case; the message says so.
3. Switch to the older version: put the Compose files of that version in place,
   set `STUBE_IMAGE` to the older image, and run `docker compose up -d --wait`.
   Compose warns that the previous database volume does not match the file;
   that is expected. Keep that volume until you have checked the result.

What you get is the server as it was at the moment of the copy, with the same
sign-in methods, files, photos and albums. Everything added after the copy is
gone with it, as in any restore (see the notes above). **Photos added after the
copy may exist only on a phone**: read [After a restore: phones and
computers](#after-a-restore-phones-and-computers) before anyone syncs again. A
change that you want to keep has to be made again by hand once the older server
runs.

## After a restore: phones and computers

Phones and computers may have to sign in again.

### Photos on a phone

**Do not delete photos or videos added after the backup from the phone until
Photos has checked them with the restored server.** The phone may hold the only
copy.

Open Photos, choose **Account**, then **Backup**, and let the check finish. The
screen says that the server was restored, and Photos sends the missing items
again. Until the check is finished, the screen does not say that anything is
backed up. If it says nothing about a restore, update both the server and
Photos before you delete anything.

Photos cannot resend items that are no longer on the phone or no longer part of
what you back up. It also cannot resend what you shared to Stube from another
app, so share those items again. [Photos getting
started](../photos-getting-started.md) describes
the check.

### Linux desktop command

The [Linux command](../linux-folder-sync.md) has no restore check. Stop it
before you restore. Before you run it again, copy the whole `~/.stube-linux`
folder somewhere else. Your documents are in `~/.stube-linux/Documents-*/`.

On the next run:

- A document that had synced, and was changed after the backup, is **replaced**
  in that folder by the older server version. The command moves the newer copy
  to a `~/.stube-linux/Previous-*/` folder and prints the path.
- A document that the restored server no longer has stays on the computer. The
  command reports `Missing or moved in Files`. If you chose `tree` or `both`, it
  reports `Rename or deletion unsupported` instead and stops the whole check.

Copy back what you need, then
[disconnect and pair again](../linux-folder-sync.md#stop-or-recover).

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
For a drill across two machines, `deploy/tests/replacement_drill.py` creates the
household on the first and checks it on the second; its header says how.
CI runs it in the release's PostgreSQL image through
`deploy/tests/recovery_ci.sh`, which says how to do the same.

<!-- contributors -->

### Check the report on a phone

Use a test instance and synthetic accounts. Sign in as an instance admin in Hub
and on the web. Compare **Settings → Backups** with **Admin → Backups**
after a scheduled run. The web view shows elapsed time and Hub shows local
time. After the disconnected-storage drill above, select **Check again**
in each client. Confirm that a recorded failure leaves the earlier success
visible. Open **How to recover** without leaving either client.

Repeat with an ordinary member and confirm that no report appears. Remove
the first account’s instance-admin role, return to its existing sessions
and select **Check again**. Neither client should retain the previous report.
This check exercises the signed-in clients. Only the separate restore drill
tests whether the saved set and key work together.

<!-- /contributors -->

<!-- contributors -->

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
VITE_GUIDE_SHOTS="$PWD/docs/images/admin" \
  pnpm exec vitest run --project system-browser guide-pictures
```

<!-- /contributors -->
