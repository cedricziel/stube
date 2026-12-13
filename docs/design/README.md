# Stube design

This folder holds the visual design of Stube: the idea, the principles, the decisions with their reasons, and the design tokens. `tokens.json` is the single source. The build turns it into CSS custom properties for the web shell and into Dart constants for `stube_ui`. The folder also holds `stube-mark.svg`, the app mark.

It does not hold component code. The web shell and `stube_ui` build the components.

## Artifacts

- [Design system](https://claude.ai/artifact/3bDWWvqgqsePL9Tx1cJDjx): the brand book, every token with a usage note, 22 component pages with live previews, the logos and the self-hosted fonts. Its `bundle.css` is reference CSS with the class prefix `st-`.
- [Mockups](https://claude.ai/artifact/Pk3PGbWf6B5fqDLtgDfSys): a canvas of 12 artboards. Desktop boards are 1440×900, phone boards 390×844. Each board has a Day/Evening theme switch in its Tweaks.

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
- Resizing uses an 8px invisible edge, a corner grip on hover, and a keyboard Resize mode. Arrows move 8px, Shift moves 64px, Enter keeps and Escape cancels.

**Dock.** One bar, inset 8px from the bottom and sides. It holds the launcher, pinned and running apps, the mini-player, the search field (Ctrl K), notifications, account and clock. Running apps show a small mark. The active app's mark is wider and in glow. The dock is never auto-hidden in the MVP.

**Mini-player.** It sits in the dock on `glow-soft` while anything plays. Music survives closing the Music window, and the one thing making sound is the one warm thing in the dock. It expands to a popover with seek, shuffle, repeat and the queue. It supports media keys through the Media Session API.

**Search palette.** Ctrl K or Cmd K opens a 640px palette with scope chips (All, Files, Photos, Music). Results are grouped per app, at most four each, with "Show all". The Photos group says it matches by meaning (semantic search). The launcher hands non-app queries to the same search.

### Accessibility and motion

**Focus.** Every interactive element shows `focus-ring` on `:focus-visible`: a 2px gap in the surface colour, then 2px solid `focus` (`#155b53` in Day, `#8fd5c9` in Evening). It is drawn with `box-shadow`, so it follows rounded corners. It is at least 3:1 on every surface, including selected rows. Lists and grids are one tab stop, with arrow keys inside. Desktop keys:

- Ctrl K: search.
- Super, or the dock's first button: launcher.
- Ctrl W: close window.
- Ctrl Shift `: cycle windows.

**Motion.** Durations are 120ms (hover, toggles), 200ms (menus, toasts, palette) and 320ms (window open and maximise), with enter, exit and standard easings. Windows fade in from 98% scale. Nothing bounces. Under `prefers-reduced-motion`, every movement becomes a fade of at most 120ms and skeletons stop shimmering.

### Phones and apps

**Phone collapse of the web desktop.** Below 720px wide, the shell shows one app full screen, with no windows or dock. It has a top app bar and a bottom tab bar (Home, Search, current app, Alerts), with an `accent-soft` pill on the current tab. The mini-player docks above the tab bar. Touch targets are 44px.

**Flutter apps use the same tokens through `stube_ui`.** Photos and General share them. The generator writes Dart constants and `stube_ui` builds the app theme from them, so the phone apps and the web collapse look alike. There are no default Material colours.

### Brand and imagery

**Logo.** `stube-mark.svg` is a glazed tile in the accent with a warm arched opening: the stove door, a lit doorway. Replacing the placeholder `assets/icon.svg` is left to a follow-up change.

**Imagery.** People's own photos and album art are the imagery. There are no stock photos or illustrations. Empty states use one icon in a soft tile. The mockups use gradient stand-ins for photos.

## Boards

**The designer's round 4 delivery is Stube-Journey.html (round 4: an interactive journey plus 10 boards).** It follows the Principles above and adds boards for surfaces the earlier rounds left open. Boards are the reference for screens built after them. They are not a claim that a screen exists.

**Every surface carries one status.** A status says what work may start, so the register below changes only when the facts change.

- **Designed.** A board exists. Build the screen to it.
- **Shipped, needs retrofit.** The screen exists in an older look and a board is available. The retrofit is tracked and does not block a pull request for another surface.
- **Needs design.** No board yet. UI work on the surface starts only after its board exists.
- **Blocked on an implementation prerequisite.** A board exists, but a named task group has to land first.

New motifs (the arch motif, date chips, filled rows, the queue and the Android variants) enter through the tokens, as described in Change a token below. They reuse the semantic colours and Atkinson Hyperlegible. A shared mobile component moves into `stube_ui` when a second screen needs it.

The rules, the acceptance matrix and the privacy invariants are in the [design-process spec](../../openspec/changes/design-refresh/specs/design-process/spec.md). The task groups that order the work are in the [design-refresh change](../../openspec/changes/design-refresh/tasks.md), and its [proposal](../../openspec/changes/design-refresh/proposal.md) gives the reasons. The group numbers below refer to each change's own `tasks.md` under `openspec/changes/`.

### Roadmap by status

Status counts per board, not per area. Group numbers refer to each change's own `tasks.md` under `openspec/changes/`.

**Designed boards**

- Photos phone journey: welcome and permissions, backup interruption, library, select, name and album. Build in the order of mobile-apps groups 17, 18, 19, 21, 20.
- Photos web, desktop album and cover menu (photos groups 22 and 23).
- 1440 album/desktop and 1280 Files and search. They show the windows and dock, the mini-player and the search palette, and nothing more of the shell (client-architecture groups 19 and 25, music group 27 for the mini-player only, command-palette groups 4 and 5).
- 390 Home. It maps to mobile-apps group 25, for the Home screen only.
- 390 Music playlist. No group builds a phone Music screen: music group 26 is the web library only and mobile-apps group 33 is the iPad only.
- 834 Albums. It maps to mobile-apps task 21.1 (album UI) and group 30 (iPad layout).

**Shipped, needs retrofit**

- Photos phone: connect, sign-in, signed-in.
- Files, deferred: no starts.

**Needs design**

- Photos phone: start-date counts, continue on this device, failed, retry, processing and not-backed-up states, the pause notification, search, info and share. Share is also blocked on the sharing backend, because albums are private to their owner until then.
- Photos web: map, people, mobile web and share.
- Shell: the full shell, the compact and keyboard flows (client-architecture groups 26 and 23), the queue, shortcuts and commands, and desktop-shell.
- General app: the module index, the household switcher and More (task 25.2), links and share (mobile-apps group 26).
- iPad: the Photos grid and viewer (mobile-apps group 32) and Music (group 33).
- Settings, the Admin apps, web sign-in and the public share page (client-architecture groups 30, 31, 32, 38, 40 and 41). Each needs a board and then a retrofit.

**Scope gaps**

- The persisted mobile data decision named in the brief is not in `openspec/changes`. mobile-apps D7 is Android scheduling. A board that needs persisted data cites the decision that owns it.
- The XMP rule is the photos change's "XMP space pairing (SA-1 - SA-4)".
- Files group 31 is the OpenAPI and Dart client; the visual iPad Files work is mobile-apps group 31.
- No group builds a web sign-in screen. client-architecture group 13 is the BFF sign-in.
- No group builds the phone Music screen.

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

The font files are not committed here. The build vendors the woff2 files with the shell: Atkinson Hyperlegible Next (variable, latin and latin-ext subsets) and Atkinson Hyperlegible Mono (variable, latin). The Flutter apps bundle the same families. The source is Google Fonts (fonts.google.com), under the family names "Atkinson Hyperlegible Next" and "Atkinson Hyperlegible Mono". The design system artifact holds copies under `fonts/`.
