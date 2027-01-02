# Stube design

This folder holds the visual design of Stube: the idea, the principles, the decisions with their reasons, and the design tokens. `tokens.json` is the single source. The build turns it into CSS custom properties for the web shell and into Dart constants for `stube_ui`. The folder also holds `stube-mark.svg`, the app mark.

**Product marks.** The Stube mark is a house (`stube-mark-candidate.svg`) and its Photos sibling is a cloud with a sun behind it (`photos-mark-candidate.svg`): linen silhouettes with the same arched doorway, the ochre roof or sun, on the glazed-tile green tile. cedricziel chose them on 2026-12-21 from a home-and-cloud exploration (the earlier ochre-arch candidate was dropped). `stube-mark.svg` is the legacy tile that the web manifest still pins; it stays byte-identical until the web group replaces that pin. Layers whose id starts with `cut` are punched out of one-colour and transparent renditions.

`python3 scripts/brand_export.py --review` draws the evidence sheets in `reviews/`; `--check` compares every generated Hub, Photos and web shell file with regeneration; `--write` writes them and refuses first unless the approvals below are current. Generated files are not edited by hand.

Before generating new or changed product marks, run `python3 scripts/brand_assets.py`. It checks that both source files and each small-size and monochrome review evidence file match the SHA-256 values in `brand-asset-approval.json`. The record stays pending until a human reviewer records both decisions for both marks; it now holds cedricziel's selection of the two candidates above (relayed through the coordinating agent; each entry's note says which rendered designs they saw and that the committed files differ from them only in the `aria-label`), bound to the committed bytes, so any edit to either file blocks export again. The evidence sheets were generated from those committed files after the selection and have not been reviewed by the user themselves; unit-test fixtures use synthetic approvals and are not production evidence.

**Legacy PWA copy boundary:** the approved shell design explicitly ships a byte-copy of `docs/design/stube-mark.svg` in its web app manifest. The source at base commit `ccf225f0f722cde5b7fcfa0ef1de4dda0e565caa` has SHA-256 `f9b047260d46cf6a0278ad61b658a4b681ca1f1ff50654656834245282b1cd56`. `web/shell/vite/pwa.ts` checks that exact digest before its first `emitFile` and emits the same bytes. This narrow compatibility pin preserves current Vite and Docker builds; it does not approve any new or changed mark and does not apply to a future export command. When approval-gated assets are available, replace this byte-copy in the web export layer and have the exporter validate approval before opening output paths; its rejection test must prove that the destination stays untouched. This change adds no exporter.

It does not hold component code. The web shell and `stube_ui` build the components.

## Artifacts

- [Design system](https://claude.ai/artifact/3bDWWvqgqsePL9Tx1cJDjx): the brand book, every token with a usage note, 22 component pages with live previews, the logos and the self-hosted fonts. Its `bundle.css` is reference CSS with the class prefix `st-`.
- [Mockups](https://claude.ai/artifact/Pk3PGbWf6B5fqDLtgDfSys): a canvas of 12 artboards. Desktop boards are 1440×900, phone boards 390×844. Each board has a Day/Evening theme switch in its Tweaks.
- Stube-Journey.html: the portable round 4 index (interactive journey and boards), held by the design owner; ask them for access. It has no link here.

Both links are private until the owner shares them from the artifact's Share menu.

## The idea

A Stube is the warm main room of a German house: wood, a tiled stove, lamp light. Stube should feel calm, warm, private and trustworthy. It is a home, not an admin console.

Two colours come from that room. The glaze of the stove tiles is a deep green-teal, the accent. Lamp light is amber, called glow. Everything else is warm neutral: linen by day, warm brown-charcoal in the evening, never blue-grey.

## Principles

1. **Calm first.** One accent, one highlight, quiet neutrals, short purposeful motion. Nothing blinks.
2. **Readable by everyone in the family.** Atkinson Hyperlegible Next, 13px minimum, WCAG 2.2 AA in both themes, visible focus, reduced motion honoured.
3. **Your things, not our chrome.** Photos, album art and file names carry the colour. Chrome stays neutral.
4. **One desktop, many windows.** The same window chrome, dock and overlays in every module.
5. **Plain words.** Sentence case, verbs on buttons, concrete numbers, no "Oops", no emoji.

## Decisions

### Colour

**Accent is glazed-tile green, `#1b6b62` (Evening `#72c6b8`).** It keeps continuity with the teal in the current `assets/icon.svg` (`#0d9488`) but is darker. `#0d9488` on white is 3.74:1 and fails AA for text. `#1b6b62` on the window surface is 5.96:1. It marks primary buttons, selection, the current nav item and links.

**Glow is lamp-light amber, `#c27313` (Evening `#e8b053`).** It comes with `glow-soft` and `glow-ink`. It is reserved for what is alive right now: the playing track, the mini-player, unread dots and the active app's dock mark. It is never used for buttons or links, so it keeps its meaning.

**Two themes: Day (light) and Evening (dark).** Day comes first and is the fallback. Stube follows the OS setting by default, and people can pin one in Settings. Evening is warm dark brown, not blue-black.

The sign-in screen in Evening uses teal for the passkey action. Password and recovery options sit below it.

![Stube sign-in screen in the Evening theme with passkey, password, and recovery options](../screenshots/sign-in.png)

**Contrast is verified by script.** Every text and ground pair named in a token's usage note is checked in both themes. Text needs at least 4.5:1. Control borders (`line-strong`), the focus ring and glow marks need at least 3:1. Examples: `ink` on `surface` is 15.1:1 in Day and 14.6:1 in Evening. `ink-muted` on `surface-sunken` is 6.2:1. In Evening, `ink-muted` on `surface-raised` is 6.9:1.

**Status colours start from the Okabe-Ito colour-blind-safe set, darkened for text.** Every status also carries an icon and a word. Colour is never the only signal.

**Eight swatches are for a person's own things.** `swatch-teal` to `swatch-grey` each have an edge and a soft ground. Calendar uses them to tell calendars apart. They have no meaning of their own, so the name always stands beside the colour.

### Type

**Atkinson Hyperlegible Next for all text, Atkinson Hyperlegible Mono for paths and codes.** Next is variable, weights 200 to 800. The Braille Institute designed the family for low-vision readers, and its letterforms are hard to confuse (I l 1, 0 O). That suits a household with children and older relatives. The SIL Open Font License 1.1 allows self-hosting and bundling in apps. The latin subset is about 34 KB as woff2. Fonts are self-hosted, with no font CDN at runtime. Inter was rejected because it is generic and everywhere. System fonts were rejected because they look different per platform, and Flutter needs a bundled font anyway.

**The type scale has nothing below 13px.**

| Token | Size | Use |
| --- | --- | --- |
| `display` | 32 | Greeting, empty-state heroes |
| `title` | 22 | Window and page titles |
| `heading` | 17 | Section headings |
| `body` | 15 | Default text on desktop |
| `body-touch` | 16 | Default text on phones. Also stops iOS zooming inputs. |
| `body-strong` | 15, weight 600 | File names, list primary text |
| `label` | 14 | Buttons, menu items, tabs |
| `meta` | 13 | Metadata, captions |
| `code` | 13, mono | Paths, IDs, addresses |

### Shape and depth

**Spacing uses a 4px base.** `space-1` is 4px and `space-16` is 64px.

**Radii are like glazed tiles.** `xs` 4, `sm` 6, `md` 10, `lg` 14 (windows, dialogs, dock, menus), `xl` 22 (app icons), and `full`.

**Elevation has four shadows: `rest`, `window-inactive`, `window`, `overlay`.** They are warm-tinted in Day and black in Evening. Windows and overlays also draw a 1px `edge` outline, so they separate from the desktop in both themes.

### Icons

**Lucide (ISC licence), drawn at stroke 1.75 instead of 2.** The thinner stroke matches the weight of the font. Sizes are 16, 20 and 24px, in `currentColor`. A missing icon is drawn on Lucide's 24px grid with round caps and joins. No emoji.

### Desktop shell

**Window chrome.** The app icon button sits on the left and opens the window menu: Move, Resize, Maximise, Close. Then come the object's title and optional title-bar actions. Minimise, Maximise and Close are monochrome icon buttons on the right, and Close turns `danger-soft` on hover. There are deliberately no coloured window dots. They would imitate an existing OS and use colour alone for meaning.

- An active window has a raised title bar, a full-strength title at weight 650 and a bigger shadow. An inactive window has a sunken title bar and a muted title.
- Resizing uses an 8px invisible edge, a corner grip on hover, and a keyboard Resize mode. Arrows move 10px, Shift moves 1px, Enter keeps and Escape cancels.

**Dock.** One bar, inset 8px from the bottom and sides. It holds the launcher, pinned and running apps, the mini-player, the search field (Ctrl K), notifications, account and clock. Running apps show a small mark. The active app's mark is wider and in glow. The dock is never auto-hidden in the MVP.

**Mini-player.** It sits in the dock on `glow-soft` while anything plays. Music survives closing the Music window, and the one thing making sound is the one warm thing in the dock. It expands to a popover with seek, shuffle, repeat and the queue. It supports media keys through the Media Session API.

**Search palette.** Ctrl K or Cmd K opens a 640px palette with scope chips (All, Files, Photos, Music). Results are grouped per app, at most four each, with "Show all". The Photos group says it matches by meaning (semantic search). The launcher hands non-app queries to the same search.

### Accessibility and motion

**Focus.** Every interactive element shows `focus-ring` on `:focus-visible`: a 2px gap in the surface colour, then 2px solid `focus` (`#155b53` in Day, `#8fd5c9` in Evening). It is drawn with `box-shadow`, so it follows rounded corners. It is at least 3:1 on every surface, including selected rows. Lists and grids are one tab stop, with arrow keys inside. Desktop keys:

- Ctrl K or Cmd K, or the dock's first button: launcher and search.
- Ctrl / or Cmd /: the list of shortcuts.
- Alt Shift W: close window.
- Alt `: cycle windows.

The browser keeps Ctrl W for its own tabs, so the window keys use Alt (`web/shell/src/keys/keys.ts`).

**Motion.** Durations are 120ms (hover, toggles), 200ms (menus, toasts, palette) and 320ms (window open and maximise), with enter, exit and standard easings. Windows fade in from 98% scale. Nothing bounces. Under `prefers-reduced-motion`, every movement becomes a fade of at most 120ms and skeletons stop shimmering.

### Phones and apps

**Phone collapse of the web desktop.** Below 720px wide, the shell shows one app full screen, with no windows or dock. It has a top app bar and a bottom tab bar (Home, Search, current app, Alerts), with an `accent-soft` pill on the current tab. The mini-player docks above the tab bar. Touch targets are 44px.

**Flutter apps use the same tokens through `stube_ui`.** Photos and General share them. The generator writes Dart constants and `stube_ui` builds the app theme from them, so the phone apps and the web collapse look alike. There are no default Material colours.

### Brand and imagery

**Logo.** `stube-mark.svg` is a glazed tile in the accent with a warm arched opening: the stove door, a lit doorway. Replacing the placeholder `assets/icon.svg` is left to a follow-up change.

**Imagery.** People's own photos and album art are the imagery. There are no stock photos or illustrations. Empty states use one icon in a soft tile. The mockups use gradient stand-ins for photos.

### Settings on the web

No board exists for Settings, so the project decided its look. It uses the frame of the Photos and Files windows and only existing components and tokens.

- A wide window lists the sections with icons under **You**, **This home** and **Stube**, beside the open section.
- Below the compact breakpoint the list is its own page, and a section has a link back to it.
- A section has one title and one sentence, then cards of rows.
- Actions that sign out, leave or delete come last, in a card of their own.

Admin keeps its earlier look until it has a board.

### Web sign-in pages

No board exists for the pages the server renders, so the project decided their look. They are what a family member sees first, mostly on a phone.

- The house mark sits over one centred card with one title and one short sentence.
- A page has at most one main button. Other ways to sign in are quieter, below it.
- Only the existing tokens and typeface, light and dark, with text sized in rem.
- No inline script or style and nothing from another origin.
- App approval groups what an app may do by how far it reaches. Refusing sits next to allowing, and no permission, address or warning is shortened.

## Boards

**Round 4 is Stube-Journey.html: an interactive journey plus 10 boards.** The boards are titled, with their sizes: "Photos album" (1440×900), "Files and search" (1280×800), "Library", "Backup", "Backup · interrupted", "Viewer · set cover" (each 390×844), "Album · compact" (320×640), "Albums · tablet" (834×1194), and "Home" and "Music playlist" (each 390×844). Boards are the reference for screens built after them. They do not say a screen exists.

**A surface has three facts, kept apart, and any combination is allowed.** A shipped surface can have no board, and a board can exist for a surface that is not built.

- **Implementation:** shipped, partly built (with the built part named) or not built. A label needs evidence: source on `main` and ticked tasks in the owning group or in a supporting group. A board, a spec or unticked tasks are not evidence.
- **Board:** a named board, the interactive journey, or none.
- **Depends on:** references (groups the screen reads from, which do not block it) and blockers (what must land first).

**No design gate applies to work that uses the existing `ui-components` and tokens.** A screen with no board can be built from those components without a README entry or a design review. A new motif (the arch motif, date chips, filled rows, the queue, Android variants) enters through the tokens, as in Change a token below, reusing the semantic colours and Atkinson Hyperlegible, and a shared mobile component moves into `stube_ui` on its second consumer. Widths of 320, 390 and 430 dp, 834 for tablet, and 1440, 1280, 712 and 390 px for the web are targets. VoiceOver and TalkBack are checked by hand at the milestones of the owning groups, not on every pull request.

The rules and the privacy invariants are in the [design-process spec](../../openspec/changes/design-refresh/specs/design-process/spec.md). The task groups are in the [design-refresh change](../../openspec/changes/design-refresh/tasks.md), and its [proposal](../../openspec/changes/design-refresh/proposal.md) gives the reasons. Group numbers refer to each change's own `tasks.md` under `openspec/changes/`; counts are ticked tasks of the group and exclude nested subtasks.

### Register

| Surface | Implementation | Board | References and blockers |
| --- | --- | --- | --- |
| Photos phone: connect, restore routing, account selection, server switch, sign-in step, signed-in | Partly built: `clients/apps/photos/lib/` (`server_connect_screen.dart`, `app_root.dart`, `account_selection.dart`, `app_storage.dart`, `server_switch_dialog.dart`, `sign_in_step.dart`, `sign_in_panel.dart`, `signed_in_screen.dart`, `touch_target.dart`). Built: the browser sign-in (stube_core `OAuthClient`, `AccountSessions`; supporting mobile-apps 5.1, 5.2, 7.1 to 7.3 and 8.4 to 8.7 are ticked), account selection and its start routing, following a moved server, the sign-in outcome copy, and the sign-in consent safeguards: one sign-in owned above the panels, abandoned before its commit point, the page and both Backs held while it is kept, and the relaunch cases (`sign_in_panel.dart`, `app_root.dart`, `server_connect_screen.dart`; tests `sign_in_consent_test.dart`, `sign_in_kept_test.dart`, `sign_in_busy_test.dart`, `sign_in_followups_test.dart`; mobile-apps 35 has 18 of 19 ticked). A first launch opens on a welcome (mobile-apps 17.4), which takes a pasted invitation link to the browser and then to sign-in (17.5). A checked server shows as found, with "Sign in with browser" (mobile-apps 17.3). Pending: the real-browser sign-in on an iOS and an Android device (35.14). Backup onboarding is in the next two rows; mobile-apps 17 has 3 of 5 (17.3 to 17.5) | Journey; retrofit to it | Does not wait on mobile-apps 17 |
| Photos phone: welcome, permissions, select, name | Partly built: the welcome and invitation link (mobile-apps 17.4, 17.5) and the backup setup form with its access check and folder name (`clients/apps/photos/lib/`: `photos_backup_onboarding.dart`, `photos_backup_setup_form.dart`; tests `photos_backup_onboarding_*_test.dart`). 17.1 is not ticked | Journey | Reference: mobile-apps 17 |
| Photos phone: start-date counts, continue on this device | Partly built: the choice to back up everything or from today, and continuing an earlier device folder (`clients/apps/photos/lib/`: `photos_backup_setup_form.dart`, `photos_existing_folder_choice.dart`; tests `photos_backup_onboarding_continue_test.dart`). The setup shows how many photos and videos the choice covers ("N photos and videos, all time", or "N photos and videos from" the chosen date). 17.1 and 17.2 are not ticked | None | Reference: mobile-apps 17 |
| Photos phone: Library | Partly built: the Library is shipped in `clients/packages/stube_photos/lib/src/` (`photos_library_screen.dart`, `photos_library_timeline_grid.dart`, `photos_library_month_loader.dart`, `photos_library_timeline_thumbnails.dart`, `photos_library_thumbnail_loader.dart`, `photos_library_still_preview.dart`, `saved_photos_library.dart`; tests `photos_library_*_test.dart`, `signed_in_library_navigation_test.dart`; guide [photos-online-library](../photos-online-library.md)). It shows the saved Library when the server cannot be reached (mobile-apps 19.2a). Built: the month scrubber (`photos_library_timeline_handle.dart`), the large Library title with the backup pill and the Account avatar (`backup_pill.dart`), Search as a place in the bottom bar, month headings with a count of the photos and videos in the month's grid (it can drop as refused tiles load), date chips on the first photo of each day with a full-date heading for screen readers, the favourite heart and the video duration on tiles (`stube_media_grid.dart` in `stube_ui`, `media_duration.dart`), the three-column and two-column grid, the still preview with Previous and Next, and the empty, error and access states, and filter chips under the title (All, Photos, Videos, Favourites), asked of the server, in the Photos app only. Not built: the People tab. mobile-apps 19 has 16 of 18 | "Library" | Reference: mobile-apps 19 |
| Photos phone: backup status and interruption | Partly built: `clients/apps/photos/lib/photos_backup_status_screen.dart` shows the state at a glance, and an interrupted backup says what is still only on the phone. The screen lists what is not backed up and offers Retry failed. mobile-apps 18 has 1 of 3 (18.2a, the overdue warning). Not built: thumbnails of the items, and the board's size estimate for mobile data | "Backup", "Backup · interrupted" | Reference: mobile-apps 18 |
| Photos phone: failed, retry, processing, not backed up, pause notification | Partly built: the Not backed up list, Retry failed and an in-app overdue warning (`clients/apps/photos/lib/`: `photos_backup_status_screen.dart`, `overdue_backup_notice.dart`). Not built: the local pause notification (18.2 is open) | None | Reference: mobile-apps 18 |
| Photos phone: viewer, set cover | Partly built: still preview with zoom to the original, video, motion photos and choosing an album cover (`clients/packages/stube_photos/lib/src/`: `photos_library_still_preview.dart`, `photos_video_page.dart`, `album_cover_sheet.dart`); mobile-apps 20 has 10 of 12 | "Viewer · set cover" | Reference: mobile-apps 20 |
| Photos phone: search | Shipped: `clients/packages/stube_photos/lib/src/photos_search_screen.dart`; mobile-apps 19.3 to 19.3g are ticked | None | search-and-activity 10 |
| Photos phone: info | Shipped: photo info on demand in both apps (mobile-apps 20.1a, 20.1b; tests `photos_info_sheet_test.dart` in `clients/apps/photos/test`) | None | photos 10 |
| Photos phone: share | Partly built: Send copy (mobile-apps 20.2a) and sharing an album with household members (`clients/packages/stube_photos/lib/src/`: `photos_send_copy.dart`, `album_share_view.dart`). Not built: creating a share link from the phone (20.2 is open) | None | Share links use authorization 11 (2 of 2); albums are shared with household members, not by link |
| Photos phone: albums, compact and tablet | Shipped (mobile-apps 21 has 53 of 53): the albums list shows square covers, two to a row on a phone and three on a wider screen (`photos_album_card.dart`, `owner_albums_section.dart`). **New album** and the backup state sit on the title line, the two lists are chosen with the Library's pills, and the navigation shows an album icon. The list has a sort and filter line, and on a wide window the latest shared album stands first, large, and the list's line with its sort follows it and heads the grid (`photos_album_feature_card.dart`). On a phone, one album starts with its cover as a centred arch above its name (`album_cover_header.dart`). Below it, a row names who the album is shared with and offers Add (mobile-apps 21.1, 30) | "Album · compact", "Albums · tablet" | Reference: mobile-apps 21 and 30 |
| General app: Home | Built: greeting, household, app tiles, what is on today, new photos, recently changed files (`hub-home`) | "Home" | Reference: mobile-apps 25.1 |
| General app: module index, household switcher, More | Partly built: the module index and household switcher (`clients/apps/general/lib/modules_index.dart`, `household_switcher.dart`); mobile-apps 25 has 29 of 30, and live refresh on module events (25.3) is open | None |  |
| General app: links and share intents | Partly built: opening a pasted or shared link and sharing PDFs into Files (`clients/apps/general/lib/open_link_page.dart`, `clients/apps/general/lib/sharing/`); mobile-apps 26 has 28 of 32. Open: the rest of 26.1 and 26.2, and the iOS link forms (26.1d, 26.1f) | None |  |
| iPad: Photos grid and viewer, Music | Partly built: a wide Library shows the photo beside the grid (mobile-apps 32.1a, 32.1b; 32 has 2 of 3). Not built: iPad Music (33, 0 of 1) | None |  |
| Phone Music: playlist | Not built; no group builds a phone Music screen | "Music playlist" | Gap: music 26 is the web library, mobile-apps 33 is iPad only |
| Photos web: timeline | Shipped: `server/crates/stube-photos/web/src/timeline.ts`; photos 21 has 3 of 3 | None | |
| Photos web: viewer, selection, albums | Partly built: `Viewer.svelte`, `Albums.svelte`; photos 22 has 13 of 18 | "Photos album"; retrofit to it | |
| Photos web: map, people, search, link views | Partly built: the phone bottom tab bar (23.2a); photos 23 has 1 of 3. Albums also appear in the shell's search results. Not built: map, people and the link views | None | The public share page they mount in exists (client-architecture 38) |
| Shell: windows, dock, launcher, desktop state, tab layout | Partly built: `web/shell/src/wm`, `dock`, `launcher`; client-architecture 19 (2 of 3), 20 (3 of 3), 42 (4 of 4) | "Photos album", "Files and search" show windows and dock; retrofit | |
| Shell: compact mode, keyboard model | Partly built: client-architecture 26 (1 of 2), 23 (2 of 3); `web/shell/src/keys` | None | |
| Shell: mini-player and background surfaces | Not built: the dock mini-player and background surfaces; client-architecture 25 has 1 of 3 (25.2, the progress tray), music 27 0 of 2 | "Photos album", "Files and search" show a mini-player | Reference: shell-background-activity (1 of 4) |
| Shell: search palette and quick search | Partly built: the launcher lists matching household content under the apps (`web/shell/src/launcher`; client-architecture 34.1). Not built: the command palette (command-palette 4, 0 of 3; 5, 0 of 5) and the Search app (client-architecture 34.2), whose launcher entry answers "Search is not available yet" | "Files and search" |  |
| Shell: status bar, notifications, quick settings, lock, window overview | Partly built: the notification list in the dock (`web/shell/src/dock/NotificationList.svelte`; notifications-and-outbound 32). Not built: the status bar, quick settings, lock and window overview; desktop-shell groups 1 to 12, none ticked | None |  |
| Settings and Admin web | Partly built: `web/system/src/settings`, `admin`; client-architecture 30 has 3 of 6 and 42.3 is ticked; 31 and 32 have none ticked | None: Settings follows the decision under Settings on the web; Admin is retrofitted once a board exists | |
| Web sign-in pages | Shipped: identity 6 (3 of 3), `server/crates/stube-identity/templates/login.html` | None: decided under Web sign-in pages | design-refresh 10.2 |
| Public share page | Shipped: `web/shell/src/share`; client-architecture 38 has 10 of 10. It shows shared files and folders | None | Redemption is authorization 12 (3 of 3) |
| Music web | Partly built: albums, artists, tracks and a player in the window (`server/crates/stube-music/web/src/Root.svelte`, `Player.svelte`; music 11 has 5 of 6). Music 26 and 27 have none ticked | None |  |
| Files web | Partly built: `server/crates/stube-files/web/src` (`App.svelte`, `Sidebar.svelte`, `Items.svelte`, `LinkView.svelte`, `SharePanel.svelte`, `UploadPanel.svelte`); ticked are 28.1 to 28.3, 28.5, 29.1 to 29.6 and 30.1 to 30.5 (15 of 16); bundle embedding (28.4) is not | "Files and search"; retrofit built in `files-web-frame` (9 of 9) | Not mobile-apps 31 (iPad Files) |

### Scope gaps

- The persisted mobile data decision named in the brief is not a design in `openspec/changes`. mobile-apps D5 is the local store and sync cursors and D6 is the backup engine with its ledger.
- Files group 31 is the OpenAPI and Dart client; the iPad Files work is mobile-apps 31.
- No group builds a phone Music screen, and none builds a web sign-in screen (client-architecture 13 is the BFF sign-in).

## Tokens

`tokens.json` follows the [W3C Design Tokens Community Group Format Module](https://www.designtokens.org/), version 2025.10.

### Structure

Each top-level group sets one `$type`.

| Group | `$type` | Notes |
| --- | --- | --- |
| `color` | `color` | Object form, see below |
| `font.family` | `fontFamily` | `sans` and `mono` stacks |
| `typography` | `typography` | Composite |
| `space`, `radius`, `size` | `dimension` | `{"value", "unit": "px"}` |
| `shadow` | `shadow` | Composite, array of layers |
| `duration` | `duration` | `{"value", "unit": "ms"}` |
| `easing` | `cubicBezier` | Four-number array |
| `layer` | `number` | z-index bands |
| `opacity` | `number` | |

- Colours use the 2025.10 object form: `{"colorSpace": "srgb", "components": [r, g, b], "hex"}`. `alpha` is present only for translucent tokens (`edge`, `scrim`).
- Letter spacing is stored in px, because the spec allows only px and rem. The design system shows it in em.
- A typography token holds `fontFamily` (an alias such as `{font.family.sans}`), `fontSize`, `fontWeight`, `letterSpacing` and `lineHeight` (a unitless ratio).
- A shadow is an array of layers, each `{color, offsetX, offsetY, blur, spread}`. `shadow.focus-ring` uses the aliases `{color.surface}` and `{color.focus}`, so it resolves per theme.
- Every token has a `$description` that says where it is used. The text comes from the design system's usage notes.

### Themes

`$value` is the Day (light) value. A token that differs in Evening carries the dark value in `$extensions["dev.stube.modes"].dark`. The root `$extensions["dev.stube.modes"]` lists the modes and the default. A few tokens have no dark value because both themes share them, for example `on-media` and the `app-*` tiles.

One file stays the single source, and any tool that does not know our extension still reads a valid light theme. The DTCG Resolver Module (sets and modifiers) can replace this later without renaming tokens.

```json
"accent": {
  "$value": {
    "colorSpace": "srgb",
    "components": [
      0.1059,
      0.4196,
      0.3843
    ],
    "hex": "#1b6b62"
  },
  "$description": "Glazed-tile green. Primary buttons, selection, active indicators, links. As text on surface and surface-sunken.",
  "$extensions": {
    "dev.stube.modes": {
      "dark": {
        "colorSpace": "srgb",
        "components": [
          0.4471,
          0.7765,
          0.7216
        ],
        "hex": "#72c6b8"
      }
    }
  }
}
```

### Names in CSS and Dart

CSS names match the `tokens.css` in the design system artifact, so its reference components work unchanged. The generator must keep this mapping.

| Token | CSS | Dart |
| --- | --- | --- |
| `color.<name>` | `--<name>` | `StubeColors.<camelCase>` |
| `typography.<name>` | class `.<name>` | `TextStyle` in `StubeText.<camelCase>` |
| `font.family.sans`, `font.family.mono` | `--font-sans`, `--font-mono` | |
| `space.<n>` | `--space-<n>` | |
| `radius.<n>` | `--radius-<n>` | |
| `size.<name>` | `--<name>` | |
| `shadow.<name>` | `--shadow-<name>` | |
| `shadow.focus-ring` | `--focus-ring` | |
| `duration.<n>` | `--duration-<n>` | |
| `easing.<n>` | `--easing-<n>` | |
| `layer.<n>` | `--layer-<n>` | |
| `opacity.<n>` | `--opacity-<n>` | |

For example, `color.surface-raised` becomes `--surface-raised` in CSS and `surfaceRaised` in Dart.

### CSS theme selectors

- Light values go on `:root, [data-theme="light"]`.
- Dark values go on `[data-theme="dark"]` and inside `@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) { ... } }`.

### Change a token

1. Edit `tokens.json` in a PR.
2. Regenerate the CSS and Dart in the same PR.
3. Re-run the contrast check for every pair named in the changed token's `$description`, in both themes.
4. Update the design system artifact so the two agree.

## Fonts

The font files are not committed here. The build vendors the woff2 files with the shell: Atkinson Hyperlegible Next (variable, latin and latin-ext subsets) and Atkinson Hyperlegible Mono (variable, latin). The Flutter apps bundle the same families as variable TTF files of the same release, from `clients/packages/stube_ui/fonts`, where `fonts.lock.json` pins each file; their licence is on the licence page each app opens from its settings. The source is Google Fonts (fonts.google.com), under the family names "Atkinson Hyperlegible Next" and "Atkinson Hyperlegible Mono". The design system artifact holds copies under `fonts/`.
