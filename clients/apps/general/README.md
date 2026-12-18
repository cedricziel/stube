# general

The Stube General app (mobile-apps design D1).

It connects to a Stube server, signs in through the server's own pages in the platform browser, keeps the session in the keystore, restores it on launch and signs out on request (mobile-apps group 40). Once signed in it reads the household's modules and builds its navigation from their `ClientSurface` (task 25.1), refreshing when the app returns to the foreground; a module's page is a placeholder until module hosting ships (groups 22 and 24). Live module events (25.3), the module index and the household switcher (25.2) are still to come. It keeps one account at a time and has no account picker.

Run the workspace checks from the repository root: `make dart-check`. The real-browser sign-in on a device is a manual check in `clients/TESTING.md`.
