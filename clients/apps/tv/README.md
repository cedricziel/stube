# Stube on Apple TV

This developer build needs tvOS 17 or later and an HTTPS Stube server with phone sign-in and Photos or Music enabled. Videos and photos come from your own and shared albums. Add media to an album first if it only appears in the timeline. Music lists tracks by title.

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

1. Enter your HTTPS server address on Apple TV and choose **Sign in with your phone**. If prompted to update, upgrade your Stube server first.
2. Scan the QR code or open the displayed address on your phone and enter the short code. Sign in to the right household. Approve only when the code matches the TV. If it expires, request another code on the TV.
3. Choose **Photos and videos** and open an album, or choose **Music**. Only approved libraries appear. Select a photo for a full-screen preview or a video or track for playback. Use Back to return. Playback requires a format supported by Apple TV.
4. Anyone using this TV can reopen your libraries. Leaving the app stops playback but keeps you signed in. Choose **Account → Sign out** to remove access. If the TV is offline, also end the session in Stube settings.

If you created an access token for an earlier TV build, revoke it under **Settings → App passwords and tokens → Access tokens**.

## Checks

From the repository root on macOS with Xcode 27 and XcodeGen, run `make tv-check`. It builds a disposable copy of this app and its Swift dependency outside the repository with Debug tvOS simulator signing for team `WPW3QSLZ2F`, verifies the binary's simulator `application-identifier` is `WPW3QSLZ2F.dev.getstube.tv`, and removes the copy. It does not launch a simulator or use your Keychain.

Run `swift test` on macOS for request, authorization, paging and AVFoundation checks. The playback fixture uses one second of silence and makes no network requests.
