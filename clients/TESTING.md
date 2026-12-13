# Testing the mobile apps

Automated coverage: `make dart-check` runs `flutter analyze --fatal-infos` and
`flutter test` for every Flutter member, and `dart test` for the pure-Dart
packages. `integration_test` suites need a device or simulator and are not part
of `make check`; the design (mobile-apps D10) describes how they start a
throwaway server.

Everything below needs a person with a device.

**Prerequisite:** the checks under "Sign-in" need the sign-in entrypoint, which
arrives with the onboarding screen (mobile-apps group 17). Until that lands,
both apps open a placeholder and the browser flow cannot be started from the
UI; the automated tests cover the client and the platform declarations.

## App storage and backups (mobile-apps design D3)

The Photos app keeps its server list and the accounts' non-secret records in
the application support directory's `stube/` folder. Automated tests check the
Android rule files, the manifest and the iOS Runner source; none of them runs
a real backup. These are manual and untested until someone does them:

- [ ] **iOS: the exclusion flag is set** — run the app once on a device or
      simulator, then check the folder's `NSURLIsExcludedFromBackupKey` (for
      example with `xattr -l` on the simulator's data container, which shows
      `com.apple.metadata:com_apple_backup_excludeItem`, or by reading the
      resource value in a debug build). Also confirm the app starts and signs
      in when the flag cannot be set: the app logs "Couldn't exclude the app's
      folder from backups" and carries on.
- [ ] **Android: cloud backup leaves the folder out** — on an Android 12+
      device run `adb shell bmgr backupnow dev.stube.photos` (backup is off in
      the manifest; temporarily set `allowBackup="true"` to exercise the rules)
      and inspect the transport's archive, or use
      `adb shell bmgr` with a local transport, and confirm nothing from
      `files/stube/` appears. Repeat on an Android 11 or older device for
      `full_backup_content.xml`.
- [ ] **Android: device-to-device transfer leaves the folder out** — transfer
      an installed Photos app to a second device (Android 12+) and confirm
      `files/stube/` is empty or absent there, and the app asks to sign in.

## Sign-in (mobile-apps group 7)

Blocked until the onboarding entrypoint (group 17) exists.

- [ ] **passkey and federation sign-in on a device** — sign in to the Photos app
      on a physical iOS 17.4+ device and on a physical Android 10+ device:
      first with a passkey, then with the upstream federation provider, then
      with password + TOTP. Each must open the platform browser (never an
      in-app webview), return through
      `https://stube.58lab.org/oauth/app-callback/photos`, and land on the
      signed-in household. Repeat for the General app and its
      `/oauth/app-callback/general` path.
- [ ] **both apps installed** — with Photos and General installed on the same
      device, sign in to one and confirm the code comes back to that app only.
- [ ] **cancel** — close the browser sheet; the app returns to the sign-in
      screen with no error and nothing stored.
- [ ] **Android browser without Auth Tab** — on a device whose default browser
      lacks Auth Tab support, sign-in still completes through Custom Tabs and
      the verified App Link.
