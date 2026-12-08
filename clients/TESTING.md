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
