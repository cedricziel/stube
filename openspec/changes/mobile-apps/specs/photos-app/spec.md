# Spec Delta: photos-app

## Purpose

Defines the Photos app's onboarding and the photo library experience in the `stube_photos` package (timeline, albums, viewer, search, share), which the Photos app and the General app both use, on the photos module API.

## ADDED Requirements

### Requirement: The sign-out question says what happens to waiting photos

Before Photos signs out it SHALL say, in at most three short paragraphs and in the account's language: what has not been backed up and that backup stops, what stays in Stube, and that shared items still being added stop. It SHALL NOT claim a count it cannot read, and SHALL say the shared paragraph whenever it cannot tell.

#### Scenario: Items wait

- **WHEN** 12 items are not backed up and a person chooses Sign out
- **THEN** the question says signing out does not delete them and nothing is backed up while signed out

#### Scenario: Nothing waits

- **WHEN** backup is set up and everything is backed up
- **THEN** the question says nothing is backed up while signed out

#### Scenario: No backup is set up

- **WHEN** no backup is set up
- **THEN** the question says nothing about backup

#### Scenario: The count cannot be read

- **WHEN** the backup's record cannot be read, or the phone cannot be looked through and the record holds nothing waiting or failed
- **THEN** the question says it cannot tell whether everything is backed up, that nothing is backed up while signed out, and names no number

#### Scenario: The phone cannot be counted and items wait

- **WHEN** 300 items in the record wait or have failed and the phone cannot be looked through, as during a run or with backup off
- **THEN** the question says at least 300 items are not backed up

#### Scenario: An item no run has seen

- **WHEN** backup is set up and a photo was added that no run has recorded
- **THEN** the question counts it among the items that are not backed up

### Requirement: Photos has a Settings page

The avatar SHALL open a full "Settings" page: name and server name, then Backup (Photo backup with its state in one line, Shared photos, Remove unfinished imports), Account (a "Switch to" row per other saved account), About (Licences, Server, Version) and Sign out last on its own. A row or group with nothing to offer SHALL be left out. Back from a page a row opened SHALL return to Settings. Its words SHALL be in the account's language.

#### Scenario: Settings with one account

- **WHEN** a person with one saved account and nothing shared opens Settings
- **THEN** there is no Account group, no Shared photos row and no Remove unfinished imports row

#### Scenario: Version

- **WHEN** the app can read its own version
- **THEN** Version shows the app's version and build number and the server's version, and otherwise the row is left out

#### Scenario: The backup line stays current

- **WHEN** a backup run goes on, or ends, while Settings is open
- **THEN** the Photo backup row says what the Library's pill would say, without reopening the page

#### Scenario: The Library header with large text on a narrow phone

- **WHEN** the Library is shown narrower than 400 with text at 150% or more
- **THEN** the title is read whole, the backup pill takes a line below the header with all its words, and the filter chips wrap onto further lines instead of running past the edge
- **AND** a title that still does not fit beside the bar's buttons gets smaller instead of being cut, and the filter chips start where the title does
- **AND** the filter chips scroll away with the photos and keep the keyboard's focus as the list changes, while at the usual text size they stay above the list
- **AND** selecting photos there leaves the chips in the list, switched off, so that no photo moves under the finger

#### Scenario: A backup that cannot be told

- **WHEN** how the backup stands is not yet read or unknown
- **THEN** the Photo backup row says "What is backed up, and when"

#### Scenario: German arrives while Settings is open

- **WHEN** the account's language turns out to be German while Settings is open
- **THEN** the page's words change to German and the page stays open

#### Scenario: A short page

- **WHEN** the page is shorter than the screen
- **THEN** it starts under the bar

#### Scenario: Cancel sign-out

- **WHEN** a person chooses Sign out and then Cancel
- **THEN** they are on Settings and still signed in

### Requirement: Onboarding sets up sign-in and backup

On first launch the Photos app SHALL guide the person through adding a server, signing in, granting photo library access, confirming the device name, and choosing the backup policy and start date, and SHALL let them skip backup setup and still browse the library.

#### Scenario: Complete onboarding

- **WHEN** a person adds their server, signs in, grants full library access, keeps the name "Anna's iPhone", and chooses Wi-Fi only from the setup date instead of everything
- **THEN** the app shows the timeline and the backup status "Up to date" or "Backing up"

#### Scenario: Library access denied

- **WHEN** the person denies photo library access
- **THEN** the app shows the timeline from the server, and the backup screen explains that access is needed with a button to the system settings

#### Scenario: Existing device folder

- **WHEN** the account's home space already contains the folder `Photos/Anna's iPhone`
- **THEN** onboarding offers "Continue backup of Anna's iPhone" or a new name, selects neither for the person, and registers, binds and uploads nothing until a folder is explicitly chosen; skipping or choosing a new name never binds the existing folder

#### Scenario: Continuing shows the chosen folder

- **WHEN** the person chooses "Continue backup of Anna's iPhone"
- **THEN** the setup form shows that folder's name without a field to edit, keeps the network, power, video and start-day choices, and confirming binds only that folder; if it was renamed, moved, replaced or shared before anything was saved the person is sent back to choose again, and if the pending setup was already saved the person is told it is kept for that folder and can only retry it with the network, power, video and start-day choices they made; either way nothing is bound to another folder, no backup starts, and the setup stays pending until the ledger is reconciled

#### Scenario: A confirmed Continue needs only a run

- **WHEN** the person confirmed a Continue and the phone is bound to the folder, but no run has matched the whole folder yet, such as when one item never reads, also after a restart
- **THEN** the Backup screen offers "Back up now", never "Finish setup", and one press runs the continuing run as confirmed; the record stays pending so that the run keeps matching the folder and files nothing twice
- **AND** when more of the library can be read than was confirmed, the press asks for confirmation again
- **AND** whatever needs a set-up phone treats a confirmed Continue as set up

#### Scenario: Pending Continue after a restart

- **WHEN** the person finishes a saved setup that is a pending Continue, interrupted before the phone was bound to the folder or with more of the library readable than was confirmed, and the same account, household and session are still current
- **THEN** the person sees that setup again with the folder name (never its Files id), the network, power and video choices and the start day, and nothing runs until they confirm it again; the saved setup is read again right before the choice is handed back, and a changed, replaced, finished, unreadable or other-household record, a folder with the same name but another id, or a session that is no longer current hands nothing back and says so; leaving keeps the setup pending; a finished setup, a new device's setup or no setup shows nothing, and nothing is registered, bound, deleted or started by looking

#### Scenario: Resuming a pending Continue in onboarding

- **WHEN** the person confirms the saved pending Continue after a restart
- **THEN** the library access is read fresh and asked for if it is not yet decided, the person consents once more to that exact folder, network, power and video choices and start day only if more can be read than they confirmed, and then are the saved setup, the session and the household looked at again and the existing prepare and start path run once with that folder id, policy and start day; leaving at any step keeps the setup pending; a saved setup that changed, cannot be read, belongs to another household or whose session is no longer current starts nothing and is shown again for a new confirmation, never replaced by a new device or another folder; broader access or a folder that cannot be continued asks again for the same folder; a saved setup that is gone or finished after the person began resuming it is told and never becomes the ordinary onboarding; with no saved pending setup at the first look the ordinary onboarding runs unchanged

#### Scenario: Backup is set up and started only from the Backup screen

(On an iPhone and on Android; on other platforms the Backup screen stays a read-only status.)

- **WHEN** a person signed in to an account that has no backup on this phone opens Backup
- **THEN** the screen says what leaving Photos does to a backup and offers "Set up backup" (or "Finish setup" when a Continue was saved and not finished); nothing is read, asked, written or sent until they use it, and the sign-in itself never starts the setup

#### Scenario: Foreground backup runs while Photos is open

- **WHEN** a set-up phone's person presses "Back up now" with photo access that can be read
- **THEN** one run starts for that account's device with the policy and start day they confirmed, the screen shows its progress and keeps "Back up now" disabled while it goes, and leaving the Backup screen leaves the run going, with reopening finding the same run and starting no second; access that is off, an unfinished setup, a household that changed or an ended sign-in are said in words and start nothing

#### Scenario: Leaving the app on an iPhone ends the run, and nothing resumes by itself

- **WHEN** Photos goes to the background on an iPhone, or on an Android phone that will not hold the run, or the account is signed out, switched or its server changes, while a run goes
- **THEN** the run stops, its ledger is closed and nothing restarts when the app returns; a press, registration or Continue that had not started its run yet is refused instead of starting late (a saved setup stays saved and can be finished), and pressing "Back up now" again, or retrying the first backup, is the person's deliberate start: it waits for the stopped run to end, never overlaps it and sends no item that was already sent

#### Scenario: On Android a run goes on after the person leaves the app

- **GIVEN** a run started on an Android phone while Photos was open
- **WHEN** the person switches to another app or the screen turns off
- **THEN** the run goes on, a notification says that photos are being backed up and how far it is, and it is gone when the run ends
- **AND** closing Photos from the recent apps ends the run
- **AND** when the phone takes its hold back while Photos is out of sight, the run stops and is not restarted by itself
- **AND** before a run, the Backup screen says that leaving Photos does not stop it
- **AND** a start that waits for the home server is held in the same way, without a gap before its run, and let go when it waited in vain
- **AND** once a phone refused to hold a run or took its hold back, the screen says to keep Photos open instead

#### Scenario: A run that ended because the app was left says so

- **GIVEN** a run that stopped because the person left Photos or the screen locked
- **WHEN** the person returns to the Backup screen, or opens it later while the app is still open
- **THEN** it says that the backup stopped when they left Photos and to press "Back up now", until the next press
- **AND** on an iPhone the screen says beforehand that leaving Photos or a locked screen stops a backup
- **AND** while "Keep backing up automatically" is on, an iPhone says instead that new photos are backed up by themselves and that "Back up now" sends them right away until Photos is left, and after a stop that the rest is backed up by itself; the words follow the switch as soon as it is flipped
- **AND** while it is on, Android says that new photos are backed up by themselves and that "Back up now" sends them right away and goes on when Photos is left, or on a phone that refuses to hold a run that leaving stops it

#### Scenario: A run that was swiped away does not block the next one

- **GIVEN** a run that ended because Photos was swiped away, while the phone kept the app's process
- **WHEN** the person opens Photos again and presses "Back up now"
- **THEN** the run starts, and a lock that a live part of the app may still hold is never removed


#### Scenario: Not enough room on the phone

- **WHEN** the phone has too little free space for the next item, or cannot tell how much it has
- **THEN** the run stops with "Paused: your phone is too full to send the next item", no item is marked failed or sent, and the next run after space was freed carries on

#### Scenario: What an iPhone sends

- **WHEN** a run backs up an iPhone's photo, video or Live Photo
- **THEN** an unedited item arrives byte for byte as the library holds it, the Live Photo's video with it, and an edited item arrives as its current rendition named with the original stem and the rendition's extension; the untouched original of an item edited before its first backup is not saved, an edited Live Photo sends its rendered video, an item edited after its backup arrives once more under its dated edited name while the first file stays, and no temporary copy stays on the phone after the run or a cancelled read

#### Scenario: Back up now on Android

- **WHEN** an Android owner opens Account and Backup, sets the backup up and presses "Back up now"
- **THEN** the same setup, run and status as on an iPhone apply, the explanation also says that without access to the location of photos only videos are backed up and photos wait, and while a run goes and the Backup screen is in front the screen stays on and the page says so; it may turn off again when the run ends or the person leaves the page

#### Scenario: A phone that was never asked is asked

- **WHEN** access to photos is off on Android, which reports access that was never requested the same way as refused access
- **THEN** the setup explains and offers "Allow access", which asks; only a request that comes back refused offers the phone's settings

#### Scenario: Photos waiting only for their location

- **WHEN** a run ends with nothing waiting to be read but images whose location Android would remove
- **THEN** the headline says the photos wait until access to their location is allowed in the phone's settings, and to press "Back up now" then

#### Scenario: A selection is never called up to date

- **WHEN** the app may read only the items the person selected and nothing is left to send
- **THEN** the headline names those items with their number, never "All photos and videos backed up", and says below that the other photos are not backed up
- **AND** when what may be read cannot be told, or access is off, the screen claims no completeness either

#### Scenario: Items no run has looked at are never called backed up

- **GIVEN** a clean backup record, and items on the phone that the record does not hold in their current version, because the app may now read more (a wider selection, everything, an earlier start day or videos), because they are new or changed, or because the last run stopped early
- **WHEN** the Backup screen is opened or returned to
- **THEN** it says how many items are not backed up yet and to press "Back up now", never "up to date"
- **AND** an item already listed as waiting or failed is not counted again, the count never holds up the screen, and leaving the screen or starting a run ends it
- **AND** while it is counting it says "Checking for photos that aren't backed up yet…", also after a restart and whatever the backup takes, and nothing about what the last backup took
- **AND** when the phone cannot be counted it says only "Nothing waiting to back up"

#### Scenario: A short network loss does not end a run the person started

- **GIVEN** a run started with "Back up now" or by setup
- **WHEN** the network is lost, or Wi-Fi where the policy needs it
- **THEN** the screen says what the run waits for, nothing is read, sent or counted against an item, and the run goes on by itself when the network is back
- **AND** after 10 minutes without it the run ends, and the screen says to press "Back up now" to carry on

#### Scenario: A home server that cannot be reached does not use up a photo's attempts

- **GIVEN** a run started with "Back up now" or by setup
- **WHEN** the server gives no answer, although the phone has a network
- **THEN** the screen says it is waiting for the home server, nothing is counted against an item, and the run goes on by itself when the server answers
- **AND** the number of items waiting is what is left, without those already backed up
- **AND** after 10 minutes without an answer the run ends, and the screen says to press "Back up now" to carry on
- **AND** an item whose transfer fails while the server answers counts that failure as its own
- **AND** a `502`, a `504`, or a `503` with neither a `Retry-After` nor a problem type counts as no answer, because a proxy sends those for a server that is stopped or restarting
- **AND** any other error answer, and a request to sign in again, are handled as before

#### Scenario: Back up now waits for a home server that cannot be reached

- **WHEN** the person presses "Back up now" and the server gives no answer, or a proxy in front of it answers with a gateway error
- **THEN** within a few seconds the screen says it is waiting for the home server, or for a network connection when the phone has none, and the run starts by itself when the server answers, with the setup and photo access as they are then
- **AND** while it waits, no photo is read, no record is opened for a run and no lock is held
- **AND** after 10 minutes without an answer the press is over, nothing starts later, and the screen says to press "Back up now" to carry on
- **AND** leaving the app, signing out or switching the account ends the wait, and a server that answers but refuses is not waited for

#### Scenario: A run that cannot start because another one goes says so

- **WHEN** the person presses "Back up now" while another backup holds the phone's lock
- **THEN** the screen says another backup is already running, and nothing is read or sent

#### Scenario: What is not backed up counts down during a run

- **WHEN** a run sends items while the Backup screen is open
- **THEN** within a few seconds "Not backed up" shows the smaller number, and an item that was sent leaves its list, without the screen being opened again
- **AND** when the phone's record cannot be read for a moment, the screen keeps what it showed

#### Scenario: Automatic backup without a success for a day says so in the app

- **GIVEN** automatic backup is on
- **WHEN** no backup has succeeded for 24 hours, counted from the last success or, when that is later, from when automatic backup was turned on
- **THEN** the Library, with a way to the Backup screen, and the Backup screen say since which day automatic backup has not finished, and why the last try stopped when the app has words for it
- **AND** when the last try stopped only for the phone itself (waiting for Wi-Fi or the charger as the person chose, battery saver, no network or roaming), the Backup screen says it and the Library does not; a home server that is away, an unknown reason and no try at all show on both
- **AND** the notice goes when automatic backup is turned off or once a backup succeeds; a scheduled run that handed the system all it takes counts as one
- **AND** while automatic backup is off, or this phone is not set up, nothing is said and the Library opens no backup record

#### Scenario: The phone says when backup is stuck, only for a person who asked

- **GIVEN** the Backup screen's switch for the notice, which is offered only while automatic backup is on and is off until the person turns it on
- **WHEN** they turn it on
- **THEN** the phone asks for permission to show notifications then and not before
- **AND** when the permission is refused or later withdrawn, the switch shows off, says that notifications are off for Stube Photos and offers the phone's settings

#### Scenario: One notice for each stuck period

- **GIVEN** the notice and automatic backup are on
- **WHEN** photos or videos wait and nothing has been saved for 24 hours, counted from when Stube Photos last saw something saved or, when that is later, first saw something waiting
- **THEN** the phone shows one notice, also while Stube Photos is not running, with no file name, album, account, server or count
- **AND** no further notice comes until something is saved or nothing waits any more
- **AND** a notice that the phone did not take, or would not show because notifications are off, is not counted: the next time Stube Photos looks, it plans it again
- **AND** a run that saves the last waiting item takes the notice back at once, also when the run is ended right after
- **AND** nothing is shown when the last try stopped only for the phone itself (Wi-Fi, charger, battery saver, no network or roaming); items that failed, are too large or were left out do not count as waiting
- **AND** signing out turns the switch off and takes back a pending or shown notice; switching to another account takes it back

#### Scenario: A tap on the notice opens Backup

- **GIVEN** the notice is shown
- **WHEN** the person taps it, with Stube Photos closed, in the background or open
- **THEN** the Backup screen opens, once
- **AND** when a sign-in or the backup setup step comes first, that page shows instead and the tap is forgotten

#### Scenario: What the phone cannot know

- **WHEN** Stube Photos has not run since photos were added (an iPhone decides whether an app runs in the background, and a force-stopped Android app does not run at all)
- **THEN** no notice is promised for those photos, and the switch says so
- **AND** Android may show the notice later than 24 hours while the phone sleeps

#### Scenario: With no run going nothing is said to wait for its turn

- **WHEN** items are not backed up and no run is going
- **THEN** their rows say to press "Back up now" to carry on, and none says it waits for its turn
- **AND** a scheduled run ends at once, as before

#### Scenario: With automatic backup on, what is left goes by itself

- **GIVEN** "Keep backing up automatically" is on and no run is going
- **WHEN** items are not backed up, or a run ended while it waited for Wi-Fi, the charger, a network or the home server, or because the person left Photos or changed what to back up
- **THEN** the headline, the items' rows and the words about how the run ended say that the next automatic backup goes on with them, not to press "Back up now"
- **AND** what only the person can end (signing in, photo access, a full store, a problem with the backup folder, an item too large) promises nothing by itself
- **AND** the words follow the switch as soon as it is flipped; no time is given for the next automatic backup

#### Scenario: A waiting item says why

- **WHEN** an item waits because Android would hand it out without its location, or because the phone or iCloud did not hand out its bytes
- **THEN** its row says which, also after a restart, and Android names no iCloud

#### Scenario: A server that asks to slow down is waited for

- **WHEN** the server answers a backup request with 429 or 503 and a `Retry-After`
- **THEN** the run waits that long and goes on by itself, however often it is asked, the check of the backup folder and the listing of a continued folder's files at its start included, and leaving the app or cancelling still stops it
- **AND** when the run has spent ten minutes waiting with nothing going through (time spent sending does not count), or one wait is too long to sit out, the run ends and the Backup screen says that the server is busy and to press "Back up now", not that the items wait for their turn
- **AND** with no run going, also after a restart, no item's row says that the app asks again by itself or gives a time for a next try; a held-back item is "Still waiting. “Back up now” continues."

#### Scenario: An item that cannot be read waits

- **WHEN** an item's bytes cannot be fetched, such as an iCloud original that does not download, or the network rule no longer allows the run before its read starts
- **THEN** nothing is sent for it, it is not counted as backed up, the Backup screen says that some items could not be read, and a later run reads it again

#### Scenario: Everything is the preselected start

- **WHEN** the setup form opens for a new backup or to continue an earlier one, and the person has chosen no start before
- **THEN** "All photos and videos" is selected and listed before "From today"; with videos left out it says "All photos"
- **AND** setup stays possible while the items are still being counted

#### Scenario: A chosen start is kept

- **WHEN** the person chose a start and goes back to the choice of earlier backups, the form is shown again because library access grew, or a saved unfinished setup is resumed
- **THEN** that start is shown and used, and a phone that is already set up keeps its start day

#### Scenario: Where to start is seen at once

- **WHEN** a person opens the setup form on a phone
- **THEN** "Back up from" and its count line follow the folder name, before the network, power and video choices

#### Scenario: A backup from a day on says so

- **WHEN** a backup that starts from a day has nothing failed and nothing waiting
- **THEN** the Backup screen says "Up to date from" that day and that older photos and videos on this phone aren't included, never "All photos and videos backed up"
- **AND** when the start day cannot be read, it says "Nothing waiting to back up" and claims nothing about completeness

#### Scenario: The folder name is already on the server

- **WHEN** the suggested device name is the name of an earlier backup folder that was found
- **THEN** the form suggests it with the next free number; and when a chosen name is taken all the same, the name field says so in a whole sentence at any text size and is scrolled into view, and the folder of that name is neither used nor changed

### Requirement: Backup setup is offered after the first sign-in

After a sign-in in Photos, the app SHALL offer backup setup before the library, with "Not now", until that account on that phone answers it, by "Not now" or by setting a backup up. It SHALL NOT offer it to an account that was on the phone at app start and was never offered it, or that has a backup there. It SHALL ask for the photo permission only after the person allows access under its explanation.

#### Scenario: The choices before the system question

- **WHEN** the page that asks for photo access shows, before the system question
- **THEN** it shows "All photos", "Selected photos" and "Don't allow" as three rows with an icon and one line each on what the choice means for the backup, and on Android alone a fourth row for the location of photos, which says that without it only videos are backed up and photos wait

#### Scenario: The first sign-in offers backup

- **WHEN** a person signs in for the first time on a phone and chooses "Not now"
- **THEN** the library is shown, nothing is registered and no permission is asked, and neither a restart nor signing in again offers the step, so an update of the app shows it to nobody who answered

#### Scenario: The app goes while the step shows

- **WHEN** the system ends the app, or the person leaves it with the system's Back, before the step is answered
- **THEN** the next start offers the step again

#### Scenario: A session from before the update

- **WHEN** the app starts with an account that was signed in before, also if that sign-in later ends and the person signs in again
- **THEN** the step is not offered

#### Scenario: Backup is already set up

- **WHEN** a person signs in to an account whose backup is set up on this phone, or whose setup there cannot be told
- **THEN** the step is not offered

### Requirement: A run in progress is read at a glance

While a run made in the open app sends, the Backup screen SHALL show a ring with the share of the run's items that are saved, "Backing up", how many of the run are saved, the network and the time the run started, and below a line the item being sent with its size and its own bar. It SHALL leave out whatever it does not know and SHALL NOT estimate when the run ends. A scheduled background run has no such card.

#### Scenario: A run is sending

- **WHEN** a person looks at the Backup screen while a run sends
- **THEN** it shows the ring, "286 of 1327 in this backup", "On Wi-Fi · started 17:45", the file's name and size with its bar, the run's bytes and how many are left

#### Scenario: The library is still being read

- **WHEN** the run does not know its total yet
- **THEN** the ring turns without a figure and no count of the whole is shown

#### Scenario: Large text

- **WHEN** the text is enlarged
- **THEN** the ring stands above its words and no word is cut

### Requirement: A run shows what is next and what is saved

Below the running card the Backup screen SHALL show "Up next" with how many of the run are still to go and up to four small pictures, the item being sent first and the waiting ones faded, and "Just saved" with up to three. The pictures SHALL come from the phone's own library, SHALL NOT cause a download from iCloud, and where the phone holds none a plain tile stands. Each tile SHALL be named for a screen reader.

#### Scenario: An item kept only in iCloud

- **WHEN** the phone holds no small picture of an item and an original only in iCloud
- **THEN** its tile is plain and nothing is downloaded

### Requirement: A held backup says how much is safe
While a backup waits or is paused, the Backup screen SHALL set the status mark above its words, show a crossed-out cloud where the server cannot be reached over the current network, and name the time the wait began only when the app saw it begin. It SHALL offer no button that only waits.

#### Scenario: A full store
- **WHEN** the backup is paused because the storage is full and nobody saw it begin
- **THEN** the screen names no time

#### Scenario: A run loses Wi-Fi
- **WHEN** a run the app is watching starts to wait for Wi-Fi with 412 of 1,327 items saved
- **THEN** the screen says since when, that it goes on by itself on Wi-Fi, and that 915 items are only on this phone

#### Scenario: What is safe
- **WHEN** a held backup's library is counted
- **THEN** the screen says how many items are saved on Stube and how many are only on this phone, with a bar of the two

#### Scenario: The library is not counted
- **WHEN** the backup waits and the library is being counted
- **THEN** no number of saved items is given

### Requirement: Mobile data is offered where a backup waits for Wi-Fi
While a backup waits for Wi-Fi and mobile data is not allowed, the Backup screen SHALL offer to use mobile data, also where nothing goes on by itself, unless it knows that only videos wait. Before anything is saved it SHALL say how many items wait, as photos where that is known, that videos keep waiting, and where to turn it off. Confirming SHALL allow mobile data for photos only.

#### Scenario: A press on mobile data
- **WHEN** automatic backup is off and the person presses "Back up now" on mobile data
- **THEN** mobile data is offered

#### Scenario: Only videos wait
- **WHEN** the backup waits for Wi-Fi and no photo waits
- **THEN** mobile data is not offered

#### Scenario: Cancel
- **WHEN** the person cancels the question
- **THEN** the saved rules are unchanged and nothing is sent

#### Scenario: Confirmed
- **WHEN** the person confirms with a photo and a video waiting
- **THEN** the photo is sent and the video waits for Wi-Fi

### Requirement: Timeline

The timeline SHALL list the household's visible photos and videos newest first, grouped by month of capture, from the photos module's timeline buckets revalidated by ETag, in a virtualised grid with 3, 5 or 7 columns chosen by pinching, and SHALL load thumbnails lazily with caching.

#### Scenario: Scroll a large library

- **WHEN** the timeline holds 60,000 items and the person scrolls quickly to 2019
- **THEN** month headers stay visible, only visible thumbnails are requested, and frames render without jank on the reference device in the integration benchmark

#### Scenario: Other member's private photos

- **WHEN** another member backs up photos into their private home space
- **THEN** they do not appear in this person's timeline

#### Scenario: Photos module disabled

- **WHEN** the household disabled the photos module and the bucket list answers 404 `urn:stube:problem:not-found`
- **THEN** the app shows "Photos is turned off for this household", and backup into Files keeps working

### Requirement: Viewer

The viewer SHALL page horizontally through the current list, zoom by pinch and double tap, show the preview rendition first and the original when zoomed past 2x, play videos with seeking through ranged requests, and show an info sheet with capture date, camera, location text, albums and a link to the backing file in Files.

#### Scenario: Library photo info on demand

- **WHEN** a member opens Photo info on a loaded Library still in Hub or Photos
- **THEN** the viewer reads only that asset through the active session and shows, in this order, the capture date and time where the photo was taken, the place, the camera, and the file name with its dimensions and size, without fetching the original
- **AND** a detail the server did not send is left out, so a person who was not told the place or given the file sees neither
- **AND** a date from the file name says so below it; without a capture date the sheet shows only the day the photo is listed under, no time, and says below it that the capture date is missing
- **AND** date and time follow the phone's language and its 12 or 24 hour setting
- **AND** closing returns to the same preview without reloading it, with focus on the info button

#### Scenario: Info on a phone and on a wider screen

- **WHEN** the shorter side of the window is compact
- **THEN** the info is a sheet over the lower part of the photo that scrolls at large text sizes and closes by swiping it down, by its close button, by tapping the photo, by system Back and by Escape
- **AND** on a wider window it is a page with Back, as before

#### Scenario: Open a Library still in Files from Hub

- **WHEN** a member chooses Open in Files from Photo info for a still with a backing file
- **THEN** Hub checks the Files manifest and resolves that exact file in the current household before opening its Files route
- **AND** a refused or missing file leaves the member in Photo info, and closing the panel or changing households discards a pending answer

#### Scenario: The photo becomes unavailable while reading info

- **WHEN** the server refuses the asset or reports it missing
- **THEN** the viewer retires the preview and removes that tile just as for a denied preview
- **AND** a reply for another asset, a retired session or a closed panel displays no details

#### Scenario: Zoom into a photo

- **WHEN** the person zooms a photo to 3x
- **THEN** the original is downloaded once and replaces the preview without changing the visible region
- **AND** no original is requested up to 2x, or by a double tap, which zooms to 2x

#### Scenario: Zoom further with a keyboard

- **WHEN** the person presses + or − with the photo focused
- **THEN** the photo zooms in or out around its centre, between 1x and 5x

#### Scenario: The original can't be shown

- **WHEN** the original can't be loaded, is too large or can't be decoded on this device
- **THEN** the preview stays at the same zoom and the viewer says that full detail isn't available
- **AND** after a failed load, zooming in again asks again

#### Scenario: The original leaves with its photo

- **WHEN** the person moves to another photo or closes the viewer, or access ends
- **THEN** the download stops and no original stays in memory; none is written to the phone

#### Scenario: Seek in a video

- **WHEN** the person drags the video position to minute 5 of 10
- **THEN** playback continues from minute 5 without downloading the first half
- **AND** the app seeks once, when the person lets go

#### Scenario: Open a video from the Library

- **WHEN** a person opens a video tile in Hub or Photos
- **THEN** the app asks the server for that video first, then plays it from the server, with the account's token sent only to that server
- **AND** a missing or denied video shows "Not found" and nothing is streamed

#### Scenario: Open a video from an owned album

- **WHEN** a person opens a video tile in an album they own
- **THEN** it plays as from the Library, and Back returns to the album
- **AND** a video the server denies leaves the album's tiles

#### Scenario: Video interrupted

- **WHEN** the stream fails, for example because its token expired
- **THEN** the app offers Retry, which reads the video again and continues where it stopped

#### Scenario: Leave during a video

- **WHEN** the app goes to the background, the account signs out, the household changes or Photos is turned off
- **THEN** the video pauses in the first case and continues on return, and ends at once in the others

#### Scenario: Photo deleted while open

- **WHEN** the viewed photo is deleted elsewhere and its preview request answers 404 `urn:stube:problem:not-found`
- **THEN** the viewer shows "This photo was deleted" and moves to the next item

### Requirement: The library adapts without losing selection or viewer state

The timeline SHALL adjust the number of tiles that fit the content area. Compact windows SHALL show the grid and viewer as successive screens. Wide windows SHALL show the timeline alongside the viewer when both fit. Both SHALL provide the same selection, viewer, and info actions. Resizing SHALL preserve the timeline position, selected assets, open asset, zoom, and video position while access still permits them.

#### Scenario: Pinch the Library grid

- **WHEN** a member pinches inward or spreads two fingers over the Library
- **THEN** the grid moves one step toward more or fewer columns respectively, keeping the top photo in view where possible without opening or selecting a photo
- **AND** the steps are three, five and seven, with a two-column starting step on narrow panes. Changing to a different automatic width range restores its starting count.
- **AND** a photo removed after access loss stays absent when density changes

#### Scenario: Resize thumbnails without pinching

- **WHEN** a member uses a keyboard with focus in the grid
- **THEN** minus makes thumbnails smaller and plus makes them larger by one pinch step without opening or selecting a photo
- **AND** a screen reader can adjust Photos per row, hear the current count and reach the individual tiles
- **AND** an unavailable photo has no open action after adjustment

#### Scenario: Widen the Library month grid

- **WHEN** a member widens the Library content area from 390 to 600 to 840 logical pixels and back
- **THEN** each month's grid shows three, five and seven columns respectively and returns to three, keeping the photos in order
- **AND** a narrow 320 logical pixel pane retains two columns even in a wide window

#### Scenario: Resize partway through a month

- **WHEN** a member scrolls partway through a day and resizes the visible Library pane, even if the number of columns stays the same
- **THEN** the first photo of the top visible row stays in the top row as far as the scroll limits allow
- **AND** when a month heading or a gap between rows crosses the top edge, the next row keeps its distance from the edge where space allows
- **AND** if access to that photo ends during the resize, it disappears and the grid skips its repositioning

#### Scenario: Jump within a Library month

- **WHEN** a member focuses an unzoomed Library still and presses Home or End
- **THEN** the viewer opens the first or last eligible still in that month in grid order, skipping videos and fetching no intermediate previews
- **AND** the shortcut does nothing at that boundary, while zoomed or after access ends

#### Scenario: Resize while inspecting a still

- **WHEN** a member pans a zoomed Library still and resizes the window
- **THEN** the same point in the photo stays at the center of the preview at the same zoom without another request
- **AND** loss of access during the resize clears the preview and its controls immediately

#### Scenario: Review selected photos in Split View

- **WHEN** a person selects photos, opens one in the viewer, then resizes the iPad from wide to compact and back
- **THEN** the same asset remains open, and returning to the timeline shows the same selection and scroll anchor

#### Scenario: Selected asset is no longer visible

- **WHEN** an open asset is revalidated during a resize and answers 404 `urn:stube:problem:not-found` or 403 `urn:stube:problem:forbidden`
- **THEN** the app removes the asset from the viewer and selection and clears its cached presentation from both layouts

### Requirement: Albums

The app SHALL list albums, create, rename and delete albums, and add and remove assets through the photos module API, sending an `Idempotency-Key` with every mutation.

#### Scenario: Use the module-local album identifier
- **WHEN** a member opens an album returned with a `stube:photos:album:<uuid>` ID
- **THEN** every contents page uses only the UUID in the album REST path
- **AND** a malformed ID or another object type sends no request

#### Scenario: Owner album list uses the signed-in account

- **WHEN** a signed-in account opens Albums
- **THEN** the app requests `GET /albums?filter=owned` for that account and displays only the owner albums returned by the server, paging with the returned cursor without loading album contents

#### Scenario: Albums load without being asked

- **WHEN** a person opens the Albums tab in Photos for the first time after the app starts
- **THEN** the app loads the list with a loading state and needs no further tap
- **AND** it requests no album list before the tab was opened, nor for an account that is no longer current

#### Scenario: First look without own albums

- **WHEN** the first album list of the signed-in account loads without a choice by the person, the account owns no album and at least one album is shared with it
- **THEN** the list starts on Shared with me
- **AND** it stays on My albums when nothing is shared or the shared albums cannot be read, and it never switches by itself after that first load or after the person chose a list

#### Scenario: Album lists count items

- **WHEN** an album list shows how much an album holds
- **THEN** it says "1 item" or "N items", as the bar of the open album does, because an album can hold photos and videos
- **AND** in My albums an album the person shares with someone says Shared after the number

#### Scenario: Coming back refreshes the albums quietly

- **WHEN** a person returns to the Albums tab, or to the app while the tab is open, with My albums or Shared with me chosen
- **THEN** the app reads the pages already loaded again and shows albums created meanwhile, such as by a backup, while the previous list stays visible and usable
- **AND** an open album or album editor stays open, and the list behind it is refreshed on the way back

#### Scenario: Loading by itself never signs the person out

- **WHEN** the server has ended the session and the Photos app loads or refreshes the album list by itself
- **THEN** the app offers Sign in again in place and keeps the account, its saved photos and its unfinished imports

#### Scenario: Empty owner album list

- **WHEN** the owner-list endpoint returns no albums
- **THEN** the app shows a usable standalone empty Albums state with no create affordance until album creation has shipped

#### Scenario: Owner-list access denied

- **WHEN** the owner-list endpoint answers 403 `urn:stube:problem:forbidden`
- **THEN** the app shows the problem state with a retry and does not display albums from another account

#### Scenario: Owner-list request can be retried

- **WHEN** a page request fails with a retryable problem
- **THEN** the app keeps already loaded pages, offers retry for the failed page, and resumes with that page's cursor

#### Scenario: Album access is revoked while the list is open

- **WHEN** the owner loses access to an album and the list is refreshed
- **THEN** the album disappears from the list with no request for its contents

#### Scenario: Account switch while a page is loading

- **WHEN** the signed-in account changes before an owner-list page answers
- **THEN** the app immediately clears the prior account's loaded pages and cursor while the new account's first page loads, and ignores every late prior-account response so it cannot repopulate the list or cursor

#### Scenario: Edit an album name from the keyboard

- **WHEN** a member opens New album or Edit album in Hub or Photos
- **THEN** the name field takes focus and the keyboard's Done action submits only when the corresponding button is enabled
- **AND** Escape performs the editor's Cancel or Done action without leaving the underlying list or picker, and cannot cancel a pending write

#### Scenario: The album editor's fields and buttons

- **WHEN** a member opens New album or Edit album
- **THEN** the name and description are boxed fields, and the buttons are as wide as the fields, with the one that creates or saves first
- **AND** Delete album stands apart below them as text in the error colour, and the question that follows deletes with a filled button in that colour

#### Scenario: Share album at large text

- **WHEN** an owner opens Share album on a narrow phone with text at twice the size
- **THEN** what the people can do and what they do not see follow the people, so that Who can see it is on the first screen
- **AND** what a phone's backup may add and share is still said before the Share buttons

#### Scenario: Distinguish albums with the same name

- **WHEN** a member browses Albums or chooses a destination in Add to album
- **THEN** a nonblank description from the album list appears as a short excerpt without another request. The Add button announces the album name and any description.
- **AND** choosing Add targets the corresponding album ID even when titles match. A denied list refresh removes the descriptions with the rows.

#### Scenario: Sort albums by name

- **WHEN** a member chooses Sort: Name in Albums, or Sort albums by name in Add to album
- **THEN** the app shows matching loaded albums in ascending case-insensitive title order, including further pages as they arrive, without changing cursors or sending a sort request
- **AND** Sort: Recent in Albums, or Show recent first in Add to album, reveals the original page order with the current filter. Actions still target the displayed album. Denied access clears the sort choice with the list.

#### Scenario: The line above the albums

- **WHEN** a member looks at the Albums list
- **THEN** a line names it, Your albums or Shared with you, with the sort in words
- **AND** the filter field appears from 12 loaded albums on, or when more pages remain
- **AND** pulling the list down, or Refresh albums in its menu, reads it again from the first page

#### Scenario: A large card for a shared album

- **WHEN** a member with a shared album that has a cover looks at their albums on a window at least 600 wide
- **THEN** the most recently changed one stands first, with who it is shared with, its title and its number of items, and is not repeated in the grid
- **AND** the line naming the list, with the sort, follows the card and heads the grid, which leaves 20 between rows and 16 between columns
- **AND** the card is 330 high, darkens smoothly from 45 % down, and its people are light discs with a dark ring in Day and Evening
- **AND** a phone has no such card, finding an album puts it back in the grid, and an audience that cannot be read leaves the card saying Shared

#### Scenario: Find an album by name or description

- **WHEN** a member types part of a name or description in Find an album in the Albums list or Add to album picker
- **THEN** the app filters loaded titles and descriptions locally without regard to case or surrounding whitespace and keeps Load more albums available when there is another page
- **AND** while more pages remain, the app says that the matches come from the first albums loaded, with their number
- **AND** newly loaded pages use the same filter, clearing it reveals all loaded albums and a denied refresh clears the filter with the list

#### Scenario: Open a single loaded album from the keyboard

- **WHEN** a member submits a nonblank filter with exactly one matching loaded album in Albums
- **THEN** Hub and Photos open that album as if its row were tapped and Back retains the filter
- **AND** submitting an empty, ambiguous, missing or stale match opens nothing. Submitting in Add to album never adds photos or opens an album.

#### Scenario: Find a loaded album from the keyboard

- **WHEN** a member presses Ctrl+F or Command+F while Find an album is available in Albums or Add to album
- **THEN** the field receives focus and selects the existing text without opening an album, adding photos or making a request

#### Scenario: Clear an album filter from the keyboard

- **WHEN** a member presses Escape in a nonempty album filter
- **THEN** the app clears the filter, keeps the field focused when available and shows the loaded albums without requesting or changing anything
- **AND** Escape on a result action with a nonempty filter also restores the loaded list locally and keeps focus on that same album action when available
- **AND** Escape in the empty field leaves the usual Back behaviour available, and Escape in the name editor still cancels editing without clearing the filter

#### Scenario: Start a new album from an unmatched filter

- **WHEN** a member chooses New album after filtering the complete owned list with no matches
- **THEN** the editable name starts with the trimmed filter in its original case and nothing is sent until the member confirms
- **AND** cancelling preserves the filter, and a match or another page available leaves the new name blank

#### Scenario: Return from the album editor

- **WHEN** a keyboard user closes the album editor or successfully submits a name
- **THEN** focus returns to New album or the same album's Edit button once available
- **AND** a refresh cannot take focus back from another control or focus a different album when the original is unavailable

#### Scenario: Describe a new album

- **WHEN** an owner creates an album with or without selected photos
- **THEN** the editor accepts an optional description of up to 2000 Unicode code points in the creation request and omits an empty description
- **AND** changing the description before resubmitting starts a new request with a new key. A refusal adds no photos.

#### Scenario: Create an empty album

- **WHEN** a member chooses New album in the owned Albums list in Hub or Photos and confirms a valid name
- **THEN** the app creates an album without adding any photos and refreshes the list on confirmation
- **AND** cancellation sends nothing, a refusal stays in the editor and retrying an uncertain creation with the same name and description reuses its key

#### Scenario: Create an album from one Library still

- **WHEN** a member chooses New album in the Add to album picker in Photos or Hub and confirms a valid name
- **THEN** the app creates one album and adds the displayed photo only after a matching owner response
- **AND** cancellation before submission, denied creation and a retired session send no membership request

#### Scenario: Rate limiting interrupts creation or addition

- **WHEN** a retry after an uncertain creation receives a rate limit
- **THEN** the next retry with the same name and description keeps the original creation key
- **AND** if the member closes the editor during a retry delay, the active picker refreshes the list once the delay ends without resubmitting either change

#### Scenario: The album exists but the addition failed

- **WHEN** creation succeeds and the server skips or refuses the photo
- **THEN** the app says the album was created without confirming the addition
- **AND** Retry adds the same photo to that album without repeating creation

#### Scenario: Create album from selection

- **WHEN** the person selects 12 photos in the timeline and creates album "Summer"
- **THEN** the album exists with those 12 photos and appears in the album list

#### Scenario: Review an album selection with a screen reader

- **WHEN** a member selects or deselects a Library still for an album
- **THEN** the tile exposes its selected state, capture day and the action the next tap performs, and the count updates in a live region
- **AND** resizing the window preserves both the selection and those actions

#### Scenario: The bars while selecting

- **WHEN** a person selects photos in the Library or in an album on a phone
- **THEN** the top bar, or the buttons on an album's cover, become Cancel and the count, and one row of actions, an icon over a short word, replaces the navigation bar: Share, Add to album, then in an album Remove, then saving as a ZIP
- **AND** what does not fit is under More, the row is never two rows and never lies over the photos, and each action keeps its full accessible name
- **AND** Cancel and the system Back end the selection and keep the scroll position
- **AND** no photo of the Library moves when selecting starts, also in large text, where a month's Select button has a line of its own

#### Scenario: A selection contains unavailable photos

- **WHEN** a member adds selected stills from one or more months to a new or existing album and some are no longer available
- **THEN** the picker reports how many belong to the album and how many are unavailable, including photos already present in the membership count
- **AND** retry after creation targets the same album, and retiring the session discards the selection and late replies

#### Scenario: Retried creation

- **WHEN** the album creation response is lost and the client retries with the same `Idempotency-Key`
- **THEN** exactly one album "Summer" exists

#### Scenario: Album shared read-only

- **WHEN** the person tries to add a photo to an album shared with them for viewing only, and the server answers 403 `urn:stube:problem:forbidden`
- **THEN** the app shows the problem title and the album is unchanged

#### Scenario: Add a Library still in Photos or Hub

- **WHEN** a member chooses Add to album on a loaded still
- **THEN** the app lists owned albums and sends no mutation until Add is chosen for one album
- **AND** one keyed request names only that photo and repeat taps while pending send nothing

#### Scenario: Addition is skipped or refused

- **WHEN** the server skips the photo or denies the addition
- **THEN** the viewer distinguishes already present from unavailable or denied and never reports a new addition
- **AND** a reply after leaving the picker or ending the session changes nothing on screen

#### Scenario: Rename an owned album in Photos or Hub
- **WHEN** an owner chooses Edit and changes only the title to a nonblank value of at most 200 characters
- **THEN** the app sends only the trimmed title with the revision it read for that album and refreshes the list on success
- **AND** cancelling before Save sends no mutation

#### Scenario: Edit from an open album

- **WHEN** an owner chooses Edit album from successfully loaded album contents in Hub or Photos
- **THEN** the app opens the existing editor with freshly read details and revision. Save refreshes the album list. Cancel before a change returns to the album unless the list needs refreshing.
- **AND** denied contents offer no edit action. A stale action after a denied refresh sends no request.

#### Scenario: Delete an owned album

- **WHEN** an owner chooses Delete album in the album editor in Hub or Photos and confirms the question that names the album
- **THEN** the app sends one delete, refreshes the album list and says beforehand that the photos stay in the library and that the deletion cannot be undone
- **AND** Cancel has focus when the question opens; Cancel or Escape returns to the editor and sends nothing
- **AND** a temporary failure keeps the question open for a retry, an album that is already gone refreshes the list, and a denied delete hides the album's details

#### Scenario: Save the order of photos in an owned album

- **WHEN** an owner opens Edit album in Hub or Photos
- **THEN** the editor shows the saved photo order and offers newest taken first, oldest taken first and most recently added first
- **AND** Save sends a changed order as `taken_desc`, `taken_asc` or `added_desc` with the album revision. The server orders all pages. Cancel sends nothing and a refusal leaves the saved order unchanged.

#### Scenario: Edit an owned album description

- **WHEN** an owner edits the description in Edit album and chooses Save
- **THEN** the app accepts up to 2000 Unicode code points and sends only changed fields with the revision read when the editor opened. An empty string clears the description.
- **AND** success refreshes the list. Cancellation sends nothing and a refusal never applies the proposed description.

#### Scenario: Rename denied
- **WHEN** the server refuses a rename
- **THEN** the app shows the problem and never applies the proposed title to the list

#### Scenario: Album changed elsewhere

- **WHEN** saving album details answers 412 `urn:stube:problem:precondition-failed`
- **THEN** the app reloads the album and shows "Changed elsewhere, try again" with the latest title, description and photo order and waits for another explicit save

### Requirement: Owner album contents

The signed-in Photos app SHALL load album pages and thumbnails through the account-bound `stube_core` SDK path using the active `AccountSession`. It SHALL display only server-returned assets and preserve the Photos API's existing owner-only authorization across clients and surfaces. It SHALL make no reads for guest or link sessions and SHALL NOT persist album pages, thumbnail copies, or validators.

#### Scenario: Open or refresh owner contents without conditional support

- **WHEN** the person opens or refreshes an owner album with the current generated contents client
- **THEN** the app fetches the first page unconditionally without `If-None-Match`, ignores any album-detail revision ETag for contents, and follows fresh cursors for subsequent pages

#### Scenario: Open contents from the active owner's list

- **WHEN** a signed-in owner opens one of the albums returned by that account's owner list
- **THEN** the app requests `GET /albums/{id}/assets` through generated `PhotosApi.listAlbumAssets`, requests each next page with the returned cursor, displays server-returned assets in order, and loads visible previews through `PhotosApi.getAssetThumbnail` using the same account-bound SDK session

#### Scenario: An open album has one bar

- **WHEN** a person opens an album in Photos or Hub in a window at least 600 wide
- **THEN** one bar replaces the bar of the album list and shows a back arrow named Back to Albums, the album's name, its number of items when known, and its actions in the order Share, Edit, favourites, Refresh
- **AND** actions that do not fit beside a readable name are behind More actions, last ones first
- **AND** the photos fill the rest of the page with the side margins and gaps of the Library, and scroll as one page
- **AND** the album list, albums left behind, and the pages to create, edit and share an album use the same bar or list title and the same side margins
- **AND** an album someone else shared shows Shared by with their name below its title, and offers Leave album, with its confirmation, behind More actions

#### Scenario: An open album on a phone starts with its cover

- **WHEN** a person opens an album in Photos or Hub in a window narrower than 600
- **THEN** a bar holds Back, Share where the person owns the album, and More actions, and below it stand the cover, read as the preview, under a round arch in the middle, then the album's name and, once all items are loaded, the days they were taken and their number, both centred; every other action of the album is in More actions
- **AND** scrolling moves the cover and the words away under the bar, which takes the name
- **AND** a row below says who the album is shared with, or Shared by with the owner's name, with up to three initials, and offers Add where the person may add; Add is then not in More actions
- **AND** an owner's album that the server's audience names nobody for says Only you can see this album; an album takes no link and no guest, so the audience of people is all there is; the line under the name of the person's own shared album ends with Shared; where the audience cannot be read, that follows what the list said until sharing was opened, and the row says nothing
- **AND** an album without a chosen or automatic cover shows its first photo, a cover that cannot be read leaves the photo icon, an empty album without a cover has no arch, and large text makes the arch smaller, and leaves it out where only a stamp would be left, instead of cutting words or pushing every picture off the screen

#### Scenario: The bar follows its own tab

- **WHEN** a person scrolls the album list down and then opens the Library, which is at its top
- **THEN** the Library's bar looks as it does at the top, and the bar of Albums looks scrolled again on the way back

#### Scenario: System Back in Albums

- **WHEN** a person uses the system Back on the visible Albums tab
- **THEN** it closes one step at a time like the arrow or Cancel of what is open: a photo or the share page to its album, an album or albums left behind to the album list, and the new or edit page to where it was opened
- **AND** a running removal, or leaving an album while it runs, holds Back as it holds the arrow, and Back in a question to delete or leave an album only closes the question
- **AND** from the album list Back shows the Library tab in Photos and leaves the Albums page in Hub, and an album left open behind the Library tab never takes Back

#### Scenario: Read a full album description

- **WHEN** an owner opens an album with a nonblank description and its contents load successfully, including an empty album
- **THEN** the first two lines of the description from the list show, and only where there is more, More reveals the rest and Less collapses it without making a request
- **AND** the app removes the description and its control if a refresh denies access

#### Scenario: Empty owner album contents

- **WHEN** the contents endpoint returns no assets and no next cursor
- **THEN** the app shows a standalone empty album state and a usable Back to Albums control

#### Scenario: Album contents are denied or unavailable

- **WHEN** the contents endpoint answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the app displays no contents or thumbnails, shows that the album is unavailable, and offers Back to Albums

#### Scenario: Guest or link session cannot load owner album contents

- **WHEN** the current app session is a guest or link session rather than the signed-in owner account
- **THEN** the app makes no album-contents or thumbnail request and shows no cached album contents

#### Scenario: Retry a failed contents page

- **WHEN** a later cursor page fails with a retryable problem after earlier pages loaded
- **THEN** the app retains the visible pages and failed cursor, and Retry requests that same cursor before appending the returned page

#### Scenario: Navigate an album by keyboard

- **WHEN** a person activates a focused album row with the keyboard
- **THEN** Back to Albums receives focus
- **AND** Escape in the contents view acts like Back to Albums, keeping the filter. Escape inside a still preview or removal confirmation handles only that inner step.

#### Scenario: Return to Albums

- **WHEN** the person activates Back to Albums from album contents
- **THEN** the app returns to the owner album list without issuing another contents request
- **AND** keyboard activation restores focus to the same album if still listed after any required refresh, unless focus has moved elsewhere. A denied refresh restores no row.

#### Scenario: Owner loses album access while contents are open

- **WHEN** a contents page request answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the app immediately clears that album's visible contents and cursor, shows that the album is unavailable, and offers Back to Albums

#### Scenario: Switch albums while contents are loading

- **WHEN** the person deliberately opens another album under the same active `AccountSession` before the current page or thumbnail answers
- **THEN** the app immediately clears the prior album's contents, cursor, and rendered thumbnails before requesting the chosen replacement, and ignores every late page or thumbnail response for the album left

#### Scenario: Switch accounts while contents are loading

- **WHEN** the signed-in `AccountSession` changes while album contents are open or a contents page or thumbnail is in flight
- **THEN** the app immediately discards the open album, contents, cursor, and rendered thumbnails, ignores every late prior-session page or thumbnail response, and returns to the new account's owner list without requesting contents or thumbnails until the person deliberately opens an album from that new list

### Requirement: Act on several photos of an album

In an open album the Photos app SHALL let the person choose up to 500 loaded photos and add them to another album, take them out, or save two or more as a ZIP where the app offers ZIP files.

#### Scenario: Own photos

- **WHEN** every chosen photo is the person's own
- **THEN** adding them to another album and removing them are enabled, and removing asks first, says where the photos stay and sends one request

#### Scenario: Someone else's photo is chosen

- **WHEN** a chosen photo was added by another person
- **THEN** adding to another album is disabled, removing stays enabled only for the album's owner, and one line says why

#### Scenario: Some photos fail

- **WHEN** the server skips some photos of a removal or an addition
- **THEN** the app says how many worked and keeps the skipped ones chosen

#### Scenario: Back

- **WHEN** the person uses Back, Escape or Cancel while choosing
- **THEN** the choice ends and the album stays open

### Requirement: Conditional owner page validators remain live and exact

A future supported conditional page response MAY reuse only a live body matching the exact active session, album, query, and page. Its validator and body SHALL be discarded together on Back, disposal, album change, or account change; neither is persisted. During an active request, any missing conditional support, validator, or matching body, or an unusable 304, SHALL restart an unconditional fetch from page one.

#### Scenario: Reuse a supported conditional response only with its live page

- **WHEN** a future supported contents endpoint and SDK return 304 for a page whose body remains live in memory for the exact active session, album, query, and page
- **THEN** the app reuses only that matching in-memory page

#### Scenario: Fetch unconditionally when a conditional response is unusable

- **WHEN** conditional support, a validator, or a matching live body is missing, or a 304 cannot be paired with that body while the same contents request remains active
- **THEN** the app starts an unconditional fetch from page one and follows its fresh cursor chain without reusing the prior page

### Requirement: Set a photo as album cover

In an album they own, the app SHALL offer "Set as album cover" under More actions of an open photo or video. It opens a sheet that names the album and shows the cover now and after. Nothing SHALL show as changed before the server confirms. After saving, the app SHALL show "Cover changed", and the album page and album list SHALL show the new cover.

#### Scenario: Choose a cover

- **WHEN** the owner chooses "Set as album cover" on an open photo or video and then "Set as cover"
- **THEN** the sheet shows Now and After side by side, adds "Everyone the album is shared with sees the new cover." when the album is shared, and saves against the revision it read
- **AND** it closes, "Cover changed" offers Undo, and the album's cover on its page and in the list is the new one
- **AND** nobody else is offered the entry

#### Scenario: Undo a new cover

- **WHEN** the person chooses Undo
- **THEN** the app restores the previous chosen photo, or sends no photo when the previous cover was the newest one, against the revision the save answered
- **AND** a refused Undo says the cover could not be changed back and shows nothing as changed

#### Scenario: The photo is already the cover

- **WHEN** the sheet opens for the photo the owner chose as cover
- **THEN** the button says "This is the cover" and is disabled, and "Use the newest photo" returns the album to its newest photo
- **AND** for a photo that is only the automatic cover, "Set as cover" stays enabled

#### Scenario: A server that does not say whether a cover was chosen

- **WHEN** the album detail carries no `cover_chosen`
- **THEN** the app offers neither "Use the newest photo" nor Undo and never disables the button as "This is the cover"

#### Scenario: Saving the cover fails

- **WHEN** reading the album or saving the cover fails
- **THEN** the sheet stays with the problem's title and "Try again", which reads the album again before saving, and the cover shown stays as it was
- **AND** the sheet closes when the account, household or access to the album changes

### Requirement: Still preview from owner album contents

The app SHALL open one still selected from album contents in the Library's full-screen viewer by fetching the existing `preview` rendition through the active `AccountSession`-bound `stube_core` SDK path with `PhotosApi.getAssetThumbnail` and the asset's current `thumb_v`. The Photos server remains authoritative for asset authorization. Preview bytes SHALL stay in memory only and clear when selection, session, access, or view lifetime ends.

#### Scenario: Identify album tiles with a screen reader

- **WHEN** a member browses an owned album in Hub or Photos
- **THEN** each visible tile announces its position in the grid, media type and available local capture time without reading the asset identifier. Favourite and video duration badges use the same labels as the Library.
- **AND** unavailable tiles leave no spoken metadata. No extra details request is made.

#### Scenario: Recognize a motion photo before opening it

- **WHEN** a visible Library or album photo has a paired motion clip
- **THEN** its tile displays a motion badge and announces “motion photo” once alongside any favourite label. Videos keep their video badge instead.
- **AND** the Library viewer identifies a motion photo only while its still is visible, and resets the title on navigation or loss of access
- **AND** opening the photo fetches no clip

#### Scenario: Play a motion photo

- **WHEN** a person chooses "Play motion" on an open motion photo in the Library or an owned album
- **THEN** the app asks the server for the photo again, then streams its paired clip as it does a video, and Back returns to the photo
- **AND** a denied or missing clip shows "Not found" and leaves the photo where it was, and the clip ends when the photo's access, the session or Photos does

#### Scenario: Step through loaded album photos

- **WHEN** a member swipes, uses Previous photo or Next photo, or presses an arrow key while the photo has keyboard focus, as it has when the viewer opens
- **THEN** the app clears the old picture and requests only the chosen preview in loaded server order. It skips videos and unavailable photos without wrapping.
- **AND** Home and End jump to the first and last eligible loaded photos matching the active filter
- **AND** a denied selection, inactive session or removal question cannot advance. Back returns to the photo last looked at: its tile has keyboard focus, and the grid moves only as far as needed to show it. If that photo is gone, the nearest photo of the album takes its place, then Back to Albums.

#### Scenario: Find favourites within an owned album

- **WHEN** a person chooses Show favourites only in an open album
- **THEN** the grid shows only loaded favourite items in album order without requesting another page, and preview positions and steps include only matching eligible photos
- **AND** Back from preview retains the filter, Show all items restores the loaded grid, and an empty match still allows explicit paging when available
- **AND** access denial clears the contents and filter

#### Scenario: Know the position in an album preview

- **WHEN** a member views a photo in an album
- **THEN** the viewer shows and announces its position among the eligible photos, such as "Photo 1 of 2", excluding videos and unavailable items
- **AND** while another page exists it shows "Photo 1" without a total
- **AND** a photo that no longer matches the active filter stays open without a position or navigation

#### Scenario: Load more from the last album photo

- **WHEN** the viewer shows the last eligible loaded photo and a next page is available
- **THEN** the app loads the next page by itself with the grid cursor and keeps the current photo open
- **AND** Next stays available meanwhile. It moves on once the photo has loaded. A failure stays quiet until the person chooses Next, which asks for the same cursor again and then says so.
- **AND** a page without a further photo, such as one with only videos, is no failure: the app asks for the next page while there is one, and then shows the total
- **AND** loss of album access closes the viewer and clears the grid

#### Scenario: Open an authenticated still preview

- **WHEN** the person deliberately selects a still image in the active owner's album contents
- **THEN** the app requests only that asset's `preview` rendition through the active account-bound SDK session, displays the returned still, and does not fetch the original or motion clip

#### Scenario: See when an album photo was taken

- **WHEN** an album photo opens in Hub or Photos
- **THEN** the title shows the local capture date and time from the album entry without converting time zones or requesting photo details, and changes with the photo
- **AND** a photo whose capture date is not known shows only the day it is listed under, never a time, in the title and in the spoken label of its album tile, also when a link opens it

#### Scenario: The photo date with large text

- **WHEN** a photo is open on a phone with text at twice the size
- **THEN** the date and time have their own line below the bar, so the bar's buttons do not shrink them below the position under the photo

#### Scenario: Albums with large text on a narrow phone

- **WHEN** the person opens their albums on a narrow phone with text at twice the size
- **THEN** the albums are one to a line, and the order's name and the motion photo's title are shown whole

#### Scenario: An album that cannot be read

- **WHEN** an album's photos cannot be read and the person still may see the album
- **THEN** the page says the photos couldn't be loaded, why, and offers Try again: to check the connection when no server answered, the server's reason when it gave one, and otherwise to try again in a moment

#### Scenario: Back retains loaded album contents

- **WHEN** the person activates Back from a still preview
- **THEN** the app returns to the same album contents with its loaded pages, cursor, scroll position, and authorized thumbnails retained, makes no new album-list or contents request, and clears the selected preview bytes

#### Scenario: Preview access to one asset is lost

- **WHEN** the selected preview request answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** the viewer closes, the album says that the photo is no longer available in it, and the app clears the preview bytes and quarantines that asset from the retained album contents across Back so it has no tile, semantics label, thumbnail request, or reopen action, and preserves sibling order, other loaded pages, and the cursor

#### Scenario: Preview derivative is temporarily unavailable

- **WHEN** the selected preview request answers 404 `urn:stube:problem:derivative-unavailable`
- **THEN** the app keeps the selection and album asset unquarantined, shows a retryable preview-unavailable state, and does not fall back to a thumbnail, original, or motion clip; Retry requests the same preview through the active account-bound SDK session

#### Scenario: Back or a new selection makes preview results stale

- **WHEN** a preview request is pending and the person returns to album contents or deliberately selects another still after returning
- **THEN** any late success or error for the previous selection is ignored and cannot restore its bytes, replace the new selection, or change the album contents state

#### Scenario: Account switch makes the selected preview stale

- **WHEN** the active `AccountSession` changes while a still preview is open or its request is pending
- **THEN** the app immediately clears the selected still and all preview bytes, returns through the new account's owner-list path, and ignores every late old-session preview success or error without affecting the new session

#### Scenario: Decoded preview cache follows the selection lifetime

- **WHEN** the person leaves a still preview by Back, asset or session change, or preview access loss
- **THEN** the decoded Flutter image-cache entry is evicted or invalidated so the old preview cannot be reused for a later selection, and no preview bytes are persisted

#### Scenario: A held preview body finishes after Back

- **WHEN** preview response headers have arrived but the response body is still pending when the person activates Back
- **THEN** the app cancels or discards that body and does not display, cache, or announce any late bytes or error in the album contents

#### Scenario: Remove a photo from an owned album

- **WHEN** a member confirms Remove from album for a loaded still in Photos or Hub
- **THEN** the app sends one keyed membership request for that photo, leaving the library untouched
- **AND** only a matching removal is confirmed, the grid refreshes and returning to Albums reloads the count

#### Scenario: Cancelled, refused or stale removal

- **WHEN** the person cancels confirmation
- **THEN** the preview stays open and no write is sent
- **WHEN** the server skips the asset or refuses the write
- **THEN** the app reports the problem without claiming success and clears inaccessible content
- **AND** a reply after session retirement cannot change the next view

#### Scenario: Browse an owned album with a keyboard

- **WHEN** a member taps a still in an owned album or tabs to it and presses Enter or Space
- **THEN** arrow keys and Escape work immediately in the viewer. Going back returns focus to the tile of the photo last looked at, if it remains available
- **AND** a forbidden preview (`urn:stube:problem:forbidden`, HTTP 403) closes the viewer, removes the tile and never focuses it

#### Scenario: Cancel removal with the keyboard

- **WHEN** a member activates Remove from album, the confirmation puts focus on Cancel
- **THEN** Escape or the system Back cancels the confirmation without sending a removal request and restores focus to More actions
- **AND** Escape in the viewer acts like Back to album contents. It cannot interrupt a removal in progress.

#### Scenario: Recover from a temporary album removal failure

- **WHEN** a member confirms removal by keyboard and the request fails temporarily (HTTP 503)
- **THEN** focus returns to Cancel so Escape can dismiss the confirmation without retrying
- **AND** if the member moved focus elsewhere while waiting, the reply leaves that focus alone
- **AND** loss of access still clears the preview and offers no retry

#### Scenario: Leave an album preview without a source tile

- **WHEN** a keyboard user removes a photo from an album or leaves a preview whose photo is no longer available
- **THEN** the viewer closes and the nearest photo still loaded has focus, or Back to Albums without one, while the session is active
- **AND** a forbidden removal (HTTP 403) clears the preview and leaves Back to Albums available without focusing a hidden tile

#### Scenario: Album photo opens in the Library's viewer

- **WHEN** a person opens a photo from an album in Photos or Hub
- **THEN** it opens in the viewer the Library uses, over the whole window, titled with the date and time it was taken, with Previous, Next and the position in the album below it
- **AND** its owner is offered Photo info, Send copy, Save to the device, and under More actions Add to album and Remove from album
- **AND** a person it is shared with is offered only Save to the device, Play motion on a motion photo, zoom and navigation
- **AND** Back, by the arrow, Escape or the system, returns to the album contents

#### Scenario: Inspect a loaded album still

- **WHEN** a member zooms an open album photo
- **THEN** it zooms and pans as in the Library viewer, up to 2× from the loaded preview and beyond that with the original
- **AND** a new selection starts fitted, and denial clears the image and zoom controls

#### Scenario: Pan an album photo with a keyboard

- **WHEN** a member uses an arrow key on the zoomed photo
- **THEN** the view moves a quarter of its width or height in that direction and stops at the edge without changing photos
- **AND** at normal size the left and right arrow keys change photos again

### Requirement: Search

The app SHALL search the household's photos through the core search endpoint restricted to the `photos/asset` type and show results in the media grid.

#### Scenario: Search by name

- **WHEN** the person searches "beach"
- **THEN** the results contain visible photos whose indexed text matches the lexical query, and none the person cannot view

#### Scenario: Inspect a search result

- **WHEN** a person double-taps a loaded search image or activates Zoom in
- **THEN** Hub and Photos magnify the loaded preview to 2× and allow dragging or arrow-key panning with Reset zoom focused, without another request
- **AND** Reset zoom or a second double-tap restores the fit. Closing the preview discards zoom. An unavailable image offers no zoom controls.

#### Scenario: Find from the Library

- **WHEN** a person presses Control+F or Command+F in the active Library in Hub or Photos with Search offered
- **THEN** the app opens Search with the empty field focused without submitting a query
- **AND** the shortcut cannot open Search when the action is unavailable or another destination is active

#### Scenario: Edit the search from the keyboard

- **WHEN** a person presses Control+F or Command+F on the active Search screen in Hub or Photos while search is available, including immediately after opening the screen
- **THEN** the field receives focus with its current text selected, without clearing results or making a request
- **AND** the shortcut leaves a covering preview or unavailable search alone

#### Scenario: Escape returns to search results

- **WHEN** a person presses Escape in a search preview in Photos or Hub
- **THEN** the preview closes like Back without repeating the search, and focus returns to the source tile or the results heading if the tile is gone

### Requirement: Share

The app SHALL share an album, or a single photo or video through Photos' asset link sharing, as a link created with `POST /api/v1/share-links` and passed to the system share sheet, and SHALL send a copy of the preview or original file through the system share sheet.

#### Scenario: Share a link

- **WHEN** the person shares an album as a link
- **THEN** the system share sheet opens with the link's URL

#### Scenario: Share a single photo

- **WHEN** the person shares one photo as a link
- **THEN** the app creates a `viewer` link on that `photos/asset`, and the system share sheet opens with the link's URL, whose page shows the photo without location data

#### Scenario: Sharing not allowed

- **WHEN** creating the link answers 403 `urn:stube:problem:forbidden`
- **THEN** no share sheet opens and the app shows the problem title

#### Scenario: Retried link creation

- **WHEN** the link creation response is lost and the client retries with the same `Idempotency-Key`
- **THEN** one link exists and its URL is shared

#### Scenario: Send a copy

- **WHEN** the person chooses "Send copy, original" for a HEIC photo
- **THEN** the original file is downloaded to a temporary file and offered to the system share sheet, and the temporary file is deleted afterwards

#### Scenario: Send a copy from the library viewer

- **WHEN** the person chooses "Send copy" on a photo open in the Library viewer
- **THEN** the app says the original can include where and when the photo was taken, defaults to Original, requests nothing until the person agrees, and then offers the unchanged original, metadata included, to the system share sheet; no link is created and nothing is sent to anyone by the app itself

#### Scenario: Choose a smaller copy

- **WHEN** a member selects Preview in Send copy and confirms
- **THEN** the app requests only the preview rendition again through the active session, offers it to the system share sheet and deletes its temporary copy afterwards
- **AND** a refused preview shares nothing, with no fallback to the original or the displayed image
- **AND** cancelling before confirmation requests nothing and the next question defaults to Original

#### Scenario: A preview carries no metadata

- **WHEN** a preview is about to be shared
- **THEN** the app first rewrites a JPEG without its metadata, or drops any EXIF and XMP from a WebP, going by the bytes, and shares nothing when the preview is neither or cannot be checked

#### Scenario: Copy cannot be prepared

- **WHEN** the original answers 403, 404 or any failure, or its download is cut off
- **THEN** no share sheet opens, no preview or smaller rendition is sent in its place, no request goes to another host, and the temporary file is deleted

#### Scenario: Copy interrupted

- **WHEN** the person cancels, leaves the photo, or the signed-in account changes while the copy is prepared
- **THEN** the download stops without waiting for a stalled body, no share sheet opens, no request is made if this happened before the download began or the app's temporary folder is not a real directory, and the partial temporary file is deleted; only this feature's own copy files, never a link's target nor another plugin's cache entry, are deleted before the next send

#### Scenario: Share sheet outcome unknown

- **WHEN** the platform does not say whether the person picked a destination
- **THEN** the app does not claim a copy was sent, and the temporary file is deleted

### Requirement: Share link from the viewer

The viewer SHALL offer "Share link" for a still photo to a member the server says holds `share` on it, and SHALL NOT offer it for a video or to someone who sees the photo only through an album.

#### Scenario: Photo seen through an album only

- **WHEN** a member opens a photo they may view but not share
- **THEN** the viewer offers no "Share link" action

#### Scenario: A link exists

- **WHEN** a member opens the sheet for a photo they already made a link to
- **THEN** it says that the address cannot be shown again, shows each link's expiry and whether it has a password, and offers "End link" and "New link"

### Requirement: The link sheet says what a link gives

Its sheet SHALL say before a link is made that people with the link see and can download a smaller copy without location or camera data, and for a Live Photo that the motion is not included. A link lasts 7 days unless the maker chooses 1 or 30, and a password is optional. The texts SHALL be in English and German.

#### Scenario: A Live Photo

- **WHEN** a member opens "Share link" for a Live Photo
- **THEN** the sheet says that the motion is not included

### Requirement: The link sheet keeps a typed password

The sheet SHALL say from the start that a password needs at least 12 characters and, asked to make a link with a shorter one, SHALL show that as the field's error without asking the server. A tap beside the sheet SHALL NOT close it while a password is typed, and a refusal SHALL leave the form open with it.

#### Scenario: A short password

- **WHEN** a member types fewer than 12 characters and chooses "Create link"
- **THEN** the field says that it needs at least 12 characters, keeps the text, and no link is asked for

### Requirement: A new link's address is shown once

After making a link the sheet SHALL offer "Send link", which opens the system share sheet with the address alone, and "Copy link"; without a share sheet "Copy link" is primary. Until the link was sent or copied, a tap beside the sheet SHALL NOT close it; "Close" and Back do. The address and the password SHALL stay in memory only.

#### Scenario: A tap beside an unsent link

- **WHEN** a member made a link, neither sent nor copied it, and taps beside the sheet
- **THEN** the sheet stays

### Requirement: Linking needs an answer from the server

Without a connection the sheet SHALL say so and offer "Try again". When a request to make a link gets no answer, it SHALL say that the link may have been made and that it can be ended there, in the sheet's list.

#### Scenario: The answer is lost

- **WHEN** the connection drops after "Create link" was pressed
- **THEN** the sheet says the link may have been made and lists the links that exist

### Requirement: Shared links in Albums

While the person has a live link to a photo, the foot of My albums SHALL show "Shared links (N)", which opens a page listing those links, the newest first: the photo's picture, labelled for screen readers with its date, when the link expires, whether it has a password, and "End link". A photo that cannot be read SHALL show the photo icon. Links made on the web are listed too.

#### Scenario: The last link is ended

- **WHEN** the person ends the only listed link
- **THEN** the page says "No shared links", and after Back there is no row

#### Scenario: No connection

- **WHEN** the page is opened without a connection
- **THEN** it says so and offers "Try again"

### Requirement: People in Albums

While Stube found somebody in photos the account may see, My albums SHALL show a row "People" in the Photos app and Hub. It opens the people as round pictures with their name or "Who is this?", those in the most photos first, and each opens their photos by month. There a member SHALL add, change or take away the name. A guest, a member who does not manage a household with faces switched off, and an older server get no row and no message.

#### Scenario: A member names somebody

- **WHEN** a member opens "Who is this?", chooses "Add name" and saves "Anna"
- **THEN** the page and the list of people say "Anna", and the page shows only photos of her that the member may see

#### Scenario: The answer is lost

- **WHEN** no answer to a new name comes and the member saves it again
- **THEN** the same request is sent again, so the name is set once

#### Scenario: Somebody was faster

- **WHEN** another member changed the person meanwhile
- **THEN** the app says so, and saving again sets the name over what is there now

#### Scenario: The person is gone

- **WHEN** a member opens somebody who was joined with another person, or whose last photo went, meanwhile
- **THEN** the page says that this person isn't here any more, offers no name, and the list of people leaves them out

#### Scenario: A guest looks at Albums

- **WHEN** a guest opens My albums
- **THEN** there is no row "People" and nothing says that people exist

### Requirement: Switching face recognition in the app

Somebody who manages the household SHALL find the row "People" also while nobody was found, if the server has a photo worker or recognition is on. With recognition off, the page SHALL say what it does and, with a worker, offer "Switch on"; with it on, "Stop finding people" SHALL be behind More actions. Both SHALL ask first. After switching off, the page SHALL say that what was found is still stored and where to delete it. Nobody else SHALL be offered either.

#### Scenario: An admin switches it on

- **WHEN** an admin opens People in the Photos app or Hub, chooses "Switch on" and confirms
- **THEN** Stube starts to look for faces in the photos of the household, and People shows them once they are found

#### Scenario: An admin switches it off

- **WHEN** the admin chooses "Stop finding people" and confirms
- **THEN** nobody in the household sees people any more, and the page says that what was found is still stored

#### Scenario: A member without that right

- **WHEN** a member who does not manage the household opens My albums or People
- **THEN** nothing there switches face recognition on or off

#### Scenario: The answer is lost

- **WHEN** no answer to the switch comes
- **THEN** the question says so, and after closing it the page shows how the household is set now

#### Scenario: The right was taken away

- **WHEN** an admin lost that right before confirming the switch
- **THEN** the question says that only somebody who manages the household can change this, and does not offer to send it again

#### Scenario: The server does not say how it is

- **WHEN** nobody is shown and the state of face recognition cannot be read, also right after a switch
- **THEN** the page offers to try again and claims neither that Stube looks for people nor that it does not

### Requirement: Who is in a photo in the app

While the household recognises faces, the photo viewer of the Photos app and Hub SHALL let a member see who is in the photo: a button shows and hides a frame with the name around each face, a mouse shows the one it points at, and Photo info lists them with the number of faces without a name. Frames SHALL stay on the faces while the photo is zoomed, moved or turned. Guests, older servers and households without face recognition SHALL see none of it, and no message.

#### Scenario: Show who is who

- **WHEN** a member taps "Show faces" on a photo of Anna and somebody without a name
- **THEN** Anna's face has a frame with her name, the other one a frame with "?", and a screen reader says "Who is this?" with its place from the left

#### Scenario: A guest looks at a photo

- **WHEN** a guest opens a photo with faces
- **THEN** there is no button, no frame and no list

### Requirement: Naming people from a photo in the app

From a face a member SHALL open the person's photos, name them, or say that it is somebody else, as on the web: a name for somebody whom nobody named goes to all their photos, any other answer changes this face alone, and a name that exists offers that person first. An answer without a reply SHALL be sent again as the same one. Pages of people below the photo SHALL read again once the photo is closed.

#### Scenario: The name exists

- **WHEN** a member types "anna" for a face while there is a person "Anna" and saves
- **THEN** nothing is sent, the dialog says that there is somebody with this name and offers her, and saving again adds another person

#### Scenario: Somebody who is known already

- **WHEN** a member chooses Anna for somebody whom Stube found but nobody named, and saves
- **THEN** the dialog asks first and says that it cannot be undone, and both become one person only after that

#### Scenario: Named in the meantime

- **WHEN** somebody else named the person after the photo was read, and the member then saves a name or chooses Anna
- **THEN** nothing is sent, the dialog says that this has changed, and the photo shows the name given meanwhile

#### Scenario: No right to change people

- **WHEN** the server refuses the change with 403
- **THEN** nothing is changed, and the dialog says so and keeps only "Show photos"

#### Scenario: The photo is gone

- **WHEN** the session ends or the photo leaves while the dialog or the person's photos are open
- **THEN** they close with it

### Requirement: Correcting people in the app

On a person's page in the Photos app and Hub a member SHALL take chosen photos off it with "Not this person", also a photo alone in its month, and make one person of this and another one with "Same person as…". Both SHALL ask first and say that the change is for everyone in the household; the second SHALL say that it cannot be undone and which name goes away. A request without an answer SHALL be sent again as the same one, a joining also after going back.

#### Scenario: Somebody else in a photo

- **WHEN** a member chooses a photo on Anna's page, "Not this person" and confirms
- **THEN** the photo leaves her page for everybody and stays in the library

#### Scenario: The last photo

- **WHEN** the photo was the only one the member saw of that person
- **THEN** the page closes, and the list of people leaves the person out

#### Scenario: Two entries of one person

- **WHEN** a member opens "Who is this?", chooses "Same person as…", then Anna, and confirms
- **THEN** the page shows the photos of both as Anna, and People shows her once

#### Scenario: The answer is lost

- **WHEN** no answer comes
- **THEN** the question stays and says so, nothing says that it worked, and trying again sends the same request

### Requirement: Save to device

The app SHALL let the person save the original of a photo open in the Library viewer to this device's photo library as the unchanged file, only after an explicit action, and SHALL ask the platform for no more than permission to add. The action SHALL be named after the device the person holds ("Save to iPhone", "Save to iPad", "Save to phone" or "Save to tablet"), and its question SHALL be at most two sentences.

#### Scenario: Save the original

- **WHEN** the person chooses to save and agrees
- **THEN** the original file, metadata included, is added to the device's photo library, nothing is sent to anyone, no link is created, and the app says it was saved

#### Scenario: Save a photo with its motion

- **WHEN** the photo has a motion clip (a Live Photo) and the person agrees to save it
- **THEN** the question says the motion is taken along, and the clip is fetched before anything is stored: on an iPhone the photo and the clip are added as one Live Photo, on another device as the photo and, beside it, the clip as a video

#### Scenario: Clip not available

- **WHEN** the server does not hand out the clip (not found or not allowed, such as for a viewer of a shared album without access to the clip, or when the pair just went)
- **THEN** the photo is saved alone and the app says it was saved without its motion; a clip that fails for any passing reason (network, server error, cancel) saves nothing and the app says to try again

#### Scenario: Device keeps no Live Photo

- **WHEN** the device has no Live Photos, or says it cannot keep this photo and its clip as one (the pair is unsupported)
- **THEN** the photo is added and the clip is added as a video next to it, the app says that the motion is a video, and a clip the device then cannot store is reported as a photo saved without its motion, never as a full save; any other refusal of the pair (permission, no space) saves nothing, as under "Device refuses", and is not retried as two files

#### Scenario: Saving again

- **WHEN** the person already saved this photo with this account in this run of the app and chooses it again
- **THEN** the app says another copy will be added and adds it only after they agree; the photo library is not read to find out, and another account or server is not told

#### Scenario: Device refuses

- **WHEN** the device refuses the copy because adding is not allowed, there is no space, or the file type cannot be stored
- **THEN** nothing is saved, no smaller rendition is saved instead, the app says why, and the temporary file is deleted

#### Scenario: Save interrupted before the hand-over

- **WHEN** the person cancels, leaves the photo, or the signed-in account changes while the original is downloaded or the permission is asked
- **THEN** nothing is saved, the freshness of the request is checked again after the permission answer and before the copy is handed to the device, and the temporary file is deleted

#### Scenario: Copy handed to the device

- **WHEN** the copy has been handed to the device's photo library
- **THEN** Cancel and a second save are not offered until the device answers, and the app never reports "nothing saved" for an answer that does not say whether it landed

#### Scenario: No partial photo

- **WHEN** the device runs out of space or a write fails while the copy is stored
- **THEN** no partial photo is left visible in the library: the platform stores the whole original or nothing

#### Scenario: Add-only access

- **WHEN** the person saves a photo
- **THEN** iOS is asked only for add access, with no read access to the library, and Android needs no storage permission on the supported versions

### Requirement: Send and save a video

The app SHALL let the person send and, where the device can, save the original of a video open in the video viewer, from their own albums, their Library and albums shared with them. Each action SHALL ask first and say that the file can include where and when the video was taken. A video SHALL go as the original alone, up to 2 GiB.

#### Scenario: Save a video from a shared album

- **WHEN** a person opens a video in an album shared with them, chooses to save it and agrees
- **THEN** the original file is added to the device's library as a video, unchanged

#### Scenario: Video no longer shared

- **WHEN** the server refuses the video to this account (not found or not allowed)
- **THEN** nothing is sent or saved and no action is offered

#### Scenario: Video over the limit

- **WHEN** a video is larger than 2 GiB
- **THEN** nothing is sent or saved, and the app says to open Stube in a browser to download it

#### Scenario: Video of any container

- **WHEN** the video viewer's original is an ISO, QuickTime, WebM, Matroska or AVI file
- **THEN** it is sent or saved with that type and extension, as a video and within the video limit

#### Scenario: Video of an unknown type

- **WHEN** the video viewer's original has none of those signatures
- **THEN** it is sent as a video file without an invented type

#### Scenario: The phone cannot store the video

- **WHEN** the device's photo library cannot take the video's type
- **THEN** nothing is saved and the app says the phone cannot store this kind of video and to send a copy instead

### Requirement: Metadata removal for a sent copy

The app SHALL be able to rewrite a JPEG into a file that keeps the picture and its orientation and carries none of the metadata it was taken with. It SHALL build the file from the unchanged image data and headers it writes itself, carry a colour profile only when it is, apart from its ID field, exactly a listed standard one, verify what it wrote, read in bounded pieces, and refuse, producing no file, anything it cannot classify with certainty.

#### Scenario: Metadata removed, picture kept

- **WHEN** a JPEG carries EXIF with GPS, a thumbnail, a maker note and a serial number, XMP with location and place names, IPTC, a comment and a content credential
- **THEN** the rewritten file has none of them, its decoded pixels and orientation equal the original's, and its image data is the original's bytes

#### Scenario: Headers are rebuilt

- **WHEN** the JPEG has a JFIF or Adobe header with a density, a thumbnail or spare bytes
- **THEN** the rewritten file carries the fixed header the app writes, with nothing of the original's extra data, and a JFIF header together with an Adobe header is refused

#### Scenario: Colour profile

- **WHEN** the JPEG embeds a colour profile
- **THEN** the profile is kept only if its whole bytes, with the 16-byte profile ID (header bytes 84 to 99) set to zero, are one of the listed standard profiles, rewritten as one fresh segment with the ID zeroed; any other profile, one with a changed or appended byte outside the ID, or one over 4 KiB is refused

#### Scenario: Listed profiles

- **WHEN** the list is read
- **THEN** it holds exactly the HP "sRGB IEC61966-2.1" profile in its two rendering intents, Apple "Display P3", Adobe "Adobe RGB (1998)" and Google "sRGB IEC61966-2.1" as shipped in 2016 and 2023, each only by the SHA-256 of its bytes with the ID zeroed, and each was read tag by tag and holds only colorimetry and its public name and copyright text, nothing about a device or a person

#### Scenario: Profile ID differs

- **WHEN** an otherwise listed profile carries a non-zero ID, as Apple and Google profiles in phone photos do
- **THEN** the profile is kept with the ID zeroed, which the ICC format defines as "not calculated" and which does not change a colour

#### Scenario: Unsupported or ambiguous input is refused

- **WHEN** the JPEG has bytes after its end, a second picture or an MPF index, two EXIF blocks, EXIF or a profile after the first scan, an orientation that XMP contradicts, spare bytes in a table or frame header, or a frame type other than baseline, extended or progressive Huffman
- **THEN** the app produces no file and names no fallback

#### Scenario: Verified and bounded

- **WHEN** the written file is read back and the remover does not reproduce it byte for byte, or the caller stops the work
- **THEN** the result is refused or interrupted, and a 200 MiB photo is rewritten without holding it in memory

### Requirement: Share several photos

The app SHALL offer up to 50 chosen photos and videos, of at most 500 MB together, to one system share sheet as temporary numbered copies, with the choices a single Send copy has, and SHALL delete every copy when the run ends.

#### Scenario: Too many or too large

- **WHEN** more than 50 are chosen, or their bytes pass 500 MB while downloading
- **THEN** no share sheet opens, nothing is left behind, and more than 50 request nothing
- **AND** past 500 MB the app suggests choosing fewer items or sharing previews, and with previews already chosen, choosing fewer videos

#### Scenario: Preview

- **WHEN** the person chooses previews
- **THEN** each photo is sent as its preview and each video as its original

#### Scenario: Some cannot be fetched

- **WHEN** some are refused or fail to download and others are ready
- **THEN** the app asks before sharing only the ready ones and reports the others, so they stay chosen

#### Scenario: One cannot be cleaned

- **WHEN** metadata is to be removed and any chosen one is not a JPEG the app can rewrite
- **THEN** no share sheet opens and the app reports which ones

#### Scenario: Stopped

- **WHEN** the person cancels, or the account or screen changes before the sheet opens
- **THEN** nothing is shared and the copies are deleted

### Requirement: Share chosen photos

The Library and album selections SHALL offer Share for the chosen items, ask for Original or Preview before anything is requested, in a sheet over the photos, show how many are prepared with Cancel, and keep or end the selection by how the run ends. A tap beside the sheet and a system Back SHALL do what Cancel does.

#### Scenario: Not allowed or too many

- **WHEN** more than 50 are chosen, or a chosen album item is not the person's own
- **THEN** Share is shown disabled with the reason

#### Scenario: What is sent

- **WHEN** the question shows
- **THEN** it says that originals can include location data, that metadata removal works for JPEG photos only, and, with previews and a video chosen, that videos are sent as originals and can include location data

#### Scenario: Cleaning refused

- **WHEN** an item cannot be cleaned of metadata
- **THEN** the app says how many and offers to share previews instead

#### Scenario: Afterwards

- **WHEN** the share sheet reports a destination
- **THEN** the selection ends, keeping only items that could not be fetched; when it is dismissed or nothing is sent, the selection stays

### Requirement: Send a copy without metadata

The Library viewer's Send copy question SHALL offer "Remove metadata (JPEG only)", off every time, with what is sent unchanged when it is off. When it is on, the app SHALL disclose what is removed and kept before anything is requested, offer only a verified rewritten JPEG, delete the downloaded original before the share sheet opens, and refuse, sharing nothing and never falling back to the original, anything it cannot rewrite.

#### Scenario: Default sends the unchanged original

- **WHEN** the person sends a copy without turning the option on
- **THEN** the original is offered byte for byte, as before

#### Scenario: Disclosure before anything is requested

- **WHEN** the person turns the option on
- **THEN** the app says that where and when it was taken, who took it, the camera and its settings and any caption or rating are removed, that the picture and its orientation are kept, that anything visible in the picture stays visible, that it works for supported JPEG photos only, that other formats such as HEIC are not supported and that many phone photos with a motion clip, a depth map, an HDR gain map or an unusual colour profile cannot be rewritten safely, and it requests nothing until they agree

#### Scenario: Rewritten copy shared

- **WHEN** the person agrees with the option on and the photo is a JPEG the app can rewrite
- **THEN** the share sheet is offered a file without the original's metadata, the downloaded original is already deleted, and the temporary files are deleted afterwards

#### Scenario: Cannot be rewritten

- **WHEN** the photo is not a JPEG or the app refuses to rewrite it
- **THEN** no share sheet opens, the app says metadata could not be removed, that it works for supported JPEG photos only and why some phone photos cannot be rewritten safely, and that the person can turn the option off to send the original, and the temporary files are deleted

#### Scenario: Long explanation on a small screen

- **WHEN** the explanation is taller than the space above the keyboard or at a large text size
- **THEN** the question scrolls and its buttons stay reachable

#### Scenario: Interrupted while rewriting

- **WHEN** the person cancels, leaves the photo, or the account changes while the file is rewritten or right after
- **THEN** nothing is shared and the temporary files are deleted

#### Scenario: Other actions unchanged

- **WHEN** the person saves to the device
- **THEN** no such option is offered and the original is saved unchanged

### Requirement: Backup state in the library

Items whose backing file came from this phone SHALL show a "from this phone" marker, and the Photos app SHALL offer a "Not backed up" view listing local assets that are not yet backed up.

#### Scenario: Not backed up

- **WHEN** 5 local photos are waiting for Wi-Fi
- **THEN** the "Not backed up" view lists those 5 with the reason "Waiting for Wi-Fi"

### Requirement: A long press starts choosing

The app SHALL start selection with a photo or video chosen when the person presses and holds it, in the Library and in an open album, and SHALL offer the same as a named action to screen readers. Where selection cannot start, a long press SHALL do what a tap does.

#### Scenario: Press and hold

- **WHEN** the person presses and holds a tile outside selection mode
- **THEN** selection starts with that item chosen, and nothing opens

#### Scenario: Already choosing

- **WHEN** the person presses and holds a tile in selection mode
- **THEN** it does what a tap does

### Requirement: Status bar icons stay readable over an album

The app SHALL show light status bar icons while an album's cover lies behind them, and otherwise icons that contrast with the surface of the current theme, on Android and iOS.

#### Scenario: The cover shrinks to a bar

- **WHEN** the person scrolls an album until the bar replaces the cover, in the light theme
- **THEN** the status bar icons turn dark, and light again on scrolling back to the cover

### Requirement: A person leaves an album shared with them

"Leave album" in Photos and Hub SHALL ask first, naming the album and, where the server says who added what, what the others will no longer see. After the confirmation it SHALL first leave every share that reaches the account without naming it and then end the shares that name it, so that leaving again finishes what a failure left undone.

#### Scenario: An album for everyone

- **WHEN** a member leaves an album shared with everyone in the household, with or without a share by name
- **THEN** the album leaves their Shared with me and nobody else's lists change

#### Scenario: A left-behind album

- **WHEN** the album's owner is no longer a member of the household
- **THEN** the question says that nobody can share it with the member again and that leaving cannot be undone

#### Scenario: Leaving fails

- **WHEN** a request fails
- **THEN** the question stays with the problem's title and Leave can be chosen again

#### Scenario: A server that cannot leave a household share

- **WHEN** leaving the household share is answered with not found while the share still reaches the account
- **THEN** nothing is reported as left; the app says the album is shared with everyone in the household, and Leave then ends only the shares by name, saying that the member will still see the album

### Requirement: Hub shows what is new in Photos on its tab

While Photos is on for the household, Hub SHALL show on the Photos destination how many albums have something new, the count of the Albums button in Photos, in the bar, the rail and behind More, and a screen reader SHALL hear "2 new". It SHALL read the count at start and when it comes back to the front, at most once a minute, and take what open Photos pages report in between.

#### Scenario: Before Photos was opened

- **WHEN** Hub starts and two shared albums have something new
- **THEN** the Photos destination shows 2 without opening Photos

#### Scenario: The count cannot be read

- **WHEN** the read fails and no count was read before
- **THEN** no count is shown

#### Scenario: A later read fails

- **WHEN** a read fails after a count of 2 was read
- **THEN** the destination still shows 2, and the next return reads again without waiting for the minute
