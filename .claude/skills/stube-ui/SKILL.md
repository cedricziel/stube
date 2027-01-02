---
name: stube-ui
description: Build Stube user interface, including Flutter screens and widgets in `clients/`, shared design-system components, server-rendered login and share pages, and the UI metadata a module declares. Use when a task adds or changes anything a person sees. Not for server-only module work; use stube-module for that.
---

# Build Stube UI

Stube has several clients that must feel like one product:

Package dependencies follow the client architecture: apps depend on shared
client packages, and shared packages do not depend on apps. Web shell and module
UIs consume shared `@stube/*` packages; module UIs never import another
module's implementation. `make architecture` checks these Dart and web package
edges; update the explicit rules in `scripts/check-client-boundaries.py` when
package ownership changes.

- **Stube Photos** for automatic camera backup and a dedicated photo library.
- **Stube Hub** (General) for household modules, including Files and the shared photo library. Prioritize iPhone, iPad and Mac. Build Mac folder sync into Hub and adapt controls to platform capabilities.
- **One web shell** that hosts every module's web UI.
- **Server-rendered pages** for login, consent and public shares.

The web shell, the general app and how modules ship UI to them are defined by the `client-architecture` change. Check `openspec/changes/client-architecture/` (or `openspec/specs/`) before building web module UI or module hosting. If the change is not there yet, don't invent a contract; ask.

## Apple TV

The Flutter workspace has no tvOS target. In `clients/apps/tv` use SwiftUI system styles, native focus and AVKit. Use PhoneCode for the QR code, address and matching short code. Use FeaturedAlbum for the focused cover and AlbumViewer for full-screen stills and shuffled shows; PhotoSequence decides their order. Use Shelf for the photos of an album or a month, and PartPicker to switch the parts of a tab. Lyrics decides what LyricsView shows: timed lines follow the position and take no focus, verses do. Use NowPlaying for tracks and keep video in AVKit. Share the Music cover between the lists and player. Use MusicPages for every paged Music list, Fetched for a page that reads one thing, MusicCover for their tiles and TrackQueue for tracks that play in order; Stream moves through it. Start music with Connection.play so that it outlives the screen and ends with the session. Keep Photos and Music requests in Media and playback in Stream. Music search lives in TracksShelf and TrackBrowser: keep typed text local until submission, send the trimmed existing `q` parameter with title sort, reset results and cursor for new searches and Clear, keep the query and cursor for paging and retry, ignore late answers from superseded searches, and store no search history. Keep its search field and Clear reachable with the remote. Account shows only what the TV already holds (server, granted scopes, version), because a TV has no `core:read` for names. The home screen extension in `TopShelf` reads only what `HomeAlbums` saved: never give it a token, a request or another source file. Generate the project with XcodeGen and run `swift test` on macOS.

## Where things go

| UI                               | Location                                                         | Rules                                                                                                                                  |
| -------------------------------- | ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Design tokens and shared widgets | `clients/packages/stube_ui`                                      | The only source of colours, type, spacing and icons. `StubeMediaGrid.canOpen` may restrict per-item opening while leaving selection-mode taps available; `onItemShown` lets a caller load a thumbnail only for built tiles; `onRetry` is the separate Retry of a failed tile that cannot open; `focusableTiles` opts the tiles into keyboard and switch focus (off by default, one semantics node, never a second button). `StubeScaffold` swaps its bottom bar and rail inside one tree, so a window that changes width keeps the page's state (route, back stack, focus); never mount the page separately per layout. |
| Web tokens and shared components | `@stube/tokens`, `@stube/ui` (`web/packages/`)                   | Web tokens are generated from `design/tokens/`; the components are built on them. See [Shared web components](#shared-web-components). |
| Auth, sync, server discovery     | `clients/packages/stube_core`                                    | Screens leave tokens and cursors to the SDK. `stube_ui` may import `stube_core` for `ServerConnectScreen`, `SignInStep` and `SignInPanel`. Keep the dependency one way. Bind `EventStream` to one session and `HouseholdScope`, run a collection's `/changes` in `onStateChange`, resync everything in `onReset`, and call `stop()` on sign-out or a household switch. |
| API calls                        | the generated `stube_api` package                                | Regenerated from OpenAPI, never edited by hand and never bypassed with hand-written HTTP.                                              |
| App screens                      | one package per app in the `clients/` workspace (none exist yet) | Compose `stube_ui` widgets. A widget used by two apps moves into `stube_ui`.                                                           |
| iPhone Share extension sheet     | `clients/apps/photos/ios/ShareExtension`                         | The sheet qualifies for a native SwiftUI exception because the extension has too little memory for a Flutter engine. System fonts, colours and controls only, no tokens. A string it shares with `share_sheet.dart` is tagged `// flutter` in `ShareStrings.swift`, and `share_sheet_strings_test.dart` fails when the two drift. Document the platform constraint for each native exception. |
| Hub Watch companion | `clients/apps/general/ios` | watchOS runs a separate SwiftUI target. Use native controls and system styles. Hub owns sign-in and household selection. Through the phone, pass only the fields each view needs over WatchConnectivity. For checks and undo, revalidate shared membership on the phone and keep the original revision and idempotency key on retry. For weekly completions recheck the signed-in assignee and shared list, keep the displayed date and key on retry, and never take over. For Today, pass the phone’s local day and IANA zone to Calendar, request shown occurrences and keep section failures independent. Show a page read in the last five minutes while it is read again, and a full loading view only when there is nothing to show. Verify refresh with the paired phone locked before expanding the companion. A Watch that a member connected with **Use the Watch without iPhone** has a sign-in of its own (`WatchSignIn.swift`) and reads and changes shared lists, weekly tasks and Today on the server first (`DirectLists.swift`). Only a connection failure leads to the phone, never an answer of the server. A change that may have left the Watch is retried only by the path that sent it, because the other path would count its key as new and add the item twice. A 409 for the retry of an addition or a completion may mean that the first copy still runs: keep the key and the date, and read again. Only a change that the phone may have sent waits for the phone. Today uses the Watch’s own clock there: drop it at midnight and when the time zone changes, always ask for `shown` occurrences, and show a part that cannot be read as unavailable, never as empty. Only such a Watch stores anything: the shared list opened last, without weekly tasks, for four hours after its refresh (`StoredList.swift`). Show it read-only with the **Offline** status and its refresh time. Delete it on every refusal, never because nothing answered, and store no page of another account or household. Keep the rules of `watch_shopping.dart`, `watch_chores.dart`, `watch_today.dart` and `DirectLists.swift` the same by extending `clients/fixtures/watch`, which both test suites read. |
| Login, consent, share pages      | identity's `pages` (askama templates)                            | Server-rendered with one stylesheet and a strict CSP; forms carry CSRF tokens. No client framework.                                    |

The Hub Watch complication uses WidgetKit. Only the unchecked count and five-minute deadline cross the watchOS App Group boundary. Keep WidgetKit previews anonymous and clear the timeline on known access loss.

## What a module declares

A module never ships navigation code. It declares a `ClientSurface` (nav entry, deep-link routes, "open with" handlers by MIME type, share targets) and a `SettingsSchema` (JSON Schema). The clients render navigation and settings from these. See core-foundation design D14 and D16.

The web shell lists dynamic launcher apps only for authorized modules that declare `dynamic_apps`, fetches entries from the declaring module in the active session, validates global app IDs and built-in icons, opens them through the declaring bundle, keeps static navigation when a provider fails, and clears entries on sign-out, household switch or disablement.

Hub's signed-in launcher lists those dynamic apps on Home only for enabled authorized providers whose token has the module's read scope, validates global app IDs, built-in icons and names of at most 80 Unicode scalars, opens native modules through `/app/<global app ID>`, and fails closed without an external browser fallback. Entries live only in the session: clear them on sign-out, household switch, failed refresh, disablement or late replies, and keep static navigation usable. Run `flutter test test/hub_launcher_dynamic_apps_test.dart` in `clients/apps/general`.

## Web UI for a module

A module's web UI lives in `server/crates/stube-<module>/web/`, a pnpm workspace package with `src/index.ts` as its entry. The entry exports `mount(el, ctx)` and optionally `backgrounds`, typed by `@stube/sdk` (client-architecture design D3). Build it with `@stube/vite-plugin` in `vite.config.ts`:

```ts
import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "files",
      windows: { multi: true, default_size: [880, 600] },
      accepts: ["files/file"],
    }),
  ],
});
```

- `pnpm --filter <package> build` writes `dist/`: content-hashed JS and CSS, plus `stube-bundle.json` with the bundle metadata and file list that the Rust embed macro reads.
- `runtime: "shared"` (the default) leaves `svelte`, its mapped subpaths, `@stube/sdk` and `@stube/ui` to the shell's import map, from `@stube/sdk/shared-specifiers.json`. The build fails if the module resolves a different Svelte version than that list or imports an unmapped `svelte/*` subpath. `runtime: "bundled"` ships its own framework and shares only `@stube/sdk`.
- Imports of shell sources (`web/shell/`, `@stube/shell`) and of `/assets/` or `/ui/` URLs fail the build.
- `budget` is the gzip limit in bytes for the entry and its static imports; the default is 60 KB. Load rarely used views with `import()` instead of raising it. Component tests fetch such a part before they start, never by waiting longer: Files and Photos do it for every part in `warm-parts.ts`, other modules with a `beforeAll`.
- `vite dev` proxies `/api`, `/bff` and `/ui` to `STUBE_DEV_SERVER` (or the `devServer` option).
- Call REST routes with `createApiClient<paths>(ctx.api)` from `@stube/sdk/client` and `paths` from `@stube/sdk/openapi`; name a payload `components["schemas"]["…"]` instead of writing its interface by hand. It throws `ProblemError` for every failure answer. When `data` is `undefined` for a route that answers a body, the route lacks its utoipa annotation: add it on the server and run `make api-client`. Use `ctx.api.fetch` only for bytes, uploads and routes outside the document (`/bff/*`); for an API path there, disable `stube/generated-client` on the line and say why. In Dart, call API routes through `stube_api`: `scripts/check-api-ratchet.py` fails CI when hand-written paths increase. For bytes, uploads and links, say why in `// api-path: <reason>` on the line or the one above.
- Unit-test `mount` with `createTestContext` from `@stube/sdk/testing`. A host (shell, share page, webview) checks its context shape with `assertHostConformance` (only `dnd.draggable` and `dnd.dropTarget` may be unsupported; `contractVersion` is a version string) and proves `dnd.offer` with `assertHostBehavior` against a controlled fixture, never a real dialog. A passing shape check does not show a member works.

Native audio and video use `ctx.api.mediaUrl(path)` for the existing same-origin content route. The browser sends the session cookie and Range requests; the route checks access on every read. Keep image previews bounded. Download individual files and managed folder ZIPs with `ctx.objects.save?.(id)` when the host has it (folder ZIPs also require `ctx.objects.folderArchives` from web contract 1.4). The Hub app opens its own save dialog and returns `{ saved }`, false on cancel, with no bytes in the page. A page that made text, such as a CSV table, uses the separate optional `ctx.objects.saveText?.({ name, type: "text/csv", text })` from web contract 1.6.0; its rules are in the web-module-contract and mobile-module-hosting specs. Dart's `ObjectAccess` deliberately has no `saveText`: it is a web page's call through the bridge. A browser without a save host uses `ctx.api.fetch`.

A view link (`session.kind === "link"`) signs requests in the page, which a media element's own are not. There, play from `ctx.api.streamUrl?.(path)` (web contract 1.5) when it answers an address, and keep the bounded read otherwise. Use it for playback only: save a file with `ctx.api.fetch`. The share page serves those addresses from its media worker (client-architecture D27); hosts whose `mediaUrl` already authorizes leave `streamUrl` out.

A module UI that sends files uses `@stube/upload` (`createUpload`, `appendAll`, `hashInWorker`), never its own copy and never another module's.
Text that only the browser has goes through `@stube/kept`, so that the sign-out question can count and delete it.
For a retry with a saved idempotency key, use `startUpload` and check its `completion` before sending bytes again.

A view link mounts the module on the share page with `ctx.session.kind === "link"`, the linked object as `ctx.intent` and no account or household. Check it and offer read-only views of that object. Only `ctx.api.fetch` carries the link's token: a `mediaUrl` on a media element or a download anchor answers 401, so read the bytes with `fetch`. The page allows no frames. A file on a mounted folder (`origin: "external"`) cannot be read through a link; say so instead of offering a download.

## Native module in the General app

Hub on Mac uses Save ZIP… for the native panel and checks the active export again before publishing the chosen file. Hub on iPhone and iPad reuses the Photos album action under More actions. Supply the system save dialog through the native module factory and keep the location warning and cancellation in the shared view.

A module that ships a Flutter package (`stube_photos`) implements `NativeModule` from `clients/packages/stube_module` and is listed in the General app's `nativeModules`. Its `contract` is a caret range of the web contract (`^1`); the app hosts it natively only when that range admits the server's web contract version, else it falls back to the module's web bundle, else to "Open in browser". `NativeModuleContext` carries every member of the web `ModuleContext`; when `web/packages/sdk/src/contract.ts` gains a member, the Dart interface and its coverage test change in the same PR. A native module in Hub calls `ctx.navigate` with the declared route it shows, and `/` on its start page, so Handoff can offer that page; Hub does not send the route back through `routeChanges`. `ObjectOpener` implements `ctx.objects.open` (resolution, `open_with` matching, `/app` route mapping) so the app and every native module share one behaviour; do not reimplement it per module. The package depends on `stube_api` and `stube_core` (for the webview handoff) only; the boundary rules live in `scripts/check-client-boundaries.py`. A web module's webview gets its session through `ModuleWebViewHandoff` (`package:stube_module/webview_handoff.dart`, outside the barrel until a host exists): one fresh code per attempt from `stube_core`'s `WebviewHandoffClient`, sent only in the `Stube-Handoff-Code` header, never logged, with `end()` on sign-out or a household or account switch. Once it is `ready`, `ModuleWebViewHost` (`package:stube_module/module_web_view.dart`) mounts the module's bundle in the app-bundled host page (`assets/host/host.html`, `host.js`): the app reads the manifest with its bearer and renders the import map and a hash-based CSP into the page, which never sees a token. A host is opened for one account and household (`expectedAccountId`, `expectedHouseholdId`): it checks the manifest's `household.id` and has the page report its web session through `session.verify` before any bundle loads, so a bundle never runs in another person's session; `retry()` starts a failed host over, `ModuleWebViewHostView` draws the app's own status over the webview, and a new account or household needs a new host. Services the app does not provide yet answer `unavailable` from `ModuleBridge`; do not make them no-ops. A change to the shell's CSP in `stube-web` or to `ModuleContext` fails a test until the host page follows. The host confines its webview with `ModuleWebViewNavigation` (`package:stube_module/webview_navigation.dart`): its own page only, other origins and `/login`, `/oauth/`, `/account/` and `/bff/login` to the platform browser through an injected opener, and a same-origin 401 into `reportUnauthenticated()`.

## Shared web components

`@stube/ui` (client-architecture design D20) holds the shared Svelte components. Each one follows its WAI-ARIA Authoring Practices pattern and takes its looks only from tokens. Use them before writing your own; a test checks that this table matches the package's exports. For choosing between them, extending one with a variant, or the table/stats contracts, load the `ui-components` skill.

Svelte deprecates `{@const}`, `class:` and `use:`, and ESLint rejects them. Write `{const x = $derived(y)}`, `class={["a", { b: condition }]}` and `{@attach fn(options)}`.

| Component     | Use it for                                                                                                         |
| ------------- | ------------------------------------------------------------------------------------------------------------------ |
| `Button`      | Actions. Variants `primary`, `secondary`, `quiet`, `danger`, `danger-outline`; `loading` sets `aria-busy` and blocks clicks.         |
| `Initial`     | A person's initial in a round tile beside their name. Decoration only; the name carries the meaning.              |
| `IconButton`  | Icon-only actions. `label` is required and becomes the accessible name and the tooltip; `tip` is for a tooltip that says more or less than the label. `caption` names it under the icon on a touch bar; `label` must contain it. |
| `Icon`        | A decorative icon from the registry (`aria-hidden`); put meaning in the surrounding text.                          |
| `Switch`      | An on/off setting that applies at once.                                                                            |
| `Checkbox`    | A choice that is submitted later, or an item of a list that a person ticks off; supports the indeterminate state. `hideLabel` where the words beside it are not plain text. |
| `RadioGroup`  | One choice among a few visible options; arrow keys move and select.                                                |
| `TextField`   | Text, date or time input with label, description and error text tied by `aria-describedby`; `pointer` maps problem errors to it; `rows` takes several lines. |
| `Select`      | One choice among many, as a listbox popup.                                                                         |
| `SharePanel`  | Who has access to an object, shared with household members or by view link; takes the window's `ctx`. Files uses `changeRoles="members"` for versioned direct grants.              |
| `ShareDialog` | `SharePanel` for a collection that a person added, such as an address book or a task list; asks with the number of things in it. |
| `Table`       | Tabular data with sorting, debounced filters, selection, summary, export, cursor paging, rich cells and row actions. |
| `Stat`        | One KPI: label, formatted value, optional unit, delta and hint; `card`, `inline` or `compact`.                     |
| `StatGrid`    | A `2`/`3`/`4`-column grid of `Stat` tiles that wraps on narrow screens.                                            |
| `Popover`     | Non-modal content anchored to a trigger.                                                                           |
| `Tooltip`     | A short label shown on hover or keyboard focus. Never put interactive content in it, and give an `IconButton` a `tip` instead.                                        |
| `MenuButton`  | A button that opens a `Menu`.                                                                                      |
| `Menu`        | A list of commands with arrow keys and type-ahead. Given `at`, a context menu at that point; an item's `hint` names its key. Items with `checked` are one choice (`menuitemradio`). Ask for it with the `itemMenu` attachment on the element that holds the items: right click, press and hold, menu key and Shift+F10.                                                                 |
| `Dialog`      | Modal content: traps focus, closes on `Escape`, returns focus to its opener.                                       |
| `RestoreDialog` | What a person deleted and can restore: name, content, last day. Says when it loads, is empty or failed.          |
| `RecentlyDeleted` | The **Recently deleted** list behind `RestoreDialog`: load pages, restore with one `Idempotency-Key` per row that stays after a lost answer, ask first for an earlier version, and say too late, full, unreadable or no access. Give it the calls, texts and `about` for a row. |
| `SectionNav`  | The sections of an app: a sidebar (`side`) or a switch in a narrow title line (`bar`); `aria-current="page"`.      |
| `Tabs`        | Switching between views in one place; automatic activation.                                                        |
| `Toolbar`     | A row of controls that is one tab stop, with arrow keys inside.                                                    |
| `LineHeights` | What a line of text needs now, so that the rows of a list grow with large text.                                    |
| `textGrowth()` | How much larger than usual the text is. Multiply a width where a script changes the layout by it, such as one column instead of two. |
| `ListView`    | A virtualised list with single or multiple selection; one tab stop; can be a drag source.                          |
| `GridView`    | The same as `ListView` laid out as a grid of tiles.                                                                |
| `CoverGrid`   | Albums as tiles with a cover, a title and one line; each tile is a button, `onmenu` offers its actions. `shape="round"` for people. With larger text the tiles widen and names wrap in full. |
| `Cover`       | One square cover or its placeholder, as wide as the element around it.                                             |
| `Breadcrumbs` | The path to the current location; the last item has `aria-current="page"`.                                         |
| `ProgressBar` | Determinate or indeterminate progress with a label.                                                                |
| `UploadPanel` | Uploads in progress as rows with progress, errors, Retry and Cancel; the pause button only for a queue with pause, "Clear list" once nothing is active; `collapsible` keeps it to one line that opens on a failure. |
| `Spinner`     | Short waits where progress is unknown.                                                                             |
| `EmptyState`  | An empty list or view: one icon in a soft tile, a title and an optional action.                                    |
| `ProblemView` | A server problem: shows its `title` and `detail` and picks actions by problem `type`, never by status.             |
| `SchemaForm`  | A settings form rendered from a JSON Schema; submits only changed keys as a merge patch.                           |

## Token roles

A test checks that every custom property named in this section, the component table and the accessibility checklist is defined in `tokens.css`. Components and module UI read these CSS custom properties from `@stube/tokens`; never write a raw colour, size or duration. Each colour role has a Day, an Evening and a high-contrast value, so pick a role by meaning, not by how it looks in one theme.

- Surfaces: `--surface` (window bodies, pages), `--surface-raised` (menus, dialogs, popovers), `--surface-sunken` (sidebars, wells, inputs on raised surfaces), `--surface-hover` (hover fill of rows, menu items and quiet buttons).
- Lines: `--line` (dividers; never the only boundary of a control), `--line-strong` (control borders), `--edge` (window and overlay edges).
- Text: `--ink`, `--ink-muted` (secondary text), `--ink-disabled`.
- Accent: `--accent` (primary buttons, selection, links), `--accent-hover`, `--on-accent` (text on accent), `--accent-soft` (selected rows and tiles), `--accent-ink` (accent text on soft fills).
- Status: `--success`, `--warning`, `--danger`, `--info`, each with a `-soft` fill (for example `--danger-soft`); `--on-danger` is text on `--danger`.
- Glow: `--glow`, `--on-glow`, `--glow-soft`, `--glow-ink` are reserved for the dock, the mini player, now-playing and unread indicators; the ESLint rule `stube/glow-allow-list` rejects them elsewhere.
- Swatches: `--swatch-teal`, `-blue`, `-purple`, `-pink`, `-red`, `-orange`, `-green` and `-grey`, each with a `-soft` ground for ink text (for example `--swatch-teal-soft`). They are the colours that a person picks for something of their own, such as a calendar. They carry no meaning, so the name stands beside them.
- Overlays: `--scrim` behind modal dialogs; `--shadow-rest`, `--shadow-overlay` and `--shadow-window` for depth; `--layer-menu` and `--layer-modal` for stacking.
- Type: the `type-*` classes (`type-title`, `type-body-strong`, `type-meta`, …) from `typography.css`, which the shell links and every module host copies, or inside components `font: var(--type-body)` with `letter-spacing: var(--type-body-tracking)` (also `-label`, `-meta`, `-heading`, `-title`, `-display`, `-code`, and `-body-touch` in compact mode). A whole sentence that explains a card, a choice or an empty state is `type-body` in `--ink-muted`; `type-meta` is for the details of a row (address, date, path, status), group names in the side list and a hint directly under an input.
- Spacing and shape: `--space-1` to `--space-6`, `--space-8`, `--space-10`, `--space-12`, `--space-16`, `--radius-xs` to `--radius-xl` and `--radius-full`, `--control-sm`, `--control-md`, `--control-lg`, `--icon-sm`, `--icon-md`, `--icon-lg`, `--target-min`, `--touch-target`.
- Motion: `--duration-fast` (hover, toggles), `--duration-base` (menus, popovers), `--duration-slow` (windows), with `--easing-standard`, `--easing-enter` and `--easing-exit`.
- State: `--focus-ring` for every focus indicator, `--opacity-disabled` for disabled controls.

## Texts and languages

The sign-in pages are in English and German; `openspec/specs/interface-language` says what holds for every translated part. A page takes its texts from `texts::current()` in `server/crates/stube-identity/src/pages/texts/`, never from the template or the handler. A text missing in one language does not compile. A page is in one language throughout: until all of it is translated, it stays in English and says so in `lang`.

The web desktop takes its texts from `texts()` in `web/shell/src/texts/`. Read them when they are shown, never while a file loads, because the language is known only after the start. `stube/no-literal-text` finds a text written elsewhere; a package joins it in `web/tools/lint/src/index.ts`.

The components of `@stube/ui` bring their own texts, from `uiTexts()`. A translated window calls `provideUiTexts(await loadUiTexts(session.locale))` in its root component; without it they stay in English. It also sets `lang` on its root element, because the desktop marks every app as English. `translateWindow(el, locale, …)` from `@stube/ui` does the loading and sets `lang`; pass it the `load` of each catalogue of the app, made with `catalogue`. Calendar is the example for a module: `mount` in `server/crates/stube-calendar/web/src/index.ts`, `src/texts/` and `test/german.test.ts`. Settings and Admin call it through `mountTranslated` in `web/system/src/mount.ts`. Their texts are in `web/system/src/texts/` and its `admin/` folder. `inPageLanguage` puts a problem of the server into that language; call it where the app reads a refusal, as `apiClient` in `web/system/src/api.ts` does. The German of common problems is in `web/packages/ui/src/texts/problems-de.ts`.

In Flutter, a shared screen takes its texts from `StubeTexts.of(context)` in `clients/packages/stube_ui/lib/src/texts/`, and an app keeps its own beside it, such as `HubTexts` or `PhotosTexts`. Each language is a class, and "Sie" extends "du". The app puts a `StubeLanguageHost` above its navigator and tells it with `follow` who is signed in: then the account's choice applies, otherwise the phone's language. A text made on a signed-in screen but shown after signing out comes from `signedOutOf(context)`. A part that translated and other screens share, such as `HouseholdSwitcher`, uses `ofScreen(context)`: it is English unless a `StubeTranslated` is around it. `StubeLanguageTile` is the row that shows and changes the choice. `StubeLanguageScope.tagOf(context)` is the language as a tag with the phone's region; Hub gives it to a module as `session.locale`. Without a host, the texts are English. Wrap a page that is translated completely in `StubeTranslated`, which also puts Flutter's own texts, such as the back button, into the language. Inside one, such as below Hub's navigation, wrap a page that is not translated yet in `StubeUntranslated`. Name an app with `moduleDestination(module, language: tag)` on a translated screen, and without the language elsewhere. A sheet that needs one of those before it is built, such as the name of its barrier, takes it from `StubeTranslated.materialOf(context)`. Word a list that a page keeps, such as saved accounts, when it is shown: the account's choice can arrive after the page. The same holds for a problem that a controller keeps: keep which one it is, or a function of the texts as `ShareReview.message` does, not the words. `StubeProblemView` words the server's problem by its `type` in that language, and otherwise quotes the server; give it `unanswered`, what the screen could not do, for when no server answered. Give it `words` for a problem that the app found itself, such as a video that does not play. Android's notifications and the iPhone's card of a running backup are worded without a screen: the fixed words are in `NoticeWords.kt` and `ContinuedRun.swift`, how far the run is comes from `BackupWords`, and `tellNoticeLanguage` hands over the account's choice. So far these are the pages of Hub and Photos before signing in, the renewed sign-in, the account menu, the Backup screen, the first setup of the backup and Shared photos in Photos, the sheet that shares several photos, the Library, saving photos as a ZIP, the photo viewer with its details, the video page and the panel that sends or saves a copy in Photos and Hub, the list of albums, the page of one album with its cover, sharing and leaving it, and adding photos to one in Photos and Hub, the search for photos with its albums in Photos and Hub, the bar around the Library in Photos, the navigation, Home, the list of apps, the pages around an app, the notifications, the search, the page for a link, the account page, the members of a household, the tasks, connecting a phone, setting up this device, the sign-ins, sending a file as a guest, the checked copy of a folder and shared files in Hub, and the question before signing out.

German says "du", in short sentences. `de_formal.rs` holds only the texts that differ with "Sie", so change both files together; a test there finds a forgotten "du". Both use these words everywhere:

| English | German |
| --- | --- |
| household | Haushalt |
| owner, admin, member, guest | Haushaltsleitung, Admin, Mitglied, Gast |
| invitation | Einladung |
| join | beitreten |
| account | Konto |
| username | Benutzername |
| sign in, sign out | anmelden, abmelden |
| passkey | Passkey |
| recovery code | Wiederherstellungscode |
| authenticator app | Authenticator-App |
| save (keep safe) | sichern |
| save a file or a copy | speichern |
| back up the phone's photos, backup | sichern, Sicherung |

## Accessibility checklist

Check each of these before a component or view is done:

- [ ] Every interactive element has an accessible name; icon-only controls use `IconButton` with a `label`.
- [ ] Keyboard alone reaches and operates everything: Tab order follows reading order, Enter and Space activate, Escape closes the innermost popup, arrow keys move inside lists, grids, menus, tabs and toolbars.
- [ ] A list, grid, toolbar or tab list is one tab stop.
- [ ] Focus shows `box-shadow: var(--focus-ring)` on `:focus-visible` and is never removed.
- [ ] Opening a dialog or menu moves focus into it; closing returns focus to the control that opened it.
- [ ] Labels, descriptions and errors are tied to their control (`aria-describedby`, `aria-invalid`); errors come from the problem's JSON pointers.
- [ ] Status never relies on colour alone: an icon and a word go with every status colour.
- [ ] Text and controls meet contrast (4.5:1 for text, 3:1 for focus rings and control borders) in Day, Evening and high contrast; using token roles keeps you there.
- [ ] Targets are at least `--target-min` (24 px), and `--touch-target` (44 px) in compact mode.
- [ ] Under reduced motion, window, popover and menu movement becomes a fade of at most `--duration-fast`; busy indicators may keep a slow pulse. Select on `:global([data-motion="reduce"])`, not the media query: the shell sets the attribute from the system setting or the person's preference, on the page and inside every module's shadow root. Hub's page does the same in `host.js`. In Flutter, ask `reducedMotionOf`.
- [ ] Changes that happen out of sight (selection counts, saved, failed) are announced in a live region.
- [ ] Tests cover the states (empty, loading, error, populated), the keyboard behaviour and an axe check (`axeViolations` in `web/packages/ui/test/axe.ts`).

## Building a component

1. Check `stube_ui` (Flutter) or `@stube/ui` (web) for an existing component before creating one.
2. Read every visual value from the theme tokens. The build reads them from `design/tokens/` (client-architecture), whose values come from the design handoff in `docs/design/tokens.json`; the design principles and component rules are in `docs/design/README.md`.
3. Give every interactive element a semantics label and full keyboard support (focus, Enter, Escape, arrow keys where a list is involved). On the web, meet the [accessibility checklist](#accessibility-checklist).
4. Cover the component's states (empty, loading, error, populated) and its semantics in widget or component tests; write each test first.
5. Show errors from the server's problem `title` and `detail`, keyed by the problem `type`, never by status code alone.

## Before you report done

### Visual review pass

Review every UI change from a real screenshot in its common state, in Day and Evening
themes. Code review alone does not show visual noise. Inventory the visible words,
controls, colours and containers, then ask in order:

1. Can anything go because it repeats a label, heading, value or obvious status?
2. Can repeated information be merged?
3. Can occasional or destructive actions move behind an explicit action, menu or
   detail view? Prefer a readable summary before an edit form.
4. Is the most-used action and the content the person came for first, with secondary
   facts and navigation after them?

Use the shared components and semantic tokens; do not impose a monochrome palette on
Stube. Status, selection and other token roles remain meaningful, and accessibility
requirements take priority over reducing visible controls.

Then read the screenshot as someone unfamiliar with the screen. Each control should
make clear what it acts on and what it does. Pickers need a label or nearby context;
actions need to name their object when that is not already clear. If decluttering made
the screen ambiguous, restore the smallest useful label or grouping.

When practical, capture the revised state with the same viewport and data and compare
it with the original. Check that the layout remains clear in both themes and that no
content is clipped. For changes to shared components, also check the component's
documented keyboard, focus and accessibility behavior.

Run the focused local checks for what changed. Dart analysis is strict and `--fatal-infos`, and CI does not select `make check-dart-visuals`, so run it after Dart visual changes. Run the `verify` skill before opening the PR, then make every applicable required CI check pass.

## Music library

Music uses one bundle for the desktop and Hub. A track route is `/track/<global ID>` inside the window. Keep the ID intact for Music’s `IdPath` reads. Fetch details again on opening and focus, clear metadata on denial and test the phone layout with `pnpm exec vitest run --project music`.

With large text (`@container (max-width: 14em)`: few words fit on a line) rows drop their small picture and the player puts its buttons first and scrolls; check with `test/large-text.test.ts`, which also raises the root font size. `Player.svelte` holds the window's one audio element until background surfaces exist. Set `src` and call `play()` inside the click handler, or the browser may refuse to start. Tests that check layout import `tokens.css`. Prettier skips module web folders (`.prettierignore`); format them with `--ignore-path /dev/null`.

## Paper letters in Files

**Add paperwork** (`AddPaperwork.svelte`) makes the PDF on the device in `letter-pdf.ts`. Keep only what draws a picture and never copy a segment you do not know: a shared letter must not tell where somebody was. The folder line says who can see it before anything is sent. `PaperworkFields.svelte` is the one form for sender, date and amount, there and in Details (`Paperwork.svelte`); `paperwork.ts` turns a typed amount into whole minor units as text, so never pass one through a float, and keeps the currency table of `paperwork.rs`. `PaperworkList.svelte` offers **Download list** when `!ctx.objects.save || ctx.objects.saveText`; both paths use the same `tableOf`, and the button reads every page before saving. The start of Files is close to its limit of 60 KB, so open rarely used windows through `lazily` in `App.svelte`. Run `make web`, `pnpm exec vitest run --project files` and `pnpm exec vitest run --project module-host-page-e2e files-paperwork`.

## The text of office documents in Files

`LetterView.svelte` shows what `GET /files/{id}/text` gives, drawn by `NoteView.svelte` from the parts that `document-text.ts` makes. The words are another person's: every part is a text node, and an address in them never becomes a link or a request. Say above the text that layout is missing, and say above and below it when it was cut. Sheets and CSV files are the shared `Table`; `document-text.ts` splits them and stops at 20,000 cells. Run `pnpm exec vitest run --project files document-text`, then `make web` and `pnpm exec vitest run --project module-host-page-e2e files-letter`.

## Mac pairings in Files

Folder details list a Home folder's Macs under **Check desktop sync** (`SyncPairings.svelte`, rendered by `SyncReport.svelte`). Hub hosts the same bundle, so never add a second screen for it. Name a Mac as Hub for Mac does, such as **Work Mac · DEF456**: the preset, then the last six characters of the pairing ID in capitals, or the full ID when two match. A refused stop (including 404 or 405 from an older server) must never read as requested. Never preselect a Mac. Clear rows before every read and when the window's signal ends. Keep a stop's `Idempotency-Key` through an uncertain reply and drop it after a refusal. Run `pnpm exec vitest run --project files`, then `make web` and `pnpm exec vitest run clients/packages/stube_module/web/e2e/files-pairings.test.ts`.

## Mac checked copies

Keep Settings → Checked folder copy on the signed-in account route. Use DesktopFolder.contents and original for paged listings and streamed reads. Pass the route lifetime’s abort trigger through listings and downloads. Stop it on account changes and route exit so only the traversal unwinds the native stack. Verify reopened bytes through the checked channel. Keep the picker grant and local files separate from offline pairing.

## Mac offline folder

Keep foreground and network recovery checks in the signed-in module shell. Pass signals through `MacReconnect` so they share journal access with manual checks. Cancel on inactivity, household switch or sign-out. Test foreground recovery outside Settings in `test/module_shell_test.dart` and preserve open reviews in `test/mac_folder_test.dart`.

Keep the local stop available from Hub Settings even when Files is unavailable. Use the account route guard and the sandboxed offline channel. Keep pending counts local to the account and binding. A last check is not proof of upload. When no folder is paired, Offline folder explains a finished local or remote stop from the newest scoped record and a plain `Stube-<UUID>` folder in Hub Documents, below unreadable drafts and in the screen’s HubTexts language (English on this page), without scanning Documents or falling back to an older stop. An ordinary stop marks older records hidden in a scoped non-JSON marker without changing records; damaged records or an unreadable or invalid marker hide the row, and marker failure never blocks Stop while the open page hides the stale row. Run core’s `test/mac_journal_test.dart`, General’s `test/mac_folder_test.dart` and verify Finder and exclusive installation on macOS.

For a reviewed Mac edit, keep the exact document, destination, account, household and directory together in `EditConsent`. Test the page with the actual controller and synthetic transport in General’s `test/mac_edit_integration_test.dart`. Exercise the signed-in entry, grant denial, interruption, recovery and verified history in `test/mac_folder_test.dart`. Check now never consents to a send. Preserve displaced Mac files with a descriptor-relative atomic swap and verify exact spelling after exchange and keep recovery accessible from the pairing. Run the standalone Swift harness in `macos/Tests/OfflineSnapshotTest.swift` on macOS.

Disconnect through `MacStop`, for local Stop and for a stop that Hub resumes after a restart. Save the intent first, export every unsent draft, detach the exact native binding, then acknowledge with the saved key. Call `resume` before reading the current binding and `report` after it. A detached Mac then reports after sign-in, and a stalled server never hides Stop. `DesktopFolder` runs its `permit` before every file request, retries and upload chunks included. Call `permitted` right before each native write of staged bytes. Only the state `reported` permits a transfer, and a contact reply never does. Test each interrupted step in General’s `test/mac_stop_test.dart`.

Offer remote stop through `MacRemoteStopPage`, and only after `MacStop.others` answered: a server without pairing support must leave the folder syncing as before. Never preselect a label or enroll without the member’s choice. `MacStop.permit` records a stop that the server reports, and `_checkFolder` then finishes it. Run every kind of check through it. Never register a missing pairing again. Show the label and `pairingCode` that other devices show. Test opt-in, rollback and remote stops in `test/mac_folder_test.dart`.

Keep conflict copies outside the paired folder. Only offer a conflict send after comparing a verified sibling and the current Mac entry. Check both again on Send and refresh the folder observation after confirmation.

## Linux Files

The desktop window in `clients/apps/desktop/lib/main.dart` uses `StubeActionPage` and the same locked `Pair` as the terminal. Keep consent, progress and disconnect in the window. Only system-browser PKCE leaves the app. Run `flutter test test/window_test.dart` from that package.

## Household calendar

Calendar runs the same bundle in the shell and Hub. Keep the module opt-in,
use the host session, and clear the month on denial, failed refresh or session end.
The server works out the days: ask `GET /occurrences` for the weeks in view and never
expand a rule in the browser to show it. `Hours.svelte` draws one or more days by the hour, and `layout.ts` says without a page
where each event lies: lanes, midnight, clock changes, and what goes above the hours. The place is only visual: each day is a
list in order of time, and the words of an event say all that the picture shows. `view.ts` keeps the last view in the browser,
for each household and account; the first time it is Week, or Day below 560 pixels. The dates above a week are one tab stop, and
below 560 pixels its blocks have no text. `Month.svelte` is a grid with one tab stop whose
button names say the full date, today and the number of events. It stays local until a
second screen needs a month. Take week start and names from the session's locale.
`EventForm.svelte` sends fields to the server and never writes iCalendar text; `form.ts` holds its rules without a page. An all-day end
is the last day in the form and the day after it for the server. While a save is unconfirmed the form is locked and sends the same request again.
A new event starts in the first of `calendars()`, the private one, and `audience` in `api.ts` says beside Save who sees it.
`Import.svelte` holds the bytes of a chosen file and sends the same ones with `dry_run` and without, so the import is what the preview showed. It shares the form's route and state in `Root.svelte`. An import has no key: a repeat adds nothing twice, so after a lost answer the page offers the same request again. Its file input accepts `.ics` by ending only, because Hub on Android can filter by type only and phones disagree on it. `clients/packages/stube_module/web/e2e/calendar-import.test.ts` walks through it in Hub's page.
`save.ts` saves a whole calendar: Hub's `ObjectSaver` takes a `calendar/calendar` ID, and a browser downloads from the export route after it asked once. Rare actions of the calendar are in its **More actions** menu, as in Contacts.
A search result opens `/event/<id>?day=<day>`. The day is by the clocks of the event, so `locate` in `Root.svelte` also looks at the days beside it, then `visit` keeps the view that was used last (the week when a work week leaves the day out, which is not stored) and `mark` marks, scrolls to and focuses the event. Hub builds that path from the checked ID and day with `eventPath`, never from the link itself.
Moving is a question of its own (`Move.svelte`, on `Confirm.svelte` as `Delete.svelte` is) that says who gains or loses sight. Never move with a save.
`DeleteCalendar.svelte` says how many events go, and `Deleted.svelte` lists what can come back for 30 days. Both are open while `refresh()` waits.
"This and all following days" is the third choice wherever this day and all days are two: `daysOf` in `api.ts` names the days of a request, and `continues` in `item-actions.ts` hides it on the first day of a series.
The same form changes an event: it sends only the fields that differ from what it loaded, with the `etag` it loaded. Keep every
byte question on the server. A 409 with `changed_days` asks before days are lost, and a 412 loads the newer event.
What a person typed outlives a conflict, a lost connection and a 401; only 403, 404 and the end of the session close the form. The form has its
own route (`/form`), so Back in Hub and on a phone returns to the month, and `mayLeave` asks before anything typed is dropped.
To close such a view, call `ctx.navigate` with the route behind it and `replace: true`: the compact shell and Hub take that as a step back, so nothing is left for Back to stop at. Run `make web` and `pnpm exec vitest run server/crates/stube-calendar/web clients/packages/stube_module/web/e2e/calendar`.
`subscription.ts` and `follow.ts` show a subscribed calendar's state with a warning icon, follow each calendar independently every two seconds for up to 30 seconds without stopping when the phone panel closes, and show `Refreshing…`, a notice while the read is followed, and the result as the page's notice. Only its owner sees why a read failed, the servers and the counts. `AddressField.svelte` is the one address field with the page's own refusal text, and `NewAddress.svelte` clears it on close and success and keeps one `Idempotency-Key` per attempt across a lost connection. A subscription offers only "can see" when shared, offers no choice for writing events, opens read-only details, and asks before Unsubscribe with the same facts as Delete.

## Household contacts

Contacts runs the same bundle in the shell and Hub. The route names the open contact (`/contact/<book>/<name>`; without `<book>` it is a shared one). A new contact starts in the first of `books()`, the private one, `audience` in `api.ts` says who sees it, and `Confirm.svelte` asks before a move or a deletion. From 720 pixels it is beside the list, below that in its place, where an arrow key only moves the focus and Enter opens. Read the list from the server in pages while scrolling and search there too, never in the loaded rows. Clear names, details and the search on 401, 403 and session end. `tel:` and `mailto:` links leave Hub only through `ModuleNavigationPolicy`, with a number or one address and nothing else. Run `make web` and `pnpm exec vitest run --project contacts`, and `pnpm exec vitest run --project module-host-page-e2e contacts`.

`ContactForm.svelte` changes a contact on its own route (`/contact/<book>/<name>/edit`, `/new`), and `form.ts` holds its rules without a page. It sends only the fields that differ from what it loaded, a list with the ids of the entries that stay, and the loaded revision. While a save is unconfirmed the form is locked and sends the same request again. What a person typed outlives a conflict, a lost connection and a 401; only 403, 404 and the end of the session close it. `Root.svelte` owns the form, the question before a deletion and every route change, so that Back never hides a running deletion. `photo.ts` draws a chosen picture again as a JPEG of at most 512 pixels, which also drops its metadata, and shows it from a `data:` address, which the policies of the shell and Hub both allow.

## Household tables

The Tables web bundle in `server/crates/stube-tables/web` uses the generated client and shared `Table` for the typed grid. Discovery lives at `/` and selects `/table/<local UUID>` through `ctx.navigate` and route changes. `Root.svelte` also resolves authenticated `/app/<global app ID>` links through the app detail route, validates the global app ID and local table ID before loading the original grid through `/table/<local UUID>`, shares one grid fetch and generation check, rechecks the link on visibility, focus and resync, clears rows, dialogs and stale replies on denial or session end, and leaves direct table links working when an app link is removed. Owner publication lookup stays unknown or failed until checked, validates provider IDs, reads details one at a time without stale replies overwriting newer results, and offers retry. `TableView.svelte` receives the authorized detail and owns owner actions; readers stay read-only. `TableView.svelte` owns the owner publication states in its actions row beside Share: a visible quiet `Publish as app` Button, a spinner while checking, a retry when checking failed, or a `Remove app` Button whose accessible name includes the published app's chosen name. Keep long app names out of the remove button's visible label so compact widths fit; show the full chosen name in confirmation, say the table and its sharing stay unchanged, and keep retry keys across unanswered removals. A pending or failed owner lookup is unknown with a retry, never unpublished; validate provider IDs and read app details without stale replies overwriting newer results. Publication changes use the no-payload `stube:dynamic-apps-changed` window event instead of synthetic `visibilitychange`, so the shell refetches launcher entries while real visibility, focus and entry resync remain. Publish icons are a short human-readable built-in list including Grid and Folder; do not export the full icon-name registry from `@stube/ui`. Filter and sort run as server cursor queries with debounced input; labeled typed row dialogs use `If-Match` on edits and deletes, and a 412 keeps the draft and offers Reload with the newer revision and a new If-Match and retry key. Owner-only `ShareDialog` lists, grants and removes roles with retry keys and reloads on conflict; revocation or role downgrade closes owner controls. Every role including readers can export the whole table as a ZIP: the prompt says filtered-out rows are included and downloaded copies remain after revocation, then the bytes-only export route is fetched with `ctx.api.fetch` and saved only for a declared `application/zip` under a safe title-derived name, resetting on denial without downloading. Clear cached rows, detail and dialogs on denial or unmount. Run `pnpm exec vitest run --project tables`, build with `pnpm --filter @stube/tables-web build`, and run the host test with `pnpm exec vitest run --project module-host-page-e2e tables` (`TABLES_SHOTS=<dir>` captures screenshots).

Hub mounts Tables natively through `hubNativeModules` and the generated `TablesApi` in `NativeModuleContext`, with local UUIDs in REST paths and `If-Match` plus idempotency keys on writes. Create table and add row call `TablesApi(ctx.api.forMutation(key))` with the generated `TableTitle`/`NewTableRow` bodies and a secure per-draft key scoped to the table and exact body: `forMutation` gives a client for one generated JSON mutation that shares the original transport, auth and cancellation, quotes the key and reuses it on retries, and refuses a second write, an explicit key or a raw `send` write; keep the draft key for an unchanged retry, replace it when the body or table changes, never share it across forms or table IDs, and stop with an expired retry notice instead of a silent duplicate once the 24-hour replay window ends (with drift margin). Hub's native Tables module resolves the same authenticated `/app/<global app ID>` links through the app detail route into `/table/<local UUID>` in the original native grid. Validate the global app ID and local table ID before loading the table, recheck the link on visibility and resume, clear rows, drafts and dialogs on denial or removal, and keep direct table links working when only the app link is removed. Readers stay read-only. `NativeModulePage` marks Tables translated, and the page and its dialogs take their copy from `StubeLanguageScope` in `didChangeDependencies` so screen, accessibility locale and live language changes stay in sync. A 412 keeps the row or schema draft and offers Reload latest; denial or downgrade clears cached rows, detail, dialogs and owner controls. Export waits for the host `SaveDialog` scratch directory, opens the ZIP with `RandomAccessFile` and writes bounded 64 KiB blocks from the `StreamIterator`; on every exit, including early response or write failures, cancellation and unmount, it cancels the read stream, closes the handle and deletes the scratch. The open row editor keeps its field controllers and draft across schema refresh, adding controllers for new fields and disposing removed ones, and readers open row details and can Close them back to the grid. Run `flutter test test/tables_hub_test.dart` and `flutter test test/hub_published_link_test.dart` in `clients/apps/general`.

In Hub, owner publication controls sit in the Tables header beside Share: a visible quiet `Publish as app` button, a spinner while checking, a retry when checking failed, or `Remove app` whose accessible name includes the chosen app name. Show the full chosen name in confirmation, say the table and its sharing stay unchanged, validate provider IDs without stale replies overwriting newer ones, keep readers read-only, and provide English and German texts. Publish and remove go through `TablesApi(widget.client.forMutation(key, retryConflict: false)).publishTableApp` and `.unpublishTableApp`, with a fresh derived client on each manual retry reusing the retained key and body or local app ID. Opt out of the default 409 retry so the dialog resolves a conflict against the live publication: close on a found publication, otherwise keep the same key with an unanswered notice. Preserve the key whenever the outcome is unanswered. Prove compact and wide layouts with accessible tap targets and run `make check-dart-visuals`.

## Household Workflows

The Workflows web bundle in `server/crates/stube-workflows/web` uses the generated client for `/api/workflows/v1`, `/api/tables/v1` and `/api/tasks/v1`, with no imports from another module. Its `/` page lists the member's rules page by page, reads table and list names from fresh reads with plain words when a name is unreadable, hides label and references of unavailable rules while keeping Turn off, and turns a rule on only after a `TurnOn` dialog reviews its condition, item and audience from freshly read data. Stale revisions and lost access close the dialog and read the list again; quiet re-reads keep the pages loaded so far, focus, visibility and resync re-read the list and any open dialog, and late replies are ignored. Turn off asks nothing, repeats an unanswered request with its key, and says that waiting additions are cancelled. Its `/new` page is one guided page: table, paged rows searched through the server filter with Search rows directly under the Row heading, two different number fields, changeable non-private lists with their audience, item filled from the row name until typed, and a review visible before Confirm. Creating sends `POST /rules` then enables once; whatever enable answers returns to the list, which reads the real state. An unknown create repeats its kept key and body; lost access clears dependent choices, announces them and keeps Cancel available, while focus, visibility and resync re-read the choices and run again after a concurrent choice. Once no table is chosen the Row and field steps stay hidden, and missing Tables, Tasks or tables say what is needed instead of showing empty groups. Each rule's More actions menu offers Change, History and Delete beside Turn on or Turn off. `/rule/<local UUID>/edit` reuses `Editor.svelte` with the rule: Change on an on rule first asks and turns it off through the shared turn-off request handling, then loads the rule fresh with its table, lists and chosen row even outside the first page; the item stays as typed, gone choices are cleared and announced, and a stale `PUT` keeps the draft and offers Use my version or Load the newer rule. Save and turn on sends `PUT` with `If-Match` and its own key, then enables with the returned revision and same definition; Save and leave off sends only the `PUT` and an unchanged rule sends no `PUT`. Delete asks first with the item and list names or the stopped sentence, names the waiting additions, kept list items and deleted history, sends `DELETE` with `If-Match` and its own key, treats 404 after a lost answer as deleted, and focuses the next rule's menu button else New rule. `/rule/<local UUID>/history` is its own component: it shows the item and names or the stopped sentence, pages runs newest first with plain words for every status and reason, uncertain or not added, and Try again only with `can_retry` plus the one-line reminder. Retry keeps its key across lost answers, reads the run again on 409 and 403 with their words, returns to the list on 404, clears on 401 and session end, and its returned run wins over reads started before its answer. Following schedules the next two-second read after the previous answer, reads only the rule and first page plus each live run outside that page by id, stops after 30 seconds with Refresh and one sentence when reads failed, restarts on a new retry even while another run is live, and stops while hidden or unmounted. Only one read runs at a time; a refresh replaces a running read and runs a remembered Load more after it, re-reads as many pages as are loaded, updates older runs whose source is gone to their stopped state, hides all loaded runs at once when rule access ends, and keeps focus and scroll. Run lines put a warning icon beside failed words, keep successful lines plain and place the time under the words; the empty state uses "Nothing yet." with its explanation as description. Focus goes to the run after retry, the rule's menu button on Back, and the heading on opening. An unknown, hidden or unavailable rule on the edit route returns to the list with the stopped sentence. Texts are in English, German with "du" and formal German; the list page heading takes focus on opening and New rule takes it back on closing. Hub hosts the bundle through `WebModuleMount`: `module_shell.dart` lists `workflows` in `_webModules`, `generalOAuthApp.modules` asks for its read scope, and universal `/app/workflows/...` links open each declared route. The mount ends on a household switch, sign-out and turning the module off, the other household starts at `/`, and Hub's Back returns each route to the list. On a coarse pointer the shared `@stube/ui` buttons, icon buttons, selects, text fields, menu items and radios meet `--touch-target`, and every screen fits 390 px at 200% text. Run `pnpm exec vitest run --project workflows`, build with `pnpm --filter @stube/workflows-web build`, run the host test with `pnpm exec vitest run --project module-host-page-e2e workflows` (`WORKFLOWS_SHOTS=<dir>` captures screenshots), and run the Hub test with `flutter test test/workflows_hub_test.dart` in `clients/apps/general`.

## Household shopping

The Tasks web window uses the shell session. Show one list at a time with quick and weekly tasks together. Select by stable list ID and preserve the original Shopping and Chores links after renames. Show confirmed rows only, refresh on return and after writes, preserve the key on retry, and discard data on denial or session end. Run `pnpm exec vitest run --project tasks` for the phone-width checks.

The Tasks Chores view reads eligible names from the authorized household roster. Keep full dates as calendar dates on the client and send the displayed date on completion. Use the same refresh and denial handling as Shopping.

Hub mounts Tasks through `hubNativeModules` and the household client in `NativeModuleContext`. Select shared lists by ID. Scope both simple and weekly task reads and creates to that ID. Keep the revision from the start of a rename. A 409 can also mean the original write is still running. Keep the key until the row changes or the server confirms the write. Run `flutter test test/tasks_tab_test.dart` in `clients/apps/general`.

## Connect a phone

Web Settings → App passwords and tokens is one view with a variant: `AppPasswords.svelte` with `phone` set shows one app only. Hub's `ConnectPhonePage` says the same words, so change the steps in both, in every language. Both keep the page open while a password is created, for 30 seconds at most, and reload the list after a creation the server did not confirm. Name the other apps a password opens before disconnecting it. Copy a value that is not an address with `CopyAddressButton.value`; its widget key never holds the value. Name why a fresh sign-in did not count with `DevicesTexts.stepUp`, and word a refusal of the server that has no text of its own with `problemWords`.

**Set up this device** comes first on that page (`DeviceSetup.svelte`, and `DeviceSetupPage` in Hub, which say the same words), for every app with a phone account at once. It leaves for identity's `/device-setup`, which says what the link is for, how to install the file or open DAVx5 on Android, and how to remove it. Keep those words there, not in the clients, and never keep or show the link's address: its fragment is a secret that works once. **Set up another device** shows the same link only as a QR code, drawn by the server.

## Hub account sessions

Use `MySessionsClient` for account-wide sessions in Hub Settings. Keep the current phone on the existing local sign-out and cleanup path. Confirm another sign-in by client and time, then reload because ending a grant can also end its linked web sessions.

Use the active membership in `HouseholdSwitcher` for Hub's Household members page. The roster comes from `HouseholdMembersClient`. Clear it during reload and on denial. A household role never implies instance administration.

Keep one `MemberInvitation` through retries in Hub. Share the link only on a separate tap with a non-secret widget key. Do not put an invitation token in a route, clipboard, log or model response. Revoking answers 204 for a used invitation too, so read the pending list again before claiming a revocation.

Web Settings → Households uses the `readOnly` variant of `web/system/src/admin/Members.svelte`. Keep management actions and email addresses confined to Admin.

### Photos phone reports

In Stube Photos, Account → Backup → Phone backups reads account reports even before local enrollment. Distinguish the last observation from the last completed scan. Clear old counts while refreshing and on denial. Keep photo access, the missed-item list and retry on the source phone.

On the web, Photos → Phone backups opens the same account reports in a dialog. Abort outstanding reads when the dialog closes or the module unmounts.

For a native Files export, inject `SaveDialog` from the host. General and iOS Photos share `package:stube_module/platform_save_dialog.dart`. Stage a complete file in its private scratch directory, recheck the session before opening the picker and clean up on every outcome. Only a confirmed save counts as success.

Web Photos keeps assistant suggestions behind **Albums → Review suggestion**. Use the shared Dialog, show the full album ID and signed-in context, and recheck the suggestion before local navigation. Opening an album never starts Download.

## Guest Files requests

Apple Hub opens `GuestPage` from `ServerConnectScreen.onGuestUpload`. Use a fresh anonymous client and require origin confirmation before redemption. Keep links out of navigation, server history, diagnostics and member clients. Exercise `guest_page_test.dart` and `guest_request_test.dart` in General.
