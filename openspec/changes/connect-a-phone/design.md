## Context

App passwords are account credentials. Creating one needs a recent sign-in, and a module window has no reason to read or make them. Settings already lists, creates and revokes them. Hub hosts the Calendar and Contacts web bundles and refuses `ctx.openModule`. It has no Settings page for app passwords.

## Decisions

**One deep link.** Both modules call the existing `ctx.openModule("system:settings", "/app-passwords?connect=<module id>")`. The web contract does not change, but the desktop's `openModule` knows only the household's modules today, so it also gets the system apps that deep links already open. Any module that serves CalDAV or CardDAV can use it. An app that the server does not list with one of those protocols gets the ordinary Settings section.

**One web view.** `AppPasswords.svelte` takes an optional `app`. With it the list holds only the current household's passwords that can read that app, creation asks for a name alone, and the setup values and steps appear. Without it the section is as before. Request, retry, revoke and address code stay in one place.

**One Hub page.** The bridge passes `openModule` to a handler of the app. Hub accepts only the settings route above, and only for the module whose page asked, then pushes `ConnectPhonePage`. Every other target stays `unavailable`, but for a contact by its ID (change `calendar-birthdays`). The page sends the module nothing back, so a module never sees a password. A Hub that is too old refuses the call, and the module then names the place in web Settings.

**Step-up unchanged.** The web shell asks for a fresh sign-in as it does for Settings. Hub tries with its session and, on `urn:stube:problem:step-up-required`, repeats the creation once inside the existing `StepUp`. The refused answer is stored under its idempotency key, so the repeat uses a new one. An uncertain answer keeps the key. In the web shell only `ctx.api.fetch` knows the new key, so it remembers which key replaced a caller's own. A caller that repeats its request after a lost reply then reaches the attempt that may have run, and a second refusal is replaced again. This holds for every request that asks for a fresh sign-in.

**No unseen password.** While a creation runs, its dialog or page stays open, for 30 seconds at most. After that the person may close it, which stops the request. Every creation without a final answer reloads the list and says that an unused password may exist and how to remove it.

**Unavailable setup.** A failed discovery request shows an error with a retry instead of the ordinary section. At the window limit `openModule` rejects with a `QuotaExceededError`, so an app adds no second message to the one the desktop shows.

**Address.** `public_url` from discovery, then `/dav/<module id>/`. The slash is part of the CalDAV and CardDAV routes. Other protocols keep their address without one. The setup says that a phone cannot use a loopback or plain http address, and who can change it.

## Data

No table, event or file changes. The password lives in memory while its page or dialog is open. It reaches the clipboard only on the person's tap and never a log, route or module message.

## Risks / Trade-offs

- No phone has been tried against the current CalDAV and CardDAV profile. The guides keep saying so.
- Settings names in iOS move between versions. The steps follow Apple's current user guide.
- A lost creation reply can leave an unused password. A retry with the same key returns the same one. Otherwise the reloaded list shows it.
- Apple's current iPhone guide gives two paths for a CardDAV account: **Contact Accounts → Other** and **Contacts Accounts → Add Other Account**. The setup uses the first.

SDK surface: the web contract is unchanged. The Dart `ModuleBridgeHandlers` and `ModuleWebViewHost` gain one optional callback, which is additive.
