# Spec Delta

## Purpose

Lets a person share one or several photos or videos from another app into Stube Photos on Android and iOS, choose the account and an optional album they can write to, and have the original files land in their library once each, privately unless they choose otherwise.

## ADDED Requirements

### Requirement: Stube Photos accepts photos and videos from the share sheet

On Android the Photos app SHALL accept `ACTION_SEND` and `ACTION_SEND_MULTIPLE` for `image/*` and `video/*`, and on iOS its Share extension SHALL accept images and movies, one or many. It SHALL NOT appear for any other type, and it SHALL request no new permission to read what was shared.

#### Scenario: Several photos from a chat app

- **WHEN** the person shares three photos from another app and chooses Stube Photos
- **THEN** the confirmation sheet opens with three items and nothing has been sent to any server

#### Scenario: A document is not offered

- **WHEN** the person shares a PDF
- **THEN** Stube Photos is not listed as a target on either platform

#### Scenario: A mixed share keeps only photos and videos

- **WHEN** an Android share carries two photos and one text file
- **THEN** the sheet lists the two photos and says one item is not a photo or video and was left out

#### Scenario: Not signed in

- **WHEN** the person shares photos while no account is signed in (the sign-in or server screen shows, not the start while accounts are still being restored)
- **THEN** the person is told once per share to sign in to Stube Photos first (to open an account or sign in when the screen offers a signed-in account to open), the share stays held and is offered once an account is signed in or opened while the app's process lives, no shared file is opened or copied, and no request is sent

#### Scenario: A provider does not answer

- **WHEN** the person shares items from an app whose provider gives no answer, or sends the bytes of one item very slowly but without a pause
- **THEN** within half a second the screen says the shared items are being prepared and offers Cancel; an item whose provider says nothing for 8 seconds (its name, size and type), 60 seconds (its opening) or 30 seconds between reads of its bytes is left out as one that took too long to open and the others go on; a provider that stays blocked is not asked again, by this share or a later one, until its call returns, so the pictures of other providers are still read; an item that keeps sending bytes is never cut off; one silent authority is not asked again in that share; Cancel, or the end of the session, ends it and deletes what was copied

#### Scenario: Both Stube apps installed

- **WHEN** the General app and Stube Photos are both installed and both declare a matching share target for the shared type (Files declares `*/*`, so the General app may)
- **THEN** the person picks one in the OS chooser, only the app picked acts, neither passes the share to the other, and the General app's own share handling is unchanged; the change asserts nothing about how the OS lists or orders them

### Requirement: The app is called Stube Photos on both platforms

The launcher and the share sheet of the operating system SHALL list the app as "Stube Photos" on Android and on iOS, and the app SHALL use the same name for itself (its task in Recents, its window title). The package name, file names and links are not part of the name and do not change.

#### Scenario: The launcher and the share sheet

- **WHEN** the person looks for the app in the launcher, or opens the share sheet for a photo
- **THEN** the entry reads "Stube Photos" on Android and on iOS, and the share target on Android carries the app's name because it declares none of its own

#### Scenario: Recents

- **WHEN** the person opens the app and then the list of recent apps
- **THEN** the app's card reads "Stube Photos"

### Requirement: Eligibility is checked before any file is copied

Before opening or copying any shared file, the app SHALL check that an eligible signed-in account with a household exists and, on iOS, that a fresh App Group snapshot exists. It SHALL check again at confirmation and at adoption. A share that fails a check before confirmation SHALL leave nothing staged and send nothing, and an account that signs out SHALL lose its staging. A confirmed batch whose household no longer matches SHALL be parked, never deleted.

#### Scenario: No account

- **WHEN** a photo is shared and no account is signed in
- **THEN** the sheet says to sign in, zero bytes are staged and zero requests are sent

#### Scenario: Stale or missing iOS snapshot

- **WHEN** the extension finds no snapshot, an unreadable or newer-schema one, an empty one, or one older than the freshness limit
- **THEN** it shows "Open Stube Photos once, then share again", stages zero bytes and sends zero requests

#### Scenario: Signed out after the pick, before confirmation

- **WHEN** the chosen account is signed out between the pick and the confirmation
- **THEN** nothing is adopted, the bytes staged so far are deleted, and the sheet says to share again

#### Scenario: Household changed after the pick, before confirmation

- **WHEN** the account's household or the snapshot generation changed between the pick and the confirmation
- **THEN** the extension writes no confirmed manifest, the not-yet-confirmed staged bytes are deleted, and the person is told to share again

#### Scenario: Confirmed batch for an account that signed out

- **WHEN** the app finds a confirmed manifest for an account that was explicitly signed out
- **THEN** the batch is not adopted and its staging is deleted, as sign-out deletes that account's batches

#### Scenario: Confirmed batch for another household

- **WHEN** the account is signed in but its session is bound to another household than the manifest's
- **THEN** the batch is adopted as parked ("Switch back to <household> to finish"), nothing is uploaded elsewhere, and nothing is deleted, however long it waits

### Requirement: The person confirms the destination before anything leaves the phone

The sheet SHALL name the account, its server and its household, and offer an optional album, before any byte is sent. Dismissing the sheet SHALL send nothing and delete what was staged. Only albums the account may add to, its own and those shared with it, SHALL be offered, and the account and household SHALL be those of a signed-in session, never a guess.

#### Scenario: Account and household are named

- **WHEN** the sheet opens for an account named "Anna" on a server in the household "Home"
- **THEN** the sheet shows "Anna", the server's name and "Home" before the confirm button

#### Scenario: Several accounts

- **WHEN** two accounts are signed in and the person picks the second
- **THEN** the album list is that account's list and the batch is bound to that account only

#### Scenario: Dismissed without confirming

- **WHEN** the person closes the sheet
- **THEN** no request is made and the staged copies are deleted

#### Scenario: Denied album list

- **WHEN** reading the account's albums answers 403 `urn:stube:problem:forbidden`
- **THEN** the sheet offers no album, says albums cannot be listed, and the person can still confirm an import without an album

### Requirement: The sheet leads with where the items go

The sheet SHALL show the choice "Add to" before what is shared, and SHALL say the items in one line with their number and total size, with small pictures of them where the phone can show them. A progress bar SHALL show only while something is still being prepared. A file SHALL be named only when something is wrong with it. The chosen place SHALL carry a check mark, and the sheet SHALL be in the person's language.

#### Scenario: Everything is ready

- **WHEN** three prepared items are shared
- **THEN** the sheet shows one line with "3 items" and their size, no progress bar and no file name

#### Scenario: One item could not be read

- **WHEN** one of the shared items cannot be read
- **THEN** the sheet names that item as left out

#### Scenario: German

- **WHEN** the person's language is German with "du" or "Sie"
- **THEN** every word of the sheet and of its preparing view is German in that form

#### Scenario: Messages around the sheet

- **WHEN** the app tells the person something about a share outside the sheet
- **THEN** the message is in the person's language

#### Scenario: The iPhone extension's language

- **WHEN** the iPhone extension shows its sheet
- **THEN** it speaks the language chosen for the shown account as the app last wrote it, and the phone's language when none was chosen
- **AND** the account's name, which the app writes, is worded in the same language

### Requirement: Imports are private unless the person chooses an album, and sharing is never silent

A confirmed import SHALL land in the person's own home space and join no album unless one is chosen. Because an album's audience cannot be verified in v1, choosing one SHALL show an audience warning that claims neither private nor shared, acknowledged once per destination. Writability SHALL be re-read from the album list right before each add. The import SHALL create no share, link or permission.

#### Scenario: Private by default

- **WHEN** the person confirms with no album
- **THEN** the files are created in their home space and no album request is made

#### Scenario: Audience warning when sharing cannot be verified

- **WHEN** the person picks an album, which in v1 always has an unverifiable audience
- **THEN** the confirm button stays disabled until the person acknowledges that Stube Photos cannot check who can see the album and that the photos join it with their location, and the wording says neither that the album is private nor that it is shared

#### Scenario: An empty share list proves nothing

- **WHEN** the share and share-link routes would answer an empty list for the album
- **THEN** the app does not treat the album as private, and it reads the share route only for an album the list reports as shared

#### Scenario: A listed album reports sharing

- **WHEN** the album list shows `shared: true` or a role other than `owner` for the chosen album
- **THEN** the warning says the album is shared, and the acknowledgement is asked again if it was given for another state

#### Scenario: The people who see a shared album are named

- **WHEN** the person picks their own album that the list reports as shared, and its shares and the household's members can be read
- **THEN** the warning names the people, or says "everyone in the household, including people who join later"; when they cannot be read it only says that the album is shared

#### Scenario: An album shared with the person

- **WHEN** an album shared with the person lists them as `contributor`
- **THEN** it is offered and marked "Shared with you", and the warning names who sees it when the album tells them and says its owner can share it with more people later

#### Scenario: The warning is where the album was chosen

- **WHEN** the person chooses an album in a list longer than the screen
- **THEN** its warning and the "I understand" box appear directly under that album and are scrolled into view, and a screen reader reads them next

#### Scenario: Only viewing is not offered

- **WHEN** an album shared with the person lists them as `viewer`, at selection or at execution
- **THEN** it is not offered, and a batch for it is held with nothing added

#### Scenario: An album the person cannot write to

- **WHEN** an album's `role` is not one that may add photos
- **THEN** the album is not offered

#### Scenario: Acknowledged once per destination

- **WHEN** an add is retried or the batch resumes for the same album id and role
- **THEN** the audience question is not asked again

#### Scenario: Destination changed

- **WHEN** the person chooses another album, or the list shows another id, role or `shared` value for it
- **THEN** the audience warning is shown and acknowledged again

#### Scenario: Album missing at execution

- **WHEN** the album is not listed when the first add of a run or a retry is about to be sent
- **THEN** nothing is added, the batch is held, the photos stay in the library, and the person can only choose another album or skip the album

#### Scenario: Album no longer writable at execution

- **WHEN** the listed album's `role` no longer allows adding
- **THEN** nothing is added and the batch is held, and acknowledging the audience does not override this

#### Scenario: Album id or role changed at execution

- **WHEN** the listed album's id or role differs from the confirmed one
- **THEN** nothing is added, the batch is held, and the person can only choose another album or skip the album

#### Scenario: Denied at add time

- **WHEN** adding to the chosen album answers 404 `urn:stube:problem:not-found` or 403 `urn:stube:problem:forbidden`
- **THEN** the photos stay in the library, the batch says they were not added to that album, and the person can choose another album

#### Scenario: Offline snapshot makes no live claims

- **WHEN** the iOS extension shows albums from the App Group snapshot
- **THEN** the list is labelled as last seen, carries ids and names only, shows no counts and no privacy or sharing claim, and the live checks happen in the app at execution

### Requirement: Original bytes and metadata are kept exactly

The Photos app SHALL upload the bytes the sender supplied: no re-encoding, resizing, transcoding, metadata removal, metadata addition or rename of content. GPS and other metadata SHALL be present exactly when the supplied file holds them. The app SHALL NOT claim a location it did not receive. A Live Photo keeps both parts only when the sender supplies both.

#### Scenario: Byte-identical upload

- **WHEN** a JPEG with GPS EXIF is shared
- **THEN** the BLAKE3 of the uploaded blob equals the BLAKE3 of the file the sender supplied

#### Scenario: Location removed by the sender or the system

- **WHEN** the supplied file has no GPS because the sender's picker or the system redacted it
- **THEN** the app uploads it as is, and the guide and the sheet's help say the sender or system may remove location

#### Scenario: HEIC stays HEIC

- **WHEN** the sender supplies a HEIC file
- **THEN** the library file is that HEIC with its original extension and media type

#### Scenario: Live Photo with both parts supplied

- **WHEN** one shared item hands over both a still and its paired video as readable files
- **THEN** both are imported byte for byte, each once, in the same folder under their supplied names, and neither is merged, converted or stripped

#### Scenario: Live Photo with one part supplied

- **WHEN** the sender supplies only the still
- **THEN** the still is imported as a photo, no clip is invented or searched for, and the sheet says the video was not included

#### Scenario: A still and a video that nothing pairs

- **WHEN** a share carries a photo and a video as separate items with no structure that ties them together, or Android delivers them in one `ACTION_SEND_MULTIPLE`
- **THEN** they are two plain items, and pairing by file name is not attempted by the app

#### Scenario: One part of a pair fails

- **WHEN** the still has uploaded and linked and the video upload fails
- **THEN** a retry uploads only the video, the finished still is not uploaded or linked again, and the group counts as done only when both parts are done

#### Scenario: One part is already in the library

- **WHEN** the video's hash is already in the library and the still's is not
- **THEN** only the still is imported

### Requirement: Files land in a private folder the app created

Imported files SHALL go into a folder the app itself created under the person's home root and recorded for that account. The app SHALL NOT reuse a folder by name, and SHALL check at execution that the folder is live and that neither it nor any ancestor up to the home root carries a share or link. A found share, or a check that cannot be completed, SHALL hold the batch. The check holds for the moment it ran only.

#### Scenario: Name already taken

- **WHEN** creating `Shared to Stube` answers 409 `urn:stube:problem:files:name-conflict`
- **THEN** the app creates the next free name such as `Shared to Stube (2)`, records it, and does not read or use the folder that held the name

#### Scenario: A fresh folder is checked too

- **WHEN** the app has just created a fresh folder and the home root carries a share or link
- **THEN** the check covers the root's grants, finds the share, and holds the batch before any file is created, because the new folder inherits the root's audience

#### Scenario: Recorded folder visible to others

- **WHEN** a share or link exists on the recorded folder or an ancestor when a run starts
- **THEN** nothing is created, the batch is held, and the person can import anyway, choose a new private folder, or cancel

#### Scenario: Import anyway does not override a missing folder

- **WHEN** the recorded folder is missing, trashed, unreadable or its chain does not reach the home root
- **THEN** import anyway is not offered, and the app creates a fresh folder or holds the batch

#### Scenario: Recorded folder cannot be checked

- **WHEN** reading the folder, its path or its shares answers 403 `urn:stube:problem:forbidden` or fails
- **THEN** the folder counts as unknown and the batch is held

#### Scenario: Recorded folder was deleted

- **WHEN** reading the folder answers 404 `urn:stube:problem:not-found`
- **THEN** the app creates a fresh private folder, records it, and checks it

#### Scenario: Change after the check

- **WHEN** someone shares the folder or the home root after the check passed and while the run is still creating files
- **THEN** the app makes no promise about that run, the guarantee is only that the folder was checked when the run started, and the next run checks again and holds the batch

#### Scenario: Another account's folder

- **WHEN** a second account on the phone imports
- **THEN** it uses its own recorded folder and never one recorded for the first account

### Requirement: Only exact copies are treated as duplicates

Before uploading, the app SHALL treat an item as already present only when its BLAKE3 equals content the account holds: another item in the same share, an asset in the account's library, or a blob the account references. No similarity, name, size or date match SHALL decide it.

#### Scenario: Same bytes twice in one share

- **WHEN** two shared items have the same BLAKE3
- **THEN** one file is uploaded and linked, and the batch reports one duplicate left out

#### Scenario: Already in the library

- **WHEN** `POST /api/photos/v1/assets/lookup` returns an asset for the item's hash
- **THEN** no upload and no Files entry is made, and when an album was chosen that asset is added to it

#### Scenario: Blob held but no asset

- **WHEN** the library lookup finds nothing and `POST /api/v1/blobs/check` reports the hash present
- **THEN** the file is created from the claim without sending bytes

#### Scenario: Similar but different photo

- **WHEN** two photos look alike but differ in a single byte
- **THEN** both are imported

#### Scenario: Denied lookup

- **WHEN** the lookup answers 403 `urn:stube:problem:forbidden`
- **THEN** the batch pauses with the reason `access`, sends no bytes, and no item is marked done

### Requirement: A confirmed import is queued durably and resumes

After confirmation the batch SHALL be written to a durable per-account queue before the first upload request, and SHALL survive the app being killed, the phone restarting and a sign-in refresh. Work SHALL resume when the app next runs and, where the operating system allows it, in the background. The queue SHALL show what is waiting and why.

#### Scenario: Killed mid-upload

- **WHEN** the app is killed halfway through an append
- **THEN** the next run asks the server where the upload is and continues from that offset

#### Scenario: No network

- **WHEN** the person confirms with no connection
- **THEN** the batch is queued as waiting for the network and uploads when a connection returns

#### Scenario: iOS extension ended early

- **WHEN** the extension was terminated after staging but before the person confirmed
- **THEN** the unconfirmed batch is never uploaded and, once its lease is 24 hours stale, is deleted by a sweep that does not own the account (the account's start sweep deletes it sooner when this app instance did not make it)

#### Scenario: Background limits

- **WHEN** an iPhone does not give the app background time
- **THEN** the batch shows "If you leave Photos, this continues when you open it again" and loses nothing

#### Scenario: A share that runs on Android

- **WHEN** a share runs on Android and the person leaves Photos
- **THEN** it goes on with a notification, and its row says "This goes on when you leave Photos."; the row of a share that waits for a connection, Wi-Fi or the server says the same

#### Scenario: iOS completes on the next open

- **WHEN** the iOS extension handed off a confirmed batch and the app is not running
- **THEN** the sheet said the upload happens the next time the app is opened, nothing is promised sooner, and the app uploads on that open unless a real background transfer already did

#### Scenario: Status, retry and verification

- **WHEN** the person opens the queue
- **THEN** every item shows its state and reason, a held or failed item offers retry and discard, and a finished item can be checked against the library by hash

#### Scenario: Each file has its own line

- **WHEN** the person opens "Show files" on a share in the Shared photos screen
- **THEN** every file of the share is listed in the order it was added with its name (or "Photo N of M" when it has none) and one status word with one sentence: waiting, checking, uploading with its percentage, adding, added, left out, too large, cancelled, or "Needs you" with the reason; a file in the library but not in the album says so, and one note says the share continues by itself while the app is open when something waits (`import_item_words_test`, `import_item_list_test`)

#### Scenario: Retry or discard one file

- **WHEN** a file of a paused share waits for the person and the person taps Retry, Retry all or Discard
- **THEN** Retry moves only that file (or every file a retry can mend) and the share runs again; Discard first asks, then leaves that one file out, deletes only its staged copy (the original stays where it is) and counts it as left out so the share can end; a file already linked, a share of an earlier process and a share that runs offer neither (`item_actions_test`, `import_item_list_test`); a file that waits for storage has both, and Retry ends the wait at once; Retry after a lost blob or an upload the app could not confirm goes through the upload again under a new create key and creates the file once (`item_retry_engine_test`)

#### Scenario: A large file moves the bar while it uploads

- **WHEN** one large file of a share is uploading
- **THEN** the bar and its percentage follow the bytes the server has confirmed (`the_bar_follows_the_bytes_of_the_upload_that_runs`), so a single 200 MiB file does not sit at 0% until it is done; the line under the bar still counts files ("0 of 1 added"), no byte count or file name is shown, and the bar never goes back during a run, also when an upload resumes from the server's offset

#### Scenario: A write meets a reader

- **WHEN** the import writes its queue while another connection is reading the same file (the queue screen, a sign-out pass)
- **THEN** the write waits a moment for the reader instead of failing as "database is locked", so the step of the import that made it does not fail (`a_write_waits_for_a_reader_instead_of_failing`)

#### Scenario: A running share stays in front after the person leaves the progress screen

- **WHEN** a share is still being added and the person is on the Library or Albums, because they left the progress screen that opens after Add or opened the app after a cold start that resumed the share
- **THEN** one row above the navigation says "Uploading" with how many files are added of how many, its bar follows the bytes, and a tap opens the progress screen (`app_share_flow_test` "after the person leaves the progress screen one row still shows the running share, opens Imports, and goes when the share is cancelled"; `the_row_shows_the_bar_from_bytes_and_a_tap_opens_imports`)

#### Scenario: One row for every running share

- **WHEN** more than one share is open
- **THEN** there is still one row ("Uploading 2 shares") with the counts and bytes summed, and it says the most pressing state first: a share that needs the person, then one that runs, then one that waits (`several_shares_that_run_are_one_row_with_summed_counts`, `a_share_that_needs_the_person_comes_before_one_that_runs`)

#### Scenario: The row says what waits and what needs the person

- **WHEN** a share waits for something that ends by itself (no connection, Wi-Fi, the server, the album step)
- **THEN** the row says "Paused" and why; and when a share needs the person (sign in again, the account it was shared for, a file that could not be read, temporary copies that could not be removed) it says "A share needs you", why, and "Tap to open Imports." (`a_pause_that_ends_by_itself_says_paused_and_why`, `a_pause_the_person_must_end_says_so_and_names_the_next_step`, `copies_that_could_not_be_removed_stay_in_the_row_after_the_share_is_over`)

#### Scenario: A connection lost in the middle of a file is a wait, not a call for the person

- **WHEN** the network is lost while a file uploads
- **THEN** the engine's reading says it goes on by itself (`goesOnByItself`), the row says "Paused" with "Waiting for a connection.", both in the tray and in Shared photos, and no reason the engine retries by itself says "Resume to try again" (`an_upload_that_loses_the_network_mid_file_waits_by_itself`, `the_engines_word_decides_not_the_name_of_the_reason`, `import_reasons_test`)

#### Scenario: The row goes when nothing is open

- **WHEN** every share is done or cancelled and no staged copies are owed
- **THEN** the row is gone and takes no space; it follows the engine's own progress and adds no polling (`it_goes_when_every_share_is_done_and_comes_back_with_the_next`, and the cancel in the app test above)

#### Scenario: The Library shows what a share added

- **WHEN** a share is done and the library then holds the assets of the files it added
- **THEN** the Library looks again by the path of a return to it and keeps its scroll position, so the person finds the new photo without leaving and coming back; the engine asks the library by hash after 1, 2, 4, 8, 16 and 32 s and no longer, tells the app after each look that finds assets, and asks for nothing when the share added no file (`the_library_is_told_when_the_asset_of_an_added_file_appears`, `the_look_has_an_end_when_the_asset_never_appears`, `a_share_of_files_the_library_already_held_changes_nothing`, `the_library_is_told_at_once_when_the_album_step_found_the_assets`; app: "what the engine says about the library makes the Library look again")

### Requirement: A manual share follows the network policy

A share SHALL upload only on a network the person's policy allows, which by default is Wi-Fi only, with a metered Wi-Fi network counted as cellular and roaming never uploading. On a network that is not allowed the sheet SHALL show the batch's total size and offer a per-share opt-in to mobile data. A global opt-in SHALL set the default and the per-share choice SHALL override it.

#### Scenario: Mobile data without opt-in

- **WHEN** a person confirms a 2 GiB share on mobile data and has not opted in
- **THEN** nothing is uploaded, the batch shows "Waiting for Wi-Fi", and it uploads when Wi-Fi returns

#### Scenario: Per-share opt-in

- **WHEN** the person chooses "Upload over mobile data for this share"
- **THEN** only that batch may use mobile data, and the next share asks again

#### Scenario: Roaming

- **WHEN** the phone is roaming
- **THEN** nothing is uploaded even with an opt-in

#### Scenario: Low Data Mode

- **WHEN** iOS Low Data Mode or Android Data Saver is on and the network is restricted
- **THEN** the batch waits and says why

### Requirement: Accounts and households never mix

A batch SHALL be bound at confirmation to one server, account and household, and SHALL only ever be sent with that account's session in that household. Switching the active account or household SHALL neither redirect nor drop it. Signing the account out SHALL cancel its batches and delete their staging.

#### Scenario: Active account changes

- **WHEN** a batch is queued for account A and the person switches the app to account B
- **THEN** the batch continues for A, or waits if A's session is unavailable, and nothing is sent with B's token

#### Scenario: Household does not match

- **WHEN** the batch's household differs from the household of the session that would send it
- **THEN** the batch waits with "Switch back to <household> to finish" and sends nothing

#### Scenario: Sign-out

- **WHEN** the person signs the account out
- **THEN** its queued batches are cancelled, in-flight uploads are aborted, and its staging and the extension's snapshot entries are deleted

#### Scenario: The sign-out dialog says what happens to a share

- **WHEN** the person is asked to confirm signing out
- **THEN** the dialog says that anything shared to Photos that is still being added stops, that the originals stay where they are, and that files already added stay in the library (`signed_in_library_sign_out_dialog_says_what_happens_to_a_share_that_is_still_being_added`)

#### Scenario: A second engine of the same app

- **WHEN** a second app engine (isolate or process) tries to import, clean up or sign out an account whose import another engine owns
- **THEN** it writes, fences and deletes nothing, says the account is in use, and tries again later

#### Scenario: A share arrives while another engine owns the account

- **WHEN** a share is taken while another app engine owns the account's import
- **THEN** the share stays held, nothing is staged, the person is told it is waiting, it is offered again for a bounded time, and if the owner has not let go by then the share is ended with words that say nothing was sent and to share again

#### Scenario: A cold start with no network

- **WHEN** the app starts with no network, so its household is not known yet, and a share is held
- **THEN** the share stays held, and when the network returns while the app is in front the household is asked again and the share is taken, without the person leaving and returning to the app
- **AND** a server that answers without a token, or not in time, is asked again at growing intervals, a refresh token the server declared dead is not asked again, and nothing is asked while the app is in the background

#### Scenario: The Library after the server is back

- **WHEN** the Library shows its saved copy or cannot reach the server and the app then gets its token from the server again
- **THEN** the Library looks again without the person tapping Retry or leaving the app (`the_library_looks_again_when_the_server_is_back_without_a_tap`), keeping the list where it is, and a Library that shows the server's own answer is not reloaded (`needs_a_look_only_while_it_shows_what_the_server_could_not_give`)

#### Scenario: A share another engine is copying

- **WHEN** a share is held by the platform and one app engine has begun to copy it while another engine, which found the account's import owned, runs out of waiting
- **THEN** the second engine leaves the share alone and says nothing about it, and the first one ends it and tells the person what became of it; a share the platform no longer holds is not ended again; a share whose copy was cancelled is ended by the engine that is left, which is told of it; a share whose engine went away while it copied is given back, so the next engine, the same app after its activity was recreated included, takes it again; and the share that is promoted next is announced to the engine that ended the old one while it is there, else to the newest

#### Scenario: Recovering an account whose cleanup state is unknown

- **WHEN** an account's import stays closed because what its sign-out left is unknown, and the person asks to remove the unfinished imports and confirms a message that says copies held by Photos for that account are deleted and that originals and photos already in the library are not
- **THEN** only that account's import copies are removed, under the import owner, and only the sign-out entries the person was shown are settled, as one step against every other writer of the ledger: a sign-out begun by another engine meanwhile waits, removes nothing of its own and is never settled by it; cancelling, another owner, an unreadable ledger, a changed session, a newer sign-out attempt or an explicit cleanup that completed since remove nothing, and each is said in words

#### Scenario: Missing scope

- **WHEN** an upload or link answers 403 `urn:stube:problem:forbidden` because the token lacks `core:write` or `files:write`
- **THEN** the batch pauses with the reason `access` and offers sign-in again, and no other account is tried

### Requirement: Staging is bounded and cancelling cleans up

Staged copies SHALL stay in app-private or App Group storage under an owner and lease marker, SHALL be limited in count and bytes, and SHALL be refused when the phone lacks free space. They SHALL be deleted when the batch finishes, is cancelled, or was never confirmed and idle for 24 hours. Confirmed work SHALL never be deleted silently. Cancelling SHALL abort in-flight uploads.

#### Scenario: Too many items

- **WHEN** a share carries more items than the cap
- **THEN** the first items up to the cap are staged and the sheet says how many were left out

#### Scenario: Phone storage full

- **WHEN** copying an item would leave less than the free-space floor
- **THEN** that item is marked "Not enough space on this phone" and the others continue

#### Scenario: Cancel mid-upload

- **WHEN** the person cancels a running batch
- **THEN** in-flight uploads are aborted with `DELETE /api/v1/uploads/{upload_id}`, staging is deleted, and files already linked stay in the library; an abort is one attempt, and one that is not reached is left to the server's own expiry of an unfinished upload

#### Scenario: Orphaned unconfirmed staging

- **WHEN** a sweep that does not own the account finds a staging directory with no batch row, not confirmed, and a lease older than 24 hours
- **THEN** the next start deletes it (`share_import_sweeper_deletes_an_unconfirmed_dir_older_than_the_ttl`), and deletes nothing newer

#### Scenario: Staging left by a copy that died

- **WHEN** the import of an account starts and its staging holds an `unconfirmed` or `staging` batch with no batch row that this app instance did not make, however recently its lease was renewed (the app was killed during a copy or while the sheet was open, or an activity was recreated and the share staged again)
- **THEN** that batch is deleted at once and no longer counts against the cap (`a start sweeps what an earlier run left behind`, `the copy of an engine that died seconds ago is deleted, so a new share fits the cap`), while a batch this app instance made and still holds (a copy or an open sheet), a confirmed batch and a batch with a row are kept, and no share is left out for room that only dead copies hold

#### Scenario: Confirm while another engine starts

- **WHEN** a person confirms a share while another engine of the app takes the account and starts its import
- **THEN** the confirm holds the account's ownership while it decides, so the starting engine cannot sweep the batch between the confirm's look and its write (`the_account_is_owned_while_a_confirm_decides_and_given_up_after`), and a confirm that finds the account owned by another engine decides nothing and deletes nothing: a share that is no longer eligible is told why and its sheet ends (`a_share_that_is_no_longer_eligible_is_told_why_when_another_engine_owns_the_account`), any other stays staged and Add may be tried again (`another_engine_that_owns_the_account_decides_nothing_and_the_share_stays`)

#### Scenario: Confirmed manifest older than 24 hours without a batch row

- **WHEN** a confirmed manifest is older than 24 hours and no batch row exists for it
- **THEN** it is pending adoption, the sweeper keeps its files (`share_import_sweeper_keeps_a_confirmed_manifest_older_than_24h_without_a_batch_row`), the queue shows it as waiting to be adopted with retry and discard, and the app adopts it on its next run

#### Scenario: In-progress staging

- **WHEN** a staging directory's lease was refreshed within the last 24 hours and the sweep does not own the account (the start sweep of the account's owner is the scenario "Staging left by a copy that died")
- **THEN** the sweeper leaves it alone (`share_import_sweeper_keeps_in_progress_staging_with_a_fresh_lease`)

#### Scenario: Crash between steps

- **WHEN** the app or the extension was killed after copying and before writing the confirmed manifest, or after writing it and before the batch row exists
- **THEN** a fresh lease protects the files from a sweep that does not own the account, a stale unconfirmed one expires after 24 hours, and a confirmed one is adopted once by batch id

#### Scenario: Another account's staging

- **WHEN** the sweeper runs for one account
- **THEN** it never deletes, reads or counts another account's directories (`share_import_sweeper_never_touches_another_accounts_staging`)

#### Scenario: Cap reached by waiting items

- **WHEN** held items fill the staging cap and a new share arrives
- **THEN** the share is refused with a message naming the waiting items, and nothing is deleted to make room

### Requirement: A retry never duplicates a file or an album entry

Every creating request SHALL carry an `Idempotency-Key` stored before it is sent, and a retried upload, link or album add SHALL be safe to repeat. A lost response SHALL end with the file in Files once and in the album once.

#### Scenario: Lost link response

- **WHEN** `POST /api/files/v1/files` succeeded but its response was lost and the app retries with the same `Idempotency-Key`
- **THEN** the server returns the stored response and the folder holds the file once

#### Scenario: Same name and same content

- **WHEN** creating a file answers 409 `urn:stube:problem:files:name-conflict`, the `existing` global id is a file, and reading it with `GET /api/files/v1/nodes/{id}` shows a `blake3` equal to the item's and a `parent` equal to the folder the create asked for
- **THEN** the existing file is recorded as the item and nothing is created

#### Scenario: Same content, but no longer in the landing folder

- **WHEN** the `existing` file's `blake3` equals the item's but its `parent` is another folder, or the answer has no `parent` or a null one
- **THEN** the file is not recorded as the item, nothing is created, the item is held as unresolved without a retry, and the person decides

#### Scenario: Same name and different content

- **WHEN** the `existing` file's `blake3` differs or is absent, wherever it sits
- **THEN** the item is created again with `on_conflict: "rename"` under a new `Idempotency-Key`, and `replace` is never sent

#### Scenario: A folder holds the name

- **WHEN** the `existing` global id is a folder
- **THEN** the folder is not read or changed, and the item is created with `on_conflict: "rename"` under a new key

#### Scenario: Blob not claimed

- **WHEN** creating a file answers 404 `urn:stube:problem:not-found` because the caller holds no claim on the blob
- **THEN** the bytes are uploaded and the file is created again, and the link is not retried unchanged

#### Scenario: Denied read of the existing file

- **WHEN** reading the `existing` node answers 403 `urn:stube:problem:forbidden` or 404
- **THEN** the item is held as unresolved and nothing is overwritten or created under that name

#### Scenario: Album add repeated

- **WHEN** the same add is sent again with the same `Idempotency-Key`, or the server answers `already-present`
- **THEN** the album holds the photo once and the item counts as added

#### Scenario: Reused key

- **WHEN** the server answers 422 `urn:stube:problem:idempotency-key-reused`
- **THEN** the app does not rotate the key and resend, it first lists the folder and looks for the item's name or hash, records a match, and otherwise holds the item for the person

#### Scenario: Changed payload

- **WHEN** a request body changes, for example from `fail` to `rename`
- **THEN** it is sent under a new `Idempotency-Key` stored before sending, and a retry of the same body reuses its own key

### Requirement: Failures are named and the person can act

Each failure SHALL be shown on the item or batch with its cause in plain words and the next step, and SHALL never leave an item marked done that is not in the library. Quota, size, rate, network, session and storage problems SHALL map as in `mobile-apps` D17.

#### Scenario: Out of space on the server

- **WHEN** an upload answers 507 `urn:stube:problem:insufficient-storage` with a scope
- **THEN** the batch pauses naming the exhausted scope and resumes when a retry succeeds
- **AND** the words on screen say whose storage is full and what to do about it

#### Scenario: File too large

- **WHEN** an upload answers 413 `urn:stube:problem:payload-too-large`
- **THEN** that item is skipped with the server's limit and the others continue

#### Scenario: Signed out meanwhile

- **WHEN** a refresh and replay both answer 401 `urn:stube:problem:unauthenticated`
- **THEN** the batch waits for sign-in and keeps its staging

#### Scenario: Unreadable shared file

- **WHEN** the system cannot open a shared item
- **THEN** that item is marked unreadable, the rest continue, and nothing partial is uploaded

#### Scenario: Confirmed work that did not finish

- **WHEN** a confirmed item that has no Files entry and no library asset has not finished 7 days after its share was confirmed, or after the person last retried it or its share went on from a hold
- **THEN** it is held with "This didn't finish. Retry or discard?", its staged file is kept, and it is deleted only when the person discards it

#### Scenario: A file with its Files entry or asset keeps its own bounds

- **WHEN** an item already has its Files entry or its library asset after 7 days
- **THEN** it is not held for the 7-day prompt, and the bounds of its album step apply

#### Scenario: A create that may have been sent is not made again by itself

- **WHEN** an item at the link, whose create may have been sent, has not finished after 7 days
- **THEN** it is held as an unconfirmed result, nothing sends that create again until the person retries, and discarding it says the file may already be in the library

### Requirement: Album membership waits for the library asset

When an album was chosen, the app SHALL add a photo only after Photos has made its asset, found by hash with the lookup route, and SHALL keep waiting in the queue, within a bound, when it does not exist yet. The person SHALL see "Added to the library" separately from "Added to the album".

#### Scenario: Asset appears after a short wait

- **WHEN** the asset is not found right after the file is created and is found 20 seconds later
- **THEN** the photo is added to the album once

#### Scenario: Asset never appears

- **WHEN** no asset exists after 24 hours
- **THEN** the item stays in the library as a file, the album step ends as "Not added to the album", and nothing is retried silently afterwards

#### Scenario: Photos module off

- **WHEN** the household has the Photos module off
- **THEN** the sheet is not offered and nothing is staged

#### Scenario: Choose another album after an album-only failure

- **WHEN** only the album add failed with 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`, the files are in the library, and the person picks another writable album
- **THEN** only the album add is retried under a new `Idempotency-Key`, nothing is uploaded or linked again, and no second asset is created

#### Scenario: The new album needs the sharing confirmation again

- **WHEN** another album is chosen after the first was refused
- **THEN** the audience warning is shown and acknowledged again, an acknowledgement for the first album does not carry over, and nothing is added until it is given

#### Scenario: The replacement album is refused too

- **WHEN** the new album also answers 403 or 404 or is not writable
- **THEN** nothing is added, the library files stay, the batch stays open, and the person can try another album, skip the album, or leave the photos in the library
