# Browse your photos online with the Photos Library

The Library tab in the Stube Photos app shows the photos your server lets you see, whether or not they belong to an album. It works online only: the app reads your photos from your server each time you look and keeps nothing on the phone.

All sample content in this guide is synthetic. The pictures are generated colour blocks, the account is a made-up one at `https://home.example.org`, and no real household data, place or person appears in it.

## What the Library keeps and asks for

- The Library is online-only. It reads the server's timeline and thumbnails through your signed-in account.
- It shows server-authorized photos, including photos that are in no album.
- It keeps no offline copy. Thumbnails and month lists live in memory and are gone when you close the app.
- It never asks for permission to your phone's own photo library, and it never reads that library. There is no backup or import action in it.

## Browse by month and day

Library is the first tab when you open Photos. The newest month is at the top, and photos sit under day headings written for your device's language.

On a 390 dp wide screen the grid has three square columns with a 20 dp margin and a 4 dp gap:

![The Library on a 390 dp wide screen, with three columns of synthetic photos under two day headings, the Older action, the Library and Albums tabs and the Account avatar](images/photos-online-library/library.png)

On a 320 dp wide, short screen the grid has two columns. The last row stays above the navigation bar, and Library, Albums and the Account avatar stay within reach:

![The Library on a 320 dp wide, short screen, with two columns of synthetic photos above the navigation bar](images/photos-online-library/library-320-short.png)

To see older photos, scroll past the end of the loaded month or tap **Older**. The Library keeps only the months nearest to you in memory, but every month stays reachable.

## Open one photo

Tap a photo to open a still preview. Videos do not open. The preview has a back button and nothing else: no sharing, selection, original download, video playback or next and previous photo.

Back returns you to the same place in the Library. The months you already loaded stay on screen, and the Library does not request them again. The preview is not stored; it is dropped when you go back.

## Albums and your account

Albums is the second tab. Your account avatar sits at the top right of every Library screen. Tap it to open the account picker you already use to switch accounts.

When you switch accounts, the Library clears the previous account's photos before it loads the new account's.

## Keep the Library up to date

The Library asks the server again when you open it, when you come back to it from Albums, when the app returns to the foreground, and when you pull down to refresh. A refresh replaces what you see with what the server says now, so photos removed on the server disappear.

## Empty is not the same as broken

An empty Library says **No photos yet**. It offers no action, because the Library has nothing to back up or import:

![The empty Library with the message No photos yet and no action](images/photos-online-library/library-empty.png)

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

If one photo cannot be shown, the rest of the Library is not affected. A photo the server no longer lets you see, or that is denied to you, is dropped from the grid and not asked for again. If a thumbnail is not ready yet, its tile stays and shows **Retry**.

## Reproduce the captures

The images above come from the real Photos screens, rendered with fake storage and generated pictures. From the `clients/` directory:

```sh
for screen in library library-320-short library-empty library-error; do
  PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-library-captures \
  PHOTOS_SCREEN_EXPORT_FONT=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf \
  "${FLUTTER_BIN:-flutter}" test apps/photos/test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=$screen
done
```

The loop writes `library.png`, `library-320-short.png`, `library-empty.png` and `library-error.png` into `/tmp/photos-library-captures`. Leave out `PHOTOS_SCREEN_EXPORT_FONT` on a Mac to use the system Arial, or point it at any TrueType file on another system. The images in this guide were rendered with DejaVu Sans, so text widths differ slightly from a Mac render.

`apps/photos/test/photos_library_capture_test.dart` renders the same screens in every normal test run. It checks the three-column and two-column layouts, the reachable navigation, the empty and error states, that no control is inactive, that every id and string is synthetic, and that no permission or plugin call is made.
