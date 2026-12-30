---
description: Send pictures to Stube from another app.
slug: share-to-photos
---

# Share photos and videos to Stube Photos

You can send photos and videos to your Stube server from another app: choose **Share** in the Photos or gallery app of your phone, then **Stube Photos**. The files go to your own library and, if you choose, into one of your albums or a shared album you can add to.

All sample content in this guide is synthetic. The pictures are file names only, the account is a made-up one at `https://home.example.org`, and no real household data, place or person appears in it. The screenshots are real-widget renders of the Android confirmation sheet over made-up data, not captures of a person's account.

**Status.** Sharing on Android is in Photos on `main`. The iPhone Share extension is built only in the `share` flavor of the Photos project; no signed or TestFlight build contains it yet, and it has not been checked on a real iPhone.

## What you can share

- Photos and videos. Anything else in the same share, such as a PDF, is left out, and the sheet names it: "1 item is not a photo or video and was left out".
- Up to 100 items in one share, and about 5 GiB waiting on the phone for one account at a time. Items past the limit are left out, and the sheet says how many.
- Your phone needs free space to copy each item first. Items it had no room for are named on the sheet.

## The sheet on Android

After you choose Stube Photos, the app opens on **Add to Stube Photos**, in your language. It tells you before anything is sent:

- **Who it is for.** Your account, the server and the household. With more than one account or household, you choose one; the sheet never picks another by itself.
- **Where it goes.** **Library only** puts the files in your library in no album. Or choose one of your albums. On Android this includes albums shared with you where you can add; they are marked **Shared with you**. iPhone offers your own albums only. An album that other people can see shows a warning about who can see the files you add, and asks you to confirm it every time.
- **What is in it.** How many items there are and their total size, with small pictures where the phone can show them, and a progress bar while they are still being copied. A file is named only if it was left out, with the reason.
- **What it costs.** On Wi-Fi nothing more is asked. On mobile data the sheet shows **Upload over mobile data for this share**, off by default.

Choose **Add** to confirm, or **Cancel**: cancelling deletes what the sheet copied, and nothing is sent.

| | Day | Evening |
| --- | --- | --- |
| The sheet | ![The Add to Stube Photos sheet in Day](images/photos-share-import/share-sheet.png) | ![The Add to Stube Photos sheet in Evening](images/photos-share-import/share-sheet-evening.png) |
| On mobile data | ![The sheet with the mobile data switch in Day](images/photos-share-import/share-sheet-mobile-data.png) | ![The sheet with the mobile data switch in Evening](images/photos-share-import/share-sheet-mobile-data-evening.png) |
| Items left out | ![The sheet naming a left-out file in Day](images/photos-share-import/share-sheet-left-out.png) | ![The sheet naming a left-out file in Evening](images/photos-share-import/share-sheet-left-out-evening.png) |
| A shared album chosen | ![The sheet with another person's album chosen, its warning and the box to tick, in Day](images/photos-share-import/share-sheet-shared-album.png) | ![The sheet with another person's album chosen, its warning and the box to tick, in Evening](images/photos-share-import/share-sheet-shared-album-evening.png) |

## Wi-Fi first, mobile data when you say so

An upload goes out over Wi-Fi, or another network the app's rules allow. On a network that is not allowed, the share waits, and the progress row says **Waiting for Wi-Fi.** It goes on by itself when Wi-Fi is back. To send it now, choose **Use mobile data for this share**; that allows mobile data for this share only, and starts it at once. The row shows how much is left to send when the app knows.

## What the progress shows

A share you added shows in the Shared photos list and in the tray above the navigation. Each file has a status and one sentence:

- **Uploading**, **Adding** and **Waiting** mean the file is on its way and goes on without you. **Waiting** names what it waits for, for example a connection, or a busy server.
- **Added** means the file is in your library, and in the album if you chose one. **Already in your library** means the same file was there, so nothing was uploaded.
- **Left out** and **Too large** mean the file was not added, and say why.
- **Needs you** is a held item: it stopped and waits for your decision, for example "This didn't finish. Retry or discard?", a sign-in that has to be renewed, or "Confirm who can see the album." Nothing is deleted while it waits; you retry it or discard it. For files that did not finish, **Retry** and **Discard** are on the share's own row; **Show files** has them for each file. On Android, a file that did not finish for a week also brings one "A share needs you" notification, if you allow Photos to show notifications.

On Android the upload goes on when you switch to another app or turn the screen off, and a notification, **Adding shared photos**, shows how far it is. If a backup runs at the same time, one notification shows both. A share that waits for Wi-Fi or for you does not keep the notification up.

If you swipe Photos away from the recent apps, Android stops it, or you restart the phone, a share you confirmed goes on by itself, usually within a few minutes, over Wi-Fi unless you allowed mobile data for it, and never while roaming. This works with backup off and starts no backup. A share for an account you are signed out of waits. Files already added are not sent twice.

If you force stop Photos in the system settings, Android runs nothing for it until you open it again.

## On an iPhone

The iPhone has a Share extension: **Stube Photos** appears in the share sheet of Photos and other apps. The extension is small and cannot run an upload, so it only copies what you chose into a folder the app can read, and asks you to confirm.

- **Open Stube Photos first.** The extension knows your accounts only from what the app last wrote. If the app has not been opened for 30 days, or you are not signed in, the sheet says "Open Stube Photos once, then share again", and nothing is copied.
- **The upload completes the next time you open the app.** iOS gives an extension no time to upload and offers no promise that the app runs in the background, so a share you confirmed is uploaded when you open Stube Photos, and is kept until then. The last screen of the extension says so ("2 photos are not uploaded yet. Open Stube Photos to start the upload.").
- **The sheet is the extension's own.** It names what you are sharing ("3 photos", "1 photo and 1 video"), the account, and where it goes: **Library only** or one of your albums as the app last saw them. It is in the language you chose for that account, as the app last wrote it, or else your iPhone's. Photos it leaves out are named. Copying starts when the sheet appears, so you decide while it runs ("Preparing 2 of 5…"); choose **Add** and keep the sheet open until it says it is done.
- **Albums are checked in the app.** The extension cannot tell who can see an album, so it does not show the audience warning. The files go to your library first, and Stube Photos asks who may see the album before it adds them.
- **Sign-out.** Signing out of an account on purpose deletes what the extension holds for it, and what the app had staged. When the app signs you out because the server refused the session, the confirmed share is kept, and goes on after you sign in again to the same account; it is never sent to another account.

A Live Photo is shared as its still and its video together. How Photos hands over the two parts has not been checked on a real phone yet, so this guide makes no promise about it.

<!-- contributors -->

## Regenerate the sample renders

The sample images are host renders at 393 × 852 logical pixels, 3× pixel ratio, with the active Flutter SDK's cached Material Icons font. The committed ones used macOS system Arial; a new render draws text with the app's bundled Atkinson Hyperlegible, on any system. Run `flutter precache --material` if the Material Icons font is missing. From `clients/`:

```sh
PHOTOS_SHARE_EXPORT_DIR=../docs/images/photos-share-import "${FLUTTER_BIN:-flutter}" test apps/photos/test/import/share_sheet_capture_test.dart
```

Without `PHOTOS_SHARE_EXPORT_DIR` the same test only checks that each state renders. The iPhone extension's own sheet is a native SwiftUI view in `clients/apps/photos/ios/ShareExtension/` and is not rendered here.

<!-- /contributors -->
