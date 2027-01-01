# Stube on Apple TV

This developer build needs tvOS 17 or later and an HTTPS Stube server with phone sign-in and Photos or Music enabled. Videos and photos come from your own and shared albums and from your own library by month. Music lists albums, artists and tracks.

## Build

On a Mac with Xcode 27, the tvOS SDK and XcodeGen, run these commands from this directory.

```sh
xcodegen generate
open StubeTV.xcodeproj
```

Choose the StubeTV scheme and an Apple TV destination. For a physical device select your signing team and a unique bundle identifier. Run the app from Xcode.

## Internal TestFlight

Run **Apple signed archives** manually on main, select **tv**, enable **TestFlight** and enter a three-part version. The workflow installs a pinned XcodeGen, and the Xcode 27 runner needs the tvOS SDK. Fastlane uses the existing distribution certificate and downloads the **Stube TV App Store** profile for `dev.getstube.tv` and the **Stube TV Top Shelf App Store** profile for `dev.getstube.tv.topshelf` in read-only mode. Both App IDs need the app group `group.dev.getstube.tv`. The App Store Connect key JSON needs `in_house` set to false.

To check signing locally without uploading, run this from `clients` with the distribution identity installed and `ASC_API_KEY_PATH` pointing to the Fastlane key JSON.

```sh
bundle exec fastlane ios tv_archive version:1.0.0 build_number:1
```

## Connect

1. Enter your HTTPS server address on Apple TV and choose **Sign in with your phone**. If prompted to update, upgrade your Stube server first.
2. Scan the QR code or open the displayed address on your phone and enter the short code. Sign in to the right household. Approve only when the code matches the TV. If it expires, request another code on the TV.
3. Choose **Photos and videos** and open an album, or choose **Music**. Only approved libraries appear. Select a photo for a full-screen preview or a video or track for playback. Use Back to return. Playback requires a format supported by Apple TV.
4. Anyone using this TV can reopen your libraries, including photos that are in no album. Archived and hidden photos never appear. Leaving the app stops playback but keeps you signed in. **Account** shows who signed in and their household, the server, the libraries this TV can open and the app version. Turn on **Show albums on the home screen** there to see up to eight albums above the top row of apps while Stube is selected in it. They are the albums from the last time Stube was open, and everyone in the room sees their names and covers. Signing out removes them. Choose **Sign out** there and confirm to remove access. If the TV is offline, also end the session in Stube settings.

If you created an access token for an earlier TV build, revoke it under **Settings → App passwords and tokens → Access tokens**.

## Browse with the remote

Move left or right along the album covers to see a larger preview and the item count. Select an album to open its grid. If the grid offers **Load more**, load the photos you want to include before starting a slideshow.

Choose **All photos** at the top to see your whole library. The months are on the left, newest first. Select one to show its photos on the right.

Open a photo and press Left or Right to browse the loaded photos. Press Play/Pause to start or pause a slideshow. Slides advance every six seconds and stop at the last loaded photo. At the last photo, press Play/Pause again to replay from the first loaded photo. Videos stay in the grid so you can choose when to play them. Press Back to return to the last photo you viewed. Choose **Shuffle** above the photos to show the whole album or month in random order, without pressing Load more first. The show starts over at the end and runs until you press Play/Pause or Back. Start an album in **Music** first to hear it meanwhile.

With VoiceOver, use the photo’s Actions menu to move between photos, play and pause the slideshow, or choose Replay slideshow at the last photo.

## Listen to music

Choose **Music** to browse albums by cover. Open an album and choose **Play**, or select a track to start there. The album plays to its last track.

Choose **Artists** to find someone’s own albums, followed by the albums they appear on.

Choose **Tracks** to browse every track by title. A track you select there plays alone. To find a track, focus the search field, type part of the title with the remote and submit it. Typing does not start a search until you submit, and **Clear** returns to the full title-sorted list. Loading another page or choosing **Try again** keeps your search. If nothing matches, change the title or choose **Clear**. The TV does not save searches.

Now Playing shows the cover and credits when available. Press Play/Pause on the remote or select the center control. Once the duration is known, use the buttons on either side to skip back or forward ten seconds. In an album, the outer buttons go to the previous and next track. The previous button restarts a track that has played for more than three seconds. If Apple TV cannot play a track, choose **Next track** to go on. If the file holds lyrics, choose **Lyrics** to read along. Timed lyrics follow the music. For other lyrics, press Left and scroll with Up and Down.

Select Replay at the end to hear the last track again. Back returns to the album, track list or results and the music goes on, also while you look at photos. To return to Now Playing, choose the track name at the top right of **Music**. Play/Pause works anywhere outside a photo, where it runs the slideshow. A video pauses the music. Leaving the app stops it.

## Checks

From the repository root on macOS with Xcode 27 and XcodeGen, run `make tv-check`. This builds the app from a temporary copy of its sources and verifies the simulator application identifier required for Keychain access. It removes the copy without launching a simulator.

Run `swift test` on macOS for request, authorization, paging, title search and AVFoundation checks. The fixtures make no network requests, and the playback fixture uses one second of silence.
