# Stube on Apple TV

This developer build needs tvOS 17 or later and an HTTPS Stube server with Photos and Music enabled. Videos and photos come from your own and shared albums. Add media to an album first if it only appears in the timeline. Music lists tracks by title.

## Build

On a Mac with Xcode 27, the tvOS SDK and XcodeGen, run these commands from this directory.

```sh
xcodegen generate
open StubeTV.xcodeproj
```

Choose the StubeTV scheme and an Apple TV destination. For a physical device select your signing team and a unique bundle identifier. Run the app from Xcode.

## Internal TestFlight

Run **Apple signed archives** manually on main, select **tv**, enable **TestFlight** and enter a three-part version. The workflow installs a pinned XcodeGen, and the Xcode 27 runner needs the tvOS SDK. Fastlane uses the existing distribution certificate and downloads the **Stube TV App Store** profile for `dev.getstube.tv` in read-only mode. The App Store Connect key JSON needs `in_house` set to false.

To check signing locally without uploading, run this from `clients` with the distribution identity installed and `ASC_API_KEY_PATH` pointing to the Fastlane key JSON.

```sh
bundle exec fastlane ios tv_archive version:1.0.0 build_number:1
```

## Connect

1. In Stube on the web, choose the household you want on TV. Open **Settings → App passwords and tokens → Access tokens**.
2. Create a token for Photos and Music with write access off. Keep the token private. Anyone using it can read the media available to your account.
3. Enter the server address including HTTPS and the token on the TV. Select **Connect**.
4. Choose **Photos and videos** and open an album, or choose **Music**. Select a photo for a full-screen preview or a video or track for playback. Use Back to return. Playback requires a format supported by Apple TV.
5. Choose **Account → Disconnect** when finished. Leaving the app for the background also clears your session. Revoke the token in web settings when you no longer need it.

## Checks

Run `swift test` on macOS for request, authorization, paging and AVFoundation checks. The playback fixture uses one second of silence and makes no network requests.
