---
description: Members, files, music and photos in the Stube Hub app.
slug: hub
---

# Your apps in Hub

Stube Hub shows the apps your household has turned on. **Files**, [Notes](notes.md), **Photos**, **Calendar**, **Music**, [Contacts](household-contacts.md#find-a-contact), [Tasks](household-tasks.md#use-tasks-in-stube-hub) and [Workflows](workflows.md) open inside Hub. Other apps may open in your browser. To change households, go to **Settings → Household** and choose one. If you belong to three or more households, type part of a name in **Filter households** to narrow the list. Tap a name to switch. Clearing the field or pressing Escape shows the full list again. If you belong to one household, Settings shows its name without a chooser.

To check who belongs to the selected household, open **Settings → Household members**. You can see names, usernames and household roles. Household owners and admins manage that household. Server administration is a separate permission. Choose **Reload** to check for changes. On the web, open **Settings → Households** and choose **Members of** followed by the current household name.

To remove someone, find them under **Household members**, tap **Remove**, check the name and household, and tap **Remove member**. They lose access to the household at once, and their app passwords and access tokens for it are deleted. If they join again, they set up calendar and contacts on their devices again and make new access tokens. Their own files and photos stay on the server, where other members cannot open them, and what they shared with others stays shared. Nobody can read their private calendar, contacts and task list, and any others that only they can see. All of these are deleted after 30 days, unless they join again before then. Household owners can remove anyone else; household admins can remove members and guests. If Hub loses the response, choose **Retry removal**: Hub checks the list before it asks again.

To leave a household yourself, open **Household members**, tap **Leave household** and confirm. The same applies to your app passwords, access tokens, files and shares, your private calendar, contacts and task list, and any others that only you can see. To keep your events and contacts, [save a copy](calendar/README.md#what-happens-when-someone-leaves) first. Hub signs you out, so sign in again to use another household; if this was your only one, you need a new invitation first. The only owner of a household cannot leave it: first make someone else an owner in web **Admin → Members**.

To sign a member out without removing them, for example after a lost phone, find them under **Household members** and tap **Sign out of all devices**. Check the name and household, and tap **Sign out**. Their browsers, apps and connected devices such as phone backup lose access to this household until they sign in again. They stay a member, nothing is deleted, and other households are not affected. App passwords and access tokens keep working unless you tick **Also revoke app passwords and access tokens**. Household owners can sign out anyone else; household admins can sign out members and guests.

If you signed in more than 10 minutes ago, your browser opens and asks you to sign in again. Use your own account. Hub uses this sign-in for this one action and then ends it, so your own sign-in and running uploads stay as they are. Hub signs nobody out if you close the browser, decline the request, sign in as someone else or change the household. If Hub cannot end this extra sign-in, for example without a connection, it tries again when you sign out and each time the app starts. If Hub loses the response, it says that the person may still be signed in: choose **Retry sign-out**. Hub remembers this until the server confirms a sign-out or you leave the page. You may have to sign in again. To sign out your own devices, use **Settings → Sessions and devices** on the web.

An assistant you approve for **List household members (includes email addresses if you manage members)** can also show the current roster. If you manage members, the assistant can see their email addresses.

If you own or administer the household, choose **Invite a member**. Check the household name and choose **Create invitation**. Tap the share icon and choose the recipient privately. Anyone with the link can join once as a member within seven days. **Done** hides the link and leaves it valid. If Hub loses the response, choose **Retry invitation** to recover the same link.

**Pending invitations**, on the same page, lists invitations that can still be accepted, with their role, expiry and uses. It never shows their links again. If a link went to the wrong person, tap **Revoke** and then **Revoke invitation**. If Hub reports that the invitation is no longer pending, check the member list, because someone may have joined with it. If Hub loses the response, choose **Retry revoke**.

If someone just added you to a household, tap **Refresh households** beside your household name in Settings. You stay in your current household until you choose another one.

If a switch fails, you stay in your current household. Tap **Try again** to retry a temporary failure. If your membership ended, Hub removes that household from the list and stops offering a retry.

**Open in browser** uses your browser’s own sign-in, which Hub does not share. The browser can be signed in to a different household than Hub. If you belong to several households, check the active household in the browser before you upload or change anything.

The screens below are synthetic real-widget renders of the Hub UI. They use a fake account at `https://home.example.org` and synthetic modules, not a screenshot of a person's device or account.

## Connect another app to the same server

In **Settings**, tap **Share server address** beside the address under your name and choose a messaging app. To set up Stube Photos on the same device, tap **Copy server address** instead and paste it into the server field in Photos. The address contains no sign-in details. Each person still needs to sign in.

## Return to a saved server

On the sign-in screen, tap **Use a different address** and then **Saved servers**. If you have three or more saved servers, type part of the address in **Filter servers** to narrow the list. Choose an address to fill the field. You can edit it before tapping **Connect**. To use the address in another app, tap the copy icon beside it. Hub keeps whatever you typed in the field. Neither action contacts the server.

## What search finds

The launcher on the web (**Ctrl+K** or **Command+K**) and **Search household** in Hub ask the same search. Each result says which app it belongs to and opens there.

| Kind | Found by |
| --- | --- |
| Files and folders | Name. For text files, PDFs and office documents also the words inside, see [Find a document by the words inside it](files-search.md) |
| Notes | Name and text. A note is a file that ends in `.md` or `.markdown` |
| Photos and albums | Name, description, month, place and camera of a photo; title and description of an album |
| Music | Name of a track, album or artist; also the genre and year |
| Tasks and chores | Title of a list, a task or a chore |
| Contacts | Name, nickname, company, job title, phone number, email or postal address, and note. See [Find a contact](household-contacts.md) |
| Events | Title, place and notes, see [Find an event](calendar/README.md#find-an-event) |

You find only what you can open yourself. When another person makes a contact, event, file or album private again, your next search leaves it out.

On the web, events appear in search only after you have opened **Calendar** once and chosen **Allow access**.

## Find everything about a person

1. In Hub, tap **Search** on **Home**. On the web, press **Ctrl+K** or **Command+K**.
2. Enter a name, such as `Robin`. In Hub, then tap the magnifying glass.
3. Read the line under each result. It names the app and, for a contact or an event, who can see it.
4. Choose a result to open it in its app.

<img src="images/general-modules/search.png" alt="Search household for robin with a contact marked Household, an event marked Private with its day, a letter and a photo album (real widgets, synthetic data)" width="393">

An event shows its next day and its calendar. Choose it to see it on that day in Calendar.

## Find a phone number in Hub

1. On **Home**, tap **Search**. In an app, tap the magnifier at the top. It is also under **Settings → Search household**.
2. Enter a name, a company or a word from the note, such as `dentist`, and tap the magnifying glass.
3. Check the line under the name. It says **Private** when only you can see the contact, and **Household** when the others can see it too.
4. Tap the contact to open it in Contacts.

If you find no contacts or events, open **Contacts** or **Calendar** once. If it says **Sign in again**, do that and repeat the search. Results of an app that is turned off for your household do not appear.

## Find a trip in Files and Photos

In Hub, go to **Settings → Search household**. Enter a trip name and tap the magnifying glass. Choose a file to read it in Files, a photo or album to see it in Photos, or a track, album or artist to open it in Music. If some results can't be opened in Hub, Hub says so. Return to **Settings → Search household** to check the same search again. Hub keeps the submitted words until you edit them, switch households or leave the session. Tap **Next results** for another page.

To check sharing on a phone, use a test account with access to a shared itinerary and photo that match the same word. Open both, then have the owner withdraw each share in turn. Search again after each change. Only the remaining shared item should appear, then neither. If the connection fails, use **Retry**.

## Use Files in Hub

Files keeps every earlier save of a Markdown note (`.md` or `.markdown`), with no limit on their number or age. For any other file in your Home, it keeps one previous distinct save, and the next change replaces it. Earlier saves count toward storage, and each version of a note counts toward the storage of the person whose save replaced it. When storage is full, Files refuses the change and drops nothing. Copies start without history. Permanently deleting a file removes its history, so keep a separate backup too.

To recover a note, press and hold it, or right-click it with a mouse, then choose **Details**. **Versions** lists when each one was saved, who saved it and its size. Tap **Show** beside a version to read it, then **Restore** to bring it back. The contents you replace stay in the list. In your Home, only you see a note's versions, even if you share the note. In a shared folder, people who can edit the note can see and restore them, including someone you give edit access later, and people who can only view it cannot. Versions saved while a note was in your Home stay private to you after you move it to a shared folder. Versions saved in a shared folder stay with that shared folder: if you move the note to another one, or into your Home, they are kept but not shown until you move it back.

Some editors save by writing a second file and moving or copying it over the note. The note keeps its versions then, unless more people can edit that file than the note. Other editors rename or delete the note first and then write a new file. Files cannot tell that apart from a new note: the earlier versions stay with the renamed or deleted file, and a deleted file is removed for good when its time in Trash runs out, 30 days unless your household changed it. To check your editor, save a test note twice and open **Versions**.

To recover another file, such as a household budget, press and hold it in **Home**, or right-click it with a mouse, and choose **Details**. Under **Previous save**, check the size and when the contents were replaced. Choose **Restore previous save**. Anyone who can already open the file will see the restored contents. Choose **Cancel** to leave it alone or **Restore** to replace the current contents. Only the Home owner can see this previous save, and moving the file out of Home removes it. After a restore, **Undo restore** brings back the contents you just replaced until someone saves another change.

If someone saved another change while you were deciding, choose **Refresh history** and check the new details.

Open **Trash** in Files on the web or in Hub, select one or more items and choose **Restore** below the list or from the item's menu by right-clicking, pressing the menu key or pressing and holding. On a computer, select several items with Ctrl or Cmd, or a range with Shift; on a phone or tablet, restore one item at a time. Restored items return to their original folder, or to the space's main folder when that folder is gone; a taken name is kept with a number such as `report (1).pdf` instead of overwriting, and the restored item follows the destination folder's existing access. A selected folder and its selected contents return together, and if the folder fails its contents stay in Trash instead of going to the main folder. Files checks the selected items first; the item menu says **Checking…** while it waits, then offers **Restore**, says why it can’t restore the item, or offers **Try again** if that check fails. When you choose **Restore**, the server also checks whether you can add items to the destination folder. If you can’t, Files reports a permission error and the item stays in Trash.

<img src="images/general-modules/trash-restore.png" alt="Trash in Files on a phone with one file selected and Restore below the list." width="390">

Choose the **Files** tab. Hub signs the page in for you, shows "Opening Files…" and then your household's files. Files uses Hub's colors, shows its messages as Hub notices and opens links to other sites in your browser. Opening a file from a folder shows it in Files, and Back returns to that folder. The Back button goes to the folder you came from before it leaves Hub, and switching to another tab keeps your place in Files.

To give someone in your household access, open the folder with nothing selected and tap **Details**. Under **Sharing**, check **Person** and **Access** before tapping **Share**. Choose **Can edit** only if they should be able to change files. To end that grant, tap **Remove access** beside their name. Other grants and copies they already downloaded may remain.

To collect files without sharing the folder, open **Upload → File requests** (**More → File requests** on a phone) in a private folder you can edit and share. Set an expiry and tap **Create upload link**. Copy it before closing. Guests can [send a file](file-requests.md) from signed-out Apple Hub or a browser. To stop submissions, return to **File requests** and tap **Revoke** beside the request. Files already received stay in the folder.

On Android, **Upload files** opens the system document picker. Choose one or several files; Hub passes only the files you chose to Files, asks for no storage permission and cannot see the rest of your phone. Cancelling, or signing out or switching households while the picker is open, uploads nothing. Files cannot ask Hub to open the camera. **Choose photo** in Contacts works the same way, for one picture.

On a Mac, **Upload files** and **Upload folder** open the file window of macOS. Hub passes only what you choose to Files. Links inside a folder are left out. The window shows files of every kind, also where an app wants a picture; the app tells you if it can't use one.

Hub opens Files only for the account and household it is signed in to. If something is wrong, the tab says so and loads nothing:

- **Files couldn't be opened**: choose **Try again**, or **Open in browser**.
- **No access to Files**: your account may not read Files in this household. Check which household you selected in Settings. Hub does not open a browser from this screen.
- **Files wasn't opened**: the phone held a web sign-in for another account or household, an earlier web sign-in could not be removed yet, or the page from before had not closed yet. Nothing was loaded. Choose **Try again**.
- **Sign in again**: your sign-in ended.
- When the server has no Files page Hub can run, or one that needs a newer app, the tab offers **Open in browser** instead.

After you open a folder or a file, the back arrow at the top of Hub returns to the previous view. To go to the parent folder instead, tap **Up a folder** beside the folder name.

To download a file, open it in Files and choose **Download**. Hub asks your phone where to save it, with the phone's own save sheet, and shows "Saved <name>." once the file is written. If you dismiss the sheet, nothing is saved and Hub shows no message. If the file can no longer be read, for example after you switch households, Hub shows "<name> could not be downloaded." and saves nothing. Hub reads the file with your own sign-in and keeps it only in its cache while the sheet is open.

To save a folder, open it with no file selected and choose **Details → Download ZIP**. Your browser saves it and shows the progress in its downloads; if the download cannot start, Files says why. If it stops partway, only your browser’s downloads list shows that. Choose **Download ZIP** again, because an incomplete ZIP may miss files. Pick a private destination outside any synced folders. Extract the ZIP and open the files with your usual apps. See [Take directions offline](offline-directions.md) for a practice run. A ZIP saves a copy without the desktop export’s automatic checksum comparison.

While Files uploads, Hub shows a row above the tab bar with what is uploading and how far it is, whichever tab you are on. The upload keeps running when you switch tabs. Tap the arrow beside the progress bar (**Return to Files**) to go back to the same folder without reloading Files. The row disappears when the upload ends. It also goes when you sign out, switch households, or someone turns Files off, so a row never carries over to another household. A file that your household can no longer see, or that another app would show, is not opened.

![Hub Settings with the Return to Files arrow beside an upload (real widgets, synthetic data)](images/general-modules/upload-progress.png)

### Stop a Mac from another device

You can ask a Mac to stop syncing a folder in your Home without going to it. This works from Files on the web and from Files inside Hub on iPhone, iPad and Mac. Only the Home owner can do it.

A Mac is listed only after you allow this on that Mac: in Hub, go to **Settings → Offline folder → Stop from another device**, then choose **Allow remote stop** ([Keep a folder on your Mac](#keep-a-folder-on-your-mac)). Until then you can stop the folder only on that Mac.

1. Open the folder's **Details**. For Home itself, open **Home**, then **More**, then **Details**.
2. Choose **Check desktop sync**. Under **Macs for this folder**, each Mac has the name it was given, such as **Work Mac**, and a short code that matches the one shown on that Mac. If two codes are the same, you see each full ID instead.
3. Choose **Stop syncing…** under the Mac you mean.
4. Check the name and code, then choose **Stop syncing**. **Cancel** sends nothing.

<img src="images/general-modules/files-stop-mac-list.png" alt="Folder details listing Home Mac, which can be stopped, and Work Mac, whose stop is requested" width="375">

<img src="images/general-modules/files-stop-mac-confirm.png" alt="Confirmation that names Work Mac · DEF456 and says it keeps its copies" width="354">

**Stop requested** means the Mac hasn't confirmed yet. It may keep syncing until it receives the request, and a closed or offline Mac receives it at its next check. **Stopped** means the Mac reported that it disconnected. Either way, its copies stay on that Mac. A stop can't be undone. To sync the folder again, set it up again on the Mac.

**Last contact** says when the server last heard from that Mac. It doesn't show that the files are in sync, or that a silent Mac is turned off. If Files can't confirm that your stop arrived, it reloads the list and asks no Mac again until you confirm again. A dropped connection may repeat the same request, which has no further effect. If the server refuses the request, for example because it is too old to stop a Mac, Files says so. Check the Mac's state before you try again.

Stopping a folder doesn't sign the Mac out. To end its sign-in, use **Settings → Sessions and devices**.

<!-- contributors -->

#### Capture the Trash restore picture

Use a disposable local server and a synthetic owner, with no real data, credentials or pixel edits. From the repository root, build and start one with `make web && cargo build -p stube`, then `STUBE_LIVE_HOST=localhost python3 scripts/live-server.py target/debug/stube -- "$SHELL"` (needs Docker; the shell gets `STUBE_LIVE` with the loopback address and synthetic session). Create these synthetic household items and **trash them before opening Trash**: a Home file `Budget.txt`, a Home folder `Old letters`, a Home file `Shopping list.txt`, and a folder `School trip` inside a live Home folder `Projects`. In headless Chromium at a 390 × 844 viewport with `hasTouch: true`, sign in as the synthetic owner and keep the Day state via **Settings → Appearance → Theme → Light** (or a light color-scheme preference). Open **Trash** in Files web, select `Budget.txt`, and save the viewport with the **Restore** toolbar visible as `docs/images/general-modules/trash-restore.png`. This is the real Files web UI with synthetic data at a simulated touch viewport, not native Hub; use no CSS overrides.

#### Render the pictures again

The pictures use synthetic data. To render them again, run `make web`, then this from the repository root:

```sh
FILES_PAIRINGS_SHOTS="$PWD/docs/images/general-modules" \
  pnpm exec vitest run clients/packages/stube_module/web/e2e/files-pairings.test.ts
```

<!-- /contributors -->

## Open an app from its address

Choose **Settings → Modules → Copy shortcut link** under an app with a tab. On iPhone, paste the result into **Open URLs** in Shortcuts. On Android, paste it into a shortcut tool that opens custom URLs. When you run it on Android, review the address and choose **Open** to return to the tab. Use **Copy address** for a regular web link.

To check a shortcut before using it, paste it into **Settings → Open a link** and choose **Review shortcut**. Hub shows the web address without opening it. Check the server and destination, then choose **Open** or go back to cancel.

On iPhone and Android, you can also copy or share the web address of an enabled tab directly from **Open a link**. Paste the address or review a shortcut, then use the copy or share icon. Choose **Copy shortcut link** to save a shortcut instead. These actions leave you on the review screen and grant no access.

In **Settings → Open a link**, paste the address copied from **Modules** and choose **Open**. On Android you can also share the address as plain text to Hub. If the message includes a title, choose **Use link only** to keep the single app address, then review it before choosing **Open**. A Photos address on your server opens the Photos tab, even on your first visit or when Files is turned off. Hub checks access just as it does when you tap **Photos**. If Photos or Files is already open, you’ll return to the tab where you left it. You can also paste or share an app address when all your tabs open in the browser. Hub shows the app name and server. Check both, then choose **Open in browser**. You can leave the tab without opening the browser. If the app has no tab or Settings doesn’t offer **Open a link**, use **Settings → Modules → Open in browser**.

## Find a track in Music

Open **Music** in Hub or on the web. **Albums** shows each album with its cover, taken from the songs or from a picture such as `cover.jpg` in the album’s folder. An album without a cover shows a note. If several people have the same album, each sees the picture in a folder they can open. If there is none, they see the note. A picture in a song goes first, and everyone who has the album sees it. Choose **Artists** to browse an artist’s albums, then open an album and choose a track. The arrow at the top leads back to where you came from. To search by title, choose the magnifying glass at the top, enter part of the title and select **Find**; the cross in its place closes the search. More albums, artists and tracks load as you scroll; if that fails, choose **Show more**. When you go back to a list, it is where you left it. On the web, the song stays in sight while you use another app: in the dock on a computer, above the bar on a phone. Pause it there, or choose its title to open its album in Music. Closing Music stops the song.

To open the same track on your phone, copy its web address while viewing its details. In Hub, go to **Settings → Open a link**, paste `https://<your server>/app/music/track/stube:music:track:<uuid>` with the track’s actual ID and choose **Open**. Use the same server and household. The link gives nobody access. If the source file is no longer shared with you, the track is unavailable. If the connection fails, choose **Try again**.

## Open an album or photo link

To go straight to one of your albums, open it in Photos in the browser and copy the address, `https://<your server>/app/photos/albums/…`. In Hub choose **Settings → Open a link**, paste it and choose **Open**. The album opens in the **Photos** tab. The back arrow shows your other albums.

A link to one photo, `https://<your server>/app/photos/asset/<photo id>`, opens that photo. Photos in the browser doesn't show this address, so you mostly meet it in a shortcut or a link that another tool builds. If it's a video, it plays.

The same address works in a [phone shortcut](general-links.md). The link gives nobody access: if the album or photo was deleted or belongs to someone else, Hub says **Not found**.

## Open the address of a task or an appointment

Copy the address of a list in Tasks or of an appointment in Calendar from your browser's address bar. In Hub choose **Settings → Open a link**, paste it and choose **Open**. If the address ends in `?task=…`, Hub goes to that task in the list. If it ends in `?day=…`, Hub shows the appointment on that day. Hub refuses an address with anything else after the `?`.

## Open a Files link

If someone sends you a link to a folder or file in your household's Files, open it in Hub instead of the browser: choose **Settings**, then **Open a link**, paste the link and choose **Open**. The link has to look like `https://<your server>/app/files/folder/…` or `…/file/…`, copied from Files on the server you are signed in to (see [Copy a link to a folder or file](#copy-a-link-to-a-folder-or-file)). Hub shows the folder or file in the **Files** tab, and Back returns to where you were in Files.

On iPhone or Android, use the copy or share icon below the Files address to send the plain web link. If you pasted a shortcut, choose **Review shortcut** first. Anyone who receives the link still needs access to the item.

To return to the same folder or file from a phone shortcut, choose **Copy shortcut link** below the address. Paste the result into **Open URLs** in iPhone Shortcuts or an Android shortcut tool. Hub checks access when you open the shortcut.

You can paste a message with the title and address on separate lines. Choose **Use link only** to keep one complete address. If the address itself is split across lines, paste an unbroken copy.

To replace a pasted or shared address, choose **Clear link** or press **Escape** in the field or on a copy, share, review or open button. Focus returns to the empty field. Paste the new address and choose **Open**.

Hub opens the link only when your account can see it in the household you are in. Otherwise the screen says why next to the field and keeps what you pasted, so you can fix it:

- **That link is for another server**: Hub opens links to the server you are signed in to only.
- **Hub can’t open that link**. For a page inside another app, use your browser.
- **That folder or file isn't available in <household>**: it was removed, isn't shared with you, or is in another household. Switch household in Settings and try again.
- **You don't have access to Files in <household>**: ask a household admin.
- A link that contains a sign-in or a password, or whose address Hub can't make sense of, is not opened.

Hub never reads your clipboard by itself. It only uses what you paste or share into the field, and it sends your sign-in only to your own server, never to the address in the link.

On an iPhone or an Android phone, another app or a shortcut can build the link for you: see [Open a Files link in Hub from another app](general-links.md).

**Settings → Modules** lists Files as "Web" only while it is open in Hub, and as "Browser" otherwise. Signing out or switching households closes Files and clears its notices. If someone turns Files off, Hub closes the page the next time it refreshes the app list, including when you return to Hub.

### Open a link shared from another app (Android)

With a Files link open in your browser, choose **Share → Stube Hub**. Hub accepts plain text. If the other app added a title or message, choose **Use link only** on **Open a link**. Hub keeps the single Files address from your server for you to review. If there are several links, paste the one you want. If the text is longer than 2,048 characters, Hub leaves the field empty so you can paste just the link. Choose **Open** to check access and go to the file or folder.

Share while signed in. Hub discards the link if you’re signed out, switch households or close the review screen. If your household has Photos but no Files, share just the Photos address copied from **Modules**, without extra words. You can still review it and choose **Open**. Hub dismisses the previous review if a newer share can’t open.

### Open a link from a shortcut or another tool (Android)

A shortcut, an automation app or another tool can start Hub with `dev.stube.general:/open?url=<web address>`. [Open a Files link in Hub from another app](general-links.md) gives the exact form, with an example. Hub shows that address on the same **Open a link** screen and **nothing opens until you choose Open**. Every check above applies.

Hub drops a link that isn't exactly in that form and shows nothing for it. Any app on the phone can send a link like this, so Hub never signs you in with it and never opens it by itself. Signing in always goes through your server's own page. The same rules as for a shared link apply when you are signed out, switch households or sign out.

### Open a Files link you tap (Android)

When you tap a link to a Files folder or file in another app, for example `https://home.example.org/app/files/folder/…`, Android can offer it to Hub instead of the browser. Hub shows the address on the same **Open a link** screen and **nothing opens until you choose Open**. Every check above applies, so a link for another server, another household or something you can't see is refused.

This works only for links to Files folders and files on one domain, and only in some builds:

- **The domain is fixed when the app is built.** The default build uses `stube.58lab.org`. For a self-built app, set `manifestPlaceholders["filesLinkDomain"]` in `clients/apps/general/android/app/build.gradle.kts` to your server’s host name. Sign-in doesn’t use this domain. If your Stube is on another domain, a link to it opens in the browser, and you share or paste it into Hub instead.
- **Android has to verify the domain.** Your server must publish the app's `assetlinks.json` (the server's `[identity.app_links]` setting). Until Android has verified it, links open in the browser. On Android 12 and later, **Settings → Apps → Stube Hub → Open by default** shows whether Hub may open the domain's links.
- **Everything else stays in the browser.** Links to Photos, Music, settings, sign-in pages and any other path of the domain, and links to other sites, never go to Hub.

Like a shared link, a tapped link is discarded when you are signed out, switch households or close the review screen, and it never signs you in.

## Copy a link to a folder or file

Files has no address bar in Hub, so Files gives you the link instead.

1. Hold a row until its actions open and choose **Details**. To link to the folder you are in, choose **Details** in the toolbar with nothing selected.
2. Under **Link**, choose **Copy link**. Files says "Link copied."
3. Paste the link in a message, a note or Hub's **Settings → Open a link**.

The link looks like `https://<your server>/app/files/folder/<id>` or `…/file/<id>`. It carries no sign-in and no other part. It opens the item only for people who are signed in to your server and can already see it. Other people see that it isn't available. Copying the link **does not share the item or give anyone access**. To let someone else see it, or to make a link for people without an account, use **Sharing** in the same details. Those links are different: a sharing link works for whoever has it.

Files writes to the clipboard only when you choose **Copy link**, and it never reads what is on the clipboard. If your phone refuses the copy, Files says "The link could not be copied" and shows the link in a field. Touch and hold the field to select it and copy it yourself. Choosing another item hides the link again.

The public page of a sharing link offers no **Copy link**.

## Share a private folder with one editor

Finish and verify your copy in **Home** before sharing it. Use a folder with no other grants or sharing links, including on its parents. For a trial, put a disposable document in it.

1. Open the copied folder and choose **Details** with nothing selected. Under **Sharing**, select the household member under **Person**, set **Access** to **Can edit** and choose **Share**. Check the name beside the grant.
2. Have the member open **Shared with me**, open the folder and rename the test document. Refresh your folder to check the new name. The original should still have its old name.
3. To check privacy, use **Copy link** under **Link** in the folder details. A third member opening that signed-in address should see that the folder is unavailable. A public sharing link would grant access to anyone who has it.
4. Under **Sharing**, choose **Remove access for** the editor, the cross beside their name. Have them refresh **Shared with me** and try the saved address again. The folder should disappear and further downloads and edits should fail. You keep their last saved edit.

Removing one grant leaves any other access in place. It cannot erase copies someone already downloaded.

## Move and copy items in Files

### Move items on a phone

1. Hold a row until its actions open and choose **Move to…**. If you close the actions instead, the row stays selected and **Move to…** is in the toolbar. The current folder stays visible above the list.
2. In the dialog, which names the items you are moving, open the folders until you reach the destination. **Up** goes to the parent folder, and the spaces list switches to another space.
3. Choose **Move here**. The items leave the list and you are told, for example, "2 items moved to Archive."

**Move here** is unavailable for a folder the items are already in, for a folder inside the item you are moving, and for a folder on an external disk, which is read-only in Files. If the server refuses a move, for example because you may not move that file or the folder already has an item with that name, the dialog says which item and why. The item stays where it was and stays selected. Choose **Try again** to repeat the move.

There is no copy action on a phone. Copy and paste need a keyboard.

### Preview, copy and move items with a keyboard

Select a file and press **Space** to preview it. Press **Escape** or choose **Close preview** to return to the same selection and scroll position. Close the preview before copying, cutting or pasting items in the folder.

| Keys | What happens |
| --- | --- |
| Ctrl+C (Cmd+C on a Mac) | Copies the selected items. Nothing changes until you paste. |
| Ctrl+X (Cmd+X) | Cuts the selected items. They stay where they are and nothing is deleted until you paste. |
| Ctrl+V (Cmd+V) | Pastes into the folder you are looking at. A cut moves the items, a copy adds a copy. |

Open the destination folder, in the same Files window or in another one, and paste. A copy can be pasted as often as you like. A cut moves the items once. If a copy lands in a folder that already has an item with that name, the copy gets a number, such as `Report (1).pdf`, and nothing is replaced.

Files tells you what happened, for example "Mine.pdf moved to Archive." When the server refuses an item, you see its name and the reason, the other items still move, and a refused cut stays ready to paste again. An item that was deleted or moved elsewhere in the meantime is reported and then forgotten. Pasting into the folder the items are already in, or into an external disk, does nothing and says why.

These keys work only on the items you selected in Files, and only for your own account in the household you are signed in to. Files keeps the items in memory and puts just a random token on the system clipboard. Pasting in another app gives the item names as text, not the files. Reloading the page or signing out forgets a copy or cut. Other text or files you copy never choose what Files moves.

Text fields keep their normal keys: Ctrl+C, X and V in the rename or new folder field copy, cut and paste text. Files you copy outside Stube, such as screenshots or files from your computer, still upload when you press Ctrl+V in Files.

## Share PDFs from Android

1. Sign in to Stube Hub. In a mail app or file manager, select one or more PDFs and choose **Share → Stube Hub**.
2. On **Share to Stube**, check the server, household and filenames. Choose **Files** if more than one destination is available. You can leave now without sending anything.
3. Tap **Send** to upload the PDFs to that household. In **Save to Files**, open the destination folder and tap **Save here**. Files uses the existing uploads. Cancelling here leaves the files out of the folder but does not undo the transfer.

If you see “No module accepts this type”, check that Files is enabled for your household and that your server has a Files bundle supporting shared uploads (web contract 1.3). Hub has not copied or uploaded the PDFs. If Files is busy, wait for the other task to finish and tap **Send** again. Hub reuses the finished uploads unless they have expired.

## Save shared files in Files

When files are shared to Files from another app, Files opens **Save to Files** with the names and sizes of what you shared. Open the share screen by hand (without sharing anything) and it says "Nothing to save" and offers **Open Files**.

1. Files starts in **Home**. Open folders, choose **Up** or pick another space until the folder you want is shown under **Destination**.
2. Choose **Save here**. Each file appears in that folder, and the screen says, for example, "2 files saved to Documents." **Open folder** shows the folder; **Done** closes the screen.

**Cancel** before **Save here** closes the screen without creating files in the folder.

**Save here** is unavailable, with the reason beside the destination, for a folder you may only view, for a folder on an external disk (read-only in Files) and for a folder that cannot be opened. Files checks the folder and your permission again when you choose **Save here**. If the folder was deleted or your access ended in the meantime, nothing is saved and the screen says so; choose another folder.

If a name is taken in the folder, or you shared two files with the same name, Files keeps both and numbers the new one, such as `scan (1).pdf`. It never replaces a file. Choosing **Save here** twice saves once.

If the server refuses a file, that file shows the reason, **Try again** and, for all refused files, **Choose another folder**. The files that were saved stay where they are. **Try again** continues from what the server already holds and creates the file once, even when the answer to an earlier try was lost. For files uploaded directly in Files, closing the screen leaves the upload running. Hub shows progress above the tab bar.

### Files that Hub already uploaded

When Hub on Android shares a file to Files, it uploads the file first and Files saves that upload. Nothing is sent a second time, so saving is fast and the tray shows no upload for it. Hub keeps the upload for a limited time.

- If the time ran out before you chose **Save here**, Files leaves that file out of the list and says "1 shared file expired. Share it to Files again from the other app." If every file expired, the screen says "Nothing left to save" and offers **Open Files**.
- If it runs out while you choose, or the server no longer knows the upload, the file shows "The shared file expired" or "The shared file is no longer available". It has no **Try again** and **Choose another folder** does not take it along. Share the file to Files again from the other app.
- A file the server refuses for another reason, such as a folder you may not add to, is handled as described above: **Try again** or **Choose another folder**. Retrying after a lost answer still creates the file once.

## See your photos in Hub

Choose **Photos** to see your household's photo library, newest month first. Tap a photo to open it. To zoom in or reset, double-tap the photo, activate it with your screen reader, or focus it and press Enter or Space. With the photo focused at normal zoom, use Left and Right to browse within the month or press **Home** or **End** to jump to its first or last photo. When zoomed in, use all four arrow keys to pan. Resizing the window keeps the same part of the photo in view. Hub only reads the library on your server: it does not look at the photos on your phone, start a backup or ask for access to them. To back up this phone, use the Stube Photos app.

To check when a photo was taken, open it in the Library and tap **Photo info** (ⓘ). It shows the date and local time at capture, then the place, the camera, and the file name with its dimensions and size. A row with nothing to show is left out. On a phone it opens as a sheet over the photo, which you close by swiping it down or with **Close photo info** (✕); on a wider screen it is a page, and **Back** returns to the same photo. Opening the panel doesn’t download the original.

If the photo has a backing file, choose **Open in Files** in Photo info to see it in the Files tab. Hub checks that your current household can still open that file. If the check fails, you stay in Photo info.

In **Albums** and **Add to album**, check the description under the name to tell similar albums apart. An open album shows the first two lines of its description. Choose **More** to read the rest and **Less** to collapse it. Type part of a name or description in **Find an album** to narrow the list on your device. With a keyboard, press **Ctrl+F** or **Command+F** to jump to the filter and select its text. In **Albums**, press Enter or tap **Go** to open the only loaded match. Back keeps the filter. In **Add to album**, choose **Add** to confirm. If the album is missing, choose **Load more albums** to check the next page with the same filter. Use **Clear search** or press **Escape** in the field or on an album action to see all loaded albums again. If you were on an album or its **Add** button, focus stays there. When adding a single photo, press **Escape** again to return to the photo.

With two or more albums loaded, **Sort: Recent** above them shows the order. Choose it and pick **Name** for A–Z. As you load more albums, they appear in name order too. Pick **Recent** to undo the sort and keep your filter. In **Add to album**, the same two orders are the **Sort albums by name** and **Show recent first** buttons. **Albums** shows its filter once 12 albums are loaded or more pages remain.

If you’ve loaded every page and nothing matches, **New album** fills in the name you typed. You can edit it before confirming or tap **Cancel** to return to the filtered list.

To make an album before choosing photos, go to **Albums → New album**, enter a name and an optional description, then tap **Create**. If the connection drops, keep the name and description unchanged and tap **Retry** to avoid creating a duplicate.

When creating or renaming an album, type the name and press **Done** on the keyboard to submit it. Press **Escape** before submitting to return to the list or photo picker without saving. When the editor closes, focus returns to **New album** or to the same album in the list, if it’s still there. If you move focus while the list refreshes, it stays where you moved it.

To delete an album you own, open it, choose **Edit album** (the pencil in the top bar, or under **More actions** on a narrow screen), then **Delete album**. Check the name and choose **Delete**. You can’t undo this, but the photos stay in your library. Choose **Cancel** or press **Escape** to keep the album.

Open a photo in the library and choose **Add to album**. Tap **Add** beside an album you own. If the photo already belongs to that album, you’ll see **Already in** followed by its name. Use **Back** to return to the photo.

To start an album with that photo, choose **New album**, enter a name and an optional description, then tap **Create and add**. If the connection drops, keep the name and description unchanged and tap **Retry** in the open editor. Once the app confirms it created the album, **Retry** only adds the photo. Tap **Done** to return to the album list.

To add several photos, tap **Select** beside a month, tap each photo, in that month or any other, then choose **Add to album**. Tap **Add** beside an album you own or choose **New album**. **Back** lets you change the selection. You can select up to 500 stills at once; at 500 the count says it is the limit, and tapping one more says so too. Photos already in the album count toward the total. If any are unavailable, the picker tells you how many.

To let people in your household look at an album you own, open it from **Albums** and choose **Share**. Pick a person, or **Everyone in the household**, which also includes people who join later but no guests. Choose **Remove** on the same page to stop. The [Photos guide](photos-getting-started.md#share-an-album) says what they can see and do.

To take a photo out of an album you own, open it from **Albums**, choose **Remove from album**, check the album name and tap **Remove**. A motion photo’s paired clip leaves the album too. Both stay in your library.

The **Photos** tab shows a number when albums have something new, the same number as **Albums** inside Photos; a screen reader says it as “2 new”. Hub reads it when it starts and when you come back to it.

Choose **Albums** in Photos to browse albums you own. In Library and albums, a circular badge marks a motion photo. Open it and choose **Play motion** to play its short clip. In the album grid, a heart marks favourites and videos show their length when available. Screen readers announce the item’s position and capture time. Choose **Show favourites only** (the heart in the bar, or under **More actions** on a narrow screen) to filter loaded items. **Load more album contents** keeps the filter on. Choose **Show all items** to clear it. Tap a photo to open it in the same viewer as in the Library. Swipe left for the next photo or right for the previous one, or use **Previous photo** and **Next photo**. Double-tap a detail to magnify it in place, or choose **Zoom in** to magnify the center. Past 2× the viewer loads the original. The title shows when the photo was taken, by the local clock there. The counter shows your position in the album. It leaves out videos and unavailable photos, and shows a total once the whole album has loaded. More photos load by themselves when you reach the last one. The left and right arrow keys work as soon as a photo opens. Press **Home** or **End** to jump to the first or last loaded photo that matches the filter. With a keyboard, press **Tab** to reach a photo and **Enter** or **Space** to open it. Press **Escape** or activate the back arrow to return to the photo you looked at last, when it’s still available.

If you choose **Remove from album**, focus starts on **Cancel**. Press **Escape** once to cancel and again to leave the photo. When the photo is removed or no longer available, the album opens at the nearest photo still there, or with focus on its back arrow if there is none. A temporary failure returns focus to **Cancel**.

The back arrow of an open photo returns to the album, and the back arrow of the album returns to the list. Screen readers call them **Back to album contents** and **Back to Albums**. Opening an album with Enter focuses its back arrow. Press Escape in the album contents to return to the filtered list. Focus returns to the album you opened if it’s still listed and you haven’t moved focus elsewhere. From the list, the back arrow returns to the library.

**Albums** shows each album as its cover, with its name and item count underneath. Open an album and choose **Edit album** (the pencil in the top bar, or under **More actions** on a narrow screen) to edit its name, description or photo order. Saving returns you to the updated list. Cancelling before saving returns you to the open album unless the list needs a refresh. Clear **Description** to remove it. Under **Photo order**, choose **Newest photos first** or **Oldest photos first** to sort by when the photos were taken. Choose **Recently added first** to see the latest additions at the top. Choose **Save** to apply the changes across devices. If someone changed the album while you were editing, Hub reloads the latest name and description. Review them and reapply your changes before saving again.

To find a photo by name, choose **Search** in the Photos Library or press **Ctrl+F** or **Command+F** to start typing immediately. Type part of the name; the search runs when you pause, or press Enter to search at once. Tap a result to preview it. From the results, press **Ctrl+F** or **Command+F** to select the current search text. While a new search loads, the previous results stay under a progress bar. Double-tap a detail or choose **Zoom in** to see it at twice the size. Drag to pan, then choose **Reset zoom** to fit the picture again. Back returns to the results, then to the library. Search appears after the library loads if your server confirms it can search photos. Hub keeps the query and results only while the search screen is open.

Hub reads Photos the first time you open its tab, for the account and household you are signed in to. If you switch household or sign out, the library disappears at once and nothing it was still loading shows up.

To send a photo to another app, open it and choose **Send copy**. Choose **Preview** for a screen-sized copy or keep **Original** for the full file. Both may include metadata such as where and when you took the photo. For supported JPEGs, choose **Original** and turn on **Remove metadata** to leave that information out. If Hub cannot remove it, nothing is shared. Choose **Cancel** to go back without downloading the original, or confirm and pick a destination in your phone’s share sheet. This sends a file and grants no access to the rest of the library.

To save a photo to your device’s library, use **Save to phone** (named after your device) in the standalone Stube Photos app.

If your account has no access to Photos in this household, the page says so and offers **Check again**; there is no browser fallback, because the browser would not have more access. If Hub cannot reach the server it offers **Try again**, and **Sign in again** when your sign-in ended. When the server runs a Photos version this Hub cannot show, the tab is the **Open in browser** page, and Settings → Modules lists Photos as Browser. Settings → Modules lists Photos as Native while its library is open.

## Open an app in the browser

Choose the app’s tab and check the server name and address. Tap **Open in browser** to visit `https://<your server>/app/<app>`.

To send the address without opening the browser, tap the share icon below the button or use the copy icon to paste it yourself. The link contains no sign-in details. Anyone who follows it needs their own access.

![A Hub app page with the app's icon, the server and Open in browser](images/general-modules/files-page.png)

Under the button, a note reminds you that the browser signs in on its own and may be in a different household. Check the household there before you add or change anything.

If the browser cannot open, the page says so. Choose **Try again** to repeat it.

## See every app

Choose **Settings**, then **Modules**. The list shows every app your household has turned on, including apps that have no tab. A household owner or admin also sees the apps that are off, after the others, with **Turn on**. To turn an app off, use **Admin → Apps** on the web. With several apps, type part of a name or module ID in **Filter modules** to narrow the list. If the only match offers **Open in Hub**, press Enter or tap **Go** on the keyboard to return to that tab. Browser links still require **Open in browser**. Press Escape in the field or on a result button to see all apps again. Focus stays on the button. This is where each app's version, how Hub runs it and its full address are. Choose **Open in Hub** on a Web or Native row to return to the running tab where you left it. Tap the share icon to send the app’s web address through another app, or tap the copy icon to paste the address yourself. Anyone who follows it still needs their own access. Each row also has **Open in browser**, which uses your browser’s own sign-in. Choose Back to return to Settings.

![Settings → Modules with Open in Hub and Open in browser for Files (real widgets, synthetic data)](images/general-modules/modules.png)

Choose **Refresh apps** at the top right to check for changes without leaving Hub. This works even when the list is empty. Hub also refreshes when you return to the app. If an app was turned off, its tab disappears. If your sign-in can no longer read the list, Hub asks you to sign in again and shows no app until you do.

<!-- contributors -->

## Publish iPhone app links for a self-built Hub

Keep this setting off until your build can handle incoming HTTPS links. Publishing the association file alone does not open Files in Hub. You can already paste a Files link in **Settings → Open a link**.

1. Use a signed build that can sign in to your server. In `clients/apps/general/ios/Runner/Runner.entitlements`, add your server as a separate entry such as `<string>applinks:home.example.org</string>` in the associated domains array. Keep both existing `$(APP_LINK_DOMAIN)` entries.
2. Serve the association file over HTTPS on your server's domain without a redirect. Use the team and bundle IDs of your signed build.
3. Set `deep_links = true` in the existing `[identity.app_links]` section. Keep existing entries for other apps. This example shows just the Hub entry.

```toml
[identity.app_links]
deep_links = true

[[identity.app_links.app]]
callback_path = "/oauth/app-callback/general"

[identity.app_links.app.ios]
team_id = "ABCDE12345"
bundle_id = "dev.stube.general"
```

Restart the server and check the file using your own domain.

```sh
curl -fsS https://home.example.org/.well-known/apple-app-site-association
```

Look for both `/oauth/app-callback/general` and `/app/*` under Hub’s entry in `applinks`. The server rejects the opt-in if no iOS entry claims the General callback. Omit `deep_links` or set it to `false` to publish only the callback paths. Photos and Android associations stay unchanged.

## Regenerate the sample renders

From `clients/apps/general/`. Text is drawn with the app's bundled Atkinson Hyperlegible; the committed images are older and used Arial. Run `flutter precache --material` if the Material Icons font is missing. The images are 393 × 852 logical pixels at 3×, or 393 × 472 for the search, light theme, 1× text scale. The app page and the list use the real Hub widgets with a synthetic server named “Home”.

```sh
for screen in files-page modules search upload-progress; do
  GENERAL_SCREEN_EXPORT_DIR=../../../docs/images/general-modules \
    flutter test test/screen_export_test.dart --dart-define=GENERAL_SCREEN=$screen
done
```

<!-- /contributors -->

## Keep a folder on your Mac

Offline copies stay on this Mac even if someone revokes your access to the folder. If you share or lose this Mac, someone else could read those files.

In Hub, go to **Settings → Offline folder**. Choose a folder directly in Files Home, then choose **Create private copy**. Hub creates a new folder in its own Documents area. Choose **Open in Finder** to locate it.

When Hub is in front, it checks the paired folder on launch, when you return to Hub and when the Mac regains a network connection. You can stay in another Hub screen. Checks pause while you review an edit. Hub never sends your edits automatically. If only the server was offline, choose **Check now** when it returns.

Choose **Check now** to receive missing documents up to 16 MiB. Hub skips subfolders. When only Files changed, Hub updates your unchanged copy and keeps the previous file in a separate **Recovery-** folder in Hub’s Documents. Choose **Open recovery copies** to find earlier versions and any edits saved during an update. Each update keeps a separate copy until you remove it. If both sides changed before the check, Hub leaves your edited file untouched. New files stay local. Save them separately before removing Hub. To end the pairing, note the folder location in Finder and choose **Stop and keep files**. This works even if Files denies access. If Hub starts without a connection and cannot load your apps, choose **Open offline folder** on that screen. Hub saves interrupted sends in separate **Unsent-** folders in Hub’s Documents before disconnecting or sending a newer edit. If Hub cannot read a stored edit when you stop, it keeps the data unchanged in an **Unreadable-** folder there and names that folder on the Offline folder page. When a stop finishes in the background, opening **Offline folder** later names the folder’s previous location in Hub Documents and explains that edits there stay on this Mac.

To stop this folder later without going to the Mac, choose **Stop from another device** in **Offline folder**. Hub checks that your server supports it, then asks which Mac this is. Choose **Home Mac**, **Work Mac**, **Travel Mac**, **Shared Mac** or **Other Mac**, then **Allow remote stop**. Your server stores that choice, a random code and when this Mac last checked, never the name of your computer. Until you do this, the folder can only be stopped on the Mac itself.

After you allow it, Hub asks your server before every transfer. If the server does not confirm this Mac, syncing waits, your files stay where they are and **Stop and keep files** still works. When another device asks this Mac to stop, Hub does so the next time it checks. It keeps the paired files, saves unsent edits in **Unsent-** folders and disconnects. A Mac that is closed or offline stops when Hub next opens and reaches the server. To sync the folder again, create a new private copy.

Reopen **Offline folder** to see edits since the last check, even without Wi-Fi. **Pending** counts local changes to previously verified documents. **Need review** includes unavailable files and differences with no trusted baseline. Neither count means Hub has uploaded anything.

With a signed-in session that allows uploads, choose **Review edit** under a pending document. Check the file and Home folder, then choose **Send** to replace the copy for everyone with access. **Cancel** leaves Files unchanged. **Stop** interrupts a send but cannot undo a replacement already received by Files. If Hub cannot confirm the result, check both copies before trying again. Older servers without guarded replacement stay receive-only.

When both versions changed, choose **Check now**, then **Review both copies**. Select the numbered Files version to find its saved copy in Finder. **Keep both** leaves the original Mac file and the Files version separate. On the next check Hub reuses the saved copy outside the paired folder. **Send Mac copy** replaces the reviewed version for everyone with access. If either copy changes, check again before deciding. Close the successful send to check both copies and refresh the shared status.
