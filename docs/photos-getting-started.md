---
description: Connect the Photos app, share albums and set up backup.
slug: photos
---

# Photos getting started

This guide covers Stube Photos **0.1.0, Build 3**.

The Build 3 screens below are synthetic real-widget renders of the shipped Photos UI. They use a fake account at `https://home.example.org`, synthetic albums and generated thumbnails. They are not screenshots from a person's device or account. The separate still-preview sample later in this guide is a current-main render of an unreleased capability.

## Connect to your Stube server

On first launch, choose **Connect to your Stube**.

![Welcome screen of Stube Photos](images/photos-getting-started/welcome.png)

**Current main, unreleased:** if someone sent you an invitation link, choose **I have an invitation link**, paste the link and choose **Open invitation**. You join in your browser. Then return to Photos and choose **Sign in with browser**.

On **Find your Stube**, type the address you use at home, then choose **Connect**. When the server shows as **Found**, choose **Sign in with browser**. It opens a browser window, where your passkeys and saved sign-ins work. Return to Photos after signing in.

![Find your Stube server address screen](images/photos-getting-started/find-your-stube.png)

![A found server above the Sign in with browser button](images/photos-getting-started/found-server.png)

On a return visit, a signed-out notice may appear above **Sign in**, as in this sample.

![Return-visit sign-in screen showing a signed-out notice](images/photos-getting-started/connected-sign-in.png)

## Switch accounts or sign out

Tap your avatar at the top of the Library to open **Settings**. It shows who is signed in and on which server, the backup, the licences and the version of the app and of Stube. When another account is saved on this phone, choose **Switch to** with its name. Choose **Sign out** at the bottom and confirm to sign this phone out. The question says how many items are not backed up yet, and that shared items still being added stop. Signing out asks Stube to end the session and removes the sign-in and the copies kept for viewing from this phone. Backup history stays, so signing in again does not send the same photos twice. If Stube cannot be reached, the app says that the end of the session is not confirmed. To end it, open **Settings**, then **Sessions and devices**, in the web app.

## Open your albums

Open the **Albums** tab. It loads the albums the signed-in account owns, and refreshes them when you come back to the tab or to the app; the list stays visible meanwhile. To reload it at once, pull the list down, or choose **Refresh albums** in the list's menu. On a tablet or another wide window, the album you shared that changed last stands large above the others, with who sees it. If the list cannot load, the app says why and offers **Retry**, or **Sign in again** when the server has ended your session. If more album pages remain, **Load more albums** appears below the list. An album you share with someone says **Shared** next to its number of items. Press and hold an album, or right-click it with a mouse, to add photos, share, edit or leave it from the list; on the web you can also download it there. Choose an album to open its contents; use **Back to Albums** to return, or **Refresh album contents** to reload that album. If more contents pages remain, **Load more album contents** appears below the grid. On a phone, an album shows its cover under a round arch, with its name and dates below, and **Share** and **More actions** (⋮) in the bar above; a row below the name says who it is shared with, or that only you can see this album, and has **Add** where you may add photos; everything else you can do with the album, such as **Edit album** and **Refresh album contents**, is in **More actions**.

![Albums tab with synthetic owned albums](images/photos-getting-started/albums-tab.png)

In a wider window, an open album has one bar: a back arrow to **Albums**, the album’s name with its number of items, and its actions. Where they do not fit, the last actions are behind **More actions** (⋮). Your system Back does the same as the arrow: from a photo to its album, then to the album list, then to the Library.

![Synthetic open album with its name, item count and actions in one bar](images/photos-getting-started/album-contents.png)

### Choose several photos

**Current main, unreleased:** not part of Photos 0.1.0, Build 3.

1. In an open album, press and hold a photo, or open **More actions** (⋮) and choose **Select photos**. In Library, press and hold a photo or choose **Select**. With a mouse, right-click a photo to select it or to act on it alone; with a keyboard, press Shift+F10 or the menu key. For a photo from your own library, **Show in Files** in that menu opens Files with it.
2. Tap the photos.
3. Below the photos, choose **Share**, **Add to album**, **Remove from album**, or, on iPhone and iPad and in Hub on a Mac, **Save ZIP**. A ZIP needs two or more photos.

In an album someone shared with you, you can add to another album and remove only the photos you added. In your own album you can also remove what others added, but you cannot add their photos to another album. While the choice holds a photo that does not allow an action, the action is greyed out and a line says why. Removing asks first. If some photos cannot be added or removed, they stay chosen. **Cancel** or your system Back ends the choice.

![Two photos chosen in a synthetic album, with the actions below](images/photos-getting-started/album-selection.png)

### Share several photos with another app

**Current main, unreleased:** not part of Photos 0.1.0, Build 3.

Choose photos in the Library or in an album, then **Share**. Pick **Original** or **Preview**, then **Choose where to send**. You can share 50 photos and videos at a time, 500 MB in all. In an album you can share only your own photos.

- **Original** files can include where the photo was taken. **Remove metadata** works for JPEG photos only; if a chosen photo cannot be cleaned, nothing is shared, and **Share previews instead** sends the smaller copies.
- **Preview** copies of photos carry no location or camera data. Videos are always sent as originals and can include location data.
- If some cannot be fetched, the app asks before it shares the others, and the failed ones stay chosen.

![The question before two chosen photos are shared](images/photos-getting-started/album-share-several.png)

### Share an album

**Current main, unreleased:** sharing albums is not part of Photos 0.1.0, Build 3, and your Stube server must be a version that can share albums. An older server refuses, and the app shows its message.

You can let people in your household look at an album you own, and add to it.

1. Open the album and choose **Share** (the person with a plus).
2. Under **Share with**, choose **Share** beside a person, or beside **Everyone in the household**. Everyone also includes people who join later. Guests cannot see shared albums.
3. Go back with the arrow. In **My albums**, the album now says **Shared**.

People you share with can look at the photos and videos and save them. They cannot rename or delete the album, and they cannot share it with others.

If your server lets others add, each person has a choice: **Can view** (the default) or **Can view and add**. Choose it before you choose **Share**, or change it later on the person's row. If **Everyone in the household** can add, a person with **Can view** can add too, and their row says so. If the share was removed or changed somewhere else while you had the page open, the app says so and changes nothing.

They see only photos that you can edit and have not hidden. The page says how many photos of the album are not shown to others.

On the phone, **Share with** appears after Photos checks whether backup adds photos to this album. If the check fails, choose **Retry backup check**. You can still remove access while the check is pending or unavailable.

If backup on your phone adds photos to the album, the share page says so: new photos from that phone album are added and shared by themselves, with their location. The Backup screen names the albums like this that are already shared. Only the phone that backs up an album knows that it does; the web and your other devices say instead that a phone's backup may add and share new photos. The render below is of current main.

![Synthetic share page of an album that backup fills, saying that new photos are shared by themselves](images/photos-getting-started/album-share-backup.png)

To stop sharing, open the same page and choose **Remove** beside the person or beside **Everyone in the household**, and confirm with **Stop sharing**. They lose the album, and the others no longer see what they added. Copies they saved before stay with them.

![Synthetic share page of an album, with the people who can see it and the people to share with](images/photos-getting-started/album-share.png)

The app and the web ask first. These renders are of current main.

![Synthetic question in the app before sharing with one person stops](images/photos-getting-started/album-stop-sharing.png)

![Synthetic question on the web before sharing with one person stops](images/photos-getting-started/album-stop-sharing-web.png)

### Albums shared with you

Choose **Shared with me** above the list to see the albums other people in your household share with you, with the name of the person who shared each one. You can look at the photos and videos. **My albums** goes back to your own. If you have no albums of your own and someone shares one with you, the app starts on **Shared with me**. The web does the same. On the web, an open album also shows what others add within half a minute, without a reload. The web marks the photos others added since you last looked with **New** and counts them under the album's title. The marks stay until you leave the album. An album you open for the first time says **New** under its title and marks no single photo. Sharing an album tells the people who could not see it before. When photos are added to an album you share, the bell in the web dock also tells the others, once the adding has stopped for 15 minutes, or after 2 hours. Opening the album marks that notice read. To stop these notices, open the bell, choose **What to notify me about** and switch off **New photos in shared albums** or **Shared with you**.

To keep a photo from a shared album or one of your own, open it and choose **Save to phone** (on an iPhone or iPad the button says so). The app says what the file can contain, then adds the original to this phone's photo library when you confirm.

Videos work the same way: open one and choose **Save to phone**, or **Send copy** to hand the original to another app or person. A video goes unchanged, so it can include where and when it was taken. Videos over 2 GB cannot be saved or sent from the app; open Stube in a browser to download them.

On the web, an album sorted by date with photos of more than one day also offers **All** and **Days** above its photos. **Days** puts each day under its own heading. Photos remembers your choice on this device, for every album.

To stop seeing an album, open it, choose **More actions** (⋮), then **Leave album**, and confirm with **Leave**. This also works for an album shared with everyone in the household: you stop seeing it, and everyone else sees it as before. The owner can share it with you again by name. If the owner has left the household, nobody can, and the app says so before you confirm. A server that cannot yet do this says that the album cannot be left.

![Synthetic albums shared by another person](images/photos-getting-started/shared-albums.png)

![Synthetic open album shared by another person, with their name below the title](images/photos-getting-started/shared-album.png)

### Add to a shared album

If you **Can view and add**, the album has an **Add photos** button. You can also choose **Add to album** from your Library (on a narrow screen it is under **More**) and pick the shared album there. Before anything is added, the app names who can see the album now, says that its owner can share it with more people later, and says that the originals include where each photo was taken. An owner sees **Add photos** in every album of their own.

Each added photo and video says who added it. You can remove what you added: open it, then **More actions** (⋮) and **Remove from album**. The owner can remove anything. The photo stays in the library of the person who added it. If you change to **Can view**, what you added stays and you can still remove it.

When you leave an album you added to, the others no longer see what you added, until the album is shared with you again.

### Albums left behind

When someone leaves the household, the albums they shared stay with the people who see them. If you are an owner of the household and there are such albums, **My albums** ends with **Albums left behind**. The page lists each album, who left and how many people see it. If the name is not known, it says **Someone who left**. It does not show the photos, because the album was not yours.

To end an album for everyone who sees it, choose **Delete** and confirm with **Delete album**. No photo is deleted.

Photos on the web has the same page: choose **All albums** in the sidebar (in a narrow window, the **Albums** tab), then choose **Albums left behind** at the end of **My albums**.

![Synthetic albums left behind in Photos on the web](images/photos-getting-started/albums-left-behind-web.png)

![The web question before a synthetic album is deleted](images/photos-getting-started/albums-left-behind-web-delete.png)

<!-- contributors -->

The web pictures come from `VITE_CAPTURE=1 pnpm exec vitest run server/crates/stube-photos/web/tests/browser/albums-left-behind.browser.test.ts`, run from the repository root.

<!-- /contributors -->

![Synthetic albums left behind, each with Delete](images/photos-getting-started/albums-left-behind.png)

### Open a photo from an album

**Current main, unreleased:** opening album photos this way is not part of Photos 0.1.0, Build 3. This sample documents the implementation on `main`; it makes no TestFlight availability claim.

Tap a photo in an album to open it in the same viewer as in the Library, with the date it was taken as the title. A video tile [plays the video](photos-online-library.md#play-a-video) instead. If the server has not generated the preview yet, its problem message appears with **Retry**. Tap **Retry** to request the preview again. If the server supplies a `Retry-After` delay, wait until it expires before retrying.

Swipe, or use **Previous photo** and **Next photo**, to move through the album. The position between them, such as **Photo 1 of 2**, leaves out videos and unavailable photos. In a long album, more photos load by themselves as you reach the last one, and the total appears once everything has loaded. If loading fails, choose **Next photo** to try again.

In your own album you can also open **Photo info**, send a copy, save the photo to your device, and choose **More actions** (⋮) to add it to another album or remove it from this one. In an album someone shares with you, you can look, zoom, play a motion photo and save, and remove what you added.

With a keyboard, press **Tab** to reach a photo and **Enter** or **Space** to open it. The left and right arrow keys work at once, and **Home** and **End** go to the first and last loaded photo. Press **Escape** or activate the back arrow to return to the album.

If you choose **Remove from album**, focus starts on **Cancel**. Press **Escape** once to cancel and again to leave the photo. When the photo is removed or no longer available, the app returns to the album at the photo next to it. If removing fails, the question stays open and says why.

The back arrow returns to the album at the photo you looked at last. Choose the back arrow of the album to select a different one.

![Synthetic photo opened from an owned album in the viewer; not in the Build 3 release](images/photos-getting-started/album-still-preview.png)

If the list says **No albums yet**, the account has no albums that it owns. This describes server albums; it does not describe the photos in the phone's library.

![Signed-in screen with no owned albums](images/photos-getting-started/albums-empty.png)

## Check a phone backup

In Stube Photos choose **Account → Backup → Phone backups**. On the web, choose the backup line at the foot of the sidebar in Photos; in a narrow window, open **Albums** and choose **Phone backups**. Match the six characters next to **This phone** with the phone in the list. Only your account in the same household sees these reports. The first time, choose **Back up now** on the source phone and then **Refresh** on the other client.

The report shows when the phone last checked in and when a scan last finished. A scan can finish with failed or skipped items. Counts cover only media the phone could access and you selected. A Live Photo can count as two resources. Reports contain no filenames, photos or permission settings.

If no report arrived, the last check stopped early or the phone was not fully checked in 24 hours, open **Backup** on that phone. Check photo access, the selected albums, network and charging requirements. Review the lists on that screen. Use **Retry** for items that couldn’t be backed up, then choose **Back up now**. Items under **Too large for Stube** stay on the phone only. An offline phone cannot update its report. An older report does not verify what is on the server today.

## Set up backup

[Auf Deutsch: die erste Sicherung](de/first-backup.md)

The first time you sign in on a phone, Stube Photos offers to set up backup before it shows your photos. Choose **Not now** to go straight to them. Once you have chosen **Not now** or set backup up, it does not ask again. You can set up backup later from the Backup screen.

[What the apps ask for, and why](app-permissions.md) explains the questions your phone may ask.

On an iPhone or an Android phone, tap your avatar, then **Photo backup**, to reach the Backup screen. The Library's header also has a small backup pill that opens it. The pill says **Backing up** with the number of items left, when everything was last **Backed up**, or what needs you, such as **Backup needs you** or a number that failed. It never says backed up while something is open. Where they don't fit on one line, it shortens them: **Backed up** for a backup of the last day, the age, such as **3 days ago**, for an older one, **Needs you** or **Problem**. With very large text on a small phone it shows only its icon. Backup never starts by itself: on a phone with no backup the screen offers **Set up backup**, which explains and asks for photo access, lets you choose the device name, what to back up, the network and power rules and the start day, and only then starts the first backup. **All photos** is selected. Choose **Selected albums** to back up only the albums you pick: on an iPhone **My albums**, **Shared** (your iCloud Shared Albums) and **Automatic** (groups the phone puts together, such as Videos or Favourites), where each appears only if it has albums; on Android the folders of your photos. The start is **All time** unless you choose **From today**. Afterwards **Back up now** starts a run whenever you press it.

On an iPhone, **All photos** means your own library and every iCloud Shared Album, also one you join later. With **Selected albums**, a shared album is backed up only if you tick it. iCloud may keep smaller copies there, and albums can contain other people’s photos. With access to selected photos only, shared albums aren’t listed or backed up. Photos in the iPhone’s **Hidden** album aren’t backed up with either choice. A shared photo that can’t be read from iCloud is tried again later. Sometimes an iPhone shows and hands out a different picture for a shared photo. Such photos aren’t backed up, and the Backup screen says how many there are under **Wrong picture on this iPhone**. Keep them wherever you still see the right one. The Backup screen says how many couldn’t be read, and so does each shared album in the list of albums there. If you turn **Shared Albums** off and on again in the iPhone’s settings, wait until the albums are back before you back up. Photos already backed up aren’t sent again, and the albums in Stube go on. With **Selected albums**, tick the shared albums again. This is not about the iCloud Shared Photo Library: the app reads your library as the iPhone gives it, without leaving those photos out.

To change what is backed up later, open the Backup screen and scroll to **Folders on this phone**, on an iPhone **Albums on this iPhone**. Pick **All photos**, or **Selected folders** (on an iPhone **Selected albums**) and switch on the ones you want. Each change is saved at once. If switching something on would start to fill an album in Stube that is shared, Photos first says who would see the photos and asks you to confirm. With nothing switched on, backup stays as it was until you switch one on, and the screen says what it still uses. Switching an album off stops new uploads from it and deletes nothing on your server or phone.

In **Backup settings**, **Turn off backup** asks first, then stops a running backup and automatic backup; nothing is deleted. **Turn backup on** continues the same backup. Automatic backup comes back with it if it was on before.

**Create my phone albums in Stube**, also in **Backup settings**, makes your own phone albums appear among your albums in Stube, with the photos that are backed up. It is on when you back up selected albums and off with all photos, until you choose. The switch is saved at once; if turning it on would put photos into a shared album, Photos asks first. With all photos it takes every album of your own and every iCloud Shared Album; on Android, every folder. An iPhone's automatic groups never become albums in Stube, also when you back them up. Albums appear once a backup run has finished. If a run is interrupted, as a large first backup often is, the next run first adds what is already backed up, so albums fill up while the backup goes on. A photo the server is still processing then follows a few seconds later while the app is open (on Android also after an automatic backup); otherwise the next run adds it. The app only adds to the albums it created: removing a photo from a phone album, or switching the setting off, changes nothing in Stube. A photo you take out of such an album in Stube stays out. If you have an album of the same name already, the new one has the device name in brackets. If you reinstall the app, it makes new albums beside the old ones.

The card at the top of the Backup screen says where the backup stands. While it runs, a ring shows how far it is and how many items are left, with the server it sends to and whether the phone is on Wi-Fi or mobile data and charging. **All photos and videos backed up**, with a check mark, appears only when nothing is waiting, failed, unreadable or unconfirmed and the backup takes all your photos and videos. With selected albums or without videos, the card says what is backed up and what is not included.

Below that, the Backup screen says which folder the phone was set up to save to, and lets you choose whether photos and videos may go over mobile data, whether backup waits for the charger, and whether videos are included. Each change applies at once. Videos that are already backed up stay on your server when you turn videos off, and turning them on again backs up the older ones too.

If you start the backup from a day, older photos and videos on the phone are not backed up, and the Backup screen says from which day it is up to date. When you open the screen, it also counts what on the phone no backup has looked at yet, such as new photos or photos you have since allowed it to read, and says how many are not backed up.

Each phone needs its own folder name; if a name is taken, the form suggests the next free one.

An iPhone sends each photo and video as the library holds it. For an item you edited, it sends the edited version you see in Photos; the unedited original is not saved. An item that cannot be read, for example one that is only in iCloud and does not download, is not counted as backed up, and the next run tries it again. A download from iCloud that already started can finish on mobile data if the phone leaves Wi-Fi meanwhile. Backup runs on a real iPhone, but not every case has been tried there.

On Android, allow access to your photos, and also to where they were taken if Android asks: without that, only videos are backed up and photos wait. While a backup runs and the Backup screen is in front, the screen stays on. Backup on Android has not been tried on a real phone yet. Do not delete anything from your phone only because it is backed up.

If you let Photos read only some items, the Backup screen never says that the backup is up to date. It says that the items you selected are backed up and that your other photos are not.

If a photo or video can’t be read from the phone or iCloud, the backup skips it, goes on with the rest and tries it again next time. The list under **Waiting** says so. Open the item once in the phone’s own photo app so that it downloads, then press **Back up now**. An item you deleted from the phone leaves the list when you open **Backup** again, if the app may see all your photos.

If the network drops during a run, or Wi-Fi where your settings need it, the run waits up to 10 minutes and goes on by itself; after that it ends, and you press **Back up now** again. The same happens when the phone has a network but your home server does not answer: the screen says **Waiting for Stube**. If it does not answer when you press **Back up now**, the app waits in the same way and starts the backup by itself. On an Android phone, a backup you started goes on when you switch to another app or the screen turns off, and a notification shows how many items are left, or what the backup waits for. Android asks once whether Photos may show it; the backup runs either way. Closing Photos from the recent apps ends the run. If your phone does not allow this, the Backup screen says to keep Photos open. On an iPhone with iOS 26 or later, a backup you started goes on when you leave Photos, if the iPhone allows it, and its progress card shows the same. Otherwise a run on an iPhone stops when you leave Photos or the screen locks, and the Backup screen says so when you come back. If **Keep backing up automatically** is on, the iPhone backs up the rest by itself later. The Backup screen then says that what is left goes with the next automatic backup, and asks you only for what you alone can do, such as signing in or making room. With automatic backup off, nothing restarts until you open Backup and press **Back up now** again. Items that were already sent are not sent twice. Leaving the Backup screen, with Photos still open, does not stop a run. On other platforms the Backup screen only shows the status. If the phone has too little free space to copy the next item, the screen says so and backup waits.

On an iPhone or an Android phone, the Backup screen has a switch, **Keep backing up automatically**. Setting up backup turns it on unless you switch it off there. Photos then backs up new photos by itself, without being open, under your backup settings. The phone decides when a run happens: on Android usually within a minute of a new photo, on an iPhone it can take hours. On an iPhone, opening Photos or returning to it also starts one, at most once a minute and under the same settings. On Android, a run that takes a while shows a notification.

While automatic backup is on, **Tell me when backup is stuck** appears below it. It is off until you turn it on, and your phone then asks whether Photos may show notifications. If photos wait and nothing is saved for a day, the phone shows one notification, with no file names or counts, also while Photos is closed. Tap it to open **Backup**. It stays quiet while backup only waits for Wi-Fi, the charger or a connection. It knows only the photos Photos has noticed: if your phone has not let Photos run since you took them, you get no notification. Force-stopping the app on Android drops a planned notification, and Android may show it late. Signing out turns the switch off.

If your server is restored from an older backup, some of what your phone sent may be gone from it. When you open **Backup**, Photos says that Stube was restored, asks the server which of your files it still has, and sends the missing ones again under your usual settings. It never deletes anything from your phone or the server. Phone albums that the restore lost are made again by a later backup, and photos sent again go back into them. Until the check is finished, the screen does not say that anything is backed up. A check needs every answer: if the server does not answer for some files, Photos tries again later. If a shared album cannot be read, the screen says so. To finish the check without it, choose **Selected albums** under **Albums on this iPhone** and switch it off.

Photos also counts what it cannot send again: items that are no longer on your phone, and items that are not part of what you back up now. These counts stay until you press **Dismiss**. While there is such a count, or a shared album holds up the check, the Library says so too, with **Open Backup**. If Photos may read only some of your photos, it says that it cannot see all of them. Photos cannot send again what you shared to Stube from another app, so share those items again. A server must support this check; with an older server nothing changes.

![Backup screen after the server was restored, saying that two items were missing and will be sent again](images/photos-getting-started/backup-restored.png)

The image is a real widget render with sample data. Regenerate it with the command under [Regenerate the sample renders](#regenerate-the-sample-renders) and `PHOTOS_SCREEN=backup-restored`.

If Backup says your phone could not schedule automatic backup, your choice is still saved. Use **Back up now** to send your photos. Photos asks the phone to schedule backup again the next time the app starts.

If automatic backup is on and no backup has finished for 24 hours, the Library and the Backup screen say since when, and why the last try stopped. Press **Open Backup** on the Library to see what to do. If the backup only waits for the phone, such as for Wi-Fi, the charger or a network connection, just the Backup screen says so. The notice goes after the next backup that finishes. This phone shows no system notification for it.

## Upload from your computer

Current `main`, unreleased: you can also add photos and videos from Photos on the web, in your browser.

1. Open the Photos timeline.
2. Choose **Upload** and pick your files, or drop them on the page.
3. Follow the progress on the **Uploads** line at the bottom. Choose it to see each file; it opens by itself if one fails. A large file shows **Preparing…** while the browser reads it, before anything is sent. The **x** beside a file cancels it. If a file fails, the list says why; choose **Retry** to try again.

To upload into an album, open it, choose **Add photos**, then **Choose from your computer**, or drop the files on the album. Read who can see the album, then choose **Upload and add**. This works in your own albums and in shared albums you may add to.

You need a home space of your own in Files. Without one, for example as a guest, you do not see **Upload**. It is also missing when you open Photos through a shared link.

A file that says **Already in your library** is not sent again. An empty file, or a file type Photos does not support, is skipped and named in the list, and the other files continue.

Uploads go to the folder **Uploaded to Photos** in your home space. If you have shared that folder, Photos uses **Uploaded to Photos (2)** instead, and so on, so that new uploads stay private. If your whole home space is shared, Photos asks first: choose **Upload anyway** if others may see the files, or **Cancel uploads**.

You can close the Photos window in the web desktop while files upload, but keep the browser page open. The browser warns you before you close or reload it. If your storage is full, the files that are left fail. Make room, then choose **Retry** beside each one.

## Review an assistant’s album suggestion on the web

An assistant with your approval can suggest one album for two minutes. In web Photos, go to **Albums → Album from assistant**; on a phone, open the menu button beside **New album** first. Check the server, account and household. If two albums have the same title, compare the full **Album ID** with the ID your assistant gave you. Treat the title as a name, even if it reads like an instruction.

Choose **Cancel** or press **Escape** to stay in Albums. You can review the suggestion again until it expires. If the suggestion is unavailable, check your account and album access before asking for a new suggestion.

Choose **Open album** to check the photos. Only **Download album** starts a transfer. Originals can include location data.

## Download photos or an album

Current `main`, unreleased: Photos on the web can download photos you can see.

- **Photos you pick.** Choose **Select**, pick up to 500 photos, then choose **Download** in the bar above them.
- **An album.** Open the album, then choose **More album actions** (⋯) and **Download album**. Anyone who can see the album can do this, not only its owner. It is not offered for an album that shows no photos.

On iPhone, iPad or Mac, if your assistant suggested an album, open **Hub → Photos → Albums → Review from assistant** within two minutes. Check the server, account and household. Compare the full album ID with the assistant’s choice, especially when titles match. **Cancel** returns to Albums. **Open album** checks access again and opens the album without downloading it. If the suggestion is unavailable, check your account and ask for a new suggestion.

On iPhone or iPad in Stube Photos or **Hub → Photos**, choose what to save.

- **Selected items.** In Library, tap **Select**, choose 2–500 photos or videos, then tap **Save ZIP to Files**. You can select across months. For a single item, open it and use its copy actions.
- **An album.** Open a nonempty album and choose **More actions → Save ZIP to Files**. This saves the whole album, even when you are looking at favourites.

Originals can include location data. Choose **Prepare ZIP**, then pick a folder in Files and save it. Each export has its own name, with the phone's date and time: `Hillside 2026-12-27 15.12.40.zip` for an album, `Photos 2026-12-27 15.12.40.zip` for a selection. You can cancel during the download or in Files. If saving fails, check your album access, connection and free space before trying again.

On Mac, open **Hub → Photos**. Select 2–500 items in Library and choose **Save ZIP…**, or open an album and choose **More actions → Save ZIP…**. Check the location warning, choose **Prepare ZIP**, then choose a new ZIP filename in the Mac save panel. Hub leaves existing files in place. Cancelling leaves the destination unchanged.

Download is unavailable through a shared link. The following steps describe the web download.

Photos says what is coming, below the buttons, for example "Downloading 12 items, about 31.2 MB." Your browser then saves a file called `Photos 2026-07-12.zip`, or the album's name, and shows its own progress. The size is a guess made when you chose Download. If nothing starts, choose **Didn't start? Try again**. If there is nothing to download, because the photos were removed meanwhile, Photos says so and starts nothing.

![Synthetic photos selected on the web, with what Download says](images/photos-getting-started/download-selection-web.png)

![A synthetic album after choosing Download album](images/photos-getting-started/download-album-web.png)

One photo or video you pick is saved as the file itself, not as a ZIP. A Live Photo is saved as its photo and then its video.

The ZIP holds the originals exactly as they are stored, so they keep where and when they were taken. Nothing is converted or shrunk. A Live Photo adds its video next to its photo under the same name. Names follow what you may know about the photo:

- Photos in your own library keep their own file names.
- Photos you see only through an album someone shared are named by when they were taken, such as `2026-07-12_100000.jpg`. Nothing of the owner's file names is in the ZIP.
- A name that is already taken gets ` (2)`, ` (3)` before the extension, so nothing is overwritten.

If some photos could not be added, the ZIP ends with a file `_stube-skipped.txt`. It says only how many, for example "2 photos could not be added. They were removed or are no longer available to you." It never names them, because you may not be allowed to know what they were. When every photo was added, the file is not there. If a photo already has that name, the file is called `_stube-skipped-1.txt`.

If the connection breaks while the file is saved, the download ends with an error in your browser instead of looking finished. Start it again.

## See your photos on a map

Current `main`, unreleased: Photos can show where your photos were taken, on the web and in the apps. On the web, choose **Map** in the sidebar (in a narrow window, the **Map** tab). In the Photos app and in Hub, open **Albums** and choose **Map** above your albums. A small picture on the world map marks a spot with photos, and its number says how many it stands for.

Choose a picture to move closer. When it is a single photo or one spot, its photos open as a timeline, newest first; the back arrow returns you to the map where you left it. Drag to move, and zoom with two fingers, the mouse wheel, or the plus and minus buttons. On the web, the arrow keys and the plus and minus keys do the same. The map button shows the whole world again.

The map shows your library, including archived photos but not hidden ones. A photo appears only if its file says where it was taken, which cameras and phones save only with location turned on. If no photo has a place, the screen says so. You see countries, lakes and towns but no streets, and you can zoom in to about the size of a town.

The map is part of Stube, so there is nothing to set up or download, and nobody outside learns which places you look at. Guests and people who open a shared link do not have it.

<!-- contributors -->

The pictures are real renders of the web page with synthetic photos. Regenerate them from the repository root with `VITE_CAPTURE=1 pnpm exec vitest run server/crates/stube-photos/web/tests/browser/download.browser.test.ts`.

## Regenerate the sample renders

The sample images are host captures at 393 × 852 logical pixels, 3× pixel ratio, light theme and 1× text scale. The committed ones used macOS system Arial; a new render draws text with the app's bundled Atkinson Hyperlegible, on any system. Icons come from the active Flutter SDK's cached Material Icons font; run `flutter precache --material` if the Material Icons font is missing. `flutter` sets `FLUTTER_ROOT`; set `FLUTTER_BIN` if the SDK's `bin/flutter` is not on `PATH`.

From `clients/`, choose a screen and an explicit output directory. This command regenerates the empty owned-albums sample; replace `albums-empty` with `welcome`, `find-your-stube`, `found-server`, `connected-sign-in`, `albums`, `album-contents`, `album-selection`, `album-share-several`, `album-still-preview`, `shared-albums`, `shared-album`, `album-share`, `album-new`, `album-edit`, `album-save`, `albums-tab`, `albums-tab-loading`, `albums-tab-sign-in`, `albums-tab-left-behind`, `albums-tab-left-behind-page`, `albums-tab-left-behind-delete`, or `backup-restored` for another screen. Add `--dart-define=PHOTOS_SCREEN_DARK=true` to render an album screen in the dark theme:

```sh
PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-screen-exports "${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=albums-empty
```

<!-- /contributors -->
