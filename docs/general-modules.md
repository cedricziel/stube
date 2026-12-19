# Your apps in Hub

Stube Hub shows the apps your household has turned on. **Files** opens inside Hub; every other app opens in your browser. To change households, go to **Settings → Household** and choose one. If you belong to one household, Settings shows its name without a chooser.

**Open in browser** uses your browser’s own sign-in, which Hub does not share. The browser can be signed in to a different household than Hub. If you belong to several households, check the active household in the browser before you upload or change anything.

The screens below are synthetic real-widget renders of the Hub UI. They use a fake account at `https://home.example.org` and synthetic modules, not a screenshot of a person's device or account.

## Use Files in Hub

Choose the **Files** tab. Hub signs the page in for you, shows "Opening Files…" and then your household's files. Files uses Hub's colors, shows its messages as Hub notices and opens links to other sites in your browser. Opening a file from a folder shows it in Files, and Back returns to that folder. The Back button goes to the folder you came from before it leaves Hub, and switching to another tab keeps your place in Files.

On Android, **Upload files** opens the system document picker. Choose one or several files; Hub passes only the files you chose to Files, asks for no storage permission and cannot see the rest of your phone. Cancelling, or signing out or switching households while the picker is open, uploads nothing. Files cannot ask Hub to open the camera.

Hub opens Files only for the account and household it is signed in to. If something is wrong, the tab says so and loads nothing:

- **Files couldn't be opened**: choose **Try again**, or **Open in browser**.
- **No access to Files**: your account may not read Files in this household. Check which household you selected in Settings. Hub does not open a browser from this screen.
- **Files wasn't opened**: the phone held a web sign-in for another account or household, or an earlier web sign-in could not be removed yet. Nothing was loaded. Choose **Try again**.
- **Sign in again**: your sign-in ended.
- When the server has no Files page Hub can run, or one that needs a newer app, the tab offers **Open in browser** instead.

To download a file, open it in Files and choose **Download**. Hub asks your phone where to save it, with the phone's own save sheet, and shows "Saved <name>." once the file is written. If you dismiss the sheet, nothing is saved and Hub shows no message. If the file can no longer be read, for example after you switch households, Hub shows "<name> could not be downloaded." and saves nothing. Hub reads the file with your own sign-in and keeps it only in its cache while the sheet is open.

While Files uploads, Hub shows a row above the tab bar with what is uploading and how far it is, whichever tab you are on. The upload keeps running when you switch tabs, and the row goes when the upload ends. It also goes when you sign out, switch households, or someone turns Files off, so a row never carries over to another household. A file that your household can no longer see, or that another app would show, is not opened.

![Hub on another tab, with an upload row above the tab bar](images/general-modules/upload-progress.png)

## Open a Files link

If someone sends you a link to a folder or file in your household's Files, open it in Hub instead of the browser: choose **Settings**, then **Open a link**, paste the link and choose **Open**. The link has to look like `https://<your server>/app/files/folder/…` or `…/file/…`, copied from the address bar in Files on the server you are signed in to. Hub shows the folder or file in the **Files** tab, and Back returns to where you were in Files.

Hub opens the link only when your account can see it in the household you are in. Otherwise the screen says why next to the field and keeps what you pasted, so you can fix it:

- **That link is for another server**: Hub opens links to the server you are signed in to only.
- **Only Files folder and file links open here for now**: links to other apps, and to Files places such as Shared, aren't opened in Hub yet. Use your browser for those.
- **That folder or file isn't available in <household>**: it was removed, isn't shared with you, or is in another household. Switch household in Settings and try again.
- **You don't have access to Files in <household>**: ask a household admin.
- A link that contains a sign-in or a password, or whose address Hub can't make sense of, is not opened.

Hub never reads your clipboard by itself. It only uses what you paste into the field, and it sends your sign-in only to your own server, never to the address in the link.

**Settings → Modules** lists Files as "Web" only while it is open in Hub, and as "Browser" otherwise. Signing out or switching households closes Files and clears its notices. If someone turns Files off, Hub closes the page the next time it refreshes the app list, including when you return to Hub.

## For operators: let iPhones offer to open `/app` links in Hub

This is off by default and only for a household that builds Hub itself and serves it from its own domain. A link such as `https://<your server>/app/files/folder/…` opens in the browser unless the phone has been told that your domain belongs to Hub. The App Store build of Hub cannot be told that for a domain chosen later, so it is not affected, and people using it keep pasting links under **Settings → Open a link**.

What you need:

- **A Hub you build and sign yourself**, with the build setting `APP_LINK_DOMAIN` in `clients/apps/general/ios/Flutter/Debug.xcconfig` and `Release.xcconfig` set to your server's host name instead of `stube.58lab.org`. The setting feeds the app's Associated Domains entitlement (`applinks:` and `webcredentials:`).
- **Your server on that same domain**, reachable over HTTPS from the internet without a redirect on `/.well-known/apple-app-site-association`, which Apple's servers fetch.
- **The Hub entry in `[identity.app_links]`**, with your Apple team ID and Hub's bundle ID, claiming the General callback path.

Then add `deep_links = true`:

```toml
[identity.app_links]
deep_links = true

[[identity.app_links.app]]
callback_path = "/oauth/app-callback/general"

[identity.app_links.app.ios]
team_id = "ABCDE12345"
bundle_id = "dev.stube.general"
```

Restart the server and check the file:

```sh
curl -s https://<your server>/.well-known/apple-app-site-association
```

Under `applinks`, the entry for Hub lists `/oauth/app-callback/general` and `/app/*`. Without `deep_links`, or with it set to `false`, the file is the same as before: no entry lists `/app/*`. Photos, the Android file (`assetlinks.json`) and the sign-in callback paths never change. The server refuses the configuration when `deep_links = true` and no iOS app claims `/oauth/app-callback/general`, so a typo does not silently publish nothing.

Current limits:

- This only publishes the file. Hub does not yet read an `/app/…` link that iOS hands it, so turning this on does not by itself make a tapped link show the page in Hub. Until link handling ships in Hub, **Settings → Open a link** is the way to open a link in Hub.
- It has not been checked on an iPhone. iOS reads the file when the app is installed or updated, not on every tap, so allow for a reinstall of your build after changing it.
- Android is unchanged: its links are bound by the Android app's own intent filter, not by this setting.

## Move and copy items in Files

### On a phone: Move to…

A phone has no drag and drop, so Files offers **Move to…**.

1. Hold a row until its actions open and choose **Move to…**. If you close the actions instead, the row stays selected and **Move to…** is in the toolbar. The current folder stays visible above the list.
2. In the dialog, which names the items you are moving, open the folders until you reach the destination. **Up** goes to the parent folder, and the spaces list switches to another space.
3. Choose **Move here**. The items leave the list and you are told, for example, "2 items moved to Archive."

**Move here** is unavailable for a folder the items are already in, for a folder inside the item you are moving, and for a folder on an external disk, which is read-only in Files. If the server refuses a move, for example because you may not move that file or the folder already has an item with that name, the dialog says which item and why. The item stays where it was and stays selected. Choose **Try again** to repeat the move.

There is no copy action on a phone. Copy and paste need a keyboard.

### With a keyboard: copy, cut and paste

Select one or more items, then:

| Keys | What happens |
| --- | --- |
| Ctrl+C (Cmd+C on a Mac) | Copies the selected items. Nothing changes until you paste. |
| Ctrl+X (Cmd+X) | Cuts the selected items. They stay where they are and nothing is deleted until you paste. |
| Ctrl+V (Cmd+V) | Pastes into the folder you are looking at. A cut moves the items, a copy adds a copy. |

Open the destination folder, in the same Files window or in another one, and paste. A copy can be pasted as often as you like. A cut moves the items once. If a copy lands in a folder that already has an item with that name, the copy gets a number, such as `Report (1).pdf`, and nothing is replaced.

Files tells you what happened, for example "Mine.pdf moved to Archive." When the server refuses an item, you see its name and the reason, the other items still move, and a refused cut stays ready to paste again. An item that was deleted or moved elsewhere in the meantime is reported and then forgotten. Pasting into the folder the items are already in, or into an external disk, does nothing and says why.

These keys work only on the items you selected in Files, and only for your own account in the household you are signed in to. Files keeps the items in memory and puts just a random token on the system clipboard. Pasting in another app gives the item names as text, not the files. Reloading the page or signing out forgets a copy or cut. Other text or files you copy never choose what Files moves.

Text fields keep their normal keys: Ctrl+C, X and V in the rename or new folder field copy, cut and paste text. Files you copy outside Stube, such as screenshots or files from your computer, still upload when you press Ctrl+V in Files.

## Open an app in the browser

Choose the app's tab at the bottom of the screen. The page shows the app's icon and name and the server it is on (its name and address), under a large **Open in browser** button. Choose it to open the app in your browser at `https://<your server>/app/<app>`. Hub never puts a sign-in token in that address.

![A Hub app page with the app's icon, the server and Open in browser](images/general-modules/files-page.png)

Under the button, a note reminds you that the browser signs in on its own and may be in a different household. Check the household there before you add or change anything.

If the browser cannot open, the page says so. Choose **Try again** to repeat it.

## See every app

Choose **Settings**, then **Modules**. The list shows every app your household has turned on, including apps that have no tab. This is where each app's version, how Hub runs it and its full address are. Each row has its own **Open in browser**. Choose Back to return to Settings.

![Settings → Modules with an Open in browser action on each row](images/general-modules/modules.png)

The lists follow your server. When an app is turned off, its tab and row disappear the next time Hub refreshes (when you return to the app). If your sign-in can no longer read the list, Hub asks you to sign in again and shows no app until you do.

## Regenerate the sample renders

From `clients/` on a Mac with Arial installed (set `GENERAL_SCREEN_EXPORT_FONT` to another TrueType font elsewhere). Run `flutter precache --material` if the Material Icons font is missing. The images are 393 × 852 logical pixels at 3×, light theme, 1× text scale. The app page and the list use the real Hub widgets with a synthetic server named “Home”.

```sh
for screen in files-page modules upload-progress; do
  GENERAL_SCREEN_EXPORT_DIR=../docs/images/general-modules \
    flutter test apps/general/test/screen_export_test.dart --dart-define=GENERAL_SCREEN=$screen
done
```
