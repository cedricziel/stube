# Spec Delta: photo-backup

## Purpose

Backs up the phone's camera roll into the person's Files home space without supervision, resuming interrupted uploads, never storing the same content twice, respecting the person's battery and network choices and the platforms' background limits, and saying clearly what is pending and what went wrong.

## ADDED Requirements

### Requirement: Backup target folder

The Photos app SHALL back up into the folder `Photos/<device name>` in the signed-in account's home space in Files, with every file directly in it under its original file name. The device folder SHALL be tracked by its global id, so renaming the device renames the folder.

#### Scenario: First photo

- **WHEN** backup uploads `IMG_0042.HEIC` taken on 2026-11-03 from device "Anna's iPhone"
- **THEN** Files contains `Photos/Anna's iPhone/IMG_0042.HEIC`, byte-identical to the original

#### Scenario: Rename the device

- **WHEN** the person renames the device to "Anna's old iPhone" in backup settings
- **THEN** the folder is renamed and later uploads go into it

#### Scenario: Backup folder deleted on the server

- **WHEN** the device folder was deleted in Files and the next upload's link step answers 404 `urn:stube:problem:not-found`
- **THEN** backup pauses with "Backup folder was deleted" and offers to recreate it

#### Scenario: Home space not writable

- **WHEN** linking a file answers 403 `urn:stube:problem:forbidden`
- **THEN** backup pauses with reason `access`, shows the problem title, and uploads nothing further

### Requirement: The device folder is made by the app and stays private

The app SHALL make the device folder itself, never adopting one by name; an earlier folder is continued only by explicit selection of its id, revalidated before binding. It SHALL put nothing into the folder unless no direct share and no public link exists on the folder or on any folder above it up to and including the home root, checked when the folder is first bound or recreated and again whenever a run starts, a resumed run included. A check that cannot be completed SHALL count as failed.

#### Scenario: Folder name already taken

- **WHEN** the device folder is made by the app (a new backup, including after a reinstall when the person did not select "Continue backup of …") and `Photos/<device name>` already exists
- **THEN** backup pauses with reason `folder-name-taken`, binds and uploads nothing, and leaves the existing folder untouched

#### Scenario: Continue selects by id, not by name

- **WHEN** the person selected the listed folder `Photos/Anna's iPhone` (by its id) to continue, and before it is bound that folder is no longer a direct subfolder of `Photos` in the account's home space under that name, is shared, or has been replaced by another folder of the same name (another id)
- **THEN** nothing is bound or uploaded, the selection is not carried over to any folder found by that name, and the person is asked again

#### Scenario: Folder or ancestor shared

- **WHEN** a share role or a public link exists on the device folder, on `Photos` or on any other folder above it up to the home root, when the folder is bound, recreated or a run starts
- **THEN** backup pauses with reason `backup-folder-shared` before any file is linked, and resumes only after the next check finds no share

#### Scenario: Sharing cannot be verified

- **WHEN** the folder's path does not start at the id of the account's home root (it is cut above it, or lies in another space, whatever the root is named), a sharing list is refused (no `share` permission) or missing, or an answer is not the documented shape
- **THEN** backup pauses with reason `backup-folder-unverified` and links nothing

### Requirement: Every resource of an asset is backed up

Backup SHALL upload the original of each photo and video, the paired video of a Live Photo with the same base name, and both files of a RAW+JPEG pair. An asset edited after it was backed up SHALL be uploaded again as a new file named `<stem> (edited <yyyy-mm-dd>).<ext>`, keeping the earlier file.

#### Scenario: Live Photo

- **WHEN** a Live Photo `IMG_0100` is backed up
- **THEN** Files contains `IMG_0100.HEIC` and `IMG_0100.MOV` in the same folder

#### Scenario: Edited after backup

- **WHEN** the person crops `IMG_0042.HEIC` on 2026-11-20 after it was backed up
- **THEN** the next run uploads `IMG_0042 (edited 2026-11-20).HEIC` and the original file stays

### Requirement: Content is never uploaded twice

Backup SHALL skip done, unchanged ledger entries without reading them, SHALL check BLAKE3 hashes with `POST /api/v1/blobs/check` before uploading, and SHALL link a present hash without sending its bytes. Files SHALL be created with `on_conflict: "fail"`; on 409 `urn:stube:problem:files:name-conflict` the app SHALL record the `existing` file if its `blake3` matches, else retry with `rename`. BLAKE3 SHALL be the only content hash.

#### Scenario: Already uploaded content

- **WHEN** the check reports the asset's BLAKE3 as present
- **THEN** no upload is created, a Files entry is created from the claim, and the ledger marks the asset done

#### Scenario: Reinstall

- **WHEN** the app is reinstalled and the person explicitly chooses "Continue backup of Anna's iPhone" (selecting that listed folder by its id)
- **THEN** the app lists the device folder with content hashes, marks matching local assets done, and uploads only assets missing on the server

#### Scenario: Lost link response

- **WHEN** the link request succeeded on the server but its response was lost, and the app retries with the same `Idempotency-Key`
- **THEN** the server returns the stored response and the folder contains the file once

#### Scenario: Same name and content after a lost ledger

- **WHEN** creating `IMG_0001.JPG` answers 409 `urn:stube:problem:files:name-conflict` and the `existing` file's `blake3` equals the asset's
- **THEN** the app records the existing file as the backup of the asset and creates nothing

#### Scenario: Name collision with different content

- **WHEN** a different photo also named `IMG_0001.JPG` is backed up into a folder that already contains `IMG_0001.JPG`
- **THEN** creating it with `on_conflict: "fail"` answers 409 `urn:stube:problem:files:name-conflict`, the `existing` file's `blake3` differs, and the retry with `on_conflict: "rename"` stores it as `IMG_0001 (1).JPG`

#### Scenario: Check without the write scope

- **WHEN** the token lacks `core:write` and the check answers 403 `urn:stube:problem:forbidden`
- **THEN** backup pauses with reason `access` and sends no bytes

#### Scenario: Continue stays pending until reconciled

- **WHEN** the person confirms "Continue backup of Anna's iPhone" and the app binds the device to that folder
- **THEN** the device takes the folder's name, nothing is created or renamed in Files, on a retry too, the setup stays pending and no backup runs until the ledger is reconciled with the folder's files, and a folder that is gone, changed or now shared is chosen again, never recreated or found by its name

#### Scenario: A Continue finishes only after its own clean run

- **WHEN** the run started from a pending Continue ends having taken everything in the setup's range and policy, with no stop, no failed or waiting item and no unsettled resource, while the session, household, ledger device and folder are still the ones recorded and the setup record is still the pending one it started from
- **THEN** that same record, with the same policy, start day, folder and confirmation time, is replaced in one step by its finished form; any other ending (a stop, a failure, a retry wait, a changed or replaced record, a rebound ledger, another household, a lost session, a busy lock, a crash) leaves the pending record exactly as it was and the same run can be tried again, and no earlier or unrelated run counts; the chosen folder is looked at once more right before the record is finished, and one that was renamed, moved, deleted, shared or cannot be checked keeps the record pending

### Requirement: Uploads resume after interruption

Each upload SHALL be created with an empty body, `Upload-Length`, `Stube-Blake3` and an `Idempotency-Key` stored in the ledger before the request, and SHALL be completed by appending from the server's offset. After a network error, a process kill or a 409 with problem type `https://iana.org/assignments/http-problem-types#mismatching-upload-offset`, the app SHALL read the offset with HEAD and continue from it.

#### Scenario: Connection lost mid-video

- **WHEN** a 2 GB video upload breaks off after 1.2 GB were stored and the network returns
- **THEN** the app sends HEAD, receives `Upload-Offset` near 1.2 GB, and appends only the remaining bytes

#### Scenario: App killed

- **WHEN** the OS terminates the app during an append
- **THEN** the next run resumes the same upload URL from the server's offset

#### Scenario: Retried creation

- **WHEN** the creation response was lost and the app retries with the same `Idempotency-Key`
- **THEN** the server returns the same `Location`, and only one upload exists

#### Scenario: Corrupted transfer

- **WHEN** completion answers 400 `urn:stube:problem:blobs:digest-mismatch`
- **THEN** the app re-reads and re-hashes the asset and uploads it once more; a second mismatch marks the item failed with the problem title

#### Scenario: Expired upload

- **WHEN** a paused upload's HEAD answers 404 `urn:stube:problem:not-found` after its expiry
- **THEN** the app starts a new upload for the item

### Requirement: Quota and size limits pause or skip

A 507 `urn:stube:problem:insufficient-storage` SHALL pause backup and name the exhausted scope (`account`, `household` or `instance`); a 413 `urn:stube:problem:payload-too-large` SHALL skip that item with the limit shown. A 429 `urn:stube:problem:rate-limited` or 503 `urn:stube:problem:not-ready` SHALL delay by `Retry-After`.

#### Scenario: Account quota full

- **WHEN** an upload creation answers 507 `urn:stube:problem:insufficient-storage` with `scope: "account"`
- **THEN** backup pauses with "Your Stube storage is full" and "Free up space, then try again", lists the items waiting without row words that say to carry on, and retries after 6 hours or on "Back up now", which is not the main button

#### Scenario: A storage that is not the person's own is full

- **WHEN** the 507 names `scope: "household"`, `"instance"` or none
- **THEN** the card says whose storage is full and, in turn, to ask the people in the household to free up space, to ask the person who runs the Stube to make space, or that backup goes on once there is space again

#### Scenario: A wait the server asked for outlasts a restart

- **WHEN** a 429 or 503 asked to wait before one item is sent again and the app is closed or killed before that time
- **THEN** the next run does not send that item before the time (and does at the time), sends the other items it may, and an item whose content changed since waits for nothing

#### Scenario: A full store stays paused across a restart

- **WHEN** a 507 paused backup and the app restarts before the recheck time
- **THEN** a scheduled run ends at once naming the scope, without reading the library or asking Files, a run the person asks for tries again, and the pause ends when a file goes through or its time has passed

#### Scenario: File above the server limit

- **WHEN** creating an upload for a 70 GiB video answers 413 `urn:stube:problem:payload-too-large`
- **THEN** that item is skipped and the run continues
- **AND** it is named, however many other items wait, under "Too large for Stube" with "Stube can't take files this large, so don't delete it from this phone.", with no retry
- **AND** it is counted in no "keep them until they are" sentence, and with only such items left the card still does not say everything is backed up

### Requirement: Battery and network policies

Backup SHALL follow the person's policy: network (Wi-Fi only by default; optionally cellular for photos, or for photos and videos), pause on battery saver or Low Power Mode (default on), only while charging (default off), include videos (default on). Metered Wi-Fi and Low Data Mode SHALL count as cellular, and roaming SHALL never upload.

#### Scenario: Cellular with Wi-Fi-only policy

- **WHEN** the phone is on cellular and the policy is Wi-Fi only
- **THEN** no bytes are uploaded and the status reads "Waiting for Wi-Fi"

#### Scenario: Videos on cellular

- **WHEN** the policy allows cellular for photos only and the queue has a photo and a video
- **THEN** on cellular the photo uploads and the video waits

#### Scenario: Battery saver

- **WHEN** battery saver turns on during a scheduled run
- **THEN** the run stops after the current request and the status reads "Paused: Low Power Mode is on" on an iPhone or iPad and "Paused: Battery Saver is on" on Android

#### Scenario: Explicit run overrides battery saver

- **WHEN** the person taps "Back up now" while battery saver is on, on Wi-Fi
- **THEN** the run proceeds; network policy still applies

### Requirement: Background backup on Android

On Android the app SHALL schedule periodic backup with WorkManager under constraints from the policy, SHALL enqueue a run when MediaStore reports new images or videos, SHALL run "Back up now" as a user-initiated data transfer job with a progress notification on Android 14 and later (an expedited job promoted to a `dataSync` foreground service on earlier versions), and SHALL stop cleanly when the system stops the work.

#### Scenario: New photo, whether or not the app is open

- **WHEN** the person takes a photo with the camera app and the phone is on Wi-Fi, whether or not the Photos app is open
- **THEN** a backup run starts within the WorkManager content trigger delay and uploads it, without a press

#### Scenario: System stops the work

- **WHEN** WorkManager stops a run because its constraints are no longer met
- **THEN** the run abandons the current request and the next run resumes the upload from the server's offset

#### Scenario: Partial media access

- **WHEN** the person granted access to selected photos only
- **THEN** backup uploads only those and shows "Backing up N selected items; allow access to all photos to back up everything"

### Requirement: Background backup on iOS

On iOS the app SHALL transfer uploads through a background `URLSession` it owns, so they continue while the app is suspended or terminated, SHALL register `BGAppRefreshTask` and `BGProcessingTask` to scan and hash new items, SHALL run "Back up now" as a `BGContinuedProcessingTask` with system progress where available, and SHALL use no other background mode for backup.

#### Scenario: Upload continues after leaving the app

- **WHEN** the person starts the first backup and switches to another app
- **THEN** the uploads already handed to the background session continue and their results are recorded the next time the app is woken or opened

#### Scenario: Automatic backup is a visible choice at setup

- **WHEN** the person sets up backup on an iPhone
- **THEN** "Keep backing up automatically" is shown, preselected, with the Wi-Fi only policy named beside it (or "On the networks chosen above" when the person chose mobile data), and the button that sets the backup up confirms it
- **AND** the person can turn it off before pressing that button, and then nothing is asked of the system
- **AND** the words say "Your iPhone decides when; it can take hours" and promise nothing more

#### Scenario: Confirming a saved setup never decides the choice for the person

- **WHEN** the person confirms a saved, pending setup after a restart
- **THEN** a choice already saved, on or off, is left as it is and not asked again
- **AND** when none was ever made, the confirmation shows "Keep backing up automatically" preselected, nothing starts by itself, and the button that follows saves what the switch says
- **AND** where the choice is not offered, nothing is asked and nothing is saved

#### Scenario: A backup that was set up before stays off until the person turns it on

- **WHEN** the app opens with a backup that was set up before the choice existed
- **THEN** no background run is asked for, and nothing asks the person
- **AND** "Keep backing up automatically" on the Backup screen turns it on, and off again

#### Scenario: The phone refuses automatic backup scheduling

- **WHEN** a person enables automatic backup during setup or on the Backup screen and the phone rejects the scheduling request
- **THEN** Backup keeps the choice on and says automatic backup could not be scheduled, with a way to back up manually
- **AND** on iPhone either accepted request suffices because both can start a backup
- **AND** a later successful schedule or turning the choice off clears the scheduling warning
- **AND** if saving a rule fails only at scheduling, settings name the refused operation (scheduling or cancellation) without suggesting an upload is still running
- **AND** refusing a cancellation does not prevent the app from stopping uploads or saving the off choice, and a separate failure to stop uploads stays visible alongside the scheduling problem

#### Scenario: A refused schedule is asked for again without a restart

- **WHEN** the phone refused the schedule, as an iPhone does while "Background App Refresh" is off, and the person returns to the app
- **THEN** the app asks the system again, and once it takes the request the warning is gone
- **AND** a request the system took is not asked for again on every return
- **AND** the Backup screen says of a refusal also after the app was started again

#### Scenario: The person turned Background App Refresh off

- **WHEN** an iPhone refuses the schedule, reports Background App Refresh as denied and is not in Low Power Mode
- **THEN** the warning says "Background App Refresh is off for Stube Photos, so your iPhone backs up only while the app is open." and offers "Open Settings"
- **AND** it goes on with "If the switch is greyed out, first turn on Background App Refresh under Settings > General.", without saying which of the two switches is off
- **AND** German names the setting "Hintergrundaktualisierung" and the way to it "Einstellungen > Allgemein", as the iPhone does

#### Scenario: Background App Refresh cannot be turned on

- **WHEN** the iPhone reports it as restricted, by Screen Time or a profile, and is not in Low Power Mode
- **THEN** the warning says only that Background App Refresh is off for Stube Photos and what follows, and offers no button

#### Scenario: The cause is not known

- **WHEN** the iPhone is in Low Power Mode or reports anything else, or the phone is not an iPhone
- **THEN** the warning names no setting

#### Scenario: A stale token in a background upload

- **WHEN** a background upload reaches the server after its access token expired and the server answers `401`
- **THEN** the app records the result, keeps the chunk file, refreshes the token, and sends the same chunk again from the offset the server reports, without asking the person and without losing the file

#### Scenario: Sent is not backed up

- **WHEN** the server accepted the bytes of a file but the app has not yet confirmed the offset and the Files link
- **THEN** the file reads "Sent, confirming" and is not in the count of backed-up photos

#### Scenario: iCloud-optimised library on cellular

- **WHEN** an original is only in iCloud and the policy is Wi-Fi only while the phone is on cellular
- **THEN** the app does not download it from iCloud and the item waits with "Waiting for Wi-Fi"

### Requirement: Opening the app backs up on an iPhone

With automatic backup on, the app on an iPhone SHALL start the run an automatic backup makes when it is opened and when it returns to the front, under the same rules, after the first frame and without asking the person for anything. The open app SHALL send this run's uploads itself, SHALL leave an item the system is sending to the system, and SHALL say that a backup is going while it goes.

#### Scenario: Opening with automatic backup on

- **WHEN** the person opens Photos, or returns to it, with automatic backup on and new photos on the phone
- **THEN** the new photos are sent and added to Files without a press

#### Scenario: Automatic backup that is off stays off

- **WHEN** the person opens Photos with automatic backup off, or with no backup set up
- **THEN** no run starts and nothing is asked of the phone or the server

#### Scenario: A rule holds the run

- **WHEN** the person opens Photos while a backup rule holds automatic runs, such as Wi-Fi only on cellular or battery saver
- **THEN** nothing is sent, opening does not override the rule, and Backup says why it waits

#### Scenario: Not too often, and never beside another run

- **WHEN** Photos returns to the front less than a minute after such a run started, or while any backup run goes
- **THEN** no further run starts

#### Scenario: "Back up now" goes first

- **WHEN** the person presses "Back up now" while the run that opening started goes
- **THEN** that run ends and the person's run starts

#### Scenario: A transfer the system has is left alone

- **WHEN** the person opens Photos while iOS is sending an item an earlier run handed over, and leaves again
- **THEN** that transfer was never cancelled, other items are sent, and one the system has finished is added to Files

#### Scenario: The run is seen

- **WHEN** the run that opening started is sending
- **THEN** the pill and the Backup screen say it is backing up, and show what came of it when it ends, without a press

#### Scenario: Nothing new

- **WHEN** Photos is opened with nothing waiting and nothing added, removed or edited since the last such run
- **THEN** the app asks the library only for its size and its latest change, and sends nothing to the server

#### Scenario: The run ends with what allowed it

- **WHEN** the person leaves Photos, signs out, changes a backup setting or turns automatic backup off while the run goes
- **THEN** the run ends and sends nothing more under what no longer holds

### Requirement: Progress and errors are visible

The Photos app SHALL show the backup state (up to date, backing up with item and byte progress, waiting with the reason, paused with the reason, or failed items), the time of the last completed run, the number of items waiting, and a list of failed items with their problem titles and a retry action that names how many it retries. When backup has been paused for `auth`, `access`, quota or a deleted folder for 24 hours, the app SHALL post one local notification.

#### Scenario: A new photo while the server is away

- **WHEN** a photo is added after a completed backup and the server cannot be reached, so that no run records it
- **THEN** the pill says "1 to back up" ("1 noch zu sichern"), never "Backed up"
- **AND** with photo access taken away it says only "Backup"

#### Scenario: Backed up only after the phone was looked through

- **WHEN** the Library's backup pill or the Settings row would say "Backed up"
- **THEN** it says so only if the phone itself was looked through and holds nothing left to send, offline as online, and an item no run has seen counts as waiting
- **AND** while the phone cannot be looked through (no access to the library, or a shared album that cannot be listed with nothing else waiting) it claims nothing

#### Scenario: Status while uploading

- **WHEN** a run is uploading the 12th of 40 items
- **THEN** a card at the top of the backup screen shows "Backing up 40 items", where it sends ("to" the server's name) and over what (Wi-Fi or mobile data, and whether the phone charges), the last run's time, and below a line the item under way with the bytes so far and one bar with 30% and "28 left"
- **AND** items that failed or that the server never takes are not counted as left, the bar never shows 100% while items are left, and when none is left but some failed it says how many failed
- **AND** the total is known as soon as the library was listed, before the photos are read; until then, and when there is nothing to do, the bar moves without figures

#### Scenario: Interrupted

- **WHEN** backup waits or is paused with items waiting or failed
- **THEN** the card says why, and that the waiting and failed items are not backed up yet and should stay on the phone
- **AND** where the reason says what is waited for, it is the headline, followed by "Goes on by itself" or how to carry on, and the rows below don't repeat it; otherwise the headline is "Backup is waiting" or "Backup paused" above the reason
- **AND** it shows how many are sent and how many are still to go only while the run knows its total, both counted from that run

#### Scenario: One main action

- **WHEN** the app carries on by itself, or pressing "Back up now" cannot end the pause (server storage full, or the backup folder deleted, shared or its name taken)
- **THEN** no button is the main one
- **AND** where only the phone's settings can end the pause, "Open Settings" is the main button
- **AND** where the sign-in was refused, "Sign in" is the main button

#### Scenario: Sign in again from the Backup screen

- **WHEN** the person presses "Sign in" on a backup paused for the sign-in and signs the same account in
- **THEN** the Backup screen stays where it is, on the new sign-in, and one backup starts under the usual network, battery and album rules, so that a missing Wi-Fi shows as "Waiting for Wi-Fi"
- **AND** a cancelled or failed sign-in starts nothing and leaves the pause and the button
- **AND** where another backup already goes at that moment, the app says nothing about it, since the person pressed only "Sign in"
- **AND** another account is refused with a sentence that says to sign in as the account whose backup it is, and nothing of that account changes
- **AND** the schedule of automatic backup is never taken back by signing in again in place, and after the app signed the account out it comes back on the same person's sign-in only if automatic backup was on; the part the phone does with it is read from the native code and was not run

#### Scenario: Everything is backed up

- **WHEN** nothing waits, failed, could not be read or is still to be confirmed, the count of new items is done and found none, the app may read all photos, the backup takes all albums and videos from all time, and no check after a restore is open
- **THEN** the card says "All photos and videos backed up" with a check mark and the last run's time

#### Scenario: Less than everything is never "All photos and videos backed up"

- **WHEN** some items could not be read, or are sent and not confirmed
- **THEN** the card says "Backed up, except" that many items, or "Sent, waiting for confirmation"
- **AND** with only selected albums it says they are backed up and that other photos aren't included, and with videos left out it says that videos aren't included
- **AND** while new items are counted it says it is checking, and when they cannot be counted or what the backup takes cannot be read, it claims nothing about now or about the last backup

#### Scenario: Where and when, on the Backup screen

- **WHEN** a set-up backup that is on is shown
- **THEN** below the lists under "Saves to" the screen says "Photos/" and the folder's name, and offers the mobile data choice, "Only while charging" and "Include videos", each saved as it is changed
- **AND** "Include videos" says that videos already backed up stay on the server; turning it on again sends the older videos too
- **AND** while the setup is unfinished or backup is off none of this is offered
- **AND** changing one of these writes nothing else; in particular an unreadable choice about phone albums stays as it is
- **AND** when a change cannot be saved, what is saved is read again and shown, or nothing is offered if it cannot be read

#### Scenario: A changed choice claims nothing until it is counted

- **WHEN** what backup takes is changed
- **THEN** until the new items are counted, the card says it is checking for photos that are not backed up yet, never "All photos and videos backed up" or what the last backup took

#### Scenario: Folders on this phone

- **WHEN** a set-up backup that is on is shown
- **THEN** below "When to back up" are "All photos" and "Selected albums" under "Folders on this phone", on an iPhone "Albums on this iPhone", each album with its item count and a switch
- **AND** a switched album is saved at once
- **AND** Android says "folders" where an iPhone says "albums", and each item count is written as the phone's locale writes numbers
- **AND** with "Selected folders" (on an iPhone "Selected albums") and nothing switched on, backup stays as it was: after all photos the screen says so; after picked ones it says "Backup still uses" the one album or "your last selection" until another is switched on, or backup is turned off

#### Scenario: Asked before a shared album is filled

- **WHEN** switching on a folder, or choosing "All photos", would start to fill an album in Stube that is already shared
- **THEN** before anything is saved the app says "Photos in “<album>” will be shared with" and who, and that new photos are shared automatically, with the location they carry, with "Cancel" and "Turn on"
- **AND** when it cannot be found out whether such an album is shared, the app says so and asks the same way
- **AND** a change that fills no shared album is saved without a question

#### Scenario: Failed items

- **WHEN** three items failed because the platform could not read them
- **THEN** the backup screen lists them with their names and the reason, and "Retry 3 items" requeues them

#### Scenario: What was left behind, by what helps

- **WHEN** items failed, were refused as too large, or wait
- **THEN** each group has its own list and count, and an item is in one of them
- **AND** only failed items are offered a retry; it is the main button when no run or pause is shown, and a quiet one beside them
- **AND** when everything left is too large, no button is the main one
- **AND** with failed items and no run or pause, the headline says how many couldn't be backed up, and the items to keep on the phone include the waiting and unconfirmed ones but none that is too large

#### Scenario: Only confirmation is missing

- **WHEN** nothing failed and everything left is sent and not confirmed
- **THEN** the card says "Sent, waiting for confirmation" and to keep that many items on this phone until Stube has confirmed them
- **AND** while other items still wait, the confirmation count is only a line below the headline

#### Scenario: Automatic backup has not finished for a day

- **WHEN** automatic backup has been on for at least 24 hours without a completed run in the last 24 hours
- **THEN** Backup shows how long it has been since the later of enabling it and the last completion, with the latest stop reason since then if known
- **AND** Library shows the same warning unless that stop only waits for the phone's network or power conditions
- **AND** handing off as many uploads as the system accepts does not restart the clock, even across repeated partial runs

#### Scenario: Automatic backup is off

- **WHEN** the person has disabled automatic backup
- **THEN** the app shows no overdue warning and does not open the ledger to check for one

#### Scenario: Signed out in the background

- **WHEN** the refresh token was rejected during a background run a day ago
- **THEN** the person receives one notification "Sign in to continue backup", and the backup screen shows the same message

### Requirement: Backup counts library items
Every number backup shows or reports SHALL count one photo or video of the library once: a Live Photo and a RAW+JPEG pair are one item. An item SHALL stand as its worst part does: failed, else waiting or sent and not confirmed, else too large, else backed up. With videos off a Live Photo's unsent video SHALL NOT count against its photo, and a retry SHALL leave it as it is. A run SHALL end an item's turn with its last part.

#### Scenario: One half of a Live Photo failed
- **WHEN** the video of a Live Photo failed and its photo is on Stube
- **THEN** one failed item named "Live Photo" says the video part could not be backed up and the photo is on Stube
- **AND** "Retry 1 item" sends the failed part again

#### Scenario: One half of a Live Photo is too large
- **WHEN** the video of a Live Photo is too large and its photo is on Stube
- **THEN** it is one item under "Too large for Stube", never backed up, saying "The photo is on Stube. The video part is too large." under the advice not to delete it

#### Scenario: A run beside a failed half
- **WHEN** a run sends the photo of a Live Photo whose video failed before
- **THEN** the run counts that item as failed, not as done
- **AND** until then the lock screen and the notification count it among the items left, as it still has a part to send

#### Scenario: An attempt that is tried again
- **WHEN** an item's first or second attempt fails in a run
- **THEN** the run does not count it as failed, on its screen, the lock screen or the notification, as the card says it waits
- **AND** it says failed only after the last attempt, when the item waits for the person

#### Scenario: Retry while a run goes
- **WHEN** the person retries failed items while a run goes
- **THEN** that run no longer counts them as failed

#### Scenario: Videos off

- **WHEN** videos are off and the card says photos or items are backed up, also for selected albums or from a start date
- **THEN** it says on an iPhone "Videos aren't included, and neither is the video part of Live Photos. Keep them on this iPhone." (an iPad says iPad), and on Android "Videos aren't included. Keep them on this phone."
- **AND** the headline does not say "videos"
- **AND** "Retry N items" leaves a failed Live Photo video as it is and does not count it

#### Scenario: A mixed library
- **WHEN** Live Photos, RAW+JPEG pairs and single files stand in different states
- **THEN** the card, the list headings, the retry button, the Library's pill, the lock screen, the notification and the phone report agree on the number of items in each state
- **AND** the setup count, the restore notice and the overdue notice count a Live Photo once

### Requirement: Only one backup run at a time

The app SHALL run at most one backup run per device at a time across isolates and background tasks, and SHALL limit concurrent transfers to 2 on Wi-Fi and 1 on cellular.

#### Scenario: Periodic run during a manual run

- **WHEN** a periodic run starts while a "Back up now" run is active
- **THEN** the periodic run exits immediately without touching the ledger

#### Scenario: "Back up now" while the system's own run goes (iOS)

- **WHEN** the person taps "Back up now" while a run the system started (a refresh, a backup task or an upload wake) holds the account's lock
- **THEN** that run is asked to stop at a file boundary and counts as done, the press waits up to 30 seconds for the lock, and the person's run starts as soon as it is free
- **AND** a lock that stays held after that time is said by the run ("Another backup is already running on this phone"), never by a press that fails

#### Scenario: The person's run goes on when they leave Photos (iOS 26 and later)

- **WHEN** the person starts a backup run on an iPhone with iOS 26 or later and leaves Photos
- **THEN** the system keeps the run going as a continued processing task and shows how far it is, and the Backup screen says that a backup goes on when the person leaves Photos
- **AND** the task is asked for so that it starts at once or not at all, never waiting in a queue, and ends with the run
- **AND** the screen says that the backup goes on only once the system has started the task, not when it accepted the request; where the system says no or does not start it in time (an earlier iOS, no room, the system under load) leaving Photos or locking the screen stops the run as before, and the screen says so
- **AND** when the system takes the task back, for example because the person ended it on the system's progress card, a run that is out of sight ends and the rest goes with the next automatic backup, and a run in front of the person goes on and the screen says again that leaving Photos ends it
- **AND** the system sees progress inside a large item too, not only between items

#### Scenario: The phone's card of a run says how many items are left

- **WHEN** a run the person started is held by the phone (the iPhone's progress card, Android's notification) and 288 of its 300 items still have their turn
- **THEN** the card says "288 left", the same number as the ring on the Backup screen, also while Photos is out of sight or the phone is locked
- **AND** the number is there as soon as the library was listed and compared with the backup's record, before any photo is read, and until then the card says "Looking through your photos"
- **AND** it goes down by one for every item whose turn ends: sent, already on the server, unreadable, refused by the server, failed or left for a later run
- **AND** the number is of the items the listing showed; an edit or a deletion during the run can correct it, and it is never below zero
- **AND** the bar never goes back during a run, and the card changes at most once a second

#### Scenario: The phone's card names a wait

- **WHEN** such a run waits for the network, for Wi-Fi or for the server, or its start waits for the home server
- **THEN** the card says what it waits for, such as "Waiting for Wi-Fi" or "Waiting for Stube", instead of a number that stands still
- **AND** the number is back when the run goes on

### Requirement: A locked backup record is waited for
A read or write of the backup record that meets another connection's lock SHALL try again for a few seconds without blocking the app. A write is one statement or one transaction, so it is applied once or not at all. A run whose write never gets through SHALL end as failed, which a scheduled run answers as not done so that the system tries it again.

#### Scenario: The status is being read as a run starts
- **WHEN** the Backup screen is reading the record at the moment a run writes to it
- **THEN** the write waits and the run goes on, with no "Backup stopped because of an error"

#### Scenario: The record stays locked at night
- **WHEN** a scheduled run cannot write to the record at all
- **THEN** it uploads nothing, records nothing twice, and the task is asked for again

### Requirement: The person chooses all photos or selected albums

Backup setup and the Backup screen SHALL offer "All photos", preselected, and "Selected albums" with any number of the phone's albums, shown with name, cover and count. On an iPhone "All photos" SHALL mean the person's own library and every iCloud Shared Album, and SHALL say so; under "Selected albums" the shared ones are picked one by one (see "The person can pick iCloud Shared Albums"). The choice SHALL apply to every run and to every count of what a backup covers or still lacks.

#### Scenario: Which albums are offered

- **WHEN** the person picks "Selected albums"
- **THEN** an iPhone lists the person's own albums first and then, under "Automatic groups", the system albums of their own library, and Android lists the folders of the phone's media

#### Scenario: All photos takes every shared album

- **WHEN** "All photos" is selected on an iPhone with iCloud Shared Albums, whether or not one was ticked before
- **THEN** a run backs up the person's own library and, after it, the items of every shared album, and every count includes them

#### Scenario: A shared album joined later

- **WHEN** "All photos" is selected and a shared album appears on the iPhone after the choice was saved
- **THEN** the next run backs up its items without a new choice

#### Scenario: What all photos means is said

- **WHEN** the choice is shown on an iPhone
- **THEN** "All photos" says that it takes the library and every shared album, that iCloud may keep smaller copies of those, and that they can contain other people's photos; Android says nothing

#### Scenario: No album picked

- **WHEN** "Selected albums" is chosen and no album is picked
- **THEN** the choice cannot be saved

#### Scenario: The default is everything

- **WHEN** the person sets up backup and changes nothing
- **THEN** "All photos" is selected and every photo and video in the range is backed up

#### Scenario: A photo in two picked albums

- **WHEN** a photo is in two selected albums
- **THEN** it is counted once and uploaded once

#### Scenario: A new photo in a picked album

- **WHEN** a photo is added to a selected album and a run starts, automatic or not
- **THEN** the run backs it up, and a photo in no selected album is not read, hashed or sent

#### Scenario: Taking an album out

- **WHEN** the person removes an album from the selection
- **THEN** nothing further is uploaded from it, the "not backed up" count no longer includes its photos, and nothing already on the server or on the phone is deleted

#### Scenario: A picked album is gone from the phone

- **WHEN** a selected album no longer exists on the phone
- **THEN** it contributes nothing, the settings say it is gone, and no other album takes its place

#### Scenario: A picked album is empty

- **WHEN** a selected album holds no photo now
- **THEN** the settings do not call it gone where the phone can tell, and it contributes again when it gets photos; an Android folder without media cannot be told from a deleted one, and the settings say it has no photos now

#### Scenario: The choice cannot be read

- **WHEN** the saved choice is in a form this build does not know
- **THEN** no run starts, rather than backing up everything

### Requirement: The person can pick iCloud Shared Albums

On an iPhone, backup setup and the Backup screen SHALL offer the iCloud Shared Albums the phone shows, under "Selected albums", none of them ticked until the person ticks it. While none is ticked there, the listing, the ledger and every count SHALL be as without them. "All photos" covers them all and offers no ticks.

#### Scenario: Nothing is ticked

- **WHEN** "Selected albums" is selected, an iPhone has shared albums and the person ticks none
- **THEN** a run lists, records and sends exactly the same items as before, and every count is the same

#### Scenario: Only a shared album

- **WHEN** "Selected albums" is selected and only a shared album is ticked
- **THEN** the choice can be saved and only that album's items are backed up

#### Scenario: Ticks survive switching

- **WHEN** the person ticks a shared album and switches between "All photos" and "Selected albums"
- **THEN** it is ticked again when "Selected albums" is selected

#### Scenario: An own photo is also in a shared album

- **WHEN** iCloud gives a shared album a smaller copy of a photo that is also in the library, and both are covered
- **THEN** both are backed up, as they are different files

#### Scenario: A shared album is removed or left

- **WHEN** a covered shared album is deleted, left or no longer shared with the person
- **THEN** it contributes nothing, the settings say a ticked one is gone, and nothing on the server or on the phone is deleted

#### Scenario: A phone album in Stube

- **WHEN** "Create my phone albums in Stube" is on and a shared album is covered
- **THEN** an album of its name is made in Stube with its backed-up items; with the setting off none is made

#### Scenario: Limited access

- **WHEN** the person allowed access to selected photos only
- **THEN** no shared album is offered or backed up, and the screen says that shared albums aren't listed with this access

#### Scenario: An older app reads the choice

- **WHEN** an app that does not know shared albums reads a saved choice with one ticked
- **THEN** it backs up no more than the person chose: their library or their ticked own albums without the shared ones, or nothing when only shared albums were ticked

### Requirement: Albums are grouped by kind

The albums offered on an iPhone SHALL be grouped as "My albums", "Shared" and "Automatic" by a segmented control, and the number of ticked albums of all groups SHALL stay visible. The "Shared" group SHALL say "iCloud may keep smaller copies here, and albums can contain other people's photos." Android SHALL be unchanged.

#### Scenario: A segment is not forgotten

- **WHEN** albums are ticked in a segment that is not shown
- **THEN** the number of ticked albums includes them, and a screen reader hears it with the control

#### Scenario: One group only

- **WHEN** the phone offers only one group of albums
- **THEN** there is no segmented control

#### Scenario: A group without albums

- **WHEN** a group has no album
- **THEN** it has no segment

### Requirement: An unticked shared album is left out at once

Taking a shared album out of the choice under "Selected albums" SHALL stop what waits for it, also when the phone cannot list the album. Nothing of it SHALL be sent afterwards. An item also in a still-ticked shared album SHALL stay. What the server already holds SHALL stay.

#### Scenario: Unticked while it cannot be listed

- **WHEN** the person unticks a shared album that is gone, cannot be listed or is hidden by limited access
- **THEN** its items that were not sent yet are dropped, and none of them is sent

#### Scenario: Its rows could not be dropped

- **WHEN** the choice is saved while a run holds the backup, or the app is closed before the rows are dropped
- **THEN** nothing of the album is sent, and the next run drops what waited

### Requirement: A shared item that cannot be read is said so

An item of a shared album that cannot be read from iCloud SHALL be counted and named as "couldn't be read from iCloud", SHALL be tried again later with a wait that grows to at most one day, and SHALL count as not backed up until it is. "Back up now" SHALL try each waiting item once without waiting. It SHALL neither stop nor delay the backup of other items.

#### Scenario: One item fails

- **WHEN** an item of a shared album cannot be read
- **THEN** every other item is backed up, the backup screen counts it as "couldn't be read from iCloud" and does not say everything is backed up

#### Scenario: Tried again later

- **WHEN** a run starts before the item's wait has passed
- **THEN** the run does not try it, and a run after the wait does, waiting longer after each failure and never more than one day

#### Scenario: Back up now

- **WHEN** the person taps "Back up now" while items are waiting
- **THEN** each is tried once in that run

#### Scenario: A read that does not end

- **WHEN** reading a shared item takes longer than the limit
- **THEN** the run gives it up for now and goes on

#### Scenario: An album the phone gives no file for

- **WHEN** the phone offers no file for the items of a ticked shared album
- **THEN** that album says so on the Backup screen

### Requirement: A shared item is backed up with its own content

A shared item whose bytes are also recorded for a shared item taken at another time SHALL be backed up with them only if the time in the content is nearer to its own. Otherwise the item SHALL wait and SHALL NOT count as backed up. When the item recorded earlier is the wrong one, that item SHALL be read again.

#### Scenario: Another item's file

- **WHEN** the phone gives a shared photo the file of another one
- **THEN** nothing is sent for it, and a run a day later, or "Back up now", that gets its own file sends that

#### Scenario: Many of them

- **WHEN** the phone gives the wrong file for several shared items
- **THEN** the Backup screen says so once with their number, lists none of them, and offers neither to try one again nor to leave it out

#### Scenario: The wrong one was first

- **WHEN** an item was backed up with another item's file and that other item is read afterwards
- **THEN** the other item is backed up, and the first one is read again by the next run

#### Scenario: The same picture twice

- **WHEN** two shared items of different names have the same bytes and the same date, or two have the same bytes, different dates and no time in them
- **THEN** both are backed up

### Requirement: Shared albums that come back are not backed up twice

A shared item the phone lists under a new id SHALL keep the file sent for it before when its bytes, the date it was taken and its name are the same, also where Files had put a number behind the name. A shared album the phone lists under a new id SHALL go on with the album in Stube made for it when exactly one former shared album of that name has left the phone and most of what the app put into its album is in the new one. While what is still to be backed up decides that, no album SHALL be made.

#### Scenario: Shared Albums turned off and on again

- **WHEN** the person turns Shared Albums off and on again on the iPhone and backs up
- **THEN** no file is sent a second time and no second album appears in Stube

#### Scenario: Deleted in Stube before

- **WHEN** an album the person deleted in Stube comes back on the phone under a new id
- **THEN** it is not made again

#### Scenario: Another album of the same name

- **WHEN** a new shared album has the name of one that is still on the phone, or holds only a few of its photos
- **THEN** it gets an album of its own in Stube

### Requirement: A shared item keeps the date it was taken

The file of a shared item SHALL get the date the item was taken as its date, where the phone names it, and so SHALL any item whose last change the phone does not name.

#### Scenario: No date in the content

- **WHEN** a shared picture that names no time in its content is backed up
- **THEN** Stube shows it on the day the phone says it was taken, not on the day it was shared or in 1970

### Requirement: Shared items an earlier version mixed up are put right

The first run after the update SHALL read the backed-up shared items again that have the same bytes and different dates, once per account. What belongs to them SHALL be sent under their own name. Nothing SHALL be deleted in Stube.

#### Scenario: Backed up wrongly by an earlier version

- **WHEN** the first run after the update finds backed-up shared items with the same bytes and different dates
- **THEN** it reads them again, sends the right file of each wrong one under its own name and into its album, and does not send the right ones again

### Requirement: A shared item that is gone stops waiting

A waiting shared item SHALL be dropped from the backup when a complete, successful listing under full access shows that its ticked album no longer holds it, or that the album is gone or was left. A listing that failed, or was made with limited or no access, SHALL drop nothing. An item still listed but not found by its id SHALL keep waiting. Nothing already backed up is touched.

#### Scenario: Removed from the album

- **WHEN** an unread item is removed from a ticked shared album, or the album is removed or left, and the next run lists the albums successfully
- **THEN** the item no longer counts as "couldn't be read from iCloud"

#### Scenario: The listing fails

- **WHEN** listing a ticked shared album fails, or access is limited or withdrawn
- **THEN** every waiting item stays

### Requirement: A new choice applies to what is already under way

Saving a new choice, or turning backup off, SHALL apply to work under way: a run that is going SHALL send no item outside the new choice after the file it is on, transfers the system already holds for items outside it SHALL be stopped and discarded, and ledger rows SHALL be dropped only while holding the account's backup lock.

#### Scenario: An album is taken out during a run

- **WHEN** the person removes an album while a run is uploading from it
- **THEN** the run stops at a file boundary or takes the new choice before its next item, and no further file of that album is started

#### Scenario: The system still holds chunks

- **WHEN** an iPhone holds chunks of items that are now outside the choice, or backup is turned off
- **THEN** those transfers are cancelled and their chunk files removed, and the next launch does not record or send them

### Requirement: One item never holds up the backup or waits without a reason

An item whose original the phone does not hand out SHALL be skipped, SHALL be named on the Backup screen with the reason and what to do, and SHALL be tried again by the next run. A read that reports nothing for 2 minutes, or 15 for a video, SHALL be given up in this way, for the person's own library as for shared albums. The other items SHALL be backed up and put into their albums in the same run.

#### Scenario: A video iCloud does not deliver

- **WHEN** reading one video of the person's own library never ends
- **THEN** the run gives it up, backs up everything else, fills the albums, and the row says that it could not be read from this iPhone or iCloud, to open it once in Photos and to press "Back up now"

#### Scenario: The phone lists an item and says nothing more about it

- **WHEN** a listed item has no name or no resource when its turn comes
- **THEN** it waits with that same reason, and the run does not end as if everything were backed up

#### Scenario: An item gone before it was sent

- **WHEN** a waiting or failed item that was never sent is no longer in the library, the app has full access and the whole listing was read
- **THEN** the next run removes it from the list, and one that appears again is backed up as new

#### Scenario: A deleted item leaves the list without a backup

- **WHEN** the person deletes a waiting item from the phone and opens the Backup screen
- **THEN** it leaves the list once the library was read, no backup is needed for it, and if nothing else waits the screen no longer says that items could not be read

#### Scenario: A changed item is deleted before its change was sent

- **WHEN** an item was backed up, then changed, and is deleted before the change was sent
- **THEN** it no longer waits, its earlier backup stays, and if it is taken back out of the phone's trash its change is backed up

#### Scenario: The library was not read as a whole

- **WHEN** access is limited, a shared album could not be listed and the item is from a shared album, videos are left out and the item is a video, the item is from before the start day, or a continued backup is not finished yet
- **THEN** the item keeps waiting

### Requirement: An item that cannot be read says why

An item that waits because its bytes were not handed out SHALL say which of these it was, with the step that helps: no network, a phone without room, iCloud did not deliver, or the edited version was not handed out. Otherwise the app SHALL NOT claim a reason. It SHALL show the system's error domain and code when it has them, also for iCloud, or a code of its own. It SHALL NOT keep or show the system's message, a file name, an identifier or a path.

#### Scenario: A known reason is said

- **WHEN** an iPhone refuses an item for lack of a network or of room
- **THEN** its row says so and what to do

#### Scenario: An unknown reason shows the system's code

- **WHEN** the system fails with a code the app has no words for
- **THEN** the row shows the domain and the code, and nothing of the message

### Requirement: An edit with no rendered version does not keep the original from being backed up

When an edited photo or video of the library has no edited version to copy, and nothing else failed, the app SHALL back up its original and SHALL say on the Backup screen that it is backed up without the edit. It SHALL NOT count the edit as backed up, SHALL try the edit again on later runs without sending the original again, and SHALL send it like a later edit once it can be read. An edit that exists but was not delivered SHALL wait instead.

#### Scenario: Nothing is fetched only to be rejected

- **WHEN** a later run meets an item that still has no rendered version
- **THEN** nothing of it is exported

#### Scenario: The item leaves the backup

- **WHEN** a whole run no longer finds the item, deleted or not in the chosen albums
- **THEN** it is no longer listed, and is listed again if a later run finds it

#### Scenario: No rendered version

- **WHEN** an edited video has no rendered version
- **THEN** its original is backed up and listed as backed up without the edit

#### Scenario: The render did not arrive

- **WHEN** the rendered version exists but could not be fetched
- **THEN** nothing is sent, and the item waits with its reason

#### Scenario: The edit works later

- **WHEN** a later run can read the edit
- **THEN** it is uploaded as a new file beside the original, and the item is no longer listed

#### Scenario: After a reinstall

- **WHEN** the folder already holds the original
- **THEN** it is recognised and not uploaded again

### Requirement: A stuck item can be passed over by the person

After three attempts, an item whose original or edit cannot be fetched or read SHALL offer "Leave out", and, for a photo or video of the person's own library with no linked file whose edit does not arrive, "Back up the original". A left out item SHALL be listed as left out, never counted as backed up or as waiting, and SHALL offer to be included again. The app SHALL decide neither by itself. A chosen original SHALL be listed as backed up without the edit.

#### Scenario: Not before it is stuck

- **WHEN** an item has been tried fewer than three times
- **THEN** its row offers neither

#### Scenario: Left out

- **WHEN** the person leaves a stuck item out
- **THEN** later runs send nothing of it, even after it changes, and it is listed under "Left out"

#### Scenario: A left out item is not on the phone

- **WHEN** a whole run no longer finds it, deleted or not in the chosen albums
- **THEN** it is neither listed nor counted, and is left out again if a later run finds it

#### Scenario: Included again

- **WHEN** the person includes it again
- **THEN** the next run tries it afresh

#### Scenario: The original is chosen

- **WHEN** the person chooses "Back up the original"
- **THEN** the original is uploaded and the edit is tried again on later runs

#### Scenario: The original cannot be read either

- **WHEN** a chosen original fails three times
- **THEN** its row says why and offers "Leave out"

#### Scenario: An edit that never arrives

- **WHEN** an item backed up without its edit has one that could not be fetched
- **THEN** it is asked for again at most once a day, and on "Back up now"

#### Scenario: Only left out items remain

- **WHEN** everything else is backed up
- **THEN** the screen says "Backed up, 1 item left out", and the pill and Settings say the backup is done

### Requirement: A waiting item can be tried again and shows its download

While no run is going, a row that waits on its own item SHALL offer "Try again", which runs the backup under the same rules as "Back up now". While an item is being fetched from iCloud, its row SHALL show how far the download is in place of its buttons.

#### Scenario: Try again

- **WHEN** the person presses "Try again" on a row
- **THEN** a backup run starts

#### Scenario: The reason names what can be pressed

- **WHEN** a row offers "Try again"
- **THEN** its reason names "Try again"; while a run goes, and in the large view, it names no button

#### Scenario: A download is under way

- **WHEN** iCloud reports that a listed item is 40% fetched
- **THEN** its row shows 40% and a progress bar, without its reason and buttons

### Requirement: The fixed part of the Backup screen holds its buttons

The part of the Backup screen that stays in place SHALL hold only what a person presses there and what concerns the last press or the run under way. The automatic backup switch and what leaving the app does SHALL scroll with the page, after the rules.

#### Scenario: A backup at rest

- **WHEN** the screen of a set up backup is shown
- **THEN** the switch and the note about leaving scroll with the page

### Requirement: The Backup screen speaks the app's language

The Backup screen SHALL be worded in the app's language, German with "du" or "Sie", including its lists, buttons, notices and rules. In German the phone's backup is "Sicherung" and a server's copy "Backup".

#### Scenario: A German phone

- **WHEN** the app's language is German
- **THEN** no sentence of the Backup screen is English

### Requirement: A listed item can be recognised

Each item the Backup screen lists SHALL show its picture when the phone has one. Tapping it SHALL open a view titled "Photo" or "Video" with that picture, one line of date, time, a video's length and size where known without fetching, then why it is listed, its step and error code. The view SHALL NOT wait for a larger picture: it replaces the small one if it arrives within about 10 seconds, with no spinner.

#### Scenario: Finding the item

- **WHEN** the person taps a listed video
- **THEN** it opens with its date, time, length, size and the row's reason, and closes again

#### Scenario: The large picture never arrives

- **WHEN** the item is in iCloud only and no large picture is delivered
- **THEN** the facts and the small picture stay, and nothing keeps spinning

### Requirement: Backup settings can be changed and backup turned off

The Backup screen SHALL let the person change the album choice, the network rule, the charger rule and whether videos are included on a set-up phone, and the backup settings SHALL let them turn backup off. Turning it off SHALL stop a run that is going, turn automatic backup off and cancel its scheduled work, and SHALL let no run start until the person turns backup on again, which SHALL bring automatic backup back if it was on before. Neither SHALL delete anything on the server or on the phone.

#### Scenario: The phone albums switch applies at once

- **WHEN** the person turns "Create my phone albums in Stube" on where it would fill a shared album, and then cancels the question
- **THEN** nothing is saved and the switch stays off; without a shared album it is saved at once, and a choice that cannot be saved puts the switch back and says so

#### Scenario: Turning backup off asks

- **WHEN** the person chooses "Turn off backup"
- **THEN** the app asks first, and Cancel leaves backup on

#### Scenario: A changed rule applies to what is next

- **WHEN** the person changes "Wi-Fi only" to allow mobile data
- **THEN** the next request and the next scheduled work follow the new rule

#### Scenario: Turned off and on again

- **WHEN** the person turns backup off and later on
- **THEN** it continues into the same device folder and uploads nothing again that the server already holds

### Requirement: Backed-up phone albums appear in the Stube library

A setting, "Create my phone albums in Stube", SHALL be on by default with "Selected albums" and off by default with "All photos". While it is on, each selected album, or with "All photos" every album of their own that is not cloud-shared, SHALL appear as an album of the same name in the person's Stube library with its backed-up photos. The app SHALL write only into albums this device created, and SHALL only add to them.

#### Scenario: All photos, with albums

- **WHEN** the person turns the setting on with "All photos"
- **THEN** every album of the person's own that is not cloud-shared is created in Stube, and no automatic group

#### Scenario: An automatic group

- **WHEN** a group the phone puts together by itself, such as an iPhone's "Videos" or "Favourites", is covered by the backup, selected or with "All photos"
- **THEN** no album is created for it, and an album made for it earlier stays and gets nothing more

#### Scenario: The setting is turned off

- **WHEN** the person turns the setting off
- **THEN** nothing more is added to Stube albums and none is deleted

#### Scenario: The phone album shrinks or goes

- **WHEN** a photo leaves the phone album, or the phone album is deleted
- **THEN** nothing changes in Stube

#### Scenario: Renamed or deleted in Stube

- **WHEN** the person renames or deletes such an album in Stube
- **THEN** a renamed album keeps its new name and keeps receiving photos, and a deleted one is not created again

#### Scenario: The name is taken

- **WHEN** the library already has an album of the phone album's name, the person's own or another device's
- **THEN** the app creates its own album named with the device in brackets, such as "Camera (Pixel 8)", and leaves the other one as it is

#### Scenario: Two phone albums with one name

- **WHEN** two selected phone albums have the same name
- **THEN** each gets its own album, the second name ending in " (2)"

#### Scenario: A photo removed in Stube stays removed

- **WHEN** the person removes a photo from such an album in Stube and a later run sees it in the phone album
- **THEN** the app does not add it again

#### Scenario: The server has not processed the photo yet

- **WHEN** an uploaded photo is not yet in the Stube library
- **THEN** a later run adds it, and the backup of the file does not wait for this

#### Scenario: A backup that was interrupted

- **WHEN** a run ended early or the system stopped the app, and another run starts while the person's rules allow the network
- **THEN** before it sends anything it brings the phone albums up to date with what is already backed up, so albums do not wait for the whole library
- **AND** a failure of this step does not stop the run

### Requirement: The person is told when backup shares photos

While backup on this phone adds photos to a Stube album, the screens that show who sees it SHALL say that new photos and videos are added and shared, with their location. With a backup lookup, new recipients SHALL wait for its result; removing access stays available. A phone SHALL state this only of albums its own backup fills, not of one from an iCloud Shared Album no longer ticked. Other share screens, the web's included, SHALL say quietly that a phone's backup may fill the album.

#### Scenario: Sharing an album that backup fills

- **WHEN** the person opens the share screen of an album this phone's backup fills, shared or not
- **THEN** the screen says that backup adds new photos from the phone's album and that everyone the album is shared with sees them, with the location they carry

#### Scenario: Backup is slower than the share list

- **WHEN** the share list is ready and the phone is still checking backup
- **THEN** the owner can remove access but cannot grant a person or the household access
- **AND** the screen does not yet say that a phone's backup may fill the album
- **AND** if backup fills this album, the warning appears before the new recipient actions in reading order when they become available

#### Scenario: Backup cannot be checked

- **WHEN** the phone cannot read its backup record
- **THEN** the owner sees that the check failed and can retry or remove access, without new recipients being offered until the check succeeds
- **AND** that error stands alone, without the quiet line about a phone's backup

#### Scenario: Who has access cannot be read

- **WHEN** the share screen of an album this phone fills cannot load who has access
- **THEN** it says what backup does all the same

#### Scenario: The choice changes

- **WHEN** the person changes the albums on the Backup screen, or changes the backup settings or turns backup on there
- **THEN** the app asks again who sees the albums backup fills

#### Scenario: Another album

- **WHEN** backup is off, the phone albums setting is off, the phone album is not covered, or this phone did not make the album
- **THEN** the share screen says nothing about this phone's backup, only that if a phone's backup fills the album, new photos are added and shared too, with their location

#### Scenario: A shared album on the Backup screen

- **WHEN** the person opens the Backup screen or the backup settings and an album backup fills is shared, with phone albums in Stube on
- **THEN** it is named with "your household" or the number of people, and say that new photos are shared by themselves, with the location they carry

#### Scenario: Who sees it cannot be read

- **WHEN** the server cannot be asked
- **THEN** they say that the app could not check whether the albums are shared

### Requirement: A restored server is checked before anything is called backed up

When `/me/households` lists a restore this account and device have not seen, the app SHALL ask about every linked file made after that backup, less 24 hours, at the start of a run before it uploads, and SHALL not say anything is backed up until it was answered for. A lost file SHALL lose its link and be sent again if it can be; the phone and the server SHALL lose nothing. An answer that is missing or not told SHALL never count as lost.

#### Scenario: A lost file

- **WHEN** a file made after the backup is gone and its item is on the phone and covered
- **THEN** the item waits to be sent again, under the usual network, power and storage rules

#### Scenario: A file in the trash

- **WHEN** the file is in the trash
- **THEN** nothing is sent again

#### Scenario: No full answer

- **WHEN** a question fails, is refused or leaves a file untold
- **THEN** the restore stays unchecked, the backup still sends what is new, and the app does not say the items are backed up

#### Scenario: A shared album that cannot be read

- **WHEN** a ticked shared album cannot be read
- **THEN** the person's own lost items are sent again, those that may be in that album wait, and none of them is counted as not on the phone

#### Scenario: A run that ends early

- **WHEN** the run ends before every file was asked about
- **THEN** the next run goes on where it stopped

#### Scenario: What cannot be sent again

- **WHEN** a lost item is not on the phone, or is not part of what is backed up now
- **THEN** it is counted as such until the person dismisses the count

#### Scenario: Opening the Backup screen

- **WHEN** the Backup screen opens after a restore and no run is going
- **THEN** the check runs there, the screen says Stube was restored and that it is checking, and a press on Back up now waits for it

#### Scenario: What the check found

- **WHEN** the check is finished
- **THEN** the screen says how many items were missing and will be sent again, whether they wait or run, or are lost, until they have arrived or the person dismisses it

#### Scenario: What holds the check up

- **WHEN** the server does not answer for some files, or a ticked shared album cannot be read
- **THEN** the screen says which of the two it is, names the album where the phone still knows its name, and says that unticking it finishes the check

#### Scenario: Phone albums

- **WHEN** an album the app made after the backup is gone, or a photo of an album is sent again, at once or once it is covered again
- **THEN** a later run makes the album again and puts the photo back, and albums the server still has or that are older than the backup are left as they are

#### Scenario: Told without opening Backup

- **WHEN** items are gone for good, or a shared album holds the check up
- **THEN** the Library says so with Open Backup until the count is dismissed or the check finishes, says nothing there about items that are only sent again, and still says there that automatic backup is overdue

#### Scenario: An older server

- **WHEN** the server lists no restores field
- **THEN** nothing changes
