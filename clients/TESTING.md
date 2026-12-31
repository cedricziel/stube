# Testing the mobile apps

Look for **Stube Hub** on the home screen. The project and callback path still use `general`.

Automated coverage: `make dart-check` runs `flutter analyze --fatal-infos` and
`flutter test` for every Flutter member, and `dart test` for the pure-Dart
packages. `integration_test` suites need a device or simulator and are not part
of `make check`; the design (mobile-apps D10) describes how they start a
throwaway server.

Everything below needs a person with a device.

**Prerequisite:** the checks under "Sign-in" need a sign-in entrypoint: General's connect page (mobile-apps group 40) or Photos' onboarding (group 17). The automated tests cover the client and the platform declarations.

## Release build (Android)

- [ ] **A release build starts** — tests and debug builds are not shrunk, so only a release
      build shows a class or constructor that shrinking removed. Run
      `flutter build apk --release --target-platform android-arm64` in `clients/apps/photos`,
      install it, clear old entries with `adb logcat -b crash -c` and open it: the app starts,
      and `adb logcat -b crash -d` names no `dev.stube.photos`.

## App storage and backups (mobile-apps design D3)

The Photos and General apps each keep their server list and the accounts' records in the
application support directory's `stube/` folder. A record holds the issuer, the
subject, the household and the identity session id: not secrets (refresh tokens
are in secure storage), but private, so they must not leave the device. The
accounts' sub-folder (`stube/accounts-root/`) is handed to the app only when the
exclusion from backups is verified: an explicit yes from the iOS or macOS
Runner, or the Android manifest rules. On any failure, a missing handler, an
unexpected error or an unsupported platform the app refuses account storage and
keeps only the server list.

Automated tests check that logic, the Android rule files, the manifest and both
Apple Runner sources. The macOS target is built locally, but the checks do not
run a real backup or exercise a device. Everything below is manual and untested
until someone does it:

- [ ] **iOS: the exclusion flag is set** — run the app once on a device or
      simulator, then check the folder's `NSURLIsExcludedFromBackupKey` (for
      example with `xattr -l` on the simulator's data container, which shows
      `com.apple.metadata:com_apple_backup_excludeItem`, or by reading the
      resource value in a debug build). Also build the Runner: the Swift in
      `AppDelegate.swift` has not been compiled.
- [ ] **iOS: a failed exclusion refuses accounts** — make the Runner answer
      `false` (a debug build) and confirm the app shows no sign-in and writes no
      account file, and that a retry after fixing it enables it.
- [ ] **macOS: launch and backup exclusion** — run `flutter run -d macos` from
      `clients/apps/general`, confirm the signed-out Hub connect page appears,
      then inspect `NSURLIsExcludedFromBackupKey` on the app's support `stube/`
      directory. The native Runner must set it before account records are opened.
- [ ] **macOS: a failed exclusion refuses accounts** — in a debug build make
      the Runner answer `false` and confirm no account file is read or written;
      after fixing the answer, Retry should enable the shared sign-in screen.
- [ ] **Android 12+: cloud backup and device transfer leave the folder out** —
      `android:allowBackup` is `false`. With a debug build that sets it to
      `true`, run `adb shell bmgr backupnow dev.stube.photos` and inspect the
      transport's archive for `files/stube/`; then transfer the app to a second
      device and confirm `files/stube/` is absent there. `dataExtractionRules`
      governs both on Android 12+, also with `allowBackup="false"` for the
      transfer.
- [ ] **Android 11 and older** — with `allowBackup="false"` there is no backup
      and no transfer; with `true`, `fullBackupContent` must keep
      `files/stube/` out of both. Check on a device.

Do not change `android:allowBackup` until these have been done.

## Photos library access (mobile-apps group 12, 12.1b)

The Photos app reads the device photo library through `photo_manager` and
declares read-only access (design D7, D8). The automated tests pin the plugin's
channel traffic (the filter, the call order, that nothing prompts) and the
declarations in `AndroidManifest.xml` and `Info.plist`. What the operating
system then does needs a device. **Every item here is PENDING: nothing below is
claimed to work until a person has run it.** Use a library with a few hundred
items, including a Live Photo, a video and an edited photo.

### iPhone backup reads (mobile-apps 12.1b)

Back up to a throwaway server, then compare each file's size and hash with what
the Photos app exports as the unmodified original (the current version for an
edited item). Delete the test server afterwards.

- [ ] A HEIC photo, a video and a Live Photo (both files) arrive byte for byte,
  with location and capture date.
- [ ] An edited photo, an edited video and an edited Live Photo arrive as they
  look in Photos, with the right extension. Edit one after its backup: a second
  file with "(edited date)" appears, once.
- [ ] A real iPhone with "Optimise iPhone Storage": an item only in iCloud is
  downloaded on Wi-Fi and arrives complete. With no connection it is reported as
  not read, not as backed up. A simulator cannot show this.

### iOS limited-library validation target

This test-only entry point calls `PhotoManagerLibrarySource` with the real
`PhotoManagerPlatform`. It reads the existing permission state and enumerates
only when that state is already `limited`. It does not request permission,
invoke `PhotoManager.requestPermission*`, call `scanLibrary`, open media, access
the backup ledger, or make network requests. It compares the enumerated local
IDs against an operator-supplied exact fixture set using SHA-256 fingerprints;
matching only the count is insufficient. The validation target rechecks that
access is still limited immediately before each page request and once more
after enumeration; success requires the final check to remain limited. It fails
closed if a page-boundary check changes. The test's own validation line reports
only aggregate permission state, count, exact-set match and pass/fail; it does
not print IDs, hashes, names, contents, paths or exception messages. Flutter,
Xcode, IDEs and device diagnostics may expose `--dart-define` values or other
build details. Treat the command, build settings and all diagnostic logs as
sensitive: enter fingerprints without echo, avoid verbose logging, and do not
capture or share those logs.

The permission check and PhotoKit query cannot be made atomic by this Dart
adapter. The operating system may change access after the boundary check; its
own authorization at query time determines what PhotoKit returns. A passing
run proves the observed limited state and exact returned fixture set for that
run, not an atomic guarantee against a concurrent Settings change.

Prerequisites:

- A physical iOS device with a development build/install path available.
- In iOS Settings, grant Photos access as **Limited Access** and select the
  known fixture items. Keep a private trusted inventory of those exact items'
  PhotoKit local identifiers; prepare their lowercase SHA-256 fingerprints
  locally. Do not put identifiers or fingerprints in source control or logs.
- Enter the comma-separated fingerprint list when prompted below. An empty or
  malformed list cannot pass. Do not type the values in a shell command or
  export statement, which may be saved in shell history.

From `clients/apps/photos`, run on a Mac with Flutter on `PATH` (replace the
device UDID and use the prepared private fingerprint value):

```sh
printf 'Enter private fixture fingerprints: '
stty -echo
IFS= read -r STUBE_IOS_LIMITED_FIXTURE_SHA256
stty echo
printf '\n'
export STUBE_IOS_LIMITED_FIXTURE_SHA256
flutter test integration_test/ios_limited_library_validation_test.dart \
  -d '<ios-device-udid>' \
  --dart-define="STUBE_IOS_LIMITED_FIXTURE_SHA256=$STUBE_IOS_LIMITED_FIXTURE_SHA256"
unset STUBE_IOS_LIMITED_FIXTURE_SHA256
```

The entry point fails unless iOS reports `limited` before enumeration, every
page boundary remains limited, the complete enumerated ID set equals the known
fixture set, and the final permission read is still `limited`. A matching count
or fixture set alone is not proof of success. Do not run this target with full
access to a personal library. It has not been run on a device; device
verification remains **PENDING**.

- **Permission states, without prompts.** With access never asked, denied,
  restricted (iOS, with a Screen Time restriction), limited and full, the app
  reports each state and a scan raises no system prompt. On Android, check
  Android 12 and older, 13 and 14 or newer (partial access).
- **Limited access.** Share only some items: the scan lists exactly those, and
  the count matches. On iOS, no automatic limited-access alert appears on launch
  or during a scan (`PHPhotoLibraryPreventAutomaticLimitedAccessAlert`).
- **Denied or not asked.** The scan lists nothing and does not ask.
- **Android Activity.** Read the permission with the app in the foreground and
  from a background run: note whether the read fails without an `Activity`. A
  failure must surface as a platform failure; the permission check is never
  bypassed (the background strategy is decided with the scheduler, 15.x).
- **Live Photo pairing.** A Live Photo lists a still and a paired video. The
  video's name is derived as `<still stem>.MOV`; compare it with the video
  resource's real name in Photos, for an unedited and an edited Live Photo.
- **Order.** Items come newest first. On Android the order is by when each item
  entered MediaStore, so it is approximate; check a photo taken long ago and
  saved today.
- **Android permission flow (PENDING, never run on a device).** Nothing prompts
  on launch or during a scan. From the explanation dialog, "Not now" raises no
  system prompt; "Continue" raises the media prompt and then the location one.
  Check: allow all plus location (photos back up with their GPS EXIF intact:
  compare a backed-up file's bytes and BLAKE3 with the original); allow selected
  items only on Android 14 or newer (only those are listed and the summary says
  so); allow media but refuse location (videos back up, photos wait and the
  summary says so); deny (nothing backs up and the summary says so); on Android
  12 and older the storage prompt appears instead of the media prompts.
- **Android volumes (PENDING, nothing here has been compiled or run on a
  device).** `MediaStoreBridgePlugin.kt` lists `getExternalVolumeNames` with
  `getVersion(volume)` and reads each volume's photos and videos. With an SD
  card or secondary volume mounted, check: both volumes' items appear merged by
  when they entered MediaStore; the same `_ID` on two volumes gives two
  different `local_id`s; unmounting the card mid-scan skips it without marking
  its rows missing; Android 10 (the sort-order `LIMIT` form) and 11 and newer
  (`QUERY_ARG_LIMIT`) both page without repeats; with partial access only the
  selected items appear.
- **Undated and unusual items.** Items without a creation date, very small or
  very large images, and very short and very long videos all appear.
- **Hidden items (iOS).** Hidden photos are not listed, a known gap awaiting a
  product decision. Confirm that and note any change.
- **No writes.** The library's contents, favourites and albums are unchanged
  after a scan.
- **Android free space and leftover copies.** `StagingSpacePlugin` reports the free
  bytes of the volume holding the staging directory (inside the app's cache or files
  folder; any other path is refused). Compare its figure with Settings > Storage on a
  phone with little free space, with the folder missing, and on a device with an SD card
  as the app's external cache. Kill the app during a copy, wait past the sweep's age (or
  set it to a minute in a debug build), run `sweepStagingOrphans` and confirm that only
  the orphaned `<16 hex>.part` file goes, and that a copy still queued for upload stays.

## Automatic camera backup on physical phones ([#1599](https://github.com/cedricziel/stube/issues/1599))

**Pending on both platforms.** Run the steps in order on a dedicated iPhone
and again on a dedicated Android phone. Start with an empty, local-only
library. Keep the same library, account and server state between steps on
that phone. Stop if personal media
or a synced account is present. Use a throwaway server and fresh test account
per phone, a private device folder and a second account with no shares.
Keep the source files until comparison is complete. A host test, a simulator
or a successful manual retry cannot establish automatic recovery.

### Prepare synthetic media

On a test computer with Bash and FFmpeg including libx264, in an empty folder,
make three distinct stills and two silent clips.

```bash
for color in red blue green; do
  ffmpeg -loglevel error -f lavfi -i "color=$color:s=640x480" -frames:v 1 -threads 1 "$color.jpg"
done
for seconds in 20 60; do
  ffmpeg -loglevel error -f lavfi -i testsrc2=s=1280x720:r=25 -t "$seconds" \
    -c:v libx264 -threads 1 -preset ultrafast -crf 20 "$seconds.mp4"
done
wc -c *.jpg *.mp4
```

Set `[blobs]` `max_upload_size = "32MiB"` on the disposable server.
Check the shorter clip is below that limit and the longer above it. Adjust
the limit between their measured sizes if needed. Import without conversion
only when asked below. Verify the phone's unmodified exports against the
fixtures first. A converted input invalidates the comparison.

### Run and record

1. **Limited access.** Import red and blue. In Account → Backup → Set up
   backup allow only red, select All photos, All time, Wi-Fi only and
   Keep backing up automatically. Confirm only red arrives and Backup
   distinguishes the selection from the whole library. Revoke access, try
   again and verify no new bytes arrive. Grant full access including Android
   media location if requested. Verify blue arrives once. Record OS versions
   without a limited picker as unsupported.
2. **Interruption and lock.** With Photos in the background import the short
   clip. Observe upload progress on the test server. Throttle test Wi-Fi if
   necessary. Cut connectivity mid-transfer, lock the phone and restore Wi-Fi
   after two minutes while still locked. Leave it locked for 30 more minutes,
   then unlock for five minutes before opening Photos. Record when progress
   resumes and when the file arrives, including whether either required
   unlocking or reopening. Check for incomplete or duplicate files and false
   completion at each step. If no run starts within a day of import or the
   transfer remains incomplete a day after reconnecting, record that outcome
   before trying **Back up now** to diagnose foreground recovery.
3. **Stale and recovered.** After a completed run, block only the test server
   and import green. Leave automatic backup enabled and the clock unchanged.
   Reopen Backup just before and after 24 hours since completion. Expect the
   warning after a day, also on Library unless the latest wait is for phone
   network or power conditions. Record the displayed reason and time.
   Restore access, record whether green arrives automatically within a day,
   and verify completion clears the warning. Log any manual retry separately.
4. **Skipped item.** Import the long clip. Check **Not backed up** for
   “Too large for the server”. Confirm the clip is absent in Files. Repeat
   a run and check that all four eligible originals still appear exactly once.
   Verify the second account cannot list the folder or download an original.

Download the contents of `Photos/<device name>` from Files as individual
originals into an empty sibling folder named `received`. From the fixture
folder compare byte counts and SHA-256 digests, including multiplicity even
when the phone renamed a file. Keep the comparison local.

```bash
python3 - <<'PY'
from collections import Counter
from hashlib import sha256
from pathlib import Path

def manifest(files):
    return Counter((p.stat().st_size, sha256(p.read_bytes()).digest()) for p in files)

expected = manifest(map(Path, ['red.jpg', 'blue.jpg', 'green.jpg', '20.mp4']))
actual = manifest(Path('../received').iterdir())
if expected != actual:
    raise SystemExit('Missing, changed or extra originals')
print('Four matching originals')
PY
```

Record model, OS, app and server revisions, power and network settings,
elapsed times, automatic versus manual recovery, counts, comparison result
and platform limits per row. Share no identifiers, hashes, media or raw logs.
On iPhone distinguish queued background transfers from confirmed Files links
and record whether leaving the app ends a foreground run. On Android record
whether the progress notification appears and work continues under lock.
Keep an unobserved background launch marked unverified.

| Check | Physical iPhone | Physical Android |
| --- | --- | --- |
| Limited, revoked and restored access | Pending | Pending |
| Interrupted transfer and lock | Pending | Pending |
| 24-hour warning and recovery | Pending | Pending |
| Skip, byte comparison and private access | Pending | Pending |

### The notice that backup is stuck (mobile-apps A42)

Unbuilt in CI: build Photos for Android and, on a Mac, for iOS first. To see the notice without a day's wait, use a debug build with `stuckNoticeAfter` shortened; do not commit that.

- [ ] Turn the switch on: the system prompt appears then. Refuse it: the switch stays off and "Open settings" reaches the app's notification settings.
- [ ] With the server unreachable and a new photo, leave Photos and lock the phone: one notice arrives after the delay, also with the app closed, and it names no file, account or count.
- [ ] Reach the server again before the delay ends and let a backup run: no notice.
- [ ] Tap the notice with Photos closed, in the background, and behind another page of Photos (Android: while it is in the recents): Backup opens, once.
- [ ] Android only: after a tap, close Photos and open it from the recents: it opens as usual, not on Backup again. With a sign-in page open, a tap leaves it on top.
- [ ] Sign out, and separately switch account, with a notice pending: none arrives.
- [ ] Android only: restart the phone with a notice pending; it still arrives.

## Share to Photos (Android, photos-share-import group 4)

Photos is a share target for pictures and videos on Android: `.ShareReceiverActivity`
carries one `SEND` and one `SEND_MULTIPLE` filter for `image/*` and `video/*`
(no permission). It is a translucent activity in a task of its own that is never in
Recents: it hands the share to the process, takes the app's own read right on the
shared items, and starts `.MainActivity` (`singleTop`, launcher filter only) with
the launcher's own intent, so a share brings the app's task forward as it is. The
automated tests pin the manifest, the two activities as source, the grants, the
intake and the flow over fakes and a second isolate.

Ticked items were run by a person on an **emulator, Android 16**: "first build"
is the build that carried the share target on `MainActivity` (`singleTask`);
"second round" is the build with `ShareReceiverActivity` (server edge at
8c5701bba, files shared from the Files app). Not yet run on any build: passkey
sign-in, two engines, senders other than the Files app, a reboot after the
process died in the middle of a share, and an item whose provider gives no type. Use a debug build
(`flutter build apk --debug --target-platform android-arm64` in
`clients/apps/photos`), a household whose server has the Photos module, and a
gallery app with a few pictures, a video and a Live/motion photo.

- [x] **one photo** (emulator, Android 16, first build) — share one picture from
      the gallery to Photos: the app opens on the confirmation sheet, Add uploads
      it once, and it appears in the library with its original bytes.
- [x] **several photos** (emulator, Android 16, first build) — select several and
      share: the sheet counts them, and each arrives once.
- [x] **a video** (emulator, Android 16, first build) — share one, small and
      110 MB: it arrives as a video once, with identical bytes, and the staged
      copy is removed.
- [x] **a non-media item** (emulator, Android 16, first build) — share a text, a
      PDF, a contact or audio: Photos is not offered in the share sheet.
- [x] **pictures with a video** (emulator, Android 16, second round) — Android
      declares the wildcard type, each item takes the provider's own type after
      the permit and all arrive. (First build: all were refused.)
- [x] **pictures with a PDF** (emulator, Android 16, third build: a PDF, a picture and a video together with the app closed; the sheet lists the picture and the video and says "1 item is not a photo or video and was left out" with the PDF's name; Add works; a video already in the library is not added twice; no grant is left) — the sheet lists the pictures and says "1 item is
      not a photo or video and was left out: <name>"; the PDF is not uploaded.
      An item whose type the provider does not give is named as "could not be
      identified", not as a non-photo. (Second round: the PDF was left out
      without being named. The "could not be identified" text has not been run
      on a device.)
- [x] **signed out** (emulator, Android 16, first build) — share while signed
      out: the share is kept, nothing is sent, and after signing in the sheet
      appears for it.
- [x] **cold start** (emulator, Android 16, second round) — force-stop Photos, share a picture: one engine starts, the
      sheet appears (the household is known once the first token exists, with no
      need to leave and return), one upload happens. Also: confirm a share,
      force-stop the app while it uploads, open Photos again with no new share:
      the confirmed work resumes by itself. (First build: only after leaving and
      returning.)
- [x] **app open** (emulator, Android 16, second round) — with Photos open on the library, share a picture: no second
      Photos task appears in Recents, the sheet shows over the running app and
      one upload happens.
- [x] **app closed** (emulator, Android 16, second round) — force-stop Photos, share a picture: the app starts once and
      shows the sheet; Recents holds one Photos task and no share activity.
- [x] **share during the browser sign-in** (emulator, Android 16, second round) — start the sign-in, press Home while
      the browser page is open, share a picture from the gallery: the app comes
      forward on the browser page, which is still there; finish the sign-in: it
      completes in that same app and the sheet appears for the share. No second
      signed-out app is seen.
- [x] **sign-in with the launcher icon** (emulator, Android 16, second round) — start the sign-in, press Home, tap the
      Photos icon: the browser page is still there ("Sign-in didn't complete" is
      not shown).
- [x] **the shared items stay readable** (emulator, Android 16, second round; the system lists the grant as global=0x1 and drops it after Add, after Cancel and with a second share) — share three pictures from the Files
      app (a provider that grants per item) and, before tapping Add, leave the
      app for a minute: Add still copies every item; after the share ends (Add or
      Cancel), `adb shell dumpsys activity providers` / the provider's own
      permission list shows no grant left for Photos.
- [x] **second share during an upload** (emulator, Android 16, first build) —
      share again while the first is uploading: the second waits behind the first
      and both arrive once.
- [x] **cancel** (emulator, Android 16, first build) — cancel from the sheet
      (nothing is staged or sent) and cancel from the progress row while uploading
      (the upload is cancelled, the staged copy is gone, no asset is made).
- [x] **sign-out during an upload** (emulator, Android 16, first build) — sign
      out while a share uploads: the upload stops, the staged copies of that
      account are removed, and nothing of it is offered after signing in again.
- [x] **network** (emulator, Android 16, second round: 35 s in the background, airplane mode) — with Wi-Fi on all the time, put Photos in the background for
      a minute, return and share: the upload does not pause for "a connection". An
      upload that is running when the app is opened for a second share keeps
      running. Turn Wi-Fi off during an upload: it pauses for the connection and
      goes on by itself within a few seconds of Wi-Fi returning.
- [x] **password sign-in returns** (emulator, Android 16, first build) — sign in
      through the browser with a password and return to the app: the
      code reaches Photos.
- [ ] **a picture and a video of one family type together** — share a JPEG and a
      PNG together, then a JPEG with a video: the sheet lists them all, Add
      uploads each once, and the files in Files carry their own types (the type
      of a file is never `image/*` or `*/*`).
- [ ] **a network drop during an upload** — turn Wi-Fi off, wait for the row to
      say it waits, turn it on: the upload goes on by itself and finishes. Also
      make the server unreachable for a minute (stop it) during an upload and
      start it again: the upload goes on by itself, with longer waits between the
      tries, and is not tried again every few seconds while it is down.
- [x] **a hundred small pictures against the default rate limit** (emulator,
      Android 16, build e8f3e945f) — share 100 small pictures to a server with
      the default limits (per IP 300 a minute, burst 60): all arrive without a
      tap, the row never says "Paused", and the gateway's log shows a few
      refusals, not one for every waiting picture. Result: 100 of 105 shared
      pictures (the other 5 were over the cap and named on the sheet) arrived in
      74 s with 28 refusals (the build before: over 1000), and the row stayed
      "Uploading".
- [x] **more than 100 items** (emulator, Android 16, build e8f3e945f; the notice
      on top of the list since this build) — share more than 100 pictures: the
      sheet lists 100 and says how many more are over the limit for one share and
      were left out.
- [ ] **a picture whose provider denies the read** — share it with others: it is
      named as "could not be read and was left out".
- [x] **an encoded address of the app's own files cannot be shared to it** (emulator, Android 16, build bf7f37d47; the earlier bad addresses too) — the
      same with the provider's authority written with escapes
      (`content://dev%2Estube.photos.flutter.share_provider/cache/<file>`, and
      with `%64ev`): the item is left out and nothing of the app's files is
      copied (before this fix the sheet offered it and the bytes were copied).
      Result: `%2E` and `%64ev` were refused and named as left out, and the
      normal item beside them was offered.
- [ ] **the app's own files cannot be shared to it** — from a second test app (or
      `adb shell am start -a android.intent.action.SEND` with a `content://`
      address of Photos' own share provider as the stream): the item is left out
      and nothing of the app's files is copied.
- [ ] **a provider that does not answer** — share two pictures from a test app
      whose provider sleeps (does not return from `query` or `openFile`) and one
      from Files: after the limit (8 s for the name, 60 s for the open) the sheet
      shows the picture from Files and says the others "took too long to open and
      were left out"; share the same again several times, then a normal share: it
      still works, and a provider that has not returned is not asked again until
      it does.
- [ ] **the preparing screen** — share three pictures from a test app whose
      provider is slow to open (a few seconds each): after half a second a
      "Preparing the shared items…" sheet shows with Cancel, a disabled Add
      beside it and "0 of 3 items checked"; the count rises, and the same sheet
      becomes the confirmation sheet (no second sheet slides in) with Cancel and
      Add exactly where they were. Press where Add is just after the swap: nothing
      is added; after half a second Add works. Share the same and press Cancel: the
      sheet goes at once, nothing is added, nothing stays in the staging folder.
      Press Cancel as the sheet swaps in: the share is cancelled. With a screen
      reader on, the swap says "Add to Stube Photos" and the focus is on the
      sheet. A share that is ready within half a second shows no preparing sheet.
      End the session (for instance revoke it on the server) while the preparing sheet is up: it
      goes and nothing is added.
- [ ] **passkey sign-in returns** — the same with a passkey.
- [ ] **two engines** — start a share from a cold start and, at once, open the
      app from the launcher: the share is read once and only one import runs; the
      other waits ("Photos is busy with this account") or finds nothing.
- [x] **no new permission** (emulator, Android 16, first build) — Settings > Apps
      > Photos > Permissions lists no new entry after installing.

## Share to Photos (iPhone, photos-share-import group 5)

Nothing below was run on an iPhone. The automated tests pin the extension's copy,
its manifest and sheet model on a simulator, and the app's take-over of the inbox
over a real folder and queue. Use the `share` flavor of the Photos project
(`flutter build ios --flavor share`; the signed lanes build no extension), a
household whose server has the Photos module, a phone with a few pictures, a
video and a Live Photo, and a build of the app opened once while signed in.

- [ ] **the extension is offered** — Stube Photos is in the share sheet of Photos
      for a picture and a video, and not for a PDF or a contact.
- [ ] **one photo** — share it, choose Add and keep the sheet open: it says the
      upload starts when Stube Photos is opened; open the app and the photo is
      uploaded once and appears in the library with its original bytes (a HEIC
      stays HEIC).
- [ ] **several photos and a video** — the sheet counts them; each arrives once.
- [ ] **signed out, and a stale app** — sign out, then share: "Open Stube Photos
      once, then share again", nothing is copied. Sign in and share again: it
      works.
- [ ] **the share is not lost** — confirm, then force-quit the app before opening
      it: the next open uploads it.
- [ ] **an album** — pick an album in the extension: the app asks who may see it
      before adding the files; decline, and the files stay in the library only.
- [ ] **Wi-Fi first** — confirm a share on mobile data: it waits for Wi-Fi, and
      "Use mobile data for this share" sends it.
- [ ] **sign-out deletes what waits** — confirm a share, sign out from the app
      before opening it, sign in again: nothing of the old share is uploaded.
- [ ] **the session ended** — confirm a share, let the server refuse the session,
      sign in again to the same account: the share goes up; it never goes to
      another account.
- [ ] **a real Live Photo** — share one with both its parts: the library shows one
      Live Photo (the device spike of task 5.1; the guide makes no claim until
      this is run).
- [ ] **a large video** — share one of several GB: the extension stays under the
      memory limit and the copy can be cancelled.

## Screen readers on the start screens (mobile-apps group 17)

Widget tests check the semantics the Photos start screens declare (headings,
live regions, focus, labels, 48 dp targets). They do not run VoiceOver or
TalkBack, so what a person hears is manual and untested until someone does it:

- [ ] **Library selection with VoiceOver and TalkBack** — in Hub and Photos,
  choose Select above a month and select two stills. Listen for the updated
  count after each tap. Resize the window and return to a selected photo.
  Check that its day, selected state and “Deselect photo” action are clear.
  Activate it and check that the count drops to one and the action changes
  to “Select photo” without opening the viewer.
- [ ] **VoiceOver (iOS) and TalkBack (Android): the retry screens** — force each
      message (the exclusion refused, the keystore unreadable, another task using
      the account) and confirm the message is read out when the screen appears,
      focus starts on it, and "Try again" is reachable and announced as a button.
      After a tap the loading state is announced, then the result.
- [ ] **VoiceOver and TalkBack: the sign-in step** — with a signed-out account,
      confirm the heading and the reason ("You were signed out. Sign in again.")
      are read out on arrival, and "Sign in" and "Use a different address" are
      reachable in order.
- [ ] **VoiceOver and TalkBack: the address screen with a note** — with a saved
      account whose server is gone, confirm the note is read out and the address
      field is reachable after it.

## Sign-in (mobile-apps group 7)

The Photos app starts sign-in from its onboarding (group 17); the General app starts it from its connect page (mobile-apps group 40), so General can be checked now.

- [ ] **passkey and federation sign-in on a device** — sign in to the Photos app
      on a physical iOS 17.4+ device and on a physical Android 10+ device:
      first with a passkey, then with the upstream federation provider, then
      with password + TOTP. Each must open the platform browser (never an
      in-app webview), return through
      `dev.stube.photos.auth:/oauth/callback`, and land on the
      signed-in household. Repeat for the General app and its
      `dev.stube.general.auth:` scheme. Use a server on your own domain, and
      repeat for Hub on a Mac.
- [ ] **both apps installed** — with Photos and General installed on the same
      device, sign in to one and confirm the code comes back to that app only.
- [ ] **cancel** — close the browser sheet; the app returns to the sign-in
      screen with no error and nothing stored.
- [ ] **Android browser without Auth Tab** — on a device whose default browser
      lacks Auth Tab support, sign-in still completes through Custom Tabs and
      the app's scheme.

## Hub server address (mobile-apps 25.2g)

- [ ] On iPhone and Android, open Settings and choose Share server address. Check the draft in a messaging app contains only the displayed server address. Discard it without sending.
- [ ] On iPad, check the sheet opens at the Share button. Cancel and open it again.

## General Files tab (mobile-apps 25.5, 25.6)

The widget tests cover the host with a fake webview platform and a fake server (`clients/apps/general/test/files_tab_test.dart`). These need a real device and a server with the Files bundle built (`make web`):

- [ ] **Files mounts** — sign in to General, open the Files tab: "Opening Files…", then the household's folders. The platform webview keeps the `__Host-stube_web` cookie, and a create-folder request passes the gateway's CSRF rule.
- [ ] **Back** — open two nested folders, press Back (Android) or use the back gesture: Files goes to the parent folder, and only the last Back leaves Hub.
- [ ] **Tabs** — switch to Settings and back: Files keeps its folder and scroll position, with no new "Opening Files…".
- [ ] **Toast** — rename a file to an existing name: the error appears as a Hub notice and is read out by TalkBack and VoiceOver.
- [ ] **Sign-out and household switch** — with Files open, sign out, then sign in as another account: Files shows only that account's household. Repeat with a household switch.
- [ ] **Links** — a link in Files that leaves the server opens the platform browser, not the webview.
- [ ] **Upload files (Android, 25.7)** — tap "Upload files": the system document picker opens with no storage-permission prompt. Pick one file, then several (including one from a cloud provider): each reaches Files and uploads. Cancel: nothing uploads and the button works again. Open the picker, then sign out or switch households from another path and return: nothing uploads. `adb shell dumpsys package <package>` lists no storage or camera permission.
- [ ] **Upload files (macOS, 25.7a)** — in Files, choose **Upload files** and pick one file, then several; choose **Upload folder** and pick a folder with a subfolder. Each reaches Files with its content. Cancel: nothing uploads, and the window opens again. Add a picture to a note and upload one in Photos.
- [ ] **Closing a page (real iPhone, 25.5a)** — with Files open, switch the household and open Files again; then, with Files open, sign out, sign in and open Files. Each time Files opens without **Try again** and shows the household you chose.
- [ ] **Review an app address without Files (26.1p)** — in a household with only browser tabs, paste an address from Modules into **Settings → Open a link**. On Android also share it to Hub. Choose **Open** and verify that the browser waits for **Open in browser**.
- [ ] **Share a Files link (Android, 26.1b)** — in the browser or another app, share the address of a Files folder of your server to "Stube Hub" (text only; Hub does not appear for files or images). Cold (Hub not running) and warm (Hub open on another tab, then sent to the background): Hub shows "Open a link" with the address already in the field and opens nothing until you choose **Open**; then Files shows the folder. Share a link to another server, or text with extra words: the screen explains and nothing opens. Share while signed out: nothing happens and nothing opens after you sign in. After opening or closing the screen, press Home and bring Hub back from Recents: nothing reopens. Sign-in through the browser and the Files upload picker behave as before.
- [ ] **Share the web link (iOS and Android, 26.1s)** — paste a Files shortcut into Open a link, choose Review shortcut and tap the share icon. Check the sheet contains only the web address. Dismiss it and check the item stayed closed. Check the copy icon gives the same web address.
- [ ] **Copy a Files shortcut (iOS and Android, 26.1r)** — paste a folder link from Files into Settings → Open a link. Choose Copy shortcut link and check the folder stays closed. Run the shortcut on iPhone or confirm Open on Android. Check the right folder opens. Repeat with a file, then check a different server’s link offers no shortcut.
- [ ] **Copy an app shortcut (Android, 25.18)** — choose **Copy shortcut link** under an app in Modules. Use the copied URL in a shortcut tool. With Hub closed and again while it is open, verify the address appears for review and the tab only opens after **Open**.
- [ ] **Open a Files link from a shortcut (Android, 26.1c)** — build `dev.stube.general:/open?url=<percent-encoded address of a Files folder of your server>` and start it with a home-screen shortcut or `adb shell am start -a android.intent.action.VIEW -d '<link>' dev.stube.general`. Cold (Hub not running) and warm (Hub open on another tab, or in the background): Hub shows "Open a link" with the web address in the field and opens nothing until you choose **Open**; then Files shows the folder. Try `dev.stube.general://evil/open?url=…`, `…:/open?url=…&url=…`, an address that is not encoded, an address over 2048 characters and a link to another server: Hub shows nothing, or refuses it with the pasted-link message, and nothing opens. Send one while signed out: nothing happens, and nothing opens after you sign in. After opening or closing the screen, press Home and bring Hub back from Recents: nothing reopens. Confirm in the logs (`adb logcat`) that no address is printed, that Hub never shows a route error, and that sign-in through the browser still returns through the https callback. Sharing text (26.1b) behaves as before.
- [ ] **Open a Files link tapped on your server's domain (Android, 26.1e)** — use a build whose app-link domain is your server's own (`manifestPlaceholders["filesLinkDomain"]`), whose `/.well-known/assetlinks.json` names the app's package and signing fingerprint. After install, `adb shell pm get-app-links dev.stube.general` shows the domain as `verified` (otherwise `adb shell pm verify-app-links --re-verify dev.stube.general` and look again). Tap the address of a Files folder and of a file of your server in a message or the browser, cold (Hub not running) and warm (Hub open on another tab, or in the background): Hub shows "Open a link" with the address in the field and opens nothing until you choose **Open**; then Files shows it. Tap a link of the same domain to Photos, `/app/files`, `/app/system/settings` and a share page: they open in the browser, not in Hub. `adb shell am start -a android.intent.action.VIEW -d 'https://other.example/app/files/folder/x' dev.stube.general/.MainActivity` (a foreign host, sent to the activity explicitly) and the same with `http` and a Photos path: Hub shows nothing. A link with `?x=1`, one for another server, one for a folder you can't see, and one you close before it answers: the screen refuses it or nothing opens. Tap one while signed out: nothing happens, and nothing opens after you sign in. After opening or closing the screen, press Home and bring Hub back from Recents: nothing reopens. Confirm in `adb logcat` that no address is printed and that Hub never shows a route error. Sign-in through the browser still returns through the https callback, and the share (26.1b) and shortcut (26.1c) checks behave as before. With the domain unverified, or a build for another domain, the same links open in the browser.
- [ ] **Share a PDF to Hub (Android, 26.2)** — install a fresh build without overriding component settings. Check that Android offers Stube Hub for a single PDF and multiple PDFs. Use a server with a Files bundle declaring `^1.3`. With an older Files bundle the review says "No module accepts this type." and nothing uploads. Share one PDF and then three from a file manager and a mail app, cold and warm: Hub shows "Share to Stube" with the household name, the server and each file's name, and copies and uploads nothing until you choose **Send** (check `adb shell run-as dev.stube.general ls cache/share-staging` is empty, and that the server saw no upload). With one module it is shown chosen, with two you choose. Send: each file uploads once; the folder `cache/share-staging` is empty afterwards. Share a PDF while the household's Files is turned off or the session may not read it: "No module accepts this type." and nothing uploads. Fill the household's quota first: the review says which storage is full, stays open, and Send works again after space is freed. After Send, Files shows its save page (route `/save`) for the files and Back returns to the folder you were in; share a second PDF while Files is uploading something of its own: the review says Files couldn't take the files, Files keeps uploading, and after it finishes Send hands the same upload over without uploading again. Press Back while it uploads, switch household, or let the session end: the upload stops and `cache/share-staging` is empty. `adb shell am start -a android.intent.action.SEND -t application/pdf --eu android.intent.extra.STREAM file:///sdcard/Download/x.pdf dev.stube.general/.MainActivity`, the same with an image type and one with `content://dev.stube.general.x/y`: Hub shows nothing. Share a text link: the "Open a link" review (26.1b) behaves as before. Confirm in `adb logcat` that no file name or address is printed.

## General Photos tab (mobile-apps 25.8b, amendment A21)

- [ ] Open Photos → Albums and choose an owned album. Open a still, return to its album, then return to the library. Disable Photos while an album is open and resume Hub. Check that the album closes (21.1a).

- [ ] On a server with photo search, submit a name in Photos → Search, preview a match and go back twice. Turn off Photos while Hub is backgrounded with a result open. On return, check that the preview and search disappear (19.3).

The widget tests cover the shell with a fake server (`clients/apps/general/test/photos_tab_test.dart`, `native_module_mount_test.dart`) and the Library views have their own in `clients/apps/photos`. These need a real device and a server with the Photos module and some photos:

- [ ] **Library** — sign in to General, open the Photos tab: "Opening Photos…", then the household's months with thumbnails. Scroll to an older month; tap a photo: the same still preview the Photos app shows opens, and Back returns to the same place.
- [ ] **No device access** — a first launch of Hub shows no photo or storage permission prompt, Photos reads only your server (watch the server log: `GET` requests, no upload or link), and `adb shell dumpsys package <package>` lists no media permission.
- [ ] **Tabs** — switch to Settings and back: the library keeps its scroll position.
- [ ] **Sign-out and household switch** — with Photos open, switch household: the old months are gone at once and the new household's appear when you open the tab again. Sign out and in as another account: only that account's photos.
- [ ] **No access** — remove the account's `photos:read` (or its access to the household's Photos): "No access to Photos" and no photo requests.
- [ ] **Older server** — against a server whose web contract is newer than `^1`: the tab is the "Open in browser" page.
- [ ] **Send copy from Hub (25.8c)** — on Android and iOS, open a photo and cancel Send copy before confirming. Check no original was fetched. Confirm and dismiss the system sheet, then share a synthetic JPEG with Remove metadata enabled. Check the recipient gets one file without location data and Hub never requests photo library access.
- [ ] **Photos app** — the standalone Photos app's library, preview, Send copy and Save to device behave as before.

## General private-use link (iOS, mobile-apps 26.1d and 26.1n)

- [ ] **App shortcut** — choose **Copy shortcut link** under Photos in Modules and paste it into **Open URLs** in Shortcuts. Run the shortcut from a cold start and from Settings. Check that Photos opens both times. Repeat with a browser app and check that Safari waits for confirmation.

The widget tests cover the shell with a fake server (`clients/apps/general/test/scheme_link_test.dart`, with `link_intakes_test.dart` for the app root), `private_link_test.dart` covers the one strict reader that Android's review uses too, and `ios/RunnerTests/PrivateLinkTests.swift` covers the inbox; the Runner's `SceneDelegate` and `Info.plist` are only type-checked. These need a real iPhone, a server with the Files bundle and the example from `docs/general-links.md`:

- [ ] **Cold link** — sign in, force-quit Hub, run a Shortcut with the **Open URLs** action on the link: Hub starts and shows the folder in the Files tab, once.
- [ ] **Warm link** — with Hub on **Settings → Modules**, run it again: the Settings screen closes and Files shows the folder. Repeat with Hub in the background.
- [ ] **Not Hub's** — a link to another server, to a folder in another household and a link with `//open` each show a notice and leave Files where it was.
- [ ] **Same refusals as Android** — a link with a second `url`, an address that is not percent-encoded, a `+` in the address, an address over 2048 characters and a link with `#` each show the "isn't one Hub can open" notice and leave Files where it was, as the Android checks (26.1c) refuse them. A link that spells the scheme `DEV.STUBE.GENERAL:` opens like the lower case one.
- [ ] **Sign-in is untouched** — sign out and sign in again through the browser sheet while a private link sits in the Shortcut: sign-in finishes, and no link opens a page by itself.
- [ ] **Signed out** — run the link while signed out, then sign in: nothing opens, whatever the time between. Run it while signed in and switch households before it settles: nothing opens in the new household.
- [ ] **iOS prompt** — note whether iOS asks to open Hub from Shortcuts and from Safari, and update `docs/general-links.md` if it does.

## General tapped links (iOS, mobile-apps 26.1f)

The widget tests cover the shell with a fake server (`scheme_link_test.dart`, group `universal link`), `ios/RunnerTests/PrivateLinkTests.swift` covers the inbox and the activity router on the host, and `SceneDelegate`, `AppDelegate` and `PrivateLinkInbox` are only type-checked. These need a real iPhone, your own signed build with `applinks:<your server>` added to `Runner.entitlements`, and a server with `deep_links = true` (steps in `docs/general-links.md`):

- [ ] **Association** — after install, `curl https://<your server>/.well-known/apple-app-site-association` lists `/app/*` and the callback path under Hub's entry. In Notes, a pasted `https://<your server>/app/files/folder/<id>` shows the Hub banner or opens Hub when tapped.
- [ ] **Cold tap** — force-quit Hub, tap that link in Notes: Hub starts and shows the folder in the Files tab, once.
- [ ] **Warm tap** — with Hub on **Settings → Modules**, tap it again from Notes: Settings closes and Files shows the folder. Repeat with Hub in the background.
- [ ] **App address** — tap the Photos address copied from Modules in Notes, cold and from Settings. Check that Photos opens in Hub. Confirm a browser tab waits for **Open in browser** and a returned link does not reopen it.
- [ ] **Unsupported page** — tap `https://<your server>/app/photos/albums` (or Files trash): the page opens in Safari on that server and does not return to Hub. Note whether iOS shows the Hub banner on that page.
- [ ] **No loop** — repeat the tap three times quickly: Safari opens each time and Hub never takes the link back.
- [ ] **Another server** — a `/app/…` link on a second associated domain opens Safari on that domain and moves nothing in Files.
- [ ] **Denied** — a link to a folder in another household, or with Files turned off: Hub shows a notice, Files stays, Safari does not open.
- [ ] **Sign-in is untouched** — sign out and in again through the browser sheet: sign-in finishes, and no link opens by itself. Do it once with a link waiting in Notes.
- [ ] **Signed out** — tap a link while signed out: Hub shows sign-in; after sign-in more than a minute later nothing opens.
- [ ] **Not opted in** — with `deep_links` off, or on the App Store build, a tapped link opens Safari.
- [ ] **Flutter route** — on a cold tap, confirm Hub opens on its normal first page with no error banner in a debug build (`FlutterDeepLinkingEnabled` is false and the app ignores system routes).
- [ ] **Safari choice** — long-press a link and choose **Open in Safari**: later taps on that domain stay in Safari. Reset it by long-pressing and choosing **Open in Hub**.

## Getting an internal Hub or Photos build

Open Actions, choose "Apple signed archives" and Run workflow on `main`. Set app
to `general` for iOS Hub, `mac` for native macOS Hub or `photos` for Stube Photos. Choose one app, tick the TestFlight input and enter a version as
`MAJOR.MINOR.PATCH`. For iOS Hub, run this from a terminal. For Photos, use `app=photos` instead.

```sh
gh workflow run ios-signing.yml --ref main -f app=general -f testflight=true -f version=0.1.0
```

For Mac Hub on Apple silicon use the same command with `-f app=mac`. This requires TestFlight
and a Mac App Store profile for `dev.stube.general` in match, along with the
distribution and installer identities. Check the processed build under macOS
in App Store Connect. Install it through TestFlight on Mac and look for
Settings → Offline folder in Hub.

The build goes to internal testers only. It is never sent to external groups or
to review. With the TestFlight box unticked the workflow only archives and
uploads nothing.

Manual uploads queue separately for each app. If a third is dispatched while one runs
and one waits, it replaces the waiting one; the running upload is never
cancelled. Do not dispatch an upload while a Release Please TestFlight job is
running (check Actions). If two uploads for the same version overlap, App Store
Connect rejects the second one and overwrites nothing; rerun it.

## Public beta on TestFlight

Merging the release PR creates a GitHub pre-release and uploads Photos, Hub for iPhone and Hub for Mac. When the secrets below are set, each build also goes to the external group "Public beta" and to Apple's beta review. The release creates the group and its public link the first time. The join links are then added to the release notes. There are two: Hub for iPhone and Hub for Mac are one app in App Store Connect.

Testers can join once Apple has approved the first build. To close a beta, turn the group's public link off in App Store Connect; later releases leave it off.

If a secret is missing, the builds go to internal testers only and the job log names it. Set each one with `gh secret set NAME`, which asks for the value:

| Secret | Value |
| --- | --- |
| `BETA_FEEDBACK_EMAIL` | The address testers see for feedback. It is public. |
| `REVIEW_CONTACT_FIRST_NAME`, `REVIEW_CONTACT_LAST_NAME`, `REVIEW_CONTACT_PHONE`, `REVIEW_CONTACT_EMAIL` | Whom Apple contacts about the review. Testers do not see it. |
| `REVIEW_DEMO_USERNAME`, `REVIEW_DEMO_PASSWORD` | An account on a server that Apple can reach, with synthetic data only. Do not use `stube` as the username: GitHub drops a job output that contains a secret, and the links name Stube. |
| `REVIEW_NOTES` | The server's address and how to sign in, step by step. |

A Stube password always needs a code from an authenticator app, and a recovery code cannot sign in to the apps. So either let the demo server sign in through an external provider that asks for a password only, or put the account's authenticator setup key in `REVIEW_NOTES`. Try the notes on a phone that has never used the server.

After a failed release job, rerun it. A new build replaces the one of the same version and platform that still waits for review.
