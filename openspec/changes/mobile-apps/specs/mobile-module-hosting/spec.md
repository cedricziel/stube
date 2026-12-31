# Spec Delta: mobile-module-hosting

## Purpose

Lets a module's UI run in the General app either as a compiled-in native Flutter package or as its web bundle in a platform webview, through a bridge that implements every member of the web `ModuleContext` the web desktop gives it, within the App Store and Play rules for downloaded HTML5 software.

## ADDED Requirements

### Requirement: Native packages are preferred when compatible

For each module enabled for the household, the General app SHALL use a compiled-in `NativeModule` whose contract range admits the server's web contract version, otherwise the module's web bundle from `GET /api/v1/ui/manifest` through `ModuleWebView`, otherwise list the module with "Open in browser".

#### Scenario: Photos compiled in

- **WHEN** the household has photos enabled and the app includes `stube_photos`
- **THEN** the Photos destination renders the native timeline

#### Scenario: Files as web bundle

- **WHEN** files is enabled and no native package for files is compiled in
- **THEN** the Files destination renders the files web bundle in a webview

#### Scenario: Module without any UI

- **WHEN** an enabled module declares a nav entry but its manifest entry has `bundle: null` and no native package is compiled in
- **THEN** the destination shows "Open in browser", which opens `<public_url>/app/<module>` in the platform browser

#### Scenario: Manifest not readable

- **WHEN** `GET /api/v1/ui/manifest` answers 403 `urn:stube:problem:forbidden`
- **THEN** web modules show the problem view and native modules keep working

### Requirement: Support for completed uploads is known before uploading

`ModuleHostRegistry.acceptsUploads(manifest, moduleId, path)` SHALL be true only for an authorized module the app hosts on the web whose bundle declares a contract range that starts at `^1.3` and whose manifest lists the module-qualified route as a share target, so that nothing is uploaded for a module that cannot take it.

#### Scenario: A bundle that reads claims is accepted

- **WHEN** Files declares `^1.3` and lists `/files/save` as a share target
- **THEN** `acceptsUploads(manifest, 'files', '/save')` is true

#### Scenario: Nothing to deliver to

- **WHEN** a bundle declares `^1.2`, has no share target for the route, is not authorized or is a native module
- **THEN** `acceptsUploads` is false and the app uploads nothing

### Requirement: A module takes completed uploads once, for its own share

`ModuleWebViewHost` SHALL deliver completed upload claims only through `uploads.take`, once per share, after the page verified the session and before it imports the bundle, and only to the module, household, account and route they were made for. No claim SHALL appear in the page configuration, a URL or a log, and `ModuleHostRegistry.acceptsUploads` SHALL say before any upload whether the app can deliver.

#### Scenario: A verified page takes its claims

- **WHEN** the host was given claims for `files` at `/save`, the page loads at `/save` and the app verified its session
- **THEN** `uploads.take` answers the claims once and `ctx.intent` is `{ kind: "share", uploads }` with five fields per claim

#### Scenario: Other account, household, module or route

- **WHEN** the claims were made for another account, household, module or route than the host's
- **THEN** no page loads and the host fails with `uploads-denied`

#### Scenario: Not twice

- **WHEN** a page asks `uploads.take` a second time, asks after `ready`, or a retried page asks after the first ask
- **THEN** the answer is a refusal and no claim is sent

#### Scenario: Leaving the route forgets them

- **WHEN** the route changes to another path before the page took the claims
- **THEN** the claims are forgotten and `uploads.take` answers `denied`

#### Scenario: Lapsed claims

- **WHEN** a claim has lapsed, or lapses within 30 seconds of the ask
- **THEN** `uploads.take` answers `stale`, the page fails with `uploads-stale` and the bundle is not imported

### Requirement: Webview sessions come from the handoff, not from tokens

`ModuleWebView` SHALL obtain a webview session by redeeming a single-use code from `POST /bff/handoff` through `GET /bff/handoff` in the webview, which sets the session cookie in the webview's own cookie store. The web session SHALL be a separate token family linked to the app's, so the app's refresh token is never shared. No token or session cookie value SHALL be available to JavaScript. Signing out SHALL clear the webview cookie store.

#### Scenario: Open a web module

- **WHEN** the person opens Files for the first time after signing in
- **THEN** the app redeems a handoff code, the webview receives the session cookie, and the files bundle's API calls succeed with that cookie

#### Scenario: Token lookup from JavaScript

- **WHEN** a module bundle inspects `document.cookie`, `localStorage` and the bridge for tokens
- **THEN** it finds no access token, refresh token or session cookie value

#### Scenario: Handoff code stays out of the URL

- **WHEN** the app loads the handoff in the webview
- **THEN** the request URL is `<public_url>/bff/handoff?return_to=<path>` with no `code` parameter, the code is in `Stube-Handoff-Code`, and the code is not logged

#### Scenario: Reused handoff code

- **WHEN** the same handoff code is loaded a second time
- **THEN** no session is set and the app requests a new code

#### Scenario: App family revoked

- **WHEN** the app's refresh family is revoked from the web Settings app and the webview's next API call answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the linked web session has ended too, and the webview content is replaced by the app's "Sign in again" screen

#### Scenario: Retried handoff request

- **WHEN** the `POST /bff/handoff` response is lost and the app repeats it
- **THEN** the app uses only the code from the response it received, and an unredeemed code expires within 60 seconds

#### Scenario: Handoff code request needs sign-in

- **WHEN** `POST /bff/handoff` answers 401 `urn:stube:problem:unauthenticated` after one token refresh
- **THEN** the webview loads nothing, the app shows "Sign in again", and the account's session ends as it does for any API call the server rejects

#### Scenario: Handoff refused for this account

- **WHEN** `POST /bff/handoff` answers 403 `urn:stube:problem:forbidden`
- **THEN** the webview holds no session cookie, no further code is requested, and the module is not mounted

#### Scenario: Retries are bounded

- **WHEN** three codes in a row end on the "Sign-in link expired" page, a native load error or no answer within 20 s
- **THEN** the app requests no fourth code, the webview holds no session, and the module is not mounted

#### Scenario: Handoff leaves the server

- **WHEN** the handoff load redirects to another origin or to any page other than `/bff/handoff/done`
- **THEN** the webview refuses the navigation and the app requests no further code for that start

#### Scenario: Account switched while a code is in flight

- **WHEN** the person signs out or switches household or account before the `POST /bff/handoff` reply arrives
- **THEN** the reply is dropped without loading it, the webview's cookie store is cleared, and its page is blank

### Requirement: The host page carries the shell's CSP

The host page SHALL carry a `Content-Security-Policy` meta element equal to the shell's `index.html` policy, except that `script-src` lists the hashes of the host page's own inline scripts instead of the shell's import-map hash and directives a meta policy ignores are left out. Same-origin API requests from the host page SHALL pass the gateway's CSRF rule on iOS and Android.

#### Scenario: Shell policy changes

- **WHEN** client-architecture changes the shell's `Content-Security-Policy` header
- **THEN** the test `host_page_csp_matches_shell_policy` fails until the host page's meta policy follows

#### Scenario: Inline script injected by a bundle

- **WHEN** a module bundle inserts an inline `<script>` element
- **THEN** the webview refuses to run it

#### Scenario: CSRF rule accepts the host page

- **WHEN** a files bundle in the webview sends a mutating same-origin request
- **THEN** the gateway accepts it on both platforms, and a request without the CSRF header answers 403 `urn:stube:problem:forbidden`

#### Scenario: Another hosted module replaces the shared session

- **WHEN** a person opens Files, opens a second hosted module with another handoff in the same cookie store, then returns to Files
- **THEN** both modules can make authorized writes with the current session's CSRF token without remounting
- **AND** a host sends no write if the current account or household differs from the one verified at mount, and a revoked session cannot authorize a write

### Requirement: The bridge implements every ModuleContext member

The host page SHALL mount a module bundle with a `ctx` implementing every member of the web `ModuleContext` and `BackgroundContext` for the bundle's contract version, with `contractVersion` as a string (`"1.0.0"`), `window.presentation` `"fullscreen"`, and module-relative `route` and `navigate`. Only `dnd.draggable` and `dnd.dropTarget` MAY answer "unsupported"; `dnd.offer` SHALL open a native "Send to…" sheet.

#### Scenario: Module navigates

- **WHEN** the files bundle calls `ctx.navigate('/folder/stube:files:folder:0190…')`
- **THEN** the app records `/app/files/folder/stube:files:folder:0190…` as the current route, updates its back stack, and the system back gesture returns to the previous route

#### Scenario: Open another module's object

- **WHEN** the files bundle calls `ctx.objects.open('stube:photos:asset:0190…')`
- **THEN** the app resolves the object and opens the native photos viewer for it

#### Scenario: Open an object the person cannot see

- **WHEN** a bundle calls `ctx.objects.open` with a global id that object resolution reports in `not_found`
- **THEN** the call rejects with a not-found error and the app shows nothing

#### Scenario: Event subscription

- **WHEN** the files bundle calls `ctx.events.subscribe(['files/file'], cb)` and a file changes
- **THEN** `cb` receives the state change from the app's event stream and the webview opens no event stream of its own

#### Scenario: Send to

- **WHEN** the files bundle calls `ctx.dnd.offer` with one `photos/asset` item
- **THEN** the app shows "Send to…" listing the modules whose bundles accept `photos/asset`, and the chosen module's drop target receives the payload

#### Scenario: Theme changes

- **WHEN** the phone switches to dark mode while a web module is open
- **THEN** the bridge updates `ctx.theme` and calls its change callbacks

#### Scenario: Larger text

- **WHEN** the text size of an iPhone is not the normal one, or changes while a web module is open
- **THEN** all text of the module and its line spacing follow it without a reload, down to 0.85 times and up to twice the normal size; touch targets are never smaller than at the normal size, where nothing changes

#### Scenario: New contract member missing

- **WHEN** client-architecture adds a `ModuleContext` member and the bridge does not implement it
- **THEN** the test `bridge_covers_module_context_members` fails

### Requirement: Module progress is shown in the app

The bridge SHALL implement `ctx.progress(taskId, state)` as one native row per module and task id (label and bar, indeterminate when `total` is null) that stays while the person uses other destinations and goes on `null`, on completion and when its webview is destroyed; rows SHALL belong to one household, read as label and percentage to assistive technology, and a malformed report SHALL be refused.

#### Scenario: Upload from Files

- **WHEN** the files bundle reports `ctx.progress('u1', {label: 'Uploading report.pdf', done: 2097152, total: 4194304})` and the person switches to Photos
- **THEN** a progress row "Uploading report.pdf" at 50% stays visible above the navigation

#### Scenario: Return to the tab reporting progress

- **WHEN** a person chooses the progress row’s return button while another tab is open
- **THEN** Hub SHALL select the reporting module’s existing tab without reloading it or changing its route or history
- **AND** the button SHALL name the destination and appear only for a different tab, and an ended task or a previous household’s button SHALL do nothing

#### Scenario: Task ends

- **WHEN** the files bundle calls `ctx.progress('u1', null)`
- **THEN** the row disappears

#### Scenario: Unknown size

- **WHEN** a module reports a state with `total: null`
- **THEN** the row shows an indeterminate bar

#### Scenario: Real Files upload

- **WHEN** the person starts an upload in the real files bundle and the bundle reports `ctx.progress('files-upload', {label: 'Uploading 1 file', done, total})` with byte counts
- **THEN** a row "Uploading 1 file" shows the share of bytes sent, a screen reader says the label and the percentage, and the row is gone once the bundle reports `null`

#### Scenario: Task completes

- **WHEN** a module reports a state whose `total` is above zero and whose `done` reached it
- **THEN** the row is removed, as it is for `null`, so a module that stops before it can report `null` leaves no full bar behind

#### Scenario: Webview destroyed

- **WHEN** the host of a module is disposed, ends, fails or starts its page again while the module has rows
- **THEN** every row of that page is removed and a late `progress` message of the old page changes nothing

#### Scenario: Another household

- **WHEN** the household changes, or a host of another household offers a row to the store
- **THEN** the old household's rows are gone, and the store refuses a source for a household other than its own

#### Scenario: Malformed progress

- **WHEN** a bundle posts `progress` with an empty or oversized task id, a label that is empty or longer than 200 characters, a negative, fractional or non-numeric `done` or `total`, a `state` that is not an object or `null`, or a new task id past the limit of 16 live rows for the module
- **THEN** the bridge answers `invalid-argument` and no row appears or changes

#### Scenario: App without a progress surface

- **WHEN** the owner of the host passes no progress sink
- **THEN** the bridge answers `unavailable` and counts the call, so the missing service stays visible

### Requirement: Module toasts are shown in the app

The bridge SHALL implement `ctx.toast(message, {kind})` by showing the message as a native notice in the app's theme, with the kind (`info`, `success` or `error`) shown by an icon and spoken to screen readers, and SHALL refuse a malformed toast.

#### Scenario: Failure in Files reaches the person

- **WHEN** the person opens a file in the files bundle and the app cannot open it, so the bundle calls `ctx.toast('report.pdf could not be opened.', {kind: 'error'})`
- **THEN** the app shows "report.pdf could not be opened." with an error icon, a screen reader announces "Error: report.pdf could not be opened.", and the toast stays until dismissed or for eight seconds

#### Scenario: Confirmation in Files

- **WHEN** the person creates a folder named `.archive` in Files while hidden items are off
- **THEN** the bundle's toast ".archive was created. Hidden items are not shown here." is shown

#### Scenario: Toasts do not stack

- **WHEN** a module calls `ctx.toast` twice within a second
- **THEN** only the second message is shown, every toast has a dismiss button and is announced without taking focus, and an action passed to `ctx.toast` is not shown because it cannot cross the bridge

#### Scenario: Malformed toast

- **WHEN** a bundle posts a toast whose message is empty or longer than 500 characters, or whose kind is `fatal`
- **THEN** the bridge answers `invalid-argument` and the app shows no toast

#### Scenario: App without a toast surface

- **WHEN** the owner of the host passes no toast callback
- **THEN** the bridge answers `unavailable` and counts the call, so the missing service stays visible

### Requirement: A module opens its own objects in the app

The bridge SHALL implement `ctx.objects.open` for an object the module itself shows: it SHALL look the object up by its global id alone, choose among that module's own manifest handlers, push the route to the page and record the step in the app's back stack. It SHALL ignore anything else the page supplies, refuse an object the household cannot see or another module shows, and open nothing once the session it asked in has ended.

#### Scenario: Open a file and return to its folder

- **WHEN** the person is in a folder of the files bundle and opens `notes.txt`, and object resolution reports `notes.txt` as a visible `files/file` of type `text/plain`
- **THEN** the page shows the file in Files' own viewer with its text, the app's back stack holds the folder and then the file, and the system back gesture shows the same folder again

#### Scenario: Open an image

- **WHEN** the person opens `photo.png` from a folder of the files bundle
- **THEN** the page shows the image in Files' own viewer and the back gesture returns to the folder, even when another enabled module handles `image/*`

#### Scenario: The page names an object the person cannot see

- **WHEN** a bundle calls `ctx.objects.open` with an id that object resolution does not report, or that it rejects as invalid
- **THEN** the call rejects with `not-found`, the route and the back stack do not change, no detail of the lookup reaches the page, and the files bundle toasts "<name> could not be opened."

#### Scenario: The page supplies its own reference

- **WHEN** a bundle passes a reference whose `type`, `mime` or `deepLink` differ from what object resolution reports
- **THEN** only its `id` is used and the object opens where the manifest says it opens

#### Scenario: Another module shows the object

- **WHEN** a bundle calls `ctx.objects.open` for a visible object whose deep link belongs to another module
- **THEN** the call rejects with `unsupported` and nothing opens, until the app's own router opens other modules (task 24.3)

#### Scenario: A route outside the module

- **WHEN** a handler or deep link of the manifest would route outside the module's own paths
- **THEN** the call fails and nothing opens

#### Scenario: The session ends during the lookup

- **WHEN** the web session ends, the household changes or the host is disposed before the lookup answers
- **THEN** nothing opens and nothing is pushed to the page

#### Scenario: Not mounted or no lookup

- **WHEN** a bundle calls `ctx.objects.open` before it reported `ready`, or the owner of the host passes no lookup
- **THEN** the bridge answers `out-of-order`, or `unavailable` and counts the call

### Requirement: A module saves a file through the platform save dialog

The bridge SHALL implement `ctx.objects.save` for a `files/file` object or a `files/folder` archive, so the hosted Files viewer's existing Download control saves where the person chooses in the platform's own save dialog. The page SHALL supply only the global id. For `ctx.objects.save`, the app SHALL read the content with its own session into a temporary cache file, never through the page, and delete that file after every outcome.

#### Scenario: Same-named files stay separate

- **WHEN** a download has the same name as another temporary file
- **THEN** the save dialog exports the named file directly from its own private directory and leaves the other file untouched

#### Scenario: Save a file

- **WHEN** the person opens `notes.txt` in the hosted Files viewer and chooses Download, and the platform dialog saves it
- **THEN** the dialog offers the name `notes.txt`, the saved file has the server's bytes, the page receives `{ saved: true }`, Files toasts "Saved notes.txt" and no temporary file remains

#### Scenario: Cancel

- **WHEN** the person dismisses the dialog
- **THEN** the page receives `{ saved: false }`, Files shows no toast and no error, and no temporary file remains

#### Scenario: Denied or missing

- **WHEN** the object lookup does not report the id, or the content request answers 403 `urn:stube:problem:forbidden` or 404 `urn:stube:problem:not-found`
- **THEN** no dialog opens, the call rejects `not-found` or `failed`, Files toasts "<name> could not be downloaded." and no temporary file remains

#### Scenario: The page supplies more than an id

- **WHEN** a bundle passes a URL, a path, a name or bytes, or an id that is not a global `files/file` or `files/folder` id
- **THEN** only a valid id is used, the name comes from the lookup, and anything else is refused as `invalid-argument` or `unsupported` before any request

#### Scenario: One save at a time

- **WHEN** a bundle asks to save a second file while the first save is still downloading or its dialog is open
- **THEN** the second call rejects `busy`, no second dialog opens and the first save is unaffected

#### Scenario: The session changes during the transfer

- **WHEN** the household changes, the account signs out, the module is turned off or the host is disposed while the content downloads or the dialog is not yet shown
- **THEN** no dialog opens, the temporary file is deleted and the page receives no result

#### Scenario: The host has no save dialog

- **WHEN** the owner of the host passes no save service
- **THEN** the bridge answers `unavailable` and counts the call, no dialog opens, and Files toasts "<name> could not be downloaded." instead of pretending it saved

### Requirement: A module saves a table the page made through the platform save dialog

`ctx.objects.saveText` SHALL save a page-made `text/csv` table through the dialog, taking only `name`, `type` and `text`. The bridge SHALL refuse before mount (`out-of-order`), answer `unavailable` without a handler, and share one save at a time with `ctx.objects.save` (`busy`). Only `text/csv` up to 1 MiB UTF-8 is accepted, checked in page and Dart; only this method may send an encoded message up to 2 MiB. The app SHALL write the bytes to `.csv` in scratch and delete it after every outcome.

#### Scenario: Save a table byte for byte

- **WHEN** a page calls `ctx.objects.saveText` with `Paperwork.csv`, `text/csv` and a table with a BOM
- **THEN** the saved file has those exact UTF-8 bytes, no temporary file remains, and the page gets `{ saved: true }`

#### Scenario: A name cannot leave the directory or choose its type

- **WHEN** the page names `../Reports/notes.txt`, `.hidden`, a Windows device name such as `CON` or `nul.csv`, or a name with text-direction, C1, zero-width or control characters
- **THEN** the dialog offers a `.csv` name inside the app's scratch directory with the path, leading dots and those characters removed, a prefix on a Windows device name, and no more than 255 bytes

#### Scenario: Too large

- **WHEN** the table is over 1 MiB of UTF-8, or its encoded message including the envelope would be over 2 MiB of UTF-16 code units
- **THEN** the page rejects `too-large` before posting when the encoded message is too large, the bridge refuses `too-large` for a table over 1 MiB and drops a longer message that did not come through the page's own check, no dialog opens, and the page shows its message instead of spinning

#### Scenario: One save at a time with a file

- **WHEN** a table save is open and a file save is asked, or the reverse
- **THEN** the second call refuses `busy` and the first is unaffected

#### Scenario: Cancel and household switch

- **WHEN** the person cancels, or the household changes before the dialog opens
- **THEN** cancel answers `{ saved: false }` quietly, the household change opens no dialog and tells the page nothing, and no scratch copy remains

#### Scenario: Dialog fails and the next save works

- **WHEN** the platform dialog throws
- **THEN** no scratch copy remains and the next table save opens the dialog and succeeds

#### Scenario: Sign-out or page close while the dialog is open

- **WHEN** the session ends or the page closes while the table save's dialog or message is open
- **THEN** the page receives no result and no scratch copy remains

#### Scenario: Hub on a Mac

- **WHEN** Hub on a Mac hosts Files with a save dialog
- **THEN** the page configuration has no `saveText`, the bridge refuses `objects.saveText` as `unavailable`, and Files keeps its browser hint

### Requirement: Contract versions are checked before mounting

The app SHALL compare the bundle's `contract` range from the UI manifest with the bridge's contract version before loading the bundle, and SHALL NOT mount a bundle whose range the bridge does not satisfy.

#### Scenario: Newer contract

- **WHEN** the server's files bundle declares `^2` and the bridge implements `1.0.0`
- **THEN** the app shows "This module needs a newer app" with "Open in browser"

### Requirement: A module mounts only in the session it was opened for

The host SHALL be opened for one account and household and SHALL NOT let a bundle load until the manifest it read and the web session cookie, as `GET /bff/session` reports it, both belong to them. A web session that is not theirs SHALL end with its cookies cleared.

#### Scenario: Webview holds another household's session

- **WHEN** the web session cookie in the webview belongs to another household than the one the host was opened for
- **THEN** the page reports `session-mismatch`, no bundle is requested, the webview's cookies are cleared and its page is blank

#### Scenario: Manifest for another household

- **WHEN** the manifest the app reads names another household than the host was opened for
- **THEN** nothing of it is rendered, the web session ends and the host fails with `session-mismatch`

#### Scenario: Module signals ready without a verdict

- **WHEN** the page posts `ready` before the app confirmed the web session
- **THEN** the app refuses it and the module does not count as mounted, and a second verdict request from the same page is refused too

#### Scenario: Retry after a failure

- **WHEN** a mount failed or the web session ended and the person retries
- **THEN** the host asks for a new handoff code, reads the manifest again, loads a new page and answers only that page's messages

### Requirement: A native module is built only for the session it was opened for

The app SHALL build a compiled-in `NativeModule` for one account and household and SHALL NOT show it until the manifest the app read and `GET /api/v1/me/session` both name them. The module's `NativeModuleContext` SHALL carry the session `GET /api/v1/me/session` reported, and a member the app cannot honor SHALL refuse rather than do nothing, except the window's title, badge and close, which are hints the app ignores.

#### Scenario: Session of another household

- **WHEN** `GET /api/v1/me/session` names another household than the one the app opened the module for
- **THEN** the module is not built and the app shows that the module wasn't opened

#### Scenario: Context of another account

- **WHEN** a native module is asked to build with a context whose session names another account or household than the one it was made for
- **THEN** it builds nothing that reads data

#### Scenario: The mount ended

- **WHEN** the context's `disposed` completed (sign-out, household switch, module turned off) while a request of the module was in flight
- **THEN** the module's page is gone and that request's answer is dropped

#### Scenario: A member the app cannot honor

- **WHEN** a native module calls `background.start`, `dnd.offer`, `openModule`, `navigate` or `objects.open` and the app cannot honor it
- **THEN** the call fails with an error that says so, and nothing opens or starts

### Requirement: The webview is confined to the server

The webview SHALL load only same-origin content from the server's `public_url`, SHALL open other origins in the platform browser, SHALL open the server's `/login`, `/oauth/`, `/account/` and `/bff/login` pages in the platform browser, SHALL expose no native API beyond the bridge's `ModuleContext` members, and SHALL ask the person per module before granting camera, microphone or location access to web content.

#### Scenario: External link

- **WHEN** a module page links to `https://example.com/help`
- **THEN** the link opens in the platform browser and the webview stays on the module

#### Scenario: Link to another page of the server

- **WHEN** the module's page follows a link to a same-origin page, or to the host page itself
- **THEN** the webview stays on the host page and nothing replaces the mounted module

#### Scenario: Camera request

- **WHEN** a web module requests the camera for the first time
- **THEN** the app asks "Allow Files to use the camera?" and grants it only if the person agrees, remembering the choice per module

#### Scenario: A module asks for a picture on Android

- **WHEN** the person taps "Choose photo" for a contact, and the mounted Contacts page is the verified page of the active account and household
- **THEN** the system document picker opens for one picture, under the same limits as Files' "Upload files", and only the chosen picture reaches the page

#### Scenario: Sign-in page inside the webview

- **WHEN** a module page navigates to `/oauth/authorize`
- **THEN** the webview cancels the navigation and the app starts sign-in in the platform browser

#### Scenario: Account page inside the webview

- **WHEN** a module page navigates to `/account/security`, `/login` or `/bff/login`
- **THEN** the webview cancels the navigation and the page opens in the platform browser

#### Scenario: Frame cannot reach the browser

- **WHEN** a frame other than the main frame requests another origin or one of the server's sign-in pages
- **THEN** the navigation is refused and no browser opens

#### Scenario: Unsupported scheme

- **WHEN** a module page navigates to a `javascript:`, `data:`, `file:`, `intent:` or `sms:` URL, or to a URL that carries credentials
- **THEN** the webview refuses it and nothing else opens

#### Scenario: Handoff URL stays in the webview's own request

- **WHEN** any page navigates to `/bff/handoff` or `/bff/handoff/done`
- **THEN** the navigation is refused and neither the platform browser nor any other app receives that URL

#### Scenario: Session revoked while a module is open

- **WHEN** the server answers the webview 401 from its own origin after the app's session family was revoked
- **THEN** the webview's cookies are cleared, its page is blank and the app shows "Sign in again"; a 401 from another origin changes nothing

### Requirement: Calls and mails open the phone's own app

When a person taps, or activates with a key, a `tel:` or `mailto:` link of the module's own page that holds one number or one address and nothing else, the app SHALL open it with the platform's own app and SHALL keep the webview on the module. A script, a frame or a redirect SHALL NOT be able to open one.

#### Scenario: Call or write to a person

- **WHEN** a person taps a `tel:` or `mailto:` link of a module page
- **THEN** the webview stays on the module and the phone's own app opens with that number or address
- **AND** a link that carries more than a number or one address is refused and nothing opens

#### Scenario: Script starts a call

- **WHEN** a script clicks such a link, navigates to one or asks the app's bridge without the key of the page, or a frame or a redirect leads to one
- **THEN** nothing opens and the webview stays on the module

#### Scenario: Link that asks for a new window

- **WHEN** a person taps a link with `target="_blank"` to another site
- **THEN** the site opens in the platform browser, on iPhone as on Android, and the webview stays on the module

### Requirement: Background surfaces stay alive

A module that starts a background surface through `ctx.background.start` SHALL get its own webview mounting the bundle's `backgrounds` entry with a `BackgroundContext`, kept alive while the person switches destinations, with at most one such surface at a time; starting a second one SHALL stop the first.

#### Scenario: Music keeps playing while browsing files

- **WHEN** the music bundle starts its mini-player surface and the person switches to Files with the app in the foreground
- **THEN** playback continues and the mini-player bar stays visible above the navigation

### Requirement: Hosted Files preserves its browser and operations across resize

The Files bundle SHALL show space navigation, breadcrumbs, folder contents, and authorized details. Compact windows SHALL show one pane at a time and use an action sheet. Wide windows SHALL show folder contents and selected item details together when they fit. Resizing SHALL keep folder history, scroll anchor, selection, and in-progress uploads.

#### Scenario: Inspect and move a file on iPad

- **WHEN** a person opens a folder, selects a file, and resizes from a wide window with details to a compact window and back
- **THEN** the same folder and selection are present, details follow the layout, and the person can move the selected file once without restarting an active upload

### Requirement: Hosted Files offers its operations in either layout

Both layouts SHALL expose the same authorized Files operations and use the existing bundle actions.

#### Scenario: File actions are available at either width

- **WHEN** a person who has permission to manage files opens a folder or selects an item in either layout
- **THEN** they can create folders, upload, download, rename, move, or trash as applicable, and can preview or open supported files from their details

#### Scenario: Move without a pointer drag

- **WHEN** the hosted page runs with `ctx.dnd.pointerDrag` false and a person selects a file at a compact or wide width
- **THEN** a visible "Move to…" action is offered, opens Files' destination browser, and moving through it changes only the file's parent
- **AND** it needs no new endpoint, bridge member or per-app copy of the action

#### Scenario: File operation retried across resize

- **WHEN** the response to a move is lost and the app retries with the same `Idempotency-Key` after resizing
- **THEN** Files shows one completed move and the request has one effect, because the dialog kept the selection and the attempt's key through the resize

#### Scenario: Selected file cannot be moved

- **WHEN** a read-only viewer reaches the move action or a move request receives 403 `urn:stube:problem:forbidden`
- **THEN** the action is unavailable or shows the existing problem, and the file stays in place

### Requirement: Hosted Music keeps one playback session across layouts

Music SHALL use one foreground playback session in General. Compact windows SHALL open Now Playing from the mini-player. Wide windows SHALL place Now Playing alongside the library when both fit. Resizing SHALL preserve the library route, current track, playback position and state, and queue order.

#### Scenario: Resize while listening

- **WHEN** a person plays a track, adds another to the queue, resizes General through compact and wide widths, and switches to Files with General still active
- **THEN** the same session plays on without seeking or restarting, the queue keeps its order, and the mini-player still controls that session

### Requirement: Hosted Music offers library and playback controls in either layout

Both layouts SHALL provide the same album and track browsing, Now Playing information, playback controls, and queue actions.

#### Scenario: Browse, play, and manage the queue

- **WHEN** a person browses their library in either layout and opens Now Playing
- **THEN** they can browse albums and tracks, play or queue a track, view artwork, title, artist, and elapsed time, and use play/pause, skip, and seeking where supported
- **AND** they can view queue order and use the existing reorder and remove actions

#### Scenario: An item in the queue loses access

- **WHEN** the stream for a queued item returns 404 `urn:stube:problem:not-found` or the Music scope returns 403 `urn:stube:problem:forbidden`
- **THEN** the player follows the existing authorization error handling, and resizing does not restore denied audio or metadata
