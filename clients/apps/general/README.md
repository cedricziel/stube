# general

The Stube General app (mobile-apps design D1).

It connects to a Stube server, signs in through the server's own pages in the platform browser, keeps the session in the keystore, restores it on launch and signs out on request (mobile-apps group 40). Once signed in it reads the household's modules and builds its navigation from their `ClientSurface` (task 25.1), refreshing when the app returns to the foreground; Files runs inside the app as web content (task 25.5, `lib/modules/web_module_mount.dart`): `main` passes `HostPageAssets.load` as `loadHostPage`, a test that passes nothing keeps every module in the browser; every other module's page offers Open in browser, and Settings → Modules lists every enabled module from the same list (25.2). Settings → Household switches the active household (25.2c). Live module events (25.3) are still to come. See `docs/general-modules.md`. Signing out and switching household clear the webview's cookie store (`lib/web_session_cleanup.dart`, task 25.4), so a web session cannot outlive the account or household it was made for. It keeps one account at a time and has no account picker.

Run the workspace checks from the repository root: `make dart-check`. The real-browser sign-in on a device is a manual check in `clients/TESTING.md`.
