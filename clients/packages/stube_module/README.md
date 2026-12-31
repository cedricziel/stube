# stube_module

`stube_module` hosts module UIs in the General app (mobile-apps design D1, D9).
This package holds the contract a module's Flutter package writes against; the
webview host and bridge for modules that ship a web bundle join it later
(mobile-apps group 24).

## Writing a native module

Implement `NativeModule` and list it in the app's static `nativeModules`:

```dart
class PhotosNativeModule implements NativeModule {
  @override
  String get id => 'photos';

  // The web contract range the module was written for.
  @override
  String get contract => '^1';

  @override
  Widget build(BuildContext context, NativeModuleContext ctx) => ...;
}
```

`NativeModuleContext` is the Dart twin of the web `ModuleContext`: every member
of the web contract is there, `signal` is `disposed` and `onRouteChange` is
`routeChanges`. A test fails when `web/packages/sdk/src/contract.ts` gains a
member the Dart interface lacks. One module is visible at a time, so
`dnd.pointerDrag` is false and `dnd.offer` opens the app's "Send to…" sheet.

## How the app picks a host

`ModuleHostRegistry(nativeModules).select(manifest)` answers one `ModuleHost`
per enabled module of the UI manifest, in manifest order:

| host            | when                                                                            |
| --------------- | ------------------------------------------------------------------------------- |
| `ForbiddenHost` | the session lacks `<module>:read` (`authorized: false`), whatever UI exists     |
| `NativeHost`    | a compiled-in module's `contract` caret range admits the server's contract      |
| `WebHost`       | the module has a web bundle                                                     |
| `BrowserHost`   | neither: the app lists the module as "Open in browser"                          |

`UiManifest.fromJson` reads the few fields of `GET /api/v1/ui/manifest` that
selection needs.

## Opening objects and mapping routes

`ObjectOpener.open(ref, {mime})` resolves the object (`resolveObjects` calls
`POST /api/v1/objects/resolve`), picks the module that shows it (the best
`open_with` match for a `files/file` object or an explicit `mime`, else the owner
of the deep link) and calls `onOpen(ObjectTarget)`. It throws `ObjectNotFound`
for an object the household cannot see, and `NoModuleForObject` when only the
browser could show it; nothing opens then.

`appRoute('photos', '/asset/x')` is `/app/photos/asset/x`, and `modulePath` maps
it back. `appRoute` refuses paths with empty or dot segments.

## Saving a file

`ObjectSaver` backs `ctx.objects.save` (web contract 1.2.0). The page gives a
global id. The saver looks up the file or folder. Web contract 1.4.0 adds
`ctx.objects.folderArchives` for hosts that accept folder IDs and save ZIPs.
An address book ID saves a .vcf file and a calendar ID an .ics file.
The saver reads the file content or folder archive with the
account session into a scratch directory the `SaveDialog` provides, checks the
mount is still current, shows the dialog and deletes the directory after every
outcome. Cancel answers `saved: false`. `ModuleWebViewHost(saveObject:)` takes
`saver.save`; without it the page's call answers `unavailable`.

Web contract 1.6.0 adds the separate optional `ctx.objects.saveText` for a
page-made `text/csv` table: the page passes a name, type and `text` callback;
`host.js` checks the tap, awaits the callback and bounds the UTF-8 and encoded
message, and Dart validates and encodes once before `ObjectSaver.saveTextBytes`
writes the bytes to a sanitized `.csv` in scratch under the shared save lock.
The rules live in the `client-architecture` and `mobile-apps` specs.
`ModuleWebViewHost.saveText` is set only with the Hub capability. Dart's
`ObjectAccess` deliberately has no `saveText`: it is a web page's call through
the bridge.

Not covered by tests, so check by hand on a device before a release: on Android the
create-document sheet offers the file's name and writes to a chosen provider (Drive,
Downloads); on iOS the document picker's export sheet saves to Files; a file larger
than the free cache space fails with the "could not be downloaded" toast and leaves
no cache file; backgrounding the app while the sheet is open keeps or cancels it
without a crash.

## Signing a webview in

`ModuleWebViewHandoff` (`package:stube_module/webview_handoff.dart`, deliberately
not in the main barrel: it signs a webview in but is not yet a module host)
gives a `WebViewController` a web session without a token reaching JavaScript
(mobile-apps task 24.2, design D9):

1. `stube_core`'s `WebviewHandoffClient.issue()` posts the app's bearer token to
   `POST /bff/handoff` and returns a single-use `HandoffCode`, which prints as
   redacted. A 401 after one refresh means "Sign in again", 403 stops, and a
   reply for a session or household that has since changed is dropped.
2. `start()` loads `<origin>/bff/handoff?return_to=/bff/handoff/done` with the
   code only in the `Stube-Handoff-Code` header. The server sets its cookie in
   the webview's own store; reaching the done page means `ready`.
3. A failed attempt (expired or spent code, load error, 20 s without an answer)
   retries with a new code, at most three per `start()`. The delegate refuses
   every other navigation, so no redirect leaves the server.
4. `end()` clears the cookie store and blanks the page: call it on sign-out and
   on an account or household switch (`PlatformWebviewCookieStore` is the
   platform store). The host calls `reportUnauthenticated()` when the webview
   sees 401 `urn:stube:problem:unauthenticated`.

## The host page

`assets/host/host.html` and `host.js` are the page a web module mounts in
(mobile-apps task 24.1, design D9.2 to D9.4). `HostPageAssets.load()` reads them
and `render(importMap:, config:)` fills the template: the server's import map,
the module's bundle paths and the bridge script go inline, and the page's
`Content-Security-Policy` meta lists the SHA-256 of exactly those two scripts. A
test fails when the policy differs from `stube-web`'s `content_security_policy`
other than in `script-src` and `frame-ancestors`.

`ModuleWebViewHost.locale` becomes the page's `session.locale`. Without it, the page
uses the webview's language. A change applies to the next page the host loads.

`host.js` mounts the bundle in a shadow root with the web `ModuleContext`. It
talks to the app through the `StubeBridge` JavaScript channel; a service the app
does not provide answers `unavailable`, so its promise rejects with
`BridgeUnavailableError` and calls that return nothing are logged once per
method. `ctx.api` is same-origin only and adds the CSRF header and an
`Idempotency-Key` to unsafe requests. No token is a member of `ctx`.

## Mounting a module

`ModuleWebViewHost` (`package:stube_module/module_web_view.dart`, outside the
main barrel like the handoff) follows a `ModuleWebViewHandoff` on one
`WebViewController`. It is opened for one account and household:

```dart
final controller = WebViewController();
final handoff = ModuleWebViewHandoff(
  origin: server, codes: handoffClient, controller: controller,
  cookies: const PlatformWebviewCookieStore(),
);
final host = ModuleWebViewHost(
  moduleId: 'files',
  expectedAccountId: session.record.accountId, // stube:core:account:<uuid>
  expectedHouseholdId: session.tokens.household!, // stube:core:household:<uuid>
  origin: server,
  controller: controller,
  handoff: handoff,
  readManifest: UiManifestClient.forSession(session, httpClient: http, isCurrent: isCurrent).read,
  assets: await HostPageAssets.load(),
  onNavigate: (path, {required replace}) => /* record /app/files$path */,
  openExternal: (uri) => launchUrl(uri, mode: LaunchMode.externalApplication),
);
await host.open();
// In the tree: ModuleWebViewHostView(host: host, controller: controller,
//   statusBuilder: (context, state, failureCode, retry) => /* the app's own status */)
```

1. `open()` starts the handoff. Once it is `ready` the host reads the manifest
   (`UiManifestClient`, the app's bearer, never given to the page) and
   `ModuleMountPlan` maps it: `household.id`, `import_map.imports`, the module's
   `version`, `authorized` and `bundle.entry`, `css` and `contract`. It refuses a
   manifest for another household, a module the session may not read
   (`forbidden`), one without a bundle (`noBundle`) and one whose contract range
   the bridge does not satisfy (`needsNewerApp`); otherwise it renders the host
   page and loads it with `<public_url>/` as base URL.
2. Before the page imports the bundle it posts `session.verify` with the
   `account_id` and `household_id` of `GET /bff/session` (global IDs, as the
   server serializes them). The app answers `{verified: true}` only when both are
   the expected ones, once per page. Anything else (another account or household,
   no answer, a page that skips it) mounts nothing: a mismatch ends the web
   session (cookies cleared, page blank) and fails with `session-mismatch`.
3. The page reports `ready` (`mounted`, accepted only after the verdict) or
   `failed`; 30 s of silence is `failed` (`timeout`). A page that did not mount
   is blanked. A 401 `urn:stube:problem:unauthenticated` to the module's
   `ctx.api`, or one the Android webview reports for the server's origin, ends
   the web session through the handoff (`signInRequired`).
4. Navigation goes through `ModuleWebViewNavigation`: the page's own load and
   `about:blank` load; other origins and `/login`, `/oauth/`, `/account/` and
   `/bff/login` go to `openExternal` as a bare URL; same-origin pages, subframes,
   other schemes and the handoff are refused, so nothing replaces the module.
5. `ModuleBridge` answers the page's messages. `navigate` and the `window`
   members reach the callbacks you pass; `events.subscribe`,
   `openModule`, `dnd.offer` and `background.*` answer
   `unavailable` and are counted in `unavailableServices`, as do `progress` without a sink, `toast` until
   you pass `onToast` and `objects.open` until you pass `resolveObjects`
   (below). `objects.resolve` stays `unavailable`. Nothing pretends they
   worked.
6. `retry()` after `failed` or `signInRequired` takes a new handoff code, reads
   the manifest again and loads a new page; late replies and messages of the
   page it replaces are dropped. `ModuleWebViewHostView` shows the webview with
   the app's `statusBuilder` over it until the module mounted, and passes `retry`
   only in those two states.

`ctx.toast` shows the person what a module did or could not do. Pass the app's
messenger to the shared notice (`stube_ui`):

```dart
ModuleWebViewHost(
  // ...
  onToast: (message, kind) => showStubeToast(
    messengerKey.currentState!, // MaterialApp(scaffoldMessengerKey: messengerKey)
    message,
    kind: StubeToastKind.values.byName(kind.name),
  ),
)
```

A toast's `action` cannot cross the bridge, so none is shown. A message that is
empty or longer than 500 characters, or a kind other than `info`, `success` and
`error`, is refused with `invalid-argument` and never reaches `onToast`.

`ctx.objects.open` shows an object in the module that asked, so a person can
open a file from a folder and come back to it. Pass the lookup of the visible
objects:

```dart
ModuleWebViewHost(
  // ...
  // POST /objects/resolve, bound to the session and its household:
  resolveObjects: sessionObjectResolver(
    session,
    httpClient: httpClient,
    isCurrent: () => mountIsLive,
    onAuthenticationFailure: endAccount,
  ),
)
```

The page's request is only an id: a reference, media type, deep link or window
request it adds is ignored, and the server decides what the object is. The
host chooses among its own manifest entry's `open_with` handlers and deep links
(never another module's, whatever matches more closely), then moves the page as
`routeChanged` does and calls `onNavigate` with the route, so the app's back
stack holds the folder and then the file. The app's back gesture calls
`host.routeChanged(path)` with the previous route, which shows the folder again.
Refusals reject the page's call and open nothing: `not-found` for an object
the household cannot see, `unsupported` for one another module shows (the app's
router opens those, mobile-apps task 24.3), `out-of-order` before the module
mounted, `invalid-argument` for something that is not a global id, and
`failed`, without the lookup's detail, for anything else. A lookup that answers
after the session ended, the household changed or the host was disposed opens
nothing.

A link in the page with `target="_blank"` opens like any other link to that address,
because the page never gets a second window: the bridge drops the target, and the
navigation policy sends other sites to the platform browser.

A `tel:` link with one number or a `mailto:` link with one address opens the phone's
own app, but only after a real tap or key press on it. A navigation does not say who
asked for it, so the policy refuses both there, also for scripts, frames and redirects.
Instead `host.js` posts `links.open` with a key that it takes out of the page before the
bundle loads.

`ctx.progress` shows a running task, such as a Files upload, in the app, so the
person sees it while using any other destination. Three parts, none of which
belongs to one view:

- `ModuleProgressStore(householdId:)` holds one household's rows. Create it with
  the signed-in household, above every module page, and `dispose()` it when the
  household changes and on sign-out. It refuses a source for another household.
- `ModuleWebViewHost(progress: store.openSource(moduleId:, householdId:))` feeds
  it. Give every host its own source. The host clears the source whenever its
  page ends (failure, retry, `ended`) and closes it in `dispose()`, so a destroyed
  webview leaves no row and a late message changes nothing.
- `StubeProgressTray` (`stube_ui`) draws the rows with `StubeProgressRow`; a
  screen reader reads each as its label and a percentage, or the label alone
  while the size is unknown.

```dart
// In the signed-in shell's state, beside the hosts (not in a module's page):
final store = ModuleProgressStore(householdId: household.id);
// Per Files host:
ModuleWebViewHost(
  // ...
  progress: store.openSource(moduleId: 'files', householdId: household.id),
)
// Above the navigation bar, outside the page that switches with the tabs
// (`StubeScaffold(aboveNavigation: …)` is that place):
ListenableBuilder(
  listenable: store,
  builder: (context, _) => StubeProgressTray(
    rows: [
      for (final entry in store.entries)
        StubeProgressRow(
          key: ValueKey((entry.moduleId, entry.taskId)),
          label: entry.label,
          done: entry.done,
          total: entry.total,
        ),
    ],
  ),
)
```

A row ends when the module reports `null`, when `total` is above zero and `done`
reaches it, or when its page ends. The bridge answers `invalid-argument`, and
shows nothing, for a task id that is empty or longer than 128 characters, a
label that is empty or longer than 200, a `done` or `total` that is not a whole
non-negative number, or a seventeenth task at once; a report before the session
check is `out-of-order`; with no `progress` sink it answers `unavailable`.
`test/module_progress_tray_test.dart` is this composition under test, and General's `ModuleShell` is it in the app (`apps/general/test/files_tab_test.dart`).

One host serves one account and household: after `ended`, or when either
changes, the app builds a new controller, handoff and host and calls
`dispose()` on the old ones. General wires all of this for Files
(`clients/apps/general/lib/modules/web_module_mount.dart`, task 25.5); its
toast needs `ModuleWebViewHost.onToast` and `showStubeToast` (task 24.3b.1). Left
open: the services above, mounting a `backgrounds` entry, and the session
cookie and gateway CSRF behaviour on a device.

Test it in headless Chromium from the repository root (`make web` builds the
shell and the Files bundle first):

- `pnpm exec vitest run --project module-host-page` drives `host.js` with a fake
  channel.
- `pnpm exec vitest run --project module-host-page-e2e` renders the page with the
  real shell import map and the real built Files bundle, serves them with
  synthetic household data and the gateway's CSRF rule from a local server, and
  loads the page in Chromium with the policy enforced. `test/fixtures/host_page.golden.html`
  keeps that renderer equal to `HostPage.render` (`UPDATE_GOLDEN=1 flutter test
  test/host_page_test.dart` rewrites it).

## Knowing a module takes completed uploads

Web contract 1.3.0 adds `Intent.uploads` to a `share` intent: claims on files the
app already uploaded, so a module need not receive the bytes again (mobile-apps
amendment A17). Each claim is `{name, type, blake3, size, claimExpiresAt}` (an
ISO 8601 UTC instant) and nothing else: no upload id, path, URI or byte. `files`
stays for browser hosts. The webview host delivers `uploads` (task 24.3b.11).

`ModuleHostRegistry(nativeModules).acceptsUploads(
manifest, moduleId, path)` is true only for an authorized module that the app
hosts on the web, whose bundle range starts at `^1.3` (a bundle that reads the
claims says so) and whose manifest lists `/<moduleId><path>` as a share target
route, such as `/files/save` for `/save`. A compiled-in native module takes none.
Ask it, with the manifest of the active household, before anything is copied,
hashed or uploaded.

## Handing completed uploads to a module

Only after `acceptsUploads` (above) is true should the app upload.

**Hand them over.** Give the host what was uploaded:

```dart
final host = ModuleWebViewHost(
  /* as above */
  route: '/save',
  uploads: UploadsHandoff(
    accountId: session.record.accountId,       // who uploaded
    householdId: session.tokens.household!,    // where
    moduleId: 'files',
    path: '/save',                             // the route the page opens at
    claims: [UploadClaim(name: 'a.pdf', type: 'application/pdf',
        blake3: hex, size: n, claimExpiresAt: expiresUtc)],
  ),
);
```

1. Before it renders a page the host checks that the handoff's module, account,
   household and path are the host's own, that there is at least one claim and
   that the bundle declares `^1.3` or later. Otherwise it drops the claims and
   fails with `uploads-denied`; no page loads.
2. The page's configuration carries only `intent: {kind: "share", uploads:
   "pending"}`, never a claim. After `session.verify` and before the bundle is
   imported, the page posts `uploads.take`. The app answers `{uploads: [...]}`
   once, per page, only after the session verified and before `ready`.
3. At that first ask the host forgets the claims, whatever it answers. A claim
   that lapses within 30 s (`uploadClaimMargin`) of the ask makes the whole share
   `stale`: the answer is `stale` and the page fails with `uploads-stale`; any
   other refusal is `denied` and the page fails with `uploads-denied`. The page
   hands the module a frozen copy of the five fields.
4. Nothing replays them. A `retry()` before the ask offers them again; after it
   the new page has no marker and `uploads.take` answers `denied`. A route other
   than the handoff's path, reached by `routeChanged`, `ctx.navigate` or
   `objects.open`, forgets them. `uploadsPending` says they still wait and
   `uploadsDelivered` that a page took them: a share the person still wants after
   a failure is a new share.
5. Claims are not logged, not in a URL or the page, and print as counts
   (`UploadClaim(size: n)`).

The bundle that receives them (Files `/save`) reads `ctx.intent.uploads` and
declares `^1.3`; the server consumes a claim with `POST /files {blob}`.

## Confining a signed-in webview

`ModuleWebViewNavigation` (`package:stube_module/webview_navigation.dart`, also
outside the main barrel; mobile-apps task 24.3a) puts a navigation delegate on
the controller once the handoff is `ready`. `ModuleWebViewHost` uses it for the
page it loads (with `ownPage`, see above); on its own it serves a webview that
follows the server's pages:

```dart
await handoff.start();
if (handoff.state == ModuleWebViewHandoffState.ready) {
  final navigation = ModuleWebViewNavigation(
    origin: publicUrl,
    controller: controller,
    openExternal: (uri) => launchUrl(uri, mode: LaunchMode.externalApplication),
    onUnauthenticated: handoff.reportUnauthenticated,
  );
  await navigation.install(); // then load the host page (24.1)
}
```

`start()` takes the delegate back, so call `install()` again after each start,
and `dispose()` the object when the session ends. The webview follows
same-origin pages only. For the main frame, other origins and the server's
`/login`, `/oauth/`, `/account/` and `/bff/login` pages are cancelled and passed
to `openExternal` as a bare URL; subframes, other schemes, URLs with
credentials and `/bff/handoff*` are refused without opening anything. A 401 from
the server's own origin (reported on Android only) calls `onUnauthenticated`
once per `install()`. `ModuleNavigationPolicy.decide` is the same decision
without a controller.

Run the workspace checks from the repository root: `make dart-check`.
