---
name: ui-components
description: Pick, extend or add a shared Stube UI component instead of writing a one-off. Use whenever a task touches a table, stats, list, grid, form, dialog, toolbar, empty/loading/error state, or any screen in web/packages/ui, web/system, web/shell, a module's web/ directory, or clients/packages/stube_ui; also use it when two screens need the same widget or a component grows a variant. Enforces one implementation with variants so the product stays consistent as it grows.
---

# Shared UI components

Stube's UI grows one screen at a time, and the failure mode is silent: every screen invents its own table, its own stat tile, its own empty state, and after a year there are fifteen near-copies with different behaviour. The goal of this skill is the opposite: each family of component has exactly one implementation, and screens pick a variant of it.

Two clients implement this:

- Web: `@stube/ui` in `web/packages/ui/src`, consumed by `web/shell`, `web/system` and module web UIs (`server/crates/<module>/web`).
- Flutter: `stube_ui` in `clients/packages/stube_ui`, consumed by `clients/apps/*`.

In Hub, use `CopyAddressButton` in `clients/apps/general/lib/copy_address_button.dart` for the displayed canonical server or app address. Pass the app name for an app-specific screen reader label. For iOS and Android tabs in Modules, exact enabled tab addresses in Open a link and same-server Files links parsed by `FilesLink.parse` in Open a link, use `CopyAddressButton.shortcut` with the result of `PrivateLink.shortcut` when available. For a Files folder or file, pass the canonical web address to the ordinary copy and share buttons. Keep manual shortcut review in `OpenLinkPage`. Show the decoded address before submitting it through the existing Open action. Use the `AddressSharing` mixin on the enclosing page for the system share sheet. Its `shareAddressButton` and `shareError` keep a single share active across rows.

Both are token-driven. A screen composes them; it does not restyle them.

## Before writing any UI

1. Search the inventory below and `web/packages/ui/src/index.ts` / `clients/packages/stube_ui/lib/stube_ui.dart`.
2. If the component exists: use it. If it almost fits, add a variant to it — a new prop or a `variant` union member — with tests. Do not clone it into your screen.
3. If it does not exist and only one screen needs it: keep it local, still token-driven, and say so in the PR. Promote it to the shared package when the second consumer appears; migrate both call sites in that PR.
4. If it does not exist and several screens will need it: build it once in the shared package, with the standard behaviour below, before using it anywhere.

A per-screen copy of a shared component is a bug to fix in the PR that touches it, not a pattern to follow.

## Inventory

### Web (`@stube/ui`)

| Family | Components | Notes |
| --- | --- | --- |
| Actions | `Button`, `IconButton`, `MenuButton`, `Menu` | `Button` variants `primary`, `secondary`, `quiet`, `danger`; `loading` sets `aria-busy`. |
| Selection | `Switch`, `Checkbox`, `RadioGroup`, `Select` | Use the native-like one that matches the commitment: immediate → `Switch`, submitted → `Checkbox`. A filter over results is `RadioGroup` with `variant="chips"`. For a colour that a person picks, give each option a `swatch` and the name of the colour as its label. To show or hide things that have a colour, `Checkbox` takes a `swatch` too: the tick stays the sign, the label names the thing, and by touch the whole line is the target. |
| Input | `TextField`, `SchemaForm` | `SchemaForm` renders a module `SettingsSchema`; never hand-build settings fields. `TextField` covers dates (`type="date"`) and times (`type="time"`) with the browser's own picker, and text of several lines with `rows`. |
| Overlays | `Dialog`, `Popover`, `Tooltip` | Modal decisions use `Dialog`; `Tooltip` is never interactive. A `Dialog` with much content takes Close as its `corner`, which stays beside the title; with `fullscreen`, `fill` gives the content the height the title and buttons leave, so size it by that and never by `100vh`, which on a phone reaches under the address bar. `variant="panel"` is for content that names itself, such as search: wide, edge to edge, title kept as the accessible name only. `locked` keeps Escape from closing it while a request runs whose answer would be lost; disable Cancel with it and end both after a bounded time. |
| Sharing | `SharePanel` | One panel for the access to any object: the core's share routes, people of the household, view links. A module passes its `ctx`, the object id and `formats.date`, and never builds its own. The panel names accounts from the household member list, since the core resolves no account; groups and other subjects go through `ctx.objects.resolve`. Variants are props: `roles` (the roles the object can be shared as; one role hides the choice), `links={false}` (no view links; albums have none) and `everyone` (people first, then "Everyone in the household", which is never preselected; shared with `audience: members`; leaves guests out, marks a guest who has a share as unable to see it now, and says that people who join later see it too), `changeRoles` (albums use `true`, Files uses `changeRoles="members"` for versioned direct grants to listed household members only. The role is a choice on the share's row, changed in place with its expiry and audience; list `roles` weakest first, and a row says when the household share gives that person more) `confirmRemove` (albums: the question asked on the row, naming who loses access, before a share is removed; without it the share is removed at once), `confirmShare` (the question asked before someone gets access or a stronger role, with who they are, whether that is the whole household or a guest, and the role; without it access is given at once, and a weaker role is never asked about) and `onchange` (called after a share, a role change or a removal, so the module can read its own numbers again; also when the panel was closed meanwhile, as the change is still sent to the end). The panel changes a role in place by the share's `etag` and says when somebody removed or changed the share meanwhile; albums share again on older servers without one, while Files leaves the role as text and never re-grants during an edit. What belongs to the module, such as how many photos others will not see, is written next to the panel, not inside it. |
| Layout | `Tabs`, `Toolbar`, `Breadcrumbs` | `Toolbar` is one tab stop; bulk actions live here. |
| Collections | `Collection`, `ListView`, `GridView` | Virtualised, keyboard-driven, selection and drag built in; `initialActiveKey` starts keyboard focus on one item, such as the one a person came back from. Plain Space toggles the focused item; an owner that previews passes `onpreview` to take Space on a selected item (Ctrl, Cmd or Shift+Space and Space during type-ahead still select or type). |
| States | `EmptyState`, `ProblemView`, `Spinner`, `ProgressBar` | Every async screen renders all four states. |
| Saving a form | `unanswered`, `tooOldToRepeat` | Not components. After a lost or undecided answer a form keeps the request and sends only that one again, with its `Idempotency-Key`; a new object is not repeated after 23 hours. |
| Uploads | `UploadPanel` | The module keeps its queue and passes `UploadRow`s and callbacks; pause only when `onpause` is given; set `preparing` (whole percent) while a file is read before sending; `collapsible` where the list shares a window with the content (one line, opens on a failure, at most a third). |
| Missing, build here first | `Table`, `Stat`/`StatGrid`, column filters, export action | Do not build these inside a screen; see the contracts below. |

### Flutter (`stube_ui`)

| Family | Components |
| --- | --- |
| Theme and icons | `StubeTheme` (all text in the bundled Atkinson Hyperlegible; `registerFontLicenses()` once at app start), `StubeTokens`, `StubeIcon` |
| Layout | `StubeItemMenu` (the actions of an item by right click, menu key, Shift+F10 and, with `hold`, press and hold; a screen reader then hears them on the item), `StubeCountBadge` (a count at an icon's corner, "99+" from 100, on the tabs and Hub's notifications bell; the caller says the count in words), `StubeScaffold` (`StubeDestination.newCount` badges a destination’s icon, spoken as "2 new", in the bar, the rail and the More list, and More shows the sum of what is behind it; bar below `StubeTokens.breakpointCompact`, rail above, in one tree so a resize keeps the page's route, back stack and focus and carries a focused destination across; the rail scrolls at large text; `StubeDestination.keepAlive` keeps a costly page, such as a module's webview, mounted but hidden while another destination is open; `StubeDestination.largeTitle` gives a top-level page the large title; `StubeDestination.onBack` puts a Back arrow in the top bar while the destination has an earlier view of its own, such as a file open in a hosted module; `StubeDestination.subtitle` shows what is on screen, such as a month, under the title while it has a value; the bar’s scrolled look follows the visible destination’s own page, which it tells apart by `TickerMode`), `StubeSettingsTile` family, `StubeLicensesTile` (the settings row that opens the app’s licence page), `StubePageBar` (the bar of a page opened from another one: back arrow with a spoken destination, title with an optional second line, `StubeBarAction`s that move behind More actions when they do not fit, or always with `menuOnly`; a page inside a host’s frame sends `StubePageBarNotification` so the host drops its own bar, `StubeScaffold.showBar`), `StubeProgressRow` (an indeterminate bar with no percentage when `total` is null or zero), `StubeProgressTray` (the rows of running tasks on one raised surface above the navigation, one named group for a screen reader, no space when empty), `StubeActionPage` (scrolling body, bottom action region above the keyboard) |
| Collections | `StubeMediaGrid`, ThumbHash placeholder; `margin`, `header` and `footer` put a page’s side margins and its other content in the same scroll view; per-item `canOpen` limits opening without changing selection-mode taps; `onItemShown` reports each built tile so a caller loads thumbnails lazily; tiles are square-cornered, 2 px apart and edge to edge, with the favourite heart top right and video length bottom right drawn white: the heart and motion badge with a dark outline (`StubeIcon.outline`), the play glyph and length on one dark pill, and no shade over the picture; `StubeMediaItem.failed` marks a tile whose thumbnail could not load; `StubeMediaItem.isNew` puts "New" on a tile and adds "new" to its spoken label; `onRetry` gives a failed tile that cannot open (`canOpen` false) its own separate Retry action, so the tile stays a non-button; `focusableTiles` (off by default, so no other caller changes) gives every tile keyboard and switch focus in reading order with a token-coloured ring for non-pointer focus, on the tile's own one semantics node (focus adds flags, never a node or a button), and Enter or Space does what a tap does (select, open, or a failed tile's retry); `onLongPress` with `longPressLabel` gives a long press its own action outside selection mode, also a named screen-reader action (without it a long press does what a tap does); `scroller` (`StubeMediaGridScroller.reveal`) scrolls just far enough to show an item by id, also one whose tile is not built |
| Account flow | `ServerConnectScreen` (address, registry, server-switch prompt; shows an optional first-launch `welcome` before the form, with a pasted-invitation step when the app supplies `openLink`, then a checked server as a focused "Found" row above "Sign in with browser"; an app may supply its own `intro` words and can opt into `showSavedServers` to fill the field from saved origins, with optional `onCopySavedServer` to copy one without editing the field), `SignInStep`, `SignInPanel` with `SignInFlow` (the app supplies its `OAuthApp`), `touchTarget()`; the only `stube_ui` parts that import `stube_core` |
| States | `StubeEmptyState` (scrolls in a short region instead of overflowing at a large text scale), `StubeLoading`, `StubeOfflineBanner`, `StubeProblemView`, `StubeMessageBlock` (info or error icon plus words; the caller decides how it is read), `showStubeToast` (the one transient notice: kind icon, spoken kind, dismiss button, a newer toast replaces it, errors stay longer; an optional `action` such as Undo stays as long as an error; takes the app's `ScaffoldMessengerState` so the module bridge can call it) |
| Missing, build here first | `StubeTable` (large screens), `StubeStat`/`StubeStatGrid` |

Use the shared Library Send copy panel for Original and Preview. Default to Original each time and keep JPEG metadata removal specific to Original. Save to device always uses the original.

On manual Back, keep the exact grid offset for the source tile unless the viewport resized. After a resize, use the same nearest-edge reveal as after navigation. Automatic dismissal still targets a safe control.

Use `StubeMediaGridDensity` for pinch, keyboard sizing and the adjustable Photos per row control in both `StubeMediaGrid` and the Library’s day groups. Let the shared `PhotosLibraryTimelineGrid` choose its column count from the available pane width. Photos and Hub draw every month in that one list, including when a navigation rail takes part of the window. Every row’s height is known before it is built, and an unloaded month holds its place with empty tiles sized from the bucket count. When months load or change, photos arrive, or the pane or column count changes, the grid keeps the photo at the top of the view where it is; at the very top, new photos show. Hand it a new `months` list only when a month really changed, because it compares the list by identity to decide whether to cut the rows again. While a refresh reads the index, the screen passes the known months without bodies, and the grid holds the top photo until its month is back or the person scrolls. Account change, lost access and errors drop the months instead.

Library tiles ask for a thumbnail when they enter the screen (`onThumbnailDemand`) and give it up when they leave (`onThumbnailRelease`). `PhotosLibraryThumbnailLoader` drops requests nobody waits for and waits out a short rate limit for all tiles at once. Search passes `automaticReloadLimit: null` because its tiles offer Retry instead.

Store the Library still viewer’s zoom pivot relative to the image. Test the painted image against its clip after resizing so a stale pixel offset cannot move the photo out of view.

Keep Photo info inside the Library still preview’s session and paint gate. Both apps use the same panel and request metadata only when it opens. On a compact window (shorter side) it is a sheet inside the viewer’s route, never a route of its own; a wider window gets a page. Drop late replies on close and retire the preview if access is lost. Offer Open in Files only with a source file and a host opener. Hub checks the Files manifest and resolves the exact object on tap. A Files refusal leaves the authorized preview alone.

In Library selection mode, keep the count in one live region. Give each still its capture day, selected state and next action (Select photo or Deselect photo).

Use `showStubeChoiceSheet` for saved servers and households. Keep the scrollable All apps sheet owned by the scaffold so a refresh or loss of access can dismiss that route. Use the module’s advertised navigation icon in All apps and Send to, leaving unknown names to the shared fallback. It keeps choices above the keyboard and filters three or more by the supplied label. Leave `filterLabel` out for short lists such as years and months.

Use `StubeFilterField` for local filtering of loaded lists. The list owns the controller and matching rules. The field handles Clear and Escape. Supply `onSubmitted` only when the current results support a Go action, as in Hub’s Modules filter and the Albums list. Keep Add to album explicit. Wrap the list in `StubeFilterField.withEscape` when Escape should also clear the filter from a result action. `slim: true` is the lower field with a search icon that sits on a list's own line, as on the Albums tab.

Pass the timeline’s `hasMotion` flag to `StubeMediaItem` for Library and album tiles. The tile owns the badge and spoken label. Keep Library Home and End jumps within the current authorized month and disable them while zoomed. In the Library viewer, show the motion title only while the preview is visible and guard it with the same paint gate.

Use `photoFindShortcuts` for keyboard Find in both Photos Libraries and on the shared Search screen. Bind it only when Search is available. Album lists bind it to their `StubeFilterField` through `focusNode`; a host that keeps focus outside the list forwards Find through `OwnerAlbumsSection.findRequests`.

Use `PhotosLibraryStillPreview` for every photo opened full screen, from the Library or an album. An album passes its order (`more` while a page is missing, which hides the total), `place`, `backLabel` and `notice`; `removal` for its owner adds More actions with Add to album and Remove from album; `viewOnly` for a shared album leaves zoom, motion, navigation and Save to device. Its client must not end the session on an authentication failure. Arrow keys work as soon as it opens.

Use `PhotosChoicePills` from `stube_photos` for the choice of what a Photos tab shows (the Library's filters, My albums or Shared with me). It scrolls sideways and brings the chosen pill fully into view without moving the page.

Use `ZoomableStill` inside `stube_photos` for loaded search previews. Key it to the image and keep loading and access checks with the caller.

Apple Hub enables `OwnerAlbumsSection.reviewSuggestions` only on its native Albums route. Keep review bound to the current session, household and mount. On confirmation, reread the suggested ID and expiry and reauthorize the album. Saving remains a separate action in the opened album.

Sharing several chosen photos is `PhotosShareSeveralPanel` in `stube_photos`, one panel for the Library and albums. Choosing several photos of an album is `AlbumSelectionBar` in `stube_photos`, under the grid so the photos stay where they are; it offers an action only when every chosen photo allows it. For albums, use `OwnerAlbumsSection` from `stube_photos` (its list is a grid of `PhotosAlbumCard`s, a square `PhotosAlbumCover.fill` over the name and details, two columns below `breakpointCompact` and three from it; editing is an action of the open album, not of the card; each cover is read and kept mounted only within a screen of the visible part, through `PhotosAlbumCoverSlot`) in both apps. Its My albums and Shared with me switch loads one list at a time and starts on Shared with me only when the first look finds no own album and a shared one; the destination picker shows own albums only. `OwnerAlbumContentsView` shows a shared album without its edit, remove and favourites actions, and `SharedAlbumLeave`, asked from More actions, ends the share that names the person. `LeftBehindAlbums` lets a household owner delete shared albums whose owner left; its entry ends My albums and shows only when the server lists one. `AlbumShareView` lets an owner share an album with household members or everyone except guests, as viewers or contributors when the album read names an `audience`. `AlbumAddPage` picks photos for a shared album and `AlbumAddConfirm` names who will see them; `AlbumRemovalQuestion` is the one removal question for photos and videos. Read an owner’s name through `HouseholdMembersClient`; leave it out when it cannot be read. Route edits from the contents toolbar through the same revision-checked editor as the list. With `fillsPage` the host gives it the height of a page and drops its own bar while a page opened from the list is shown; every page inside it is an `AlbumPage`, whose `inset` and `rows` give the shared side margin. It owns paging, local filtering by title or description and optional name sorting across loaded pages, the contents grid, the order and actions of an opened photo and the owner-only album editor. Show nonblank album descriptions in both lists and include them in the Add button’s accessible name. Offer the full description only after album contents load and clear it with those contents. Keep keyboard submission and Escape tied to the same validation and busy states as the editor buttons. On keyboard entry, focus Back to Albums (the bar’s back arrow). Escape in the contents grid activates it. Back to Albums restores the opened row if still available after any refresh. Return focus to New album or the same album’s card after editing, unless focus has moved elsewhere. The section owns the one system Back handler of its page (`onBack` is the step after the list); a page opened inside it adds its step there, never another `PopScope`. Handle Escape in a nonempty filter or on a result action before the viewer handles Back. Keep focus on the same album when rows reappear. Suggest the filter as the new name only when all pages are loaded and neither a title nor a description matches. Without `addAssetIds`, New album creates an empty album and refreshes the list. Use the shared focusable tiles. Caption album tiles with grid position and capture time. Keep asset IDs out of spoken labels and let the tile announce video length and favourite status. Use `photoZoomPivot` for double-tap positioning in Library and search previews. Use `photoCaptureTime` for the Library and album capture clock. The album loads its next page by itself while the viewer shows the last loaded photo; Next retries a failed page. Keep navigation within loaded, eligible stills and off during the removal question. Close the viewer when its photo leaves the album. On the way back, reveal and focus the tile of the photo last looked at (`StubeMediaGridScroller`), else the nearest photo still there, else Back to Albums. Focus Cancel when confirming removal. Escape closes the question before the viewer and leaves a pending removal alone. After a temporary failure, restore Cancel only if the person did not move focus. Pass `addAssetIds` from the Library preview or one accepted month’s selection to show the same list as an owner-only destination picker. Reuse the name editor for New album. Reuse the optional description field for creation. Keep the same creation key for an unchanged name and description when the outcome is uncertain. Once the server confirms creation, retry only the photo addition. Keep removal in the viewer of an owned album, with confirmation and a fresh count on return. Check the individual photo result before confirming either change. Keep the editor bound to the list session. Read the name, description, photo order and revision together and send only changed fields with that revision. Use the saved photo order from the server across pages, separate from local album name sorting. The list loads itself when it is on screen, read from `TickerMode`, and refreshes quietly on the way back, so a retained tab never fetches hidden albums. Pass `onReauthenticate` so a load nobody asked for offers Sign in again instead of ending the session. Keep the favourites filter local to the open album and apply it to both the grid and preview navigation. Home and End use the same eligibility checks as Previous and Next.

Name a person who left the household through `HouseholdMembersClient.listFormerMembers` (household owners only), else say "Someone who left", as Albums left behind does.

## Table contract

When `Table` is built (or extended), it carries the whole behaviour once, so every table behaves the same:

- **Sorting.** Every data column is sortable by default; the header is a button and sets `aria-sort`. Sorting is stable and the default sort is explicit, never implicit insertion order. Server-side sort when pagination is server-side; the cursor must encode the sort.
- **Filtering.** A filter row under the header, one control per filterable column, debounced, with a visible "clear all". Filters are part of the query state, not a client-only post-filter over the loaded page.
- **Endless scrolling.** Cursor pagination (`has_more` + cursor), never offsets or page numbers. A sentinel at the bottom loads the next page, preserves scroll position, shows a loading row, and never duplicates or drops rows when a page is retried.
- **Summary row.** Pinned below the body. It states its scope in words: totals for the loaded set say "of N loaded", server-aggregated totals say "all N". Numbers use the same formatting and alignment as their column; an empty set shows zeroes, not a blank row.
- **Selection and bulk actions.** Selection is keyboard-reachable, announces the count, and bulk actions render in the `Toolbar` above the table. "Select all" means the current filter, not just the loaded page, and says which.
- **Export.** One action, exporting the current filter and sort. CSV by default; add JSON only when a consumer needs it. Large exports stream from the server rather than truncating silently in the browser, and the filename follows `<resource>-<yyyy-mm-dd>.csv`.
- **States.** Loading, empty (with the action that creates the first row), and error (`ProblemView`, retry) render inside the table's own frame so the layout does not jump.
- **Rich cells and row actions.** A string cell cannot show a `ProgressBar` or a button; the table takes a `cell` snippet for richer content and an `actions` snippet for row-scoped controls. A screen supplies those snippets instead of adding a hand-built column.
- **Responsive.** Below the narrow breakpoint, priority columns stay and the rest collapse into a detail row; do not introduce horizontal scrolling on a phone. Reuse `ListView`'s compact layout rather than a second table implementation.
- **Accessibility.** Real table semantics (`<table>`, `<caption>`, `scope`), header buttons with `aria-sort`, and roving focus or natural tab order through the filter row.

A screen never forks `Table` to change one behaviour; it passes a variant or a column definition.

## Stats contract

- One `Stat` (label, value, unit, optional delta/trend, hint, `loading`) and one `StatGrid` layout (`2`/`3`/`4` columns, wrapping on narrow screens).
- Variants: `card` (dashboard), `inline` (in a header), `compact` (inside a table summary). Same component, different density.
- Numbers are formatted centrally (locale, significant digits, units); a stat never renders a raw float. Deltas carry direction in text and icon, not colour alone; "no change" is a state, not a blank.
- A stat links to the filtered view that explains it; the whole tile is the target.
- Loading renders a skeleton with the same box size, so the grid does not reflow.
- Do not build stat-like tiles from styled `<div>`s in a screen; if the shape is genuinely new, add a variant.

## Rules that keep it consistent

- **One implementation per family.** Variants are props (`variant`, `size`, `density`), not forks and not boolean explosions. If a variant needs a new behaviour, it needs a test in the shared package.
- **Tokens only.** Colours, type, spacing, radius and motion come from `@stube/tokens` / `StubeTokens`. Web avoids hard-coded colours and sizes; Flutter's `check-dart-visuals` fails on literal `Color(`, `TextStyle(` sizes and `EdgeInsets` outside the theme.
- **Compose, don't reimplement.** A screen's job is data, state and layout; behaviour (focus, keyboard, sorting, virtualization) belongs to the component.
- **Promote on the second consumer.** A first use may stay local; the second use moves it into the shared package and migrates the first. Never copy.
- **Keep the inventory current.** Adding a shared component means adding it to this skill's inventory and the package export in the same PR.
- **Accessibility is part of the component.** WAI-ARIA pattern, keyboard model, focus return, accessible names. A screen does not patch a11y per usage.
- **Tests live with the component.** Web: jsdom tests plus a browser test for focus/keyboard behaviour. Flutter: widget tests and goldens at text scale 1.0 and 2.0 where layout matters. A screen test proves the screen, not the component.

## Decision guide

| Need | Use |
| --- | --- |
| Tabular data with sorting/filtering/summary/export | `Table` (shared) |
| Large or media list, drag between windows | `ListView` / `GridView` / `StubeMediaGrid` |
| KPI or count display | `Stat` / `StatGrid` / `StubeStat` |
| Empty, loading, offline, failed | `EmptyState`, `Spinner`, `ProblemView` (Flutter: the `Stube*` states) |
| Destructive confirmation | `Dialog` with a typed name where the action is irreversible |
| Module settings | `SchemaForm` from the module's `SettingsSchema` |
| The actions of one item | Flutter: `StubeItemMenu` around the item, or `menuOf` of `StubeMediaGrid`; `hold` where press and hold does not select. Web: `onmenu` of `ListView` or `GridView`, or `itemMenu` on another list, and `Menu` with `at`; one function lists the actions for the toolbar and the menu, without what the person may not do, removing last (`item-menus`) |
| Bulk actions over a selection | `Toolbar` + selection state from the collection |

## Anti-patterns

- A `<table>` written in a screen because `Table` was "almost" right.
- A second `Button`/`Switch`/`Dialog` copy with slightly different padding.
- CSS colours or pixel sizes in a screen; Flutter literal `Color(...)`.
- Offset pagination, "load more" by page number, or a client-only summary labelled as a total.
- Export that silently truncates, or exports only the loaded page.
- A stat tile built from styled divs with a hard-coded trend colour.
- Patching keyboard or focus behaviour at the call site.
- Adding a component to the package but not to this inventory, or to this inventory but not the export.

Use `ServerConnectScreen.onGuestUpload` for the optional signed-out guest action. Keep the link outside the server address field and registry.
