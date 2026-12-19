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

Hub never reads your clipboard by itself. It only uses what you paste or share into the field, and it sends your sign-in only to your own server, never to the address in the link.

**Settings → Modules** lists Files as "Web" only while it is open in Hub, and as "Browser" otherwise. Signing out or switching households closes Files and clears its notices. If someone turns Files off, Hub closes the page the next time it refreshes the app list, including when you return to Hub.

### Open a link shared from another app (Android)

In your browser or any app that can share a link, choose **Share**, then **Stube Hub**. Hub appears for shared text only, not for files or pictures. It opens on the same **Open a link** screen with the shared text already in the field, and **nothing opens until you choose Open**. Every check above applies, and you can fix the text first: some apps add a title or a message to the link, and the field then says it isn't one whole link until you remove the extra words.

A shared link is only used while you are signed in. If you share while signed out, Hub does not keep it for later, and a link you closed without opening does not come back when you return to Hub. Switching households or signing out drops it too. If Files isn't turned on or can't be shown in Hub, Hub says so and opens nothing.

### Open a link from a shortcut or another tool (Android)

A shortcut, an automation app or another tool can start Hub with `dev.stube.general:/open?url=<web address>`, where the web address of the Files folder or file is percent-encoded (every `:` becomes `%3A` and every `/` becomes `%2F`). Hub shows that address on the same **Open a link** screen and **nothing opens until you choose Open**. Every check above applies.

Hub drops a link that isn't exactly in this form: another path or host, a second parameter, an address that isn't encoded, text around it, or an address over 2048 characters. It shows nothing for such a link. Any app on the phone can send a link like this, so Hub never signs you in with it and never opens it by itself. Signing in always goes through your server's own page. The same rules as for a shared link apply when you are signed out, switch households or sign out.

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
