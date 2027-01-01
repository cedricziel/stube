---
description: Browse by date, play videos and send copies.
slug: photo-library
---

# Browse your photos online with the Photos Library

The Library tab in the Stube Photos app shows the photos your server lets you see, whether or not they belong to an album. The app reads your photos from your server each time you look. When it can't reach the server, the Photos app shows the photos you have already looked at.

All sample content in this guide is synthetic. The pictures are generated colour blocks, the account is a made-up one at `https://home.example.org`, and no real household data, place or person appears in it.

## What the Library keeps and asks for

- It reads the server's timeline and thumbnails through your signed-in account.
- It shows server-authorized photos, including photos that are in no album.
- The Photos app keeps the month lists and thumbnails you have looked at on your phone, in its private storage and outside phone backups, using up to 1 GiB. Signing out deletes them. When a month changes on the server, the app deletes its saved copy the next time it connects.
- Full-size photos, previews, albums and searches are not kept. Hub keeps nothing.
- It never asks for permission to your phone's own photo library, and it never reads that library. It doesn’t back up or import anything itself. On an iPhone, an empty Library links to the Backup screen.

## Browse by month and day

Library is the first tab when you open Photos. The bar at the top says **Library** and keeps your Account avatar at the trailing edge. The newest month is at the top, with its name and, under it, how many photos and videos the month shows, for example **7 items** (**1 item** for a single one). The number counts the photos and videos in that month's grid, including the ones you have not scrolled to yet. If the server refuses a photo's thumbnail, that tile is dropped when it loads and the number goes down, so it can drop as you scroll. It also drops when a photo is removed from the grid. On a short screen the count sits on the same line as the month name instead of under it. Once the month name has scrolled out of view, the bar at the top shows it, under **Library** in the Photos app and beside **Albums** in Hub. The first photo of each day carries a small date in its top left corner, written for your device's language, such as **Jul 5**. For a day from an earlier year than your newest photos, it names the year too. A screen reader reads the full date, such as Sunday, July 5, 2026, as a heading before that day's photos. It says it once for each day.

A tile can carry small white marks. The heart and the motion badge have a dark outline, and a video’s play glyph and length sit on a small dark pill, so each reads on any picture:

- A **heart** at the top right means the server has that photo or video marked as a favourite.
- A **motion photo** has a circular badge at the bottom left. The second photo in the first row shows this badge and a favourite heart. Opening it shows the still image; choose **Play motion** to play its short clip.
- A video shows a play glyph at the bottom right. When the server knows its length, the length sits beside the glyph, for example **1:23**. It is minutes and seconds, or hours, minutes and seconds from one hour, rounded to the nearest second, with 0:01 as the shortest. If the server has no length for the video, or a length of zero, only the play glyph shows. The app never guesses a length, and a photo never shows one.
- The marks are not buttons and do not take keyboard focus. Tapping a tile does what it always did: a photo opens its still preview, and a video plays.
- A larger text setting makes the length larger up to 1.5 times, then the glyph and length shrink to fit the tile. The tile keeps its size.
- A screen reader reads each tile once, as its date, then "motion photo" for a photo with a paired clip or "video" and the length in words (such as 1 minute 5 seconds) for a video that has one, then "favourite" for a favourite. The heart and the length are not read separately.

In Photos and Hub, pinch two fingers together on the Library to fit more photos in each row. Spread them apart for larger thumbnails. Each gesture moves one step between three, five and seven columns. Narrow windows also offer two columns. On small tiles, tap the circular arrow to retry a failed thumbnail.

With a photo focused in the grid, press **−** for smaller thumbnails or **+** for larger ones. The number pad works too. With a screen reader, adjust **Photos per row**. Increasing the count fits more photos across the screen.

Resizing into another width range restores the default column count for that width. The grid fits five across at 600 dp and seven at 840 dp, measured after subtracting the width of any navigation rail. If you resize partway through a day, the first photo in the top row stays in that row where space allows. If a month heading is at the top, it stays in place. Near the end of the month, the grid stops at the last row.

On a 390 dp wide screen the grid has three square columns, edge to edge, with 2 dp gaps:

![The Library on a 390 dp wide screen, with the Set up backup pill, the All, Photos, Videos and Favourites chips, Select beside July 2026 and three columns of synthetic photos in one month, a small date chip on the first photo of each day, a motion badge on the second photo, hearts on two photos, a video showing its length 1:23, the Go to month button beside the Account avatar, and the Library and Albums tabs](images/photos-online-library/library.png)

On a 320 dp wide, short screen the grid has two columns. Scroll to bring the last row fully into view above the navigation bar, and Library, Albums and the Account avatar stay within reach:

![The Library on a 320 dp wide, short screen, with filter chips that scroll sideways, Select beside the item count and two columns of synthetic photos above the navigation bar, with a date chip on the first photo and a heart and motion badge on the top right photo](images/photos-online-library/library-320-short.png)

## Show only photos, videos or favourites

The chips under the **Library** title choose what you see: **All**, **Photos**, **Videos** or **Favourites**. On a narrow screen or with large text, swipe the row sideways. Your choice stays while you move between tabs, and the app starts on **All** the next time. A filter with no matches says so, for example **No videos yet**. **Photos**, **Videos** and **Favourites** need the server; only **All** shows saved items offline. You can't change the filter while you select.

## Find a month

All months are one list: scroll down for older photos and back up for newer ones. A month that has not loaded yet holds its place with empty tiles. If a month cannot be read, its heading says why and the other months show as usual; **Retry** appears where trying again can help. In the Photos app, tap the **Library** tab to jump to the newest photo; while you are selecting photos, the tab leaves your place alone. The Library keeps only the months near you in memory, but every month stays reachable.

To get far quickly, scroll a little: a handle appears at the edge of the list and stays for about two seconds. Drag it. A label beside it names the month and year you are passing, and photos load once you pause or let go. A short list, under two screens, has no handle.

**Go to month** (the calendar button in the top bar; in Hub, beside **Albums**) does the same without dragging. Choose a year and then a month. Only months with photos are offered. The list shows that month from its first photo and moves focus to its name, which a screen reader reads.

With a keyboard, put focus in the list, for example on a photo. **Page Up** and **Page Down** move by one screen, **Home** goes to the newest photo and **End** to the oldest. **Go to month** is reachable with Tab.

## Open one photo

Tap a photo to open a still preview, or a video to play it (see [Play a video](#play-a-video)). To select several photos and videos, return to the Library grid and tap **Select**. The viewer loads screen-sized previews, and the original only when you zoom in past 2x. You can step from one month into the next.

![The still preview on a 390 dp wide screen: a synthetic colour block, the Back to Library and Photo info buttons, Previous photo and Next photo with the label Photo 3 of 7 between them. A real-widget render with synthetic data.](images/photos-online-library/still-viewer.png)

- **Previous photo** and **Next photo** at the bottom step through your photos in the order of the list, on into the newer or older month. Videos and months without photos are passed over. At the newest and oldest photo, the button that has nowhere to go is not shown.
- If the next month has to be fetched, the app says it is loading it. If that fails, for example without a connection, you stay on your photo and the app says why. Press the button again to retry; if the server asked to wait, wait first.
- The label between them says where you are in the month, for example **Photo 3 of 7**.
- Swipe left for the next photo and right for the previous one. A swipe moves only while the photo is not zoomed.
- Pinch or double-tap to zoom. A double-tap goes to 2x and a pinch up to 5x. Past 2x the app downloads the original once to show full detail, which uses more data; if that isn't possible, it says so and keeps the preview. Drag to pan while zoomed. Resizing the window keeps the same part of the photo in view. Double-tap again to go back to 1x.
- With a keyboard, focus the photo and press Enter or Space to zoom to 2x. Press either key again to reset. Press **+** or **−** to zoom in steps. With the photo focused at normal zoom, use Left and Right for the previous or next photo, or press **Home** or **End** to jump to the first or last photo of the month. When zoomed in, use all four arrow keys to pan. With a screen reader, activate the photo to toggle zoom.
- **Reset zoom** appears beside Next only while the photo is zoomed, and goes away at 1x. At 1x there is no Reset.

On a 320 dp wide, short screen the controls keep the same size and stay inside the screen:

![The still preview on a 320 dp wide, short screen with Photo info, Previous photo, Photo 3 of 7 and Next photo. A real-widget render with synthetic data.](images/photos-online-library/still-viewer-320-short.png)

In a wide window, such as an iPad in landscape, the photo opens beside the grid instead of over it. Tap another photo in the grid to show it there. The grid scrolls along as you step through the month. Choose **Close photo** (✕) to give the grid the full width again. If you make the window narrower, the photo moves to a page of its own and keeps its zoom.

![The Library on a 1194 dp wide iPad screen: the July 2026 grid with three columns and date chips on the left, and the third photo beside it with Close photo, Photo info, Previous photo and Next photo. A real-widget render with synthetic data.](images/photos-online-library/still-viewer-wide.png)

To check when a photo was taken, open it in the Library and tap **Photo info** (ⓘ). It shows the date and local time at capture, then the place, the camera, and the file name with its dimensions and size. A row with nothing to show is left out. The server finds the place from the photo's coordinates, offline: no coordinate leaves it. Place names come from [GeoNames](https://www.geonames.org/) (CC BY 4.0, see the [third-party notices](third-party-notices.md)). On a phone the info opens as a sheet over the photo: swipe it down, tap the photo above it, or choose **Close photo info** (✕). On a wider screen it opens as a page, and **Back** returns to the same photo. Opening the panel doesn’t download the original.

![Photo info on a 390 dp wide screen, in a sheet over the lower part of the photo: the date and time, the place, the camera, and the file name with its dimensions and size. A real-widget render with synthetic data.](images/photos-online-library/still-viewer-info.png)

### See who is in a photo

If your household lets Stube recognise people, a photo with faces has a round button with a face over its upper corner. Tap **Show faces** to frame each face with the name below it, or with a question mark if nobody gave it a name. With a mouse, point at a face instead. **Photo info** lists the same people under **In this photo**.

Tap a face to open that person's photos, to name them, or to say that it is **Somebody else**. A name for somebody new to you goes to all photos that Stube found of them. Any other answer changes only this face. If somebody already has the name you type, Stube offers that person first, so you don't get two of them. Stube asks before it makes one person of two, because that cannot be undone. Everyone in the household who sees the photo sees the name. Guests and people with a link see no faces.

To leave the preview, use **Back to Library**, your system Back, or Escape on a keyboard. All three return you to the Library tile you were on:

- If you stayed on the same photo, keyboard focus returns to the tile you opened. You keep the same scroll position unless resizing the window put the tile out of view. In that case the Library scrolls just enough to show it.
- If you moved, you come back to the last photo you viewed, even in another month. The Library keeps the grid where it is when that photo is already fully on screen. Otherwise it scrolls just far enough to bring it into view. Keyboard focus lands on that tile.

If the photo you are looking at is no longer available to you, or your session or account changes, the preview closes by itself. The Library then puts keyboard focus on a safe place, the month heading or the Library itself, and does not go back to that photo's tile.

### Send a copy

Choose **Send copy** in the top bar. The app requests the copy only after you confirm, and nothing is sent until you choose an app or a person in your phone’s share sheet.

- **Original** is selected each time. It sends the file unchanged by default, including metadata such as where and when the photo was taken.
- **Preview** sends a screen-sized copy that may also include metadata. For a supported JPEG without metadata, choose **Original** and turn on **Remove metadata**.

Tap **Choose where to send** to fetch the selected copy and open the share sheet. **Cancel** stops preparation. If the preview is unavailable, the app sends nothing and never switches to the original.

- The app makes no link and sends nothing to anyone itself. What happens next is up to the app or person you pick in the share sheet.
- If the original is not available to you, or the download fails, nothing is shared and the app says so. It never sends the smaller preview instead.
- The app does not claim a copy was sent. On some phones the share sheet does not report whether you picked a destination, and then the app says nothing. It only says something when no copy could be prepared.
- The copy lives in a temporary file that the app deletes when the share sheet closes, when you cancel or leave the photo, when your account changes, or when the download or the file write fails. Cancelling does not wait for a download that has stopped responding. Android's share sheet keeps its own cached copy until the next share; before the next send the app removes its own copies that are older than an hour, named like `Photo.jpg`, and leaves every other file in that cache alone. It never follows a shortcut (symbolic link) out of its own folders.
- The file is named `Photo` with an ending that matches the photo's type, not its original file name.

### Send a copy without metadata (JPEG only)

In the question before **Choose where to send**, the switch **Remove metadata (JPEG only)** is off. Off, the original goes out exactly as it is. On, the app sends a rewritten copy of the photo instead.

- **Removed:** where and when the photo was taken, who took it, the camera and its settings, and any caption or rating.
- **Kept:** the picture itself, unchanged (it is not recompressed or resized), and its orientation, so it is not turned. A standard colour profile is kept when the photo has one.
- **Not hidden:** anything you can see in the picture, such as places, signs or people. The copy also keeps the pattern that the camera's sensor leaves in the image.
- **Supported JPEG photos only.** For a photo of any other type, such as HEIC (the default format on many iPhones), nothing is sent and the app says so. The same goes for a JPEG the app cannot rewrite with certainty. Many recent phone photos are in that group: they carry extra pictures or data after the image, such as a motion clip, a depth map or an HDR gain map, or a colour profile the app does not know. The app would have to copy that data unread, so it refuses instead. It never sends the original in its place; you can turn the switch off and send the original yourself.
- **Colour profiles.** The app keeps a colour profile only when it is exactly one of a short list of standard sRGB, Display P3 and Adobe RGB profiles that were read tag by tag and hold no personal or device data. A profile's optional ID field is dropped, which does not change the colours. Any other profile means the photo is refused.
- The app checks the rewritten file and deletes the downloaded original before the share sheet opens. The choice is not remembered: the switch is off every time.
- **Save to phone**, backup and import are not affected.

### Save to your phone

**Save to phone**, next to Send copy, adds the original file of the photo to the Photos library on your phone. The app names the button after what you hold: **Save to iPhone**, **Save to iPad**, **Save to phone** or **Save to tablet**. It asks first, saying that the original can include where and when the photo was taken. The same button in that question fetches the original, unchanged and with its metadata, and adds it; nothing is sent to anyone and no link is made.

- On iOS the first save asks for permission to add photos. The app only adds: it never reads your library for this. If you said no, the app says so and saves nothing; you can allow it later in Settings.
- Android needs no permission to add a photo.
- A photo with motion (a Live Photo) is saved with its motion, and the question says so. On an iPhone it arrives as a Live Photo. Where the phone keeps no Live Photos, such as Android, the photo goes to Pictures and its motion clip to Movies as a video. If you may not get the clip (for example in a shared album) or it is gone, the photo is saved alone and the app says it was saved without its motion; the same if the phone stores the photo but not the clip. If the clip fails to download for a passing reason, such as a lost connection, nothing is saved and you can try again.
- The app does not read your library, so it cannot tell if the photo is already on your phone. It remembers only what it saved in this run, for the account you are signed in with, and then asks again with **Save again**, which adds another copy.
- If your phone has no room, or cannot store this kind of photo, the app says so and saves nothing. It never saves the smaller preview instead.
- **Cancel**, leaving the photo or changing the account stops the save and deletes its temporary file, until the app hands the photo to your phone. From then on the bar says it is saving, **Cancel** and a second save are not offered, and the app waits for your phone to answer. The phone stores the whole photo or nothing, so a full disk never leaves half a photo in your library.
- If your phone does not say whether the photo was saved, the app says so and asks you to check your library; it never claims that nothing was saved in that case.

The viewer supports still photos only. Going back drops the preview and keeps the months already loaded on screen.

## Play a video

Tap a video in the Library, in an album you own or in Search to play it. Use **Play** and **Pause**, and drag the slider to jump to another moment. The app streams the original from your server as you watch and keeps no copy, so playback needs a connection and uses data. Switching to another app pauses the video, and it continues when you return.

If playback stops, choose **Retry** to continue where it stopped. Some phones can't play every video format; open those videos in Photos in your browser. If you opened the video from Search, it closes when you leave the app and come back, because Search asks your server again.

## Albums and your account

In Library and albums, a circular badge marks a motion photo. Open it and choose **Play motion** to play its short clip. In the album grid, a heart marks favourites and videos show their length when available. Screen readers announce the item’s position and capture time. Choose **Show favourites only** (the heart beside Refresh) to filter loaded items. **Load more album contents** keeps the filter on. Choose **Show all items** to clear it. Tap a photo. Swipe left for the next photo or right for the previous one. Double-tap a detail to magnify it in place, or choose **Zoom in** to magnify the center. Both use the loaded preview at 2× without downloading the original. Drag to pan, or use the arrow keys while **Reset zoom** has focus. Double-tap again or choose **Reset zoom** to resume browsing. The **Taken** time uses the local clock where the photo was taken. The counter shows your position among loaded photos. It leaves out videos and unavailable photos. Use **Previous photo** or **Next photo** to move through the album. The left and right arrow keys work immediately after you tap a photo. Press **Home** or **End** to jump to the first or last loaded photo that matches the filter. At the last loaded photo, choose **Load more album contents** to fetch another page without closing the photo. Swipe left when the next photo is available.

In **Albums** or **Add to album**, type part of a name or description in **Find an album** to narrow the list on your device. **Albums** shows the field once 12 albums are loaded or more pages remain. With a keyboard, press **Ctrl+F** or **Command+F** to jump to the filter and select its text. In **Albums**, press Enter or tap **Go** to open the only loaded match. Back keeps the filter. In **Add to album**, choose **Add** to confirm. If the album is missing, choose **Load more albums** to check the next page with the same filter. Use **Clear search** or press **Escape** in the field or on an album action to see all loaded albums again. If you were on an album or its **Add** button, focus stays there. When adding a single photo, press **Escape** again to return to the photo.

If you’ve loaded every page and nothing matches, **New album** fills in the name you typed. You can edit it before confirming or tap **Cancel** to return to the filtered list.

To make an album before choosing photos, go to **Albums → New album**, enter a name and tap **Create**. If the connection drops, keep the same name and tap **Retry** to avoid creating a duplicate.

When creating or renaming an album, type the name and press **Done** on the keyboard to submit it. Press **Escape** before submitting to return to the list or photo picker without saving. When the editor closes, focus returns to **New album** or to the same album in the list, if it’s still there. If you move focus while the list refreshes, it stays where you moved it.

To delete an album you own, open it, choose **Edit album** (the pencil in the top bar, or under **More actions** on a narrow screen), then **Delete album**. Check the name and choose **Delete**. You can’t undo this, but the photos stay in your library. Choose **Cancel** or press **Escape** to keep the album.

Open a photo in the library and choose **Add to album**. Tap **Add** beside an album you own. If the photo already belongs to that album, you’ll see **Already in** followed by its name. Use **Back** to return to the photo.

To start an album with that photo, choose **New album**, enter a name and tap **Create and add**. If the connection drops, keep the same name and tap **Retry** in the open editor. Once the app confirms it created the album, **Retry** only adds the photo. Tap **Done** to return to the album list.

To add several photos and videos, tap **Select** beside a month, tap each one, in that month or any other, then choose **Add to album**. Tap **Add** beside an album you own or choose **New album**. **Back** lets you change the selection. You can select up to 500 photos and videos at once; at 500 the count says it is the limit, and tapping one more says so too. Photos already in the album count toward the total. If any are unavailable, the picker tells you how many.

Your selection stays when the Library refreshes, for example after you switch to another app and back. **Add to album** is available again once the selected months have loaded, and photos that are gone leave the selection. If a month cannot be loaded, the reason appears beside the button with **Retry**. Losing access or switching accounts ends the selection.

To take a photo or video out of an album you own, open it from **Albums**, choose **Remove from album** (on a video, under **More actions**), check the album name and tap **Remove**. A motion photo’s paired clip leaves the album too. All of them stay in your library.

**Albums** shows each album as its cover, two to a row on a phone and three on a wider screen, with its name and item count underneath. To rename an album you own, open it and choose **Edit album**: the pencil in the top bar, or under **More actions** on a narrow screen. Saving returns you to the updated list. Enter a name of up to 200 characters and choose **Save**. If someone changed the album while you were editing, Photos shows its latest name. Review it before trying again.

Albums is the second tab. Its bar shows **Albums**. Your account avatar sits at the top right of the Library and Albums screens. Tap it to open **Settings**, where you can also switch accounts.

When you switch accounts, the Library clears the previous account's photos before it loads the new account's.

## Keep the Library up to date

The Library asks the server again when you open it, when you come back to it from Albums, when the app returns to the foreground, and when you pull down to refresh at the newest photo. A refresh replaces what you see with what the server says now, so photos removed on the server disappear. If you were further down the list, you stay at the same place.

## Empty is not the same as broken

An empty Library says **No photos yet**. On an iPhone or an Android phone it also offers **Back up your photos**, which opens the Backup screen. The Library asks the server again when you come back:

![The empty Library with the message No photos yet and a Back up your photos button](images/photos-online-library/library-empty.png)

A problem the app can recover from says what went wrong and offers **Retry**:

![The Library after a server outage, with the message Photos is unavailable and a Retry button](images/photos-online-library/library-error.png)

Retry repeats only the request that failed. The photos already on screen stay where they are, and a server's Retry-After time is respected.

## Other states

| What you see | What it means | What you can do |
| --- | --- | --- |
| Photos is turned off | Photos is off for this household. | Nothing to retry. Ask whoever runs the server. |
| No access to Photos | The server denied your account the library. The Library clears its photos. | No Retry is shown. Ask a household admin for access. |
| Library too large | The library has more photos than the app can show. | No Retry is shown. |
| Sign in again | Your session on this server expired. | Tap **Sign in again** and sign in as the same account. Your other accounts and Albums stay signed in. |

If one photo cannot be shown, the rest of the Library is not affected. A photo the server no longer lets you see, or that is denied to you, is dropped from the grid and not asked for again. If a thumbnail is not ready yet, its tile stays and shows **Retry**. If you scroll faster than your server allows, some tiles stay blank for a few seconds and then load by themselves. The Library skips photos you have already scrolled past.

### Without a connection

When the Photos app can't reach your server, it shows **Offline, showing saved items** above the Library, with the months you have opened before. If the server doesn't answer at all, this can take about 10 seconds. Opening a photo at full size, albums and Search need the connection. Tap **Retry** when you are back online.

<!-- contributors -->

## Reproduce the captures

The images above come from the real Photos screens, rendered with fake storage and generated pictures. From the `clients/` directory:

```sh
for screen in library library-320-short still-viewer still-viewer-320-short still-viewer-wide still-viewer-info library-empty library-error; do
  PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-library-captures \
  "${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=$screen
done
```

To review the Evening theme, add `--dart-define=PHOTOS_LIBRARY_EVENING=true` to the Flutter command and use a separate output directory.

The loop writes one PNG per screen into `/tmp/photos-library-captures`. A render draws text with the app's bundled Atkinson Hyperlegible, on any system. Some committed images of the open photo are older and used Arial, so text widths and weights differ from them. The two grid renders show the Select button beside the month heading.

`apps/photos/test/photos_library_capture_test.dart` renders the same screens in every normal test run. It checks the Library title beside the Account avatar, the month count and date chips, the hearts, motion badge and video length, the three-column and two-column layouts, the reachable navigation, the empty and error states, the still preview's controls at 390 dp and at 320 dp short, the photo beside the grid at 1194 dp, that no control is inactive, that every id and string is synthetic, and that no permission or plugin call is made.

<!-- /contributors -->
