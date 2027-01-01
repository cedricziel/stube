# Spec Delta: general-app

## Purpose

Defines the General app's shell: its own sign-in and account, navigation built from the household's module surfaces, the module index required for hosted HTML5 software, household switching, links in the web URL scheme, and share intents.

## ADDED Requirements

### Requirement: General starts from a real account

The General app SHALL verify its private folder is excluded from device backups before it creates or reads any account file, restore accounts through `AccountSessions`, and route by the result: a live session opens the signed-in page, a signed-out account shows its server's sign-in, an unusable account or folder shows a retryable state, and no saved server shows the connect page. It SHALL delete nothing to resolve a state.

#### Scenario: Find the installed app

- **WHEN** a person looks for the General app on their phone
- **THEN** its launcher label and app title read "Stube Hub" and its account messages use the same name

#### Scenario: Launch with a live session

- **WHEN** the person launches the app and one account restores as live
- **THEN** the signed-in page opens with the account's saved name and the server's name, and no sign-in is asked

#### Scenario: Launch with a signed-out account

- **WHEN** the account's refresh token is no longer in the keystore
- **THEN** the sign-in step of that account's server shows, and the account's record and folder are untouched

#### Scenario: The folder cannot be kept out of backups

- **WHEN** the backup exclusion cannot be verified
- **THEN** the app shows a retryable "can't use this phone's storage" state, creates no account file, and a retry checks the exclusion again

#### Scenario: An account is locked by another task

- **WHEN** another task holds the account's lock during restore
- **THEN** the app shows a retryable state and deletes nothing

#### Scenario: A first run

- **WHEN** no server is saved
- **THEN** the connect page shows, and nothing is stored until a server is validated

### Requirement: General signs in through the server's own pages

The General app SHALL ask for sign-in with its own callback `dev.stube.general.auth:/oauth/callback` and the scopes of the modules it hosts, through the platform browser, and SHALL keep the account only when the whole sign-in checks out. A sign-in that ends without an account SHALL say so in one plain line and change nothing that was saved.

#### Scenario: Sign in

- **WHEN** the person connects to `home.example.org` and signs in
- **THEN** the refresh token is in the keystore, the account record is saved and the signed-in page opens

#### Scenario: The browser is closed

- **WHEN** the person closes the browser before finishing
- **THEN** the step says the sign-in didn't complete, offers Sign in again, and nothing is saved

#### Scenario: The sign-in cannot be kept

- **WHEN** the server finishes the sign-in but the account cannot be stored on the phone
- **THEN** the app says nothing was kept and the previous state, if any, is unchanged

#### Scenario: Reuse a saved server address

- **WHEN** the person opens Saved servers on the address form
- **THEN** Hub lists only saved server origins and choosing one fills the editable field without contacting a server or starting sign-in
- **AND** dismissing the list preserves the draft, Connect follows the usual address checks and the list is unavailable when no server is saved

#### Scenario: Find a saved address

- **WHEN** a person has at least three saved servers and types in the saved server filter
- **THEN** Hub SHALL match the trimmed text against canonical origins without regard to case or contacting a server, and indicate when nothing matches
- **AND** Clear or Escape SHALL restore all choices, dismissal SHALL discard the filter without changing the address draft, and selecting a result SHALL still require Connect

#### Scenario: Copy a saved address before sign-in

- **WHEN** a person chooses Copy beside a saved server
- **THEN** Hub SHALL close the list, write only the chosen canonical origin to the clipboard and report success or failure
- **AND** Hub SHALL preserve the draft, never read the clipboard, contact no server and start no sign-in

### Requirement: General signs out only after the person confirms

The signed-in page SHALL offer Sign out. After a confirmation that can be cancelled, the app SHALL sign the account out through `AccountSessions.signOut` and return to that server's sign-in step. A blocked or partial sign-out SHALL be said plainly and keep the session when its secret may still be live.

#### Scenario: Cancel

- **WHEN** the person opens the confirmation and cancels
- **THEN** the session, record and secret are unchanged

#### Scenario: Sign out

- **WHEN** the person confirms
- **THEN** the refresh token is revoked best effort and deleted, the account's record is removed, and the server's sign-in step shows

#### Scenario: Sign-out cannot take the account lock

- **WHEN** another task holds the account's lock
- **THEN** the app says the sign-out didn't happen, the session stays signed in, and the person can try again

#### Scenario: Sign-out keeps navigation closed

- **WHEN** a person confirms sign-out and clearing the web session takes time
- **THEN** they cannot reopen a module during sign-out, and the app returns to sign-in when cleanup finishes

#### Scenario: Sign-out clears the web session

- **WHEN** the sign-out completes
- **THEN** the webview cookie store is cleared through `AccountSignOutHooks.clearWebviewCookies`, once, after the secret is deleted, and no other credential is touched

#### Scenario: The web session cannot be cleared

- **WHEN** the account is signed out but the cookie store could not be cleared (a failed or stalled platform call, retried once)
- **THEN** the person is signed out, the sign-in step says web sign-in data couldn't be removed from this phone and that the app will try again, and the app retries when the shell next opens or returns to the foreground

#### Scenario: Sign-out is blocked

- **WHEN** the sign-out is blocked by the account lock or cannot delete the secret
- **THEN** the session stays signed in and the cookie store is not touched

### Requirement: Copy the server address from Settings

Hub SHALL copy only the displayed canonical server origin when the signed-in person chooses “Copy server address”. It SHALL neither read the clipboard nor include an account identifier, credentials, path, query or fragment.

#### Scenario: Set up another app

- **WHEN** the person chooses “Copy server address” in Settings and the clipboard accepts the address
- **THEN** Hub confirms the copy and the person can paste the origin into another app’s server field

#### Scenario: Clipboard unavailable

- **WHEN** the platform refuses the write
- **THEN** Hub reports the failure without platform details, keeps the address visible and lets the person try again

### Requirement: Share the server address from Settings

Hub SHALL offer the system share sheet only on “Share server address” and supply just the displayed canonical server origin as text. It SHALL grant no access and include no account, household, path, query, credentials or file.

#### Scenario: Send the server address to a household member

- **WHEN** a signed-in person chooses “Share server address”
- **THEN** Hub opens one sheet anchored to that control, ignores another activation while it is open and returns to Settings quietly on dismissal

#### Scenario: The share sheet fails to open

- **WHEN** the platform refuses to open the sheet
- **THEN** Hub offers another attempt and reports the failure without platform details

### Requirement: Refresh the household apps from Settings

Settings → Modules SHALL offer “Refresh apps” even when no app is enabled. While the household list is loading, the action SHALL indicate progress and accept no second request. The result SHALL update both the rows and the destinations using the same access checks as a foreground refresh.

#### Scenario: An app was enabled while Hub was open

- **WHEN** a member chooses Refresh apps after a household admin turns on an app
- **THEN** the app appears in the list and its navigation entry is available on return to the tabs

#### Scenario: Access changed

- **WHEN** the server refuses a manual refresh with 403
- **THEN** the list closes, the old actions disappear and Hub offers sign-in again

### Requirement: Navigation comes from ClientSurface

The General app SHALL build its destinations from the `surface.nav` entries of the modules returned by `GET /api/v1/household/modules`, and SHALL refresh them when the app returns to the foreground or the person retries. Window width SHALL pick the layout: the bottom bar with the existing "More" overflow when compact, a navigation rail when wide. Resizing SHALL preserve the selected destination, module route, and back stack.

#### Scenario: Household with three modules

- **WHEN** files, photos and music are enabled with nav entries
- **THEN** the bottom bar shows Files, Photos and Music with their icons, and Settings

#### Scenario: Choose from All apps on a short phone

- **WHEN** Files, Music, Photos and Tasks are enabled and the person opens More at large text sizes
- **THEN** every destination including Settings is reachable with its icon and label

#### Scenario: The picker loses a destination

- **WHEN** a refresh changes the destinations or denies access while All apps is open
- **THEN** the picker closes without allowing a stale selection

#### Scenario: An iPad window changes width

- **WHEN** a signed-in person resizes the General app from wide to compact in iPad multitasking and then widens it again
- **THEN** the rail becomes the bottom bar and returns, while the same module and route remain open and Back follows the previous history

#### Scenario: Module disabled while the app is open

- **WHEN** a household admin disables music and the app next refreshes the module list (it returns to the foreground or the person retries)
- **THEN** the Music destination disappears; if it was open, the app moves to the first destination and shows "Music was turned off"

#### Scenario: Module disabled and a live event arrives (open until the event stream ships)

- **WHEN** the app receives the `dev.stube.core.module.*` state event for music
- **THEN** the destination disappears without waiting for a foreground refresh

#### Scenario: A module the app cannot host yet

- **WHEN** the person opens the Files destination and the app has neither a native package nor a web host for it
- **THEN** the page shows Files' own icon and name, the server's name and host, and a prominent "Open in browser" that opens `<public_url>/app/files` in the platform browser, with no "later release" notice and no version, mode or full address on the page

#### Scenario: Browser sign-in and household can differ

- **WHEN** the person is on the page of a module the app opens in the browser
- **THEN** one short sentence says the browser signs in on its own and may be in a different household than Hub, so they check the household there before they upload or change anything; the page shows no household name, account name or other value the app did not read

#### Scenario: The details stay in Settings → Modules

- **WHEN** the person wants the module's version, how the app runs it or its full address
- **THEN** Settings → Modules shows them on that module's row, with the same "Open in browser", failed-open message and "Try again" as the destination page

#### Scenario: Actions stay usable

- **WHEN** the page is shown on a compact or wide window, in the dark theme, or at twice the normal text size
- **THEN** "Open in browser" keeps a touch target of at least 48 dp and an accessible name that includes the module's name, the page scrolls instead of clipping, and its text stays within a readable width

#### Scenario: Household with no navigation modules

- **WHEN** no enabled module has a nav entry
- **THEN** General shows Settings alone, with the line "No apps are turned on for this household."

#### Scenario: Module list not readable

- **WHEN** `GET /api/v1/household/modules` answers 403 `urn:stube:problem:forbidden` because the token lacks `core:read`
- **THEN** the app shows the problem view and starts sign-in again with the required scopes

### Requirement: Module index

Settings SHALL contain a "Modules" screen listing every enabled module with its name, icon, version, whether it runs natively, as web content or only in the browser, and its link base (`<public_url>/app/<module>`). Each enabled module's row SHALL offer "Open in browser", which opens the link base in the platform browser. The mode shown is the mode the app actually has for the module; the screen never claims native or web support the app lacks.

#### Scenario: Module that is off

- **WHEN** a person who may turn modules on opens the screen and a module is off for the household
- **THEN** it is listed after the enabled modules with **Turn on** and no link (change `hub-new-modules`), and no one else sees it

#### Scenario: Recognize protocol modules without tabs

- **WHEN** a module without a navigation entry advertises only CalDAV or only CardDAV
- **THEN** Modules shows a calendar or address book respectively beside its id without adding a tab
- **AND** other modules without a navigation entry retain the generic module icon

#### Scenario: Index lists web modules

- **WHEN** files runs as web content and photos natively
- **THEN** the Modules screen lists Files as "Web" and Photos as "Native", each with its version

#### Scenario: Module the app cannot host

- **WHEN** files is enabled but the app has neither a native package nor a web host for it
- **THEN** the Modules screen lists Files as "Browser", shows its link base, and "Open in browser" opens `<public_url>/app/files` in the platform browser

#### Scenario: Open in browser carries no credentials

- **WHEN** the person taps "Open in browser" on any module
- **THEN** the platform browser receives only `<public_url>/app/<module>` on the signed-in server's own origin, with no token, query or fragment, and the web app asks the person to sign in there if needed

#### Scenario: The browser cannot be opened

- **WHEN** the platform refuses or fails to open the link
- **THEN** the row says the module could not be opened and offers "Try again", which repeats the open

#### Scenario: Module turned off

- **WHEN** the household's module list marks a module as not enabled
- **THEN** the Modules screen does not list it and offers no link for it

#### Scenario: Reached from Settings

- **WHEN** the person opens Settings and taps "Modules"
- **THEN** the screen lists every enabled module of the signed-in household, including one with no navigation entry, from the same module list as the navigation, and Back returns to Settings

#### Scenario: Find an enabled app in Modules

- **WHEN** a person filters a list of multiple enabled modules
- **THEN** Hub SHALL match the trimmed text against the name or module id without regard to case, locally and in the existing order
- **AND** refreshed results SHALL exclude disabled or removed apps and explain when nothing matches
- **AND** Clear or Escape in the field or on a result action SHALL restore the current enabled list without opening an app. A focused result action SHALL retain focus when still available.

#### Scenario: Return to the only matching Hub tab from the keyboard

- **WHEN** a person submits a nonblank module filter and the only matching row offers Open in Hub
- **THEN** Hub SHALL select that tab just as the row action does, preserving its position
- **AND** an empty, ambiguous, missing, browser-only or stale result SHALL open nothing. Submitting the filter SHALL never launch a browser.

#### Scenario: Copy an app address

- **WHEN** a person chooses the copy button for an enabled app in Settings → Modules
- **THEN** Hub SHALL write only the displayed canonical app URL to the clipboard and report success or failure without opening the app or browser
- **AND** the button SHALL name the app and be absent when the address cannot be linked safely

#### Scenario: Copy a mobile shortcut link

- **WHEN** a person chooses Copy shortcut link for an enabled tab in Modules on iOS or Android
- **THEN** Hub SHALL copy only its canonical app address encoded once in the private-use wrapper, report success or failure, and neither read the clipboard nor open a destination
- **AND** Hub SHALL omit the action for apps without a tab or an address the private link reader accepts and on other platforms
- **AND** opening a copied shortcut on Android SHALL still require review before selecting a tab

#### Scenario: Send an app address

- **WHEN** a person chooses Share for an enabled app with a safe web address in Modules
- **THEN** Hub SHALL send only the displayed address as text to the system share sheet anchored to that app’s button
- **AND** Hub SHALL ignore further share requests while the sheet is open, stay quiet on cancellation and allow retry after a platform failure
- **AND** no clipboard operation, browser launch or access grant occurs

#### Scenario: Send a link from a browser-only tab

- **WHEN** a person chooses Copy or Share on an enabled app’s browser landing
- **THEN** Hub SHALL copy or share only the same canonical app address as Modules, without opening a browser or granting access
- **AND** both actions SHALL name the app and be absent when its address cannot be linked safely

#### Scenario: Open a running tab from Modules

- **WHEN** a person chooses "Open in Hub" for a running Web or Native module in Settings → Modules
- **THEN** Hub SHALL close the list and select the existing tab without resetting it or opening a browser
- **AND** the action SHALL name the app for screen readers, remain separate from "Open in browser", and be unavailable for browser-only modules, missing tabs and stale account or household state

#### Scenario: Actions follow the list

- **WHEN** a refresh no longer lists a module, answers 403 or 401, or the account changes
- **THEN** that module's destination, row, link and any "could not be opened" message are gone, and no "Open in browser" action remains for it

#### Scenario: A refresh fails but the list is still good

- **WHEN** a refresh fails for another reason, such as the server being unreachable
- **THEN** the destinations and rows from the last good list stay, with a quiet "Couldn't refresh your apps." message

### Requirement: Files runs as web content in the signed-in session

The General app SHALL show the Files destination as the real Files web bundle when the server authorizes the session for it with a bundle the app's bridge can run, mounted only in the signed-in account and household, and SHALL host no other module as web content. A web session SHALL open only after the previous one's cleanup settled.

#### Scenario: Files opens in the app

- **WHEN** the signed-in person opens the Files destination and the manifest authorizes Files with a compatible bundle
- **THEN** the Files bundle mounts after the app confirmed the web session belongs to the account and household, shows the app's loading state until then, follows the app's theme and runs at the route it last showed

#### Scenario: A message from Files

- **WHEN** Files reports a failure or a confirmation through `ctx.toast`
- **THEN** the person sees it as the app's toast, and nothing is shown after the mount ended

#### Scenario: A link from Files

- **WHEN** a Files page links to another origin or to a sign-in page
- **THEN** the platform browser opens the bare URL and the web session of the app stays unchanged

#### Scenario: Choosing files to upload on Android

- **WHEN** the person taps Files' "Upload files" on Android and the mounted Files page is still the verified page of the active account and household
- **THEN** the system document picker opens for one file or several as the input asks, limited to the input's valid MIME types, and the chosen files reach the page for that one request

#### Scenario: Cancelling or leaving the picker

- **WHEN** the person cancels the picker, or the mount ended, the account signed out or the household changed before or while it was open
- **THEN** no file reaches the page, and the app opens no picker for a page that is no longer the verified Files page

#### Scenario: Choosing files on a Mac

- **WHEN** a hosted page on macOS asks for one file, several files or a folder, and it is still the verified page of the active account and household
- **THEN** the file window of macOS opens for just that, one window at a time, the page can read what the person chose and nothing else, and cancelling tells the page so
- **AND** a choice that comes back after the mount ended, the account signed out or the household changed reaches no page

#### Scenario: Selection stays narrow

- **WHEN** a page asks for a camera or capture, to save a file, or for a file by a path
- **THEN** the app selects nothing; the app reads only the files the person picked, through a read grant that ends with the app, asks for no storage permission, writes nothing and sends no file content over the bridge

#### Scenario: Files cannot load

- **WHEN** the handoff or the manifest fails
- **THEN** the page says Files couldn't be opened, offers "Try again" and "Open in browser", and "Try again" asks for a new handoff code and manifest

#### Scenario: Files is denied

- **WHEN** the manifest says the session may not read Files
- **THEN** the page says the person has no access to Files in this household, loads nothing and offers no browser fallback

#### Scenario: The web session is not the app's

- **WHEN** the webview holds the web session of another account or household
- **THEN** nothing is loaded, the web session is ended and the page says so with "Try again"

#### Scenario: Files has no bundle the app can run

- **WHEN** the manifest has no Files bundle, or one that needs a newer app
- **THEN** the destination is the browser landing with its "Open in browser", Settings → Modules lists Files as "Browser" and nothing is loaded

#### Scenario: Settings tells the truth

- **WHEN** the person opens Settings → Modules
- **THEN** Files is "Web" only while its bundle is mounted, otherwise "Browser", Photos is "Native" only while its library is mounted (otherwise "Browser"), and every other module is "Browser"

#### Scenario: The last web session could not be removed

- **WHEN** a clear of the web session cookie failed earlier and still fails
- **THEN** no web session is opened, the page says so with "Try again", and Files loads once a clear succeeds

#### Scenario: The mount ends with its session

- **WHEN** the person signs out, switches household, Files is turned off, or the shell is closed
- **THEN** the Files page is blank at once, no later reply of it shows anything, a sign-out or switch clears the cookie store as before, and the next mount opens a new web session for the account and household then active

#### Scenario: The next page waits until the last one has closed

- **WHEN** the person opens a module while the page of an ended mount is still there
- **THEN** no web session and no page is opened until that page is gone, and the app keeps closing it meanwhile
- **AND** when it is still there after a short limit, nothing is opened and the page says so with "Try again", which closes it again first
- **AND** a sign-out and a household switch finish without waiting for it, and after a second switch only the household then active is opened

#### Scenario: A late end cannot clear the next sign-in

- **WHEN** a mount that ended finishes ending after the person signed in again
- **THEN** it does not clear the cookie store the new sign-in's web session uses

#### Scenario: Another tab and back

- **WHEN** the person opens Settings and returns to Files
- **THEN** Files is where they left it, with no new web session

#### Scenario: Back inside Files

- **WHEN** the person has opened a folder inside Files and presses Back
- **THEN** Files returns to the previous folder, and only when there is none does Back leave Hub

#### Scenario: Back where the system has none

- **WHEN** the person has opened a folder or a file inside Files on a device without a system Back
- **THEN** Hub's top bar shows Back, which returns to the previous view and is gone at the first one
- **AND** Files' own step from a folder to its parent reads Up a folder, so it does not pose as a second Back

### Requirement: Send a photo copy from Hub

Hub SHALL offer the Photos viewer's Send copy action for a loaded still. It SHALL show the metadata warning and optional JPEG metadata removal before downloading the original. Only confirmation may start the account-bound read. A refusal or a session that ends before handoff SHALL open no share sheet. Hub SHALL use the shared temporary-file cleanup and SHALL NOT itself read or add to the device library.

#### Scenario: Save from the iOS share sheet

- **WHEN** a member picks the share sheet's save action for a copy on an iPhone
- **THEN** iOS asks to add to Photos with the add-only reason Hub declares, no read access, and Hub keeps running

#### Scenario: Confirm before sending

- **WHEN** a member opens Send copy and goes back
- **THEN** no original is requested and no share sheet opens

#### Scenario: Send one file

- **WHEN** a member confirms Send copy for a photo they can read
- **THEN** the system sheet receives one temporary file and the app removes its copy after the sheet closes

#### Scenario: Original is denied

- **WHEN** the server refuses the original after showing a preview
- **THEN** Hub says nothing was shared and opens no share sheet

### Requirement: Photos runs natively in the signed-in session

The General app SHALL show the Photos destination as the household's real Photos library when the server authorizes the session for Photos and the app's compiled-in Photos package satisfies the server's web contract, mounted only for the account and household the app holds, with the same Library views as the Photos app. Browsing SHALL read only the household's library: it SHALL NOT read the device's photo library, start or schedule a backup, or ask for a device permission.

#### Scenario: Photos opens in the app

- **WHEN** the signed-in person opens the Photos destination, the manifest authorizes Photos and `GET /api/v1/me/session` names the account and household the app holds
- **THEN** the person sees the library's months and photos the server returns for them, read with the app's own token for that household, and not another member's private photos

#### Scenario: Opening a photo

- **WHEN** the person taps a photo in the library
- **THEN** the same still preview the Photos app shows opens for it, and it ends with the account's session

#### Scenario: Photos is denied

- **WHEN** the manifest says the session may not read Photos, or the token may not read the manifest or the session
- **THEN** the page says the person has no access to Photos in this household, requests no photo, and offers no browser fallback

#### Scenario: The manifest or session is not the app's

- **WHEN** the manifest names another household, or `GET /api/v1/me/session` another account or household, than the app holds
- **THEN** nothing is requested from the library and the page says Photos wasn't opened, with "Try again"

#### Scenario: Photos cannot be hosted natively

- **WHEN** no Photos package is compiled in, the package's contract range does not admit the server's, or the manifest has no Photos entry
- **THEN** the destination is the browser landing with its "Open in browser", Settings → Modules lists Photos as "Browser", and nothing is loaded

#### Scenario: Photos cannot load

- **WHEN** reading the manifest or the session fails, or the token is refused after one refresh
- **THEN** the page says Photos couldn't be opened and offers "Try again", or "Sign in again" when the sign-in ended, and shows no photo from an earlier attempt

#### Scenario: The mount ends with its session

- **WHEN** the person signs out, switches household, Photos is turned off, or the shell is closed while a read is in flight
- **THEN** the library is gone at once, no later answer shows a photo or a failure, and the next mount reads for the account and household then active

#### Scenario: Browsing asks for nothing from the device

- **WHEN** the person opens Photos in Hub for the first time
- **THEN** no device-permission prompt appears, no backup starts, and the app's declared permissions are unchanged

### Requirement: Links in the web URL scheme open in the app

The app SHALL accept a web URL `<public_url>/app<deep_link>`, where `deep_link` is a module-qualified `ClientSurface` route, as the link `dev.stube.general:/open?url=<encoded web URL>`, as a universal link in builds whose app-link domain is the instance's own, or pasted or shared by the person. It SHALL pick the account for the origin and the module whose route matches the path after `/app`, pass the module-relative route, and SHALL open other paths in the platform browser.

#### Scenario: Link to a photo

- **WHEN** the person opens `dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Fphotos%2Fasset%2Fstube%3Aphotos%3Aasset%3A0190…`
- **THEN** the app opens the photos viewer for that asset, with module-relative route `/asset/stube:photos:asset:0190…`, in the household of the account signed in to `home.example.org`

#### Scenario: Link to an object the person cannot see

- **WHEN** the linked asset is private to another member and the photos API answers 404 `urn:stube:problem:not-found`
- **THEN** the viewer shows "Not found" and nothing about the asset

#### Scenario: Unknown server

- **WHEN** a link names an origin with no signed-in account
- **THEN** the app offers to add that server and opens the link after sign-in

#### Scenario: Unknown path

- **WHEN** a link's path is `/app/system/settings` or matches no module route
- **THEN** the app opens the URL in the platform browser

#### Scenario: Link to another household

- **WHEN** a link's object belongs to household B while the app is in household A, and the API answers 404 `urn:stube:problem:not-found`
- **THEN** the app shows "Not found in <A>" and offers to switch household when the account is a member of other households

### Requirement: An album link opens in the native Photos tab

While Hub has a native Photos tab, it SHALL open a canonical album address of the signed-in server, `<public_url>/app/photos/album/<global id>` or the web app's own `/app/photos/albums/<global id>`, in that tab wherever it accepts an app address. Hub SHALL check the address without a request and SHALL never fetch it. Photos SHALL read the album as the signed-in account in the active household and SHALL decide access.

#### Scenario: Address that is not a plain album link

- **WHEN** an address has another origin, user information, a query, a fragment, an extra segment or an id that is not in the form of an album id, or Hub has no native Photos tab
- **THEN** Hub SHALL handle it as any other link it does not host

#### Scenario: Open an album link

- **WHEN** a person opens the address of an album they own
- **THEN** Hub SHALL select Photos and show that album, replacing an album or Search page already open there
- **AND** Back to Albums SHALL show the album list, and leaving Albums SHALL show the Library

#### Scenario: Album the account cannot read

- **WHEN** Photos answers that the album is missing or denied
- **THEN** Photos SHALL show "Not found", nothing about the album, and a way to the album list

#### Scenario: Album link fails for now

- **WHEN** Photos cannot answer
- **THEN** Photos SHALL offer Retry, and a retry that succeeds SHALL show the album
- **AND** a link opened while the server asked Photos to wait SHALL open by itself when the wait ends

#### Scenario: Photos can't run in Hub

- **WHEN** the server's Photos can't run in this Hub
- **THEN** the Photos tab's "Open in browser" SHALL open the album's address, not the start of Photos

### Requirement: A photo link opens in the native Photos tab

Hub SHALL open `<public_url>/app/photos/asset/<global id>` under the rules for an album link. Photos SHALL read the item before it requests an image, and SHALL show a photo in the Library's viewer without neighbouring photos.

#### Scenario: Open a photo link

- **WHEN** a person opens the address of a photo they can see
- **THEN** Hub SHALL select Photos and show it with the viewer's own actions, and Back SHALL show the Library

#### Scenario: Photo the account cannot read

- **WHEN** Photos answers that the photo is missing, hidden or denied
- **THEN** Photos SHALL show "Not found" and SHALL request no image

#### Scenario: The link names a video

- **WHEN** the item is a video
- **THEN** Photos SHALL play it as it does from the Library

### Requirement: The iOS private-use link opens an app tab or a page

On iOS, General SHALL accept `dev.stube.general:/open?url=<percent-encoded web URL>`, and nothing else on its private-use scheme, and SHALL open the decoded web URL as a pasted link is opened, so the signed-in server, the active household's manifest and its lookup decide whether it opens. The link SHALL never be fetched or used as a redirect, SHALL stay out of logs and messages, and SHALL share nothing with the claimed HTTPS sign-in callback.

#### Scenario: Shortcut to an enabled app

- **WHEN** the decoded URL exactly matches an enabled tab's address from Modules on the signed-in server
- **THEN** Hub SHALL select that tab after loading the active household, even without Files, preserving any mounted page. A browser destination SHALL wait for confirmation. Hub SHALL never launch the supplied address or resolve it as a Files object.
- **AND** a missing tab, different origin, query or extra path SHALL NOT select an app by prefix.

#### Scenario: Link while the app is closed

- **WHEN** the person is signed in, the app is not running, and they open `dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190…` for the signed-in server
- **THEN** the app starts, waits for the household's modules, and shows that folder in the Files tab once the manifest and lookup confirm it

#### Scenario: Link while the app is open

- **WHEN** the same link arrives while Hub is running, whichever screen it shows
- **THEN** Hub closes Settings screens above the tabs and shows the folder or file in Files

#### Scenario: Link that is not a Hub link

- **WHEN** the link is not in the exact shape the Android review also requires (see "The app's own link is reviewed before it opens"): a host, another path, no `url`, more than one `url`, a fragment or another parameter, an address that is not percent-encoded once, malformed escapes or UTF-8, a space or control character, or more than 2048 decoded characters; or its `url` is not a web address
- **THEN** Hub opens nothing, sends nothing anywhere and says the link is not one Hub can open, without repeating it

#### Scenario: Link that the server side refuses

- **WHEN** the web URL is for another server, a route no enabled app declares or another household's object, or the session may not read Files
- **THEN** Hub shows the same refusal "Open a link" shows and Files does not move

#### Scenario: Page another app declares

- **WHEN** the web URL names a page that an enabled app with a tab declares, as `hub-handoff` specifies
- **THEN** Hub SHALL select that app and show the page

#### Scenario: Same link twice

- **WHEN** the link that is being checked arrives again
- **THEN** Hub checks and opens it once

#### Scenario: Newer link

- **WHEN** a different link arrives while an earlier one is being checked
- **THEN** only the newer link can open anything

#### Scenario: Link with no one signed in

- **WHEN** the link arrives while nobody is signed in, or the app is showing a sign-in
- **THEN** it is dropped on the spot, and signing in afterwards opens nothing

#### Scenario: Link that waited too long

- **WHEN** the link arrives before the shell exists and is not taken within 60 seconds, or the person signs out or switches household first
- **THEN** it is dropped and opens nothing

### Requirement: A tapped HTTPS link for the signed-in server opens in the app on iOS

For iOS builds associated with the server’s domain, Hub SHALL select an enabled tab for its exact Modules address, open Files objects only after the same origin, manifest and lookup checks as pasted links, and hand unsupported `/app/…` links to the browser unchanged. Hub SHALL never fetch, follow, log or use the link as a Flutter route. The separate sign-in callback SHALL take priority.

#### Scenario: Tap an app address

- **WHEN** iOS delivers an exact Modules address on the signed-in server for an enabled tab in this household
- **THEN** Hub SHALL wait for the module list, close Settings screens and select the tab without replacing its mounted page or resolving a Files object
- **AND** a browser tab SHALL wait for confirmation and suppress a returned link for ten seconds after launch

#### Scenario: Tap while the app is closed

- **WHEN** the person is signed in, the app is not running, and they tap `https://home.example.org/app/files/folder/stube:files:folder:0190…` for the signed-in server
- **THEN** the app starts, waits for the household's modules, and shows that folder in the Files tab once the manifest and lookup confirm it

#### Scenario: Tap while the app is open

- **WHEN** the same link is tapped while Hub is running, whichever screen it shows
- **THEN** Hub closes Settings screens above the tabs and shows the folder or file in Files

#### Scenario: Page that Hub does not handle

- **WHEN** the link is `https://home.example.org/app/photos/…`, a Files place the server does not declare, a link with a query, or the server's Files has no page Hub can run
- **THEN** Hub opens that exact URL in the platform browser, sends no request to the server first, and does not take the link back if the system returns it within ten seconds

#### Scenario: Link on another server

- **WHEN** the link's host is not the signed-in server
- **THEN** Hub opens it in the platform browser and does not read Files, its manifest or its objects

#### Scenario: Files link Hub may not open

- **WHEN** the session may not read Files, the household cannot see the object, Files is off, the lookup fails or the sign-in ended
- **THEN** Hub tells the person why, leaves Files where it was and does not open the browser, so a refusal is never hidden by sending the link elsewhere

#### Scenario: Link that is not a plain app link

- **WHEN** the link carries user information, a port other than 443, a scheme other than `https`, whitespace or a control character, is over-long, or its path is not `/app` or under `/app/`
- **THEN** Hub opens nothing, sends nothing anywhere and says the link is not one Hub can open, without repeating it

#### Scenario: Sign-in callback

- **WHEN** the system delivers the claimed sign-in callback
- **THEN** only the sign-in attempt receives it, and the link intake never sees it

#### Scenario: Stale or superseded link

- **WHEN** the link arrives while nobody is signed in, or waits longer than 60 seconds for session restoration, or the person signs out or switches household while it is checked
- **THEN** it is dropped and opens nothing, in Files or in the browser

### Requirement: A reviewed app address opens its tab

Settings SHALL show the shared link icon for Open a link, distinct from Modules and Files. On the existing Open a link screen, Hub SHALL also accept the exact address shown in Modules for an enabled destination on the active server. This action SHALL only select that tab, preserving its current page. Files object links still require manifest and lookup checks.

#### Scenario: App tabs without Files

- **WHEN** a household has an enabled tab with a canonical app address and no hosted Files destination
- **THEN** Settings SHALL offer Open a link for app addresses, omit Files from its instructions and refuse Files object links before any request
- **AND** this includes households with only browser tabs. Settings SHALL omit Open a link when no tab has a usable address and Files is unavailable.

#### Scenario: Inspect a pasted shortcut

- **WHEN** a person pastes a Hub shortcut into Open a link, including when replacing shared text, and chooses Review shortcut or presses Go
- **THEN** Hub SHALL decode the private link once and display its editable web address without a lookup, tab change or browser launch. Only a separate Open action SHALL submit the displayed address for the usual checks.
- **AND** malformed or nested shortcuts SHALL stay in the field with an error and trigger no request. Hub SHALL NOT decode an untouched shared address again.

#### Scenario: Send an app address from review

- **WHEN** Open a link on iOS or Android displays the exact Modules address of an enabled tab on this server, including after Review shortcut
- **THEN** the person can copy or share the plain web address or copy its Hub shortcut without selecting the tab, launching a browser or making a request, even without Files
- **AND** a foreign address, extra path, query, fragment or unavailable destination offers no app actions

#### Scenario: An app address arrives

- **WHEN** a person pastes an app address or receives it for review from another app
- **THEN** only choosing Open selects the matching tab, without requesting an object, pushing a route or launching a browser

#### Scenario: First visit to a native app

- **WHEN** the person chooses Open for an enabled native destination they have not yet visited
- **THEN** Hub SHALL select the tab and run the same session and manifest checks as a direct tab visit
- **AND** a denial SHALL show the normal access message without reading library data or launching a browser
- **AND** if the server is incompatible, Hub SHALL show the normal browser landing without launching it

#### Scenario: A reviewed app address has a browser tab

- **WHEN** a person chooses Open on the exact Modules address of a browser-only destination
- **THEN** Hub SHALL show that app’s existing browser landing and wait for an explicit Open in browser action
- **AND** only that action SHALL send the canonical module URL to the platform browser, without credentials or a household token

#### Scenario: An address does not match a tab

- **WHEN** the server or household changed, the app is unavailable or has no tab, or the address contains credentials, a query, a fragment or a path alias
- **THEN** the app address selects nothing and opens no browser

### Requirement: A pasted Files link opens in Files

While the app hosts Files, Settings SHALL offer "Open a link", where the person pastes a canonical Files folder or file link of the signed-in server (`<public_url>/app/files/folder/<global id>` or `/file/<global id>`) and the app opens it in the Files page, but only after the manifest and the active household's lookup confirm it. The app SHALL read no clipboard and send the token to no address but its own server.

#### Scenario: Copy a Files shortcut before opening

- **WHEN** Open a link on iOS or Android shows a valid Files folder or file address on the signed-in server and Hub hosts Files
- **THEN** choosing Copy shortcut link writes the canonical address in the private scheme without opening it, checking access or making a request. Opening the shortcut still requires the usual access checks.
- **AND** clearing the field, entering a foreign or invalid address, or receiving a refusal removes the action.

#### Scenario: Send the web address behind a Files shortcut

- **WHEN** a person reviews a Files shortcut or enters a Files link eligible for shortcut copying
- **THEN** Copy address and Share address use only the canonical web address of the displayed folder or file. Neither action opens the item, grants access or asks the server about it.
- **AND** an unreviewed shortcut, invalid or foreign link, or refused item offers neither action. A failed share can be retried without opening the link.

#### Scenario: Folder link

- **WHEN** the person pastes `https://home.example.org/app/files/folder/stube:files:folder:0190…` for the signed-in server and the household can see that folder
- **THEN** the Files tab shows that folder and Back returns to the folder Files showed before

#### Scenario: Files is still opening

- **WHEN** a verified link arrives after the host page was rendered but before Files is ready
- **THEN** Hub waits for the verified page to be ready before sending the route, and Back returns to the previous folder

#### Scenario: Folder the household cannot see

- **WHEN** the lookup does not return the object, because it is missing, private to another member or in another household
- **THEN** the screen says the folder or file is not available in the active household, Files does not move and the pasted text stays

#### Scenario: Files denied

- **WHEN** the manifest lists Files as not authorized, or the lookup is refused with 403
- **THEN** the screen says the person has no access to Files in the household, and nothing is shown

#### Scenario: Only a plain canonical link is checked

- **WHEN** the pasted text is not one link, names another origin or scheme, carries user information, a query or a fragment, has a segment that could leave `/app/files`, or has an id that does not match the route's kind
- **THEN** the app refuses it before any request and the message never repeats what was pasted

#### Scenario: Late answers open nothing

- **WHEN** the screen closes or the household changes while the check runs
- **THEN** nothing is shown in Files

#### Scenario: Replace an incorrect link

- **WHEN** the person chooses "Clear link" beside a pasted or shared address
- **THEN** the app removes the text and any error, focuses the empty field and makes no request
- **AND** the control is absent when empty and disabled while a lookup is running

#### Scenario: Clear a link from the keyboard

- **WHEN** the person presses plain Escape with a nonempty editable link and focus in the field or on a copy, share, review or open action
- **THEN** Hub does the same as "Clear link" and keeps the screen open
- **AND** the shortcut leaves a lookup in progress alone

### Requirement: A link shared to the app is reviewed before it opens

On Android Hub SHALL accept plain text only from the Share sheet. It MAY hold text in memory while restoring an existing session. Hub SHALL discard shares when signed out, on failed restoration or when the account or household changes, including during delivery. Hub SHALL show the text for review without logging it and apply the pasted Files link checks only when the person chooses Open.

#### Scenario: Share an app address without Files

- **WHEN** Files is unavailable and a signed-in person shares an enabled tab’s exact address with Hub on Android, either alone or as the only web address in a message
- **THEN** Hub SHALL offer review without starting a lookup and perform the normal tab access checks only on Open
- **AND** other shares SHALL dismiss any previous review and show a notice, and editing the address to a Files object SHALL cause no Files lookup

#### Scenario: An oversized share cannot open a partial link

- **WHEN** another app shares more than 2048 characters, even if the first part is a valid Files link
- **THEN** Hub shows a length error and an empty field and opens nothing

#### Scenario: Share a Files link

- **WHEN** the person shares `https://home.example.org/app/files/folder/stube:files:folder:0190…` to Stube Hub from another app, while signed in to `home.example.org`
- **THEN** the "Open a link" screen shows the link in its field, no request is made, and choosing Open opens the folder exactly as a pasted link does

#### Scenario: Cold and warm starts

- **WHEN** the share starts the app, or arrives while the app is running or in the background
- **THEN** the screen is shown once the household's modules are known, and a newer share replaces the screen of an older one

#### Scenario: Not signed in

- **WHEN** a link is shared while no account is signed in
- **THEN** nothing is shown or kept, and signing in afterwards shows nothing

#### Scenario: No replay

- **WHEN** the person closes the screen, signs out, switches household or brings the app back from Recents
- **THEN** the shared text does not open or reappear

#### Scenario: Extra words, another server or another type

- **WHEN** the shared text carries more than one link or words around it, names another origin, or the person shares a file or image
- **THEN** the text stays in the field with the pasted-link message and nothing opens, and the text filter does not accept file streams

#### Scenario: Paste a message from another app

- **WHEN** a person pastes several lines into Settings → Open a link
- **THEN** Hub SHALL preserve line breaks so a title and an address on separate lines can be reviewed with "Use link only"
- **AND** Hub SHALL NOT join fragments across lines to form an address for opening, copying or sharing

#### Scenario: Keep one Files link or app address from a message

- **WHEN** a person reviews a message containing a single web address separated from other words by whitespace, and it matches an enabled tab on this server or a Files object on this server when Hub hosts Files
- **THEN** choosing "Use link only" replaces the message with the editable link, clears any error and returns focus to the field without a request or navigation. Only Open checks access.
- **AND** Hub offers no extraction for a bare address, multiple web addresses, a foreign or invalid link, a shortcut or text over 2048 characters

### Requirement: The app's own link is reviewed before it opens

On Android the app SHALL show the address in a link `dev.stube.general:/open?url=<percent-encoded web URL>` in the "Open a link" field, as for a shared text, and SHALL drop any other form of that scheme. Nothing SHALL be checked or opened until the person chooses Open, and then the checks of a pasted Files link apply unchanged. The link SHALL NOT sign anyone in, and its caller SHALL NOT be trusted; the link SHALL NOT be logged, replayed or routed by the framework.

#### Scenario: A shortcut to a Files folder

- **WHEN** the person taps a shortcut that opens `dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190…` while signed in to `home.example.org`
- **THEN** the "Open a link" screen shows `https://home.example.org/app/files/folder/stube:files:folder:0190…`, no request is made, and choosing Open opens the folder exactly as a pasted link does

#### Scenario: Cold and warm starts

- **WHEN** the link starts the app, or arrives while the app is running or in the background
- **THEN** the screen is shown once the household's modules are known, and a newer link or share replaces the screen of an older one

#### Scenario: Not signed in

- **WHEN** the link arrives while no account is signed in
- **THEN** nothing is shown or kept, and signing in afterwards shows nothing

#### Scenario: Not the exact shape

- **WHEN** the scheme is not exactly `dev.stube.general`, the link has an authority or a path other than `/open`, anything but one `url` value, a fragment, an address that is not percent-encoded once, malformed escapes or UTF-8, a space or control character, or more than 2048 decoded characters
- **THEN** nothing is shown, checked, shortened, repaired or kept, and an older text that was waiting is dropped too

#### Scenario: Sign-in

- **WHEN** the person signs in
- **THEN** the sign-in returns through the claimed `https` callback alone, and the private-use scheme carries no code, token or redirect

#### Scenario: Another server or another household

- **WHEN** the decoded address names another origin, or an object the active household cannot see
- **THEN** the screen refuses it with the same messages as a pasted link, and nothing is sent to the named address

#### Scenario: No replay and no routing

- **WHEN** the person closes the screen, signs out, switches household or brings the app back from Recents, or the link arrives while the app runs
- **THEN** the link does not open or reappear, and Flutter does not route it to a page of the app

#### Scenario: Sharing text still works

- **WHEN** the person shares plain text to Stube Hub
- **THEN** it is reviewed as before

### Requirement: A Files link tapped on the app-link domain is reviewed before it opens

On Android, a canonical Files folder or file link on the build-time app-link domain SHALL reach the "Open a link" field as a shared text does, once Android has verified the domain. The app SHALL take only `https` links of that domain under `/app/files/file/` and `/app/files/folder/`, in the manifest and again in the intake, and nothing SHALL be checked or opened until the person chooses Open. The link SHALL NOT sign anyone in or be logged, replayed or routed by the framework.

#### Scenario: A tapped folder link

- **WHEN** the person taps `https://home.example.org/app/files/folder/stube:files:folder:0190…` in another app, and the app-link domain of this build is `home.example.org`
- **THEN** the "Open a link" screen shows the address, no request is made, and choosing Open opens the folder exactly as a pasted link does

#### Scenario: Cold and warm starts

- **WHEN** the link starts the app, or arrives while the app is running or in the background
- **THEN** the screen is shown once the household's modules are known, and a newer link or share replaces the screen of an older one

#### Scenario: Unsupported links stay in the browser

- **WHEN** the person taps a link of the app-link domain to another module, to `/app/files` itself, to a sign-in or well-known path, or to another host, or one that is not `https`
- **THEN** the app does not appear for it and the browser opens it; an explicit intent that carries such an address to the app is not read, shown, kept or launched

#### Scenario: A link for another server

- **WHEN** the address is on the app-link domain but the signed-in server is another origin
- **THEN** the screen refuses it with the message of a pasted link for another server, and nothing is sent to either address

#### Scenario: Malformed or unsafe

- **WHEN** the address has a query, a fragment, a segment that decodes to a separator or dot segment, an id of another kind, user information, a backslash
- **THEN** it is never opened, and the screen explains the refusal or, when it is not even one link, shows nothing

#### Scenario: An oversized link cannot open a partial link

- **WHEN** the address is more than 2048 characters, even if its first part is a valid Files link
- **THEN** Hub shows a length error and an empty field, as for an oversized share, and opens nothing

#### Scenario: Access is missing or goes away

- **WHEN** the session may not read Files, the active household cannot see the object, or the person closes the screen, signs out or switches household before the lookup answers
- **THEN** the screen says so as for a pasted link, nothing opens, and nothing is shown to whoever signs in or switches next

#### Scenario: No replay and sign-in stays separate

- **WHEN** the person brings the app back from Recents after opening or closing the screen, or signs in
- **THEN** the link does not reappear, Flutter does not route it to a page of the app, and the code returns through the claimed `https` callback activity alone, which this filter does not match

#### Scenario: A build without the domain's verification

- **WHEN** Android has not verified the domain for the app, the domain is not the one the build was made for, or the build declares no domain
- **THEN** the browser opens the link as before, and Hub offers the same review through a shared or pasted link

### Requirement: Household switcher

When the account belongs to more than one household, the General app SHALL show the active household and let the person switch, rebuilding navigation for the new household.

#### Scenario: Refresh households from Settings

- **WHEN** a person chooses Refresh households, even with just one listed household
- **THEN** Hub SHALL reload memberships for that account without switching, disable selection during the request and offer only the new choices on success
- **AND** if the request fails, Hub SHALL hide stale choices and offer retry for a temporary error or sign-in when access is denied

#### Scenario: Find a household by name

- **WHEN** the person has at least three households and types in the chooser
- **THEN** Hub SHALL filter the loaded names by trimmed, case-insensitive substring without sending a request or switching households
- **AND** Hub SHALL explain when nothing matches, restore all choices on Clear or Escape in the field and discard the filter when the chooser closes
- **AND** selecting a match SHALL use the normal household switch and membership checks

#### Scenario: Switch

- **WHEN** the person switches from "Home" to "Grandparents"
- **THEN** the destinations show Grandparents' enabled modules and no cached content of Home

#### Scenario: Switch clears the old web session

- **WHEN** the token moved to the new household
- **THEN** the webview cookie store is cleared before the old page is uncovered, and no web session of the old household can be used afterwards

#### Scenario: Web session of the old household cannot be cleared

- **WHEN** the token moved but the cookie store could not be cleared
- **THEN** the switch stands, the app says the previous household's web sign-in data couldn't be removed yet, and it retries when the shell opens or returns to the foreground

#### Scenario: Switch refused or failed

- **WHEN** the switch fails, or the server refuses it because the account left the target household
- **THEN** the app stays in the current household with its destinations unchanged, says why ("You are no longer a member of <name>" takes the household off the list), and offers to try again when trying again can work; the cookie store is not touched, so the current household's web session stays usable

#### Scenario: Membership changes during switch recovery

- **WHEN** a switch is refused because membership ended
- **THEN** Hub SHALL remove that choice immediately even if the following household refresh fails
- **AND** when a refresh after a temporary switch failure no longer lists the target by id, Hub SHALL withdraw the retry and keep the active household

#### Scenario: Old household's answer arrives late

- **WHEN** a module list requested for Home answers after the account switched to Grandparents
- **THEN** the destinations keep Grandparents' modules and nothing of the late answer is shown

#### Scenario: Nothing to act on while switching

- **WHEN** a switch is running
- **THEN** the page of the old household is covered and out of reach of touch, keyboard and screen readers, so Sign out cannot start until the token moved or the switch failed

### Requirement: Android share intents reach modules

On Android the General app SHALL receive `ACTION_SEND` and `ACTION_SEND_MULTIPLE` of `application/pdf` (the only file type its filter and intake name), let the person review the share and choose an eligible module, upload each file once through the resumable upload client and hand the completed uploads, never bytes or paths, to a host that can take them. Eligible means enabled, authorized, matching every type in `surface.share_targets`, with the route in `surface.routes`.

#### Scenario: Android offers Hub for one or more PDFs

- **WHEN** another app shares one or more files with the type `application/pdf`
- **THEN** Android can offer Stube Hub for both SEND and SEND_MULTIPLE, with no storage permission or app-wide file access
- **AND** if the signed-in server has no compatible target, the review explains this before any file is copied or uploaded

#### Scenario: Share a PDF into Files

- **WHEN** the person shares a PDF from another app to Stube and only files declares `application/pdf`, then reviews the share and chooses Send
- **THEN** the app uploads the PDF once and hands the completed upload to the files share target route, where the person picks the folder

#### Scenario: Recognize a destination in Send to

- **WHEN** several modules can receive a share
- **THEN** each eligible row shows its navigation icon beside its name, using the generic module icon for missing or unknown icons
- **AND** an unauthorized module has no row or icon and selection remains explicit

#### Scenario: Nothing is read or sent before the review

- **WHEN** a share arrives
- **THEN** only `content:` streams the sender granted are kept, in memory and unread, the review names the household, the server, the files and the eligible modules, and nothing is copied or uploaded until the person chooses Send, choosing the module themselves when several are eligible

#### Scenario: Files are copied once and uploaded once

- **WHEN** the person chooses Send
- **THEN** each file is copied once into the app's private cache, uploaded once and its copy deleted, and the module's share route is opened only through a host that says it can take completed uploads (the shell's own host, for a web-hosted module whose bundle reads claims); with no such host the app drops the share before reading the file contents

#### Scenario: The hosted page takes the claims once

- **WHEN** the uploads finished, the module is web-hosted and its bundle declares web contract `^1.3` or later, and its page is not busy
- **THEN** the shell shows the module at the share target's route in a new page for the active account and household, which is told only that a share is pending and takes the claims (`name`, `type`, `blake3`, `size`, `claimExpiresAt`) once; no upload id, path or byte reaches the page, and a retry, a reload or another route never receives them again

#### Scenario: A busy module page is never replaced

- **WHEN** the finished uploads are ready but the module reports a running task through `ctx.progress`, or its close guard asks the person to stay
- **THEN** the page is left as it is, the review says the module could not take the files and stays open, and sending again, once the module is free, hands over the same finished uploads without uploading again

#### Scenario: A bundle that does not read claims takes no share

- **WHEN** the module's bundle declares a contract range that starts below `1.3`
- **THEN** it is not offered for the share, the app shows "No module accepts this type" and nothing is copied or uploaded

#### Scenario: Claims that lapse are not handed over

- **WHEN** a claim would lapse within 30 seconds of the hand-over, for instance after a wait for a busy module
- **THEN** nothing is shown, the review asks the person to share the file again, and the module is not asked a second time

#### Scenario: Share with no matching module

- **WHEN** a shared MIME type matches no enabled, authorized module
- **THEN** the app shows "No module accepts this type" and uploads nothing

#### Scenario: Upload rejected for quota

- **WHEN** the shared file's upload answers 507 `urn:stube:problem:insufficient-storage`
- **THEN** the app words the exhausted scope itself (the upload client keeps no server text), stays on the review and does not open the module

#### Scenario: The share is dropped when the account or household changes

- **WHEN** the person cancels, signs out or switches household while a share is waiting, copying or uploading
- **THEN** the upload is cancelled, every private copy is deleted and the share does not reappear

#### Scenario: An untrusted share is never read

- **WHEN** an intent carries a `file:` address, a stream of the app's own package, another type, or an action other than the two above
- **THEN** it is ignored and no file, name or address of it is read, logged or shown

### Requirement: Search the household photo library in Hub

Hub SHALL offer the shared Photos search screen only after the active Library read succeeds and current discovery confirms search for `photos/asset`. Search SHALL keep queries and results in memory only.

#### Scenario: Search the active household
- **WHEN** a member submits a search from the confirmed Photos tab
- **THEN** only photo assets are requested and matching photos appear in the shared grid

#### Scenario: Search unavailable or denied
- **WHEN** discovery cannot confirm support
- **THEN** the tab offers no Search action
- **WHEN** a search request is forbidden
- **THEN** the screen shows the access problem and no results

#### Scenario: The Photos mount ends
- **WHEN** the person signs out, switches households or loses Photos
- **THEN** search closes and no late reply can display a photo

### Requirement: Browse owned photo albums in Hub

Hub SHALL offer browsing and renaming of owned albums in the signed-in Photos tab and use the same owner-only list, contents and still preview as standalone Photos.
Hub SHALL also offer the shared Add to album picker with New album from a Library still preview or a selection from one or more months and confirmed removal from the owned album preview.

#### Scenario: Open an album
- **WHEN** a member chooses Albums in Photos
- **THEN** Hub requests the first owned page and loads contents only after the member chooses an album
- **AND** choosing a still opens its preview and closing Albums returns to the library

#### Scenario: Access denied or Photos removed
- **WHEN** the server refuses the album list
- **THEN** Hub shows the problem without loading album contents
- **WHEN** the Photos mount ends during an album read
- **THEN** Hub closes Albums and ignores the late reply

### Requirement: Account lists survive a failed read

Hub SHALL keep the last member, invitation and session lists while reading them again and after a failure other than 403 or 404, marked as possibly out of date with a retry. Removing a member, signing one out, inviting, revoking an invitation and ending a session MUST stay off until a read has worked. A 403, a 404 or an ended sign-in SHALL remove the list.

#### Scenario: A reload fails
- **WHEN** reading the members again fails or the sign-in is refused but not ended
- **THEN** the list stays with a notice and "Retry", and changes are off

#### Scenario: Access is gone
- **WHEN** the server answers 403 or 404, or the sign-in has ended
- **THEN** the list is no longer shown

#### Scenario: Ending a session gets no clear answer
- **WHEN** ending another session fails without a refusal
- **THEN** the list stays and says that the sessions could not be verified

### Requirement: Table rows survive a failed read

When reading a table's rows again fails other than by a refusal, Hub SHALL keep the rows it read with the same filter and sort, marked as possibly out of date with a retry. Rows read with another filter or sort MUST NOT stand in. A 403 or 404 removes the table.

#### Scenario: A reload of the rows fails
- **WHEN** a member refreshes an open table and reading the rows fails
- **THEN** the rows stay with a notice and "Retry"

### Requirement: Notices go when access goes

Hub SHALL keep the notifications it read when reading them again fails, a refused sign-in that has not ended included. A 403 or 404 SHALL remove them and clear the unread count, and an ended sign-in closes the list.

#### Scenario: Access to the notifications is gone
- **WHEN** reading the notifications again answers 403 or 404
- **THEN** no earlier notice is shown and the problem is shown with "Retry"

### Requirement: Home, search and households stay under a refused sign-in
While the sign-in has not ended, a read of Home, household search or the household list refused with 401 SHALL keep what was shown, say that it may be out of date and offer a retry. A 403, a 404, an ended sign-in, sign-out, another account or another server SHALL remove it, and nothing kept SHALL show in another household.

#### Scenario: Home is refused
- **WHEN** reading the recent files, the new photos or the household apps answers 401
- **THEN** Home keeps them and says they may be out of date

#### Scenario: Search is refused
- **WHEN** the same words are searched again and the server answers 401
- **THEN** the earlier results stay, without a further page
- **AND** other words show none of them

#### Scenario: The household list is refused
- **WHEN** reading the households again answers 401
- **THEN** the list stays and switching is off until a read works

#### Scenario: Access is gone
- **WHEN** the next read answers 403 or 404, or the sign-in ended
- **THEN** what was kept is gone

### Requirement: Hub's own pages stay under a refused sign-in
While the sign-in has not ended, a read refused with 401 on the task list sharing page, the published app of a table, the backup report or the phone setup SHALL keep what was shown, say that it may be out of date and offer a retry. Nothing SHALL be changed from that content until a read works. A 403, a 404 or an ended sign-in SHALL remove it, and an ended sign-in SHALL close the pages opened over Hub. A new phone password SHALL stay until the person is done with it.

#### Scenario: A page is refused
- **WHEN** one of these reads answers 401
- **THEN** what was read stays, marked as possibly out of date
- **AND** sharing, publishing, removing an app, connecting and disconnecting are off

#### Scenario: Access to a page is gone
- **WHEN** the next read answers 403 or 404, or the sign-in ended
- **THEN** what was kept is gone

### Requirement: Tables stay under a refused sign-in

A 401 in Tables, while the sign-in has not ended, SHALL keep the page, table, rows and typed input. A 403 or 404 SHALL remove them, and an ended sign-in closes Tables. The way to further rows SHALL stay with the rows it belongs to when reads fail or replace each other.

#### Scenario: The sign-in is refused
- **WHEN** reading an open table answers 401 and the sign-in has not ended
- **THEN** the rows stay and Hub asks to sign in again

#### Scenario: Further rows after failed reads
- **WHEN** rows are kept after a failed read and more of them exist
- **THEN** "Load more" reads the next of them

### Requirement: Sharing keeps who has access

When reading a table's sharing again fails, Hub SHALL keep the last list of people, say it may be out of date, and offer no share, removal or role change until a read works. A 403 or 404 SHALL remove it, and an ended sign-in closes it.

#### Scenario: Reading sharing again fails
- **WHEN** the list of people cannot be read again
- **THEN** the people stay listed, marked as possibly out of date, and changes are off
- **AND** a grant, removal or role change the server had confirmed shows in that list
- **AND** after Retry reads it, changes work again
