# Rehearse a restore with the Photos app

A manual check that the Photos app notices a restored server and sends back what it
lost. It takes a disposable server, a real backup and restore, and a freshly wiped
Android emulator. All data is made up. It is not run by CI.

## Before you start

- Docker with Compose, `adb` and `python3` on the host.
- A freshly wiped emulator. Other pictures on it change the counts below.
- A server image of `main` that lists restores (`restores` on
  `GET /api/v1/me/households`) and has `POST /api/files/v1/nodes/exists`. Without
  both, the app leaves the backup as it was.
- A **debug** build of Photos from the same commit (`flutter run` in
  `clients/apps/photos`). Only a debug build accepts plain `http` on loopback.

```sh
export STUBE_IMAGE=ghcr.io/cedricziel/stube:sha-<full commit of main>
r=deploy/tests/restore_rehearsal.sh
```

The server listens on `127.0.0.1:18123` (`STUBE_REHEARSAL_PORT`). Its files are in
`~/.stube-rehearsal` (`STUBE_REHEARSAL_DIR`), which Docker must be able to mount.
Its containers and volumes are named `rehearsal-<random>`.

Chrome on Android drops the server's `__Host-` session cookie over plain `http`, so
`connect` puts a small proxy on port 18124 (`STUBE_REHEARSAL_PROXY_PORT`) between
the emulator and the server that renames the cookie. `down` stops it.

The whole guide was run from start to end with the server and the app of
`bbca21aaa` on Android 16, with a proxy like this one. Every expectation held.

## Steps

1. `$r up`. Open the printed setup link in a browser on the host, create the
   household and add a sign-in method.
2. `$r connect`, then `$r before`. In the app, connect to
   `http://127.0.0.1:18123`, sign in, allow access to all photos, and set up backup
   with **All time** and **Keep backing up automatically** on. In **Backup
   The backup starts by itself after set-up. In **Backup settings**, turn on
   **Create my phone albums in Stube** and press **Save**. Press **Back up now**.
   - Expect: **Backup** says **Backup is up to date**. **Albums** has `Pictures`
     and `RehearsalOld`.
3. `$r backup`. It ends with `Backed up:` and the set's path.
4. `$r after`, then **Back up now**.
   - Expect: **Backup is up to date**. **Albums** now also has `RehearsalNew`, and
     `RehearsalOld` holds three pictures: `before-album`, `after-join` and the older
     `before-join`.
5. `$r delete` removes `after-delete` from the phone, not from the server.
6. Force-stop the app (`adb shell am force-stop dev.stube.photos`), then
   `$r restore`. It ends with `Restored`.
7. Open the app.
   - Expect: "Sign in again to view your library."
8. Sign in with the same account and open **Backup**.
   - While it checks, it says "The server was restored from an older backup.
     Checking that your photos are still there…", usually too briefly to see.
   - Expect when it is done: "The server was restored. 3 items were missing and
     will be sent again." and "1 item is gone from the server and Stube can’t find
     it on this phone.", with **Dismiss**.
   - The three are `after-loose`, `after-album` and `after-join`.
9. Go back to the Library.
   - Expect: "1 item is gone from the server since it was restored." with **Open
     Backup**.
10. Wait for the backup to finish (press **Back up now** if it waits), then look at
   **Albums**, in the app or on the web.
   - Expect: `RehearsalNew` is back with `after-album`. `after-loose` is in
     `Pictures` again. `RehearsalOld` holds `before-album` and `after-join`.
   - Expect: `before-join` is **not** in `RehearsalOld`, although it is on the
     server. It was added after the backup, and the app cannot tell that apart from
     a picture you removed from the album. This is by design.
   - Expect: `after-delete` is nowhere.
11. Press **Dismiss** on **Backup**, then go back to the Library.
    - Expect: neither screen mentions the restore again.
12. `$r down` removes the containers, the volumes and the directory.

## If something differs

Keep the server running and note the step, the screen's words, and the output of
`docker compose -p "$(cat ~/.stube-rehearsal/project)" logs stube`.
