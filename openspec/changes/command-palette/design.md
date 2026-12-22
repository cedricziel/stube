# Design

## Context

See proposal.md for motivation. The palette sits on top of behaviour these changes already
specify and partly implement:

- `client-architecture`: the shell, `Dialog` and `ListView`, the `Mod+K` capture listener and
  text-field exemption, the `Mod+/` overview, compact mode, the UI manifest, the desktop state,
  `ClientSurface` routes, `POST /api/v1/objects/resolve`, `ctx.objects.open`, and
  `ctx.api.fetch` with CSRF, re-authentication and `Idempotency-Key`.
- `search-and-activity`: `GET /api/v1/search`, its authorization filtering after ranking, the
  pre-/post-filter limits, resolver rendering, sealed cursors, and `core_search`.
- `files`: module-qualified routes and object summaries; `photos` and `music` follow the same
  surface when they land.

The current launcher (`web/shell/src/launcher/`) filters app names and, from
`client-architecture` group 34.1, would add eight search results. It has no action model, no
shortcut registry and no module contribution. The shell's shortcut table is a constant in
`web/shell/src/keys/keys.ts`. This change replaces the launcher surface, keeps its Dialog and
list behaviour, and grows the constants into a registry.

## Goals / Non-Goals

**Goals:**

- One predictable `Mod+K` surface for every action a member can take in the shell.
- A module contributes commands through `stube-sdk` and `ctx.commands`; no palette code in a
  module, no module-to-module call.
- Shortcut defaults, conflict detection, remapping and a truthful cheat sheet.
- Object results that are exactly the server's authorization-filtered, deterministically ranked
  results, never a client-side scan.
- WCAG 2.2 AA and 200 % text from the first implementation.
- One component for desktop, compact phone and touch.

**Non-Goals:**

- Server-side command execution, AI commands, cross-household search.
- A new search index, table or index column; the palette is a query shape over the existing one.
- New search sources for accounts, memberships or households.
- A Flutter palette, or changing the mobile webview host in this change.
- Per-user command permissions beyond the manifest's module authorization and the module API's
  own authorization.

## Decisions

### D1. Surface, layout and lifecycle

`web/shell/src/palette/CommandPalette.svelte` is one component with one `fullscreen` variant:

- Desktop: a `Dialog` with `placement="top"`, at most 44 rem wide, 70 vh tall, 12 vh from the
  top; the desktop stays visible behind it and is not inert beyond the dialog's normal modal
  behaviour.
- Compact (`< size.breakpoint-compact`): the same component with `fullscreen`, opened from the
  bottom bar's first control. Rows use `size.touch-target` (44 px). No second component, route
  or lazy chunk.

Structure:

```text
Dialog (aria-labelledby="Command palette")
  input[role=combobox]          one tab stop, focus never leaves it while the list is used
  ListView (grouped variant)    one listbox, groups as role=group, options as role=option
    Recent                     commands and objects, max 8
    Commands                   contributed and core commands, max 5 per source module
    Objects                    search results grouped by type, max 5 per type
    Settings                   sections of the Settings app
  footer                       "↵ Run  ↑↓ Move  Esc Close" and the active group's count
  live region                  polite, one announcement per settled state
```

Opening:

1. `ShellKeys` calls `palette.open()`. The shell records the element that had focus; `Dialog`
   records its own opener. If focus was on `body`, the fallback is the focused window's host,
   then the dock.
2. The palette renders the cached command index synchronously, then schedules the recent-object
   resolution (`POST /api/v1/objects/resolve`) after the first paint. No search request runs
   while the query is shorter than two characters.
3. `Escape` closes through `Dialog`, which restores focus. A command that opens a window closes
   the palette first, so the new window takes focus last (the launcher's existing rule).

The dock's launcher button becomes the palette trigger with the accessible name "Search or run a
command (⌘K)" (or `Ctrl+K`); the empty-desktop hint and the compact bottom bar open the same
component. `Mod+K` stays in `SHORTCUTS` and in the overview. `Mod+/` still opens the overview,
which becomes a view over the live registry (D5).

### D2. Command model and SDK

Rust (`stube-sdk/src/commands.rs`), all `#[non_exhaustive]` with constructors:

```rust
#[non_exhaustive]
pub struct Command {
    pub id: String,                       // "<module>:<kebab-slug>", <= 80 bytes
    pub label: String,                    // <= 200 bytes
    pub description: Option<String>,      // <= 500 bytes
    pub icon: String,                     // icons::NAMES
    pub keywords: Vec<String>,            // <= 16, each <= 32 bytes
    pub scope: CommandScope,              // Global | Module | Focused
    pub when: Option<CommandWhen>,        // module, route_prefix, selection_min
    pub keybinding: Option<String>,       // portable chord grammar, <= 32 bytes
    pub destructive: bool,
    pub action: CommandAction,            // Navigate { route } | Dispatch
}
pub enum CommandScope { Global, Module, Focused }
pub struct CommandWhen { pub module: Option<String>, pub route_prefix: Option<String>, pub selection_min: Option<u32> }
pub enum CommandAction { Navigate { route: String }, Dispatch }
impl Contribution for Command { const KIND: &'static str = "command"; fn key(&self) -> Option<String> { Some(self.id.clone()) } }
```

`Command` is data only. A WASM module returns it as
`contribution { kind: "command", key: id, payload-json }`; no host callback is needed for a
static command. `Dispatch` is resolved by the module's own web bundle at runtime.

Validator (`CommandValidator`, registered in `Contributions::validators`):

- The id's namespace equals the contributing module and is not `core`; the slug matches
  `[a-z0-9]+(-[a-z0-9]+)*`; ids are unique per module and unique across the household manifest.
- `label` is non-empty; `icon` is in `icons::NAMES`; keywords and lengths are within the bounds.
- `scope`, `when.module` and `when.route_prefix` agree: a `when.module` is the contributor,
  `route_prefix` starts with `/<module>` and is a prefix of at least one declared
  `ClientSurface.routes` pattern; `selection_min` is at most 10 000.
- `keybinding` matches the grammar in D5; `destructive` is a bool; a destructive command still
  carries a label and an action.
- `Navigate.route` matches one of the module's `ClientSurface.routes` patterns.
- A module contributes at most 100 commands; the manifest refuses more than 500 commands or
  64 KiB of serialised command data in one household.

The core pseudo-module does not declare commands over REST: core commands are shell state
(window actions, navigation, settings sections, theme, shortcuts) and are registered in the
client registry. They use the `core:` namespace reserved by the same validator rule.

Manifest shape, per module (always present, empty when none):

```json
{
  "id": "files",
  "authorized": true,
  "search_types": ["files/file", "files/folder"],
  "commands": [
    {
      "id": "files:new-folder",
      "label": "New folder",
      "description": "Create a folder here",
      "icon": "folder-plus",
      "keywords": ["create", "directory"],
      "scope": "focused",
      "when": { "module": "files", "route_prefix": "/files/folder", "selection_min": 0 },
      "keybinding": "Mod+Alt+N",
      "destructive": false,
      "action": { "kind": "dispatch" }
    }
  ]
}
```

`search_types` comes from the module's `SearchSource` contributions and exists so the palette
can build `boost_type` generically from household order, without hard-coding Files, Photos or
Music in the shell. It is also the type list the Search app filters by.

Web contract addition (`@stube/sdk`), optional so a 1.0 host stays conformant:

```ts
interface BaseContext {
  /** Present from web contract 1.1; older hosts omit it. */
  readonly commands?: CommandRegistry;
}

interface CommandRegistry {
  /** A selection-dependent command, contributed by the mounted module. */
  register(command: RuntimeCommand): Unsubscribe;
  /** Re-evaluate visibility/enabled and keywords after module state changes. */
  refresh(): void;
  /** Runs for a manifest command whose action is `dispatch`. */
  on(commandId: string, handler: CommandHandler): Unsubscribe;
  /** The palette is open and querying; used for lazy selection work if needed. */
  readonly active: boolean;
}

interface RuntimeCommand {
  readonly id: string;                    // "<this module>:<slug>"
  readonly label: string;
  readonly description?: string;
  readonly icon: IconName;
  readonly keywords?: readonly string[];
  readonly scope?: "global" | "module" | "focused";
  readonly when?: CommandWhen;            // module/route_prefix/selection_min
  readonly keybinding?: string;           // default only; user binding wins
  readonly destructive?: boolean;
  visible?(): boolean;
  enabled?(): boolean | { enabled: false; reason: string };
  run(ctx: CommandRunContext): void | Promise<void>;
}

interface CommandRunContext {
  readonly source: "palette" | "shortcut";
  /** Aborted when the palette closes or the command's window closes. */
  readonly signal: AbortSignal;
  toast(message: string, opts?: ToastOptions): void;
  closePalette(): void;
}
```

`register` and `on` are bound to the mounting module; a command id of another module is
rejected. Registration ends with the window's `ctx.signal`, so a closed window cannot leave
stale commands. `refresh()` is called by the shell when a selection or route change is reported
by the module; the palette also calls `visible`/`enabled` at render time. The shell caps dynamic
commands at 200 per window.

### D3. Command index, core commands and matching

At manifest load the shell builds one in-memory index (no network on open):

- **Core commands** (`core:*`), generated in this order:
  - Navigation: one "Open <App>" per module with a nav entry and `authorized`, plus
    "Open Settings", "Open Admin" when the manifest lists it.
  - Window actions on the focused window: "Close window", "Minimise", "Maximise or restore",
    "Snap left", "Snap right"; unavailable when no window is focused.
  - Shell: "Search or run a command", "Keyboard shortcuts", "Toggle theme", "Sign out".
  - Settings sections: one command per section, derived from
    `web/system/src/settings/sections.ts`, which the Settings app also renders. The shell
    imports only that list, not the Settings chunk.
- **Module commands** from `module.commands`, filtered by `authorized`, module enablement and
  the command's `scope`/`when` at render time.
- **Runtime commands** from open windows' `ctx.commands.register`, merged by id; a runtime
  command with a manifest id overrides the manifest entry (the bundle knows its own context).

Matching is local and deterministic. Normalise with `String.prototype.normalize("NFKD")`,
strip combining marks, case-fold and collapse whitespace. For query `q` and command text
(label + keywords + module name + settings label):

| band       | score | test                                                       |
| ---------- | ----- | ---------------------------------------------------------- |
| exact      | 1000  | normalised label equals `q`                                |
| prefix     | 800   | label starts with `q`                                      |
| word       | 600   | any word of label/keywords starts with `q`                 |
| substring  | 400   | label contains `q`                                          |
| subsequence | 200  | `q` is a subsequence of the label with a gap penalty        |

Add 25 when the command is in the member's recent commands (top 5), add 10 for a keyword hit,
and never let a boost cross a band. Sort by score descending, then label, then id. Render at most
50 commands, at most 5 per module. Settings sections use the same matcher.

Object results are appended after local groups and are never fuzzy-matched client-side. The
query is sent as-is; the service owns the matching. Groups render in `boost_type` order, which
is the household's module order × each module's `search_types`. Only the first 5 rows per type
render; "See all results" closes the palette and opens the Search app at
`/app/system/search?q=<query>` (or with `type=<selected type>` when a group's action is used).

### D4. Execution

The palette executes exactly one command at a time:

- `Navigate { route }` → `ctx.openModule(moduleId, route)` (the shell's existing `openModule`),
  which qualifies the route and opens or focuses the window.
- `Dispatch` → the shell finds an open window of the command's module that registered
  `on(commandId)`. If none, it opens the module at `when.route_prefix` (or the module root) and
  waits up to 3 s for the handler; then runs it. No handler → a problem toast ("Files did not provide this action") and no
  state change. Dispatch never reaches another module's window.
- A command marked `destructive` first opens a `Dialog` with the command label, the object or
  context it affects, and a danger button. Confirming runs it; cancelling closes only the
  confirmation. No destructive command runs from a shortcut without the same dialog.
- While a command runs, its row is `aria-busy`, further activation is ignored, and the palette
  stays open for commands that report progress; commands close it by default.
- A `Problem` from the module API is rendered with `ProblemView` (title, detail, type), not by
  status alone. The palette does not retry a mutating command. The module's request already
  goes through `ctx.api.fetch`, which adds `Idempotency-Key` on unsafe methods and retries only
  network failures with the same key; the service replays the stored response.
- A command's API call checks authorization in the module, as every module call does. The
  palette never authorizes; it hides what the manifest says is unauthorized and surfaces 403.

### D5. Keybindings, conflicts and remapping

**Grammar.** A chord is 1–4 `+`-separated parts: zero or more of `Mod`, `Alt`, `Shift`, then
exactly one key from `A–Z`, `0–9`, `F1–F24`, `` ` ``, `-`, `=`, `[`, `]`, `;`, `'`, `,`, `.`,
`/`, `\`, `Space`, `Enter`, `Escape`, `Tab`, `Backspace`, `Delete`, `Home`, `End`, `PageUp`,
`PageDown`, `ArrowUp`, `ArrowDown`, `ArrowLeft`, `ArrowRight`. `Mod` is ⌘ on Apple platforms and
Ctrl elsewhere; literal `Ctrl`/`Meta` are refused so a bundle cannot bind a chord that means
different things on different platforms. At least one of `Mod`/`Alt` is required, except for
`F1–F24`. Case is normalised.

**Reserved.** Shell-owned: `Mod+K` (palette, fixed), `Mod+/` (overview), `F6`, `Shift+F6`,
`Alt+`` ` ``, `Alt+Shift+`` ` ``, `Alt+1…9`, `Alt+Shift+Arrow*`, `Alt+Shift+W`,
`Alt+Shift+Space`, `Escape`. Browser/OS-owned, refused for every default and user binding:
`Mod+W`, `Mod+T`, `Mod+N`, `Mod+Shift+W`, `Mod+Shift+T`, `Mod+Shift+N`, `Mod+L`, `Mod+R`,
`Mod+Shift+R`, `Mod+P`, `Mod+S`, `Mod+F`, `Mod+O`, `Mod+Shift+O`, `Mod+Q`, `F5`, `F11`, `F12`,
`Alt+F4`, `Alt+Tab`, `Alt+Space`, `Mod+Space`, `Mod+Tab`. The list is data in
`web/shell/src/keys/reserved.ts`; an end-to-end check proves each reserved chord is not
intercepted (the browser performs its action, no command runs).

**Resolution order.** On shell start and after every manifest/desktop load:

1. Shell shortcuts are registered first and are immutable.
2. The user binding map (`preferences.keybindings`) is applied to command ids that exist.
3. Declared defaults are applied in manifest order (core first, then modules in dock order),
   skipping any chord already taken, reserved, invalid or claimed by an earlier command.
4. A skipped default is kept as `default` with `unavailable: { reason: "conflict" | "reserved" |
   "invalid", owner?: commandId }` and surfaced in Settings → Keyboard; the command still runs
   from the palette.

`Mod+K` has no user binding and its Settings row is read-only.

**Storage.** `preferences.keybindings` is a JSON object in the desktop state document (D7):
command id → chord, or `""` to unbind. The server JSON Schema caps it at 200 properties, key
length 64 and value length 32, chord grammar and command-id grammar checked; a violation is
400 `urn:stube:problem:validation` with a pointer. The client prunes ids not in the current
manifest before saving and keeps the map under 16 KiB, so the existing 64 KiB desktop body
limit is untouched. The desktop save path is unchanged (2 s debounce, `keepalive`, last writer
wins).

**Cheat sheet.** `SHORTCUTS` becomes a derived view: shell rows first, then every command with
an effective binding grouped by module, then conflicts (in Settings only). `ShortcutOverview`
renders the effective labels with `keyLabel`, so a remap or unbind is visible immediately.

**Settings → Keyboard.** A new Settings section lists every command with its effective binding,
default and conflict state; "Record shortcut" captures the next chord, rejects reserved and
owned chords with the owner's label, offers Unbind and Reset, and announces the result. It
saves through `PATCH`-free desktop state (`PUT /api/v1/ui/desktop`) with the shell's normal
idempotency key.

### D6. Search query, ranking and grouping

The palette calls the existing service, once per settled query:

```http
GET /api/v1/search?query=<q>&rank=palette&limit=40
    &boost_type=files/file&boost_type=files/folder&boost_type=photos/photo…
```

No `type` filter is applied when the query is open; a group's "only this type" action adds
`type=<module>/<type>`. `mode` is omitted so the server's default (lexical when no embedder,
hybrid otherwise) applies. `rank` and `boost_type` are additive query parameters on the REST
route and arguments on `core_search`.

Ranking is computed by `stube-search` in the same request, after the existing
authorization-filtered candidate lists are built (search-and-activity D5):

1. The existing pipeline produces the visible lexical list, and the semantic list when a query
   embedder exists, capped at 200 each.
2. `rank=palette` sorts the visible candidates by:
   1. match band on the indexed title: exact trimmed case-folded title (3), title prefix (2),
      every query token prefixes a title token (1), otherwise 0;
   2. the existing relevance — `ts_rank_cd` for lexical, the fused RRF score for hybrid;
   3. its position in `boost_type` (earlier is better; absent is last);
   4. `updated_at` descending;
   5. object ID descending.
3. Take `limit` (the palette sends 40) and render through the existing resolver/snippet path.

Why this shape:

- Sort in Rust over at most 200 visible candidates instead of adding SQL `ORDER BY` expressions:
  the band rules are Unicode-aware, testable without a database, and identical for REST and
  MCP. The candidate window is already bounded and already authorization-filtered.
- No new column or index: candidate selection still uses the GIN `tsv` index; the band is only
  an ordering of the bounded visible list. A later `pg_trgm` index for interactive prefix
  filtering is explicitly out of scope.
- The indexed title can lag a rename until the module resubmits; the row still displays the
  resolver's current title. This is the existing rename window and does not change visibility.

`boost_type` is validated as `<module>/<type>`; unknown or disabled types are ignored, not an
error, because a module can be turned off between manifest load and query. More than 32 values
or a malformed value is 400 `urn:stube:problem:validation`. `rank` outside
`relevance|palette` is the same 400.

Grouping in the palette is presentation only: it buckets the returned rows by `type` in
`boost_type` order, preserves each bucket's order, and shows five rows. It never re-sorts across
or within buckets.

### D7. Request lifecycle and states

`web/shell/src/palette/search.ts` owns a small state machine:

```text
idle ──(query >= 2, 200 ms)──► loading ──(current response)──► settled
  ▲                              │                              │
  └──(query < 2 / cleared)───────┴──(abort)──────────────────────┘
settled ──(same query retry fails)──► stale (rows kept, labelled)
settled ──(new query fails)────────► error (rows cleared)
```

- 200 ms debounce after the last input; the timer is cleared on close.
- `AbortController` per request; a new query aborts the previous one. Every request carries a
  monotonically increasing sequence number; a response is applied only if its sequence is the
  latest and its query equals the current one.
- `navigator.onLine === false` or a fetch `TypeError` enters offline: no request, local groups
  stay, the Objects group says "Search needs a connection", and an `online` listener retries
  the current query once.
- 429 parses `Retry-After` (seconds or HTTP date) and disables Retry until then with a countdown;
  401 runs the shell's existing re-authentication once and repeats the same query; 403/500
  render `ProblemView` with Retry; an aborted request is never an error.
- A same-query failure keeps the last success, adds "Results may be out of date" and a Retry
  action. A changed-query failure clears the Objects group, so stale rows never answer a new
  question.
- The live region announces once per settled state: "3 results", "No results for …", or the
  problem's title. It does not announce on every keystroke or abort.

### D8. Accessibility

- One labelled `Dialog`; the input is the only tab stop in the combobox. `aria-expanded` is true
  while results or local groups render, `aria-controls` names the listbox, `aria-autocomplete`
  is `list`, and `aria-activedescendant` names the active option, which is a real option even
  when virtualised (the shared `ListView` already keeps the active row rendered).
- The grouped listbox keeps `role=listbox` on the scroll container, `role=group` with
  `aria-labelledby` per header, and `role=option` + `aria-selected` per row. Headers are
  `role=presentation` and never receive the active descendant.
- Arrow keys, Home/End, PageUp/PageDown, type-ahead and Enter are the shared `ListView` key
  model; the palette adds group traversal by flattening groups into one item list and skipping
  header indices. Ctrl+N/Ctrl+P are not added (they collide with browser behaviour).
- `Escape` is handled by `Dialog` and always closes. Tab cycles inside the modal until it
  closes; there is no route or state where focus cannot leave by `Escape`.
- Focus returns to the recorded opener; a command that opens a window hands focus to that
  window after the dialog's `onclose`, matching the launcher.
- Row text uses typography classes; rows wrap, the dialog scrolls at 200 % text, and no row has
  a fixed pixel height that clips text. At `size.breakpoint-compact` rows are at least
  `size.touch-target` high.
- Reduced motion and contrast come from the existing `[data-motion]`/`[data-contrast]`
  attributes and tokens; the palette adds no animation beyond the Dialog's fade.
- The command's shortcut hint is text (`⌘⇧N`), not a colour-only or icon-only affordance; the
  row's accessible name includes the label and type, and the hint is in the description, not
  duplicated as a second name.

### D9. Performance and limits

- Index build is O(commands) once per manifest load; matching is O(commands) per keystroke over
  at most 500 commands, well under a frame.
- No network on open; one request per settled query of two or more characters; max 40 rows.
- The shared `ListView` virtualises; group headers are injected in the visible slice, so
  rendering stays bounded.
- The palette's dialog is a top-layer `<dialog>`; opening does not remeasure the desktop or
  persist desktop state.
- Recents resolution is one `POST /api/v1/objects/resolve` for at most 50 ids after paint; a
  failure drops the Recent group for that opening without touching commands.
- Budget: the shell's lazy palette chunk (component + registry + matcher) targets 25 KB gzip
  and fails the build above 35 KB; commands add at most 64 KiB to the manifest.

### D10. Data, schema, events, portability, migration

**Tables.** None. No SQL migration. The palette is presentation state plus existing search
reads.

**Desktop state.** `core.web_desktops.state` gains an optional
`preferences.keybindings` object; the JSON Schema is code in `stube-web`, not SQL. The state
document version stays `1`: the property is optional and older documents validate. Limits:
200 properties, command id ≤ 64 bytes matching
`^[a-z][a-z0-9-]*:[a-z0-9]+(-[a-z0-9]+)*$`, value ≤ 32 bytes matching the chord grammar or
empty. A violation is 400 `urn:stube:problem:validation`. Rollback: the previous binary does
not know the property; if its schema rejects it, the shell falls back to the default layout
once, and removing the property restores normal operation. No user data is lost; keybindings
are presentation state.

**Browser storage.** Recents live under
`stube.palette.v1.<household-uuid>.<account-uuid>` as `{commands: string[≤50], objects:
string[≤50]}`. Only ids. Cleared on sign-out and never read by another household key. Not
exported and not sent to the server.

**CloudEvents.** None emitted, none consumed. The palette reads search and resolves objects on
demand; an ACL change hides results and recents at the next query/resolve through the existing
authorization filtering. No subscriber is added.

**Data portability.** Commands, keybindings and recents are client presentation state and are
excluded from household and account exports, like desktop geometry and idempotency records.
Nothing new lands on disk; no blob format changes.

**Search storage.** No change. Ranking is an ordering over the existing bounded visible
candidate list; no column, index or backfill.

### D11. SDK versioning and WIT

Additive, not breaking. The version numbers below are out of date: take the next free minor of each contract on `main` when this lands.

- `stube-sdk`: new `commands` module, `Command` contribution kind, validator. The module
  contract goes from 1.1.0 to **1.2.0** (minor); a module that does not contribute commands is
  unaffected, and `^1` module requirements keep working.
- `@stube/sdk`: new contract types and optional `ctx.commands`. The web contract goes from
  1.0.0 to **1.1.0** (minor); a host that does not implement `ctx.commands` stays conformant for
  1.0 bundles, and a bundle that uses it feature-detects the member. The package major stays 1.
- UI manifest: additive fields `commands` and `search_types`; older shells ignore them, older
  servers produce none and the shell still offers core commands.
- Search REST/MCP: additive optional parameters with unchanged defaults.
- Desktop state: additive optional property.

WIT mapping for the static contribution:

```wit
record command {
  id: string, label: string, description: option<string>, icon: string,
  keywords: list<string>, scope: command-scope, when: option<command-when>,
  keybinding: option<string>, destructive: bool, action: command-action
}
enum command-scope { global, module, focused }
record command-when { module: option<string>, route-prefix: option<string>, selection-min: option<u32> }
variant command-action { navigate(string), dispatch }
```

It is returned through the existing `contribution { kind, key, payload-json }` mechanism, with
the record serialised as JSON; no new host function and no callback into Rust types. The
runtime registry is JavaScript-only and therefore outside WIT; a WASM module that wants a
dynamic command contributes it through its web bundle exactly as a Rust module does.

### D12. Testing

- Rust unit: command validation, manifest assembly, ranking bands/boosts/tie-breaks, search
  parameter validation, MCP parity, desktop schema bounds. Database tests use the `stube-db`
  harness and assert the denied variants.
- TypeScript unit: matcher, keybinding grammar and resolution, conflict reporting, recents,
  search state machine (fake timers, fake fetch, abort and out-of-order), execution.
- Browser (`vitest` browser mode): combobox/listbox semantics, `aria-activedescendant`, group
  traversal, focus return, 200 % text, touch rows, axe, `Dialog` top and `ListView` groups.
- End to end (Playwright, Chromium/Firefox/WebKit): `Mod+K` in each browser, a module fixture
  command and dispatch, destructive confirmation, a remap across reload, reserved chords inert,
  offline commands, phone flow, axe.
- `make web-check` runs unit, browser and axe; CI's e2e job runs the browser suite.

### D13. Amendments to other changes

Implemented by this change's task groups; the owning change folders are not edited, following
`client-architecture` D24. The PR lists them under "Spec amendments".

- **client-architecture, `web-shell-services`:** "The launcher searches across modules" and
  "Search requests do not pile up" are replaced by this change's palette requirements. The
  launcher becomes the palette; its Apps section becomes core navigation commands. If group
  34.1 has already landed, this change folds its search component into the palette and removes
  the duplicate. Group 34.2's Search app remains the "See all results" destination.
- **client-architecture, `web-accessibility`:** "Shell shortcuts are reserved and documented"
  grows to cover contributed command shortcuts, conflicts and the remap surface; `Mod+K` is
  described as the fixed palette chord.
- **client-architecture, `web-module-contract` and `web-sdk`:** the `Command` contribution,
  `ctx.commands`, the manifest's `commands` and `search_types`, and web contract 1.1.0.
- **client-architecture, `web-desktop`:** desktop state gains `preferences.keybindings`
  (design D8's JSON document).
- **search-and-activity, `search`:** `GET /api/v1/search` and `core_search` gain `rank` and
  `boost_type`; "Ranking is computed over visible documents only" gains the `rank=palette`
  ordering; the REST/MCP parity requirement covers the new arguments.

## Problem types

| type                                        | status | where                                                                 |
| ------------------------------------------- | ------ | --------------------------------------------------------------------- |
| `urn:stube:problem:validation`              | 400    | invalid `rank`, malformed or over-32 `boost_type`, invalid keybinding map, too many bindings |
| `urn:stube:problem:unauthenticated`         | 401    | expired session on search or desktop save; the shell re-authenticates once |
| `urn:stube:problem:forbidden`               | 403    | link principal or missing scope on search; unreadable module command; denied desktop save |
| `urn:stube:problem:household-required`      | 403    | instance-admin token without a household on desktop save or manifest |
| `urn:stube:problem:not-found`               | 404    | a recent object or deep link that no longer resolves                  |
| `urn:stube:problem:rate-limited`            | 429    | search quota; `Retry-After` delays Retry                              |
| `urn:stube:problem:internal`                | 500    | search failure; the palette shows the title and keeps local commands  |
| `urn:stube:problem:idempotency-key-reused`  | 422    | a mutating command's API call reused a key with a different body      |
| `urn:stube:problem:conflict`                | 409    | a command's module API reports a stale revision; the problem is shown |

`urn:stube:problem:search:invalid-cursor` cannot occur from the palette (it sends no cursor);
`urn:stube:problem:search:semantic-unavailable` is avoided by omitting `mode`.

## Risks / Trade-offs

- [`Mod+K` versus the browser's own shortcut] → GitHub-style pages already claim it and the
  shell does today; covered in three engines. The reserved list keeps every non-claimable chord
  out of command defaults.
- [Keybindings grow the desktop state] → capped at 200 entries and 16 KiB; the 64 KiB body
  limit and last-writer-wins save are unchanged.
- [Manifest grows with commands and search types] → 100 commands per module, 500 per household
  and 64 KiB total, refused at startup.
- [Ranking on the indexed title lags a rename] → the row shows the resolver's current title;
  ranking catches up on the module's next resubmission, the same asynchronous window search
  already has.
- [Runtime commands can appear and disappear] → registration is tied to the window's `signal`
  and the palette re-reads predicates at render time; a stale command can fail with a problem
  but cannot cross modules.
- [Recents on a shared browser] → keyed by household and account, ids only, cleared on
  sign-out; a signed-out person cannot read a previous member's list under the new key.
- [Overriding a command default silently] → conflicts are retained and shown in Settings, not
  discarded.
- [Sorting 200 candidates per keystroke query] → bounded, in-memory and already part of the
  search request; no extra database round trip.
- [Two command systems (Rust static, JS runtime)] → the manifest command is the discoverable
  one; the runtime registration overrides it by id, and both share the same validator and
  execution path. Modules that only use runtime commands still need a manifest declaration for
  discovery before their window is open; that is the documented pattern.

## Migration Plan

1. Land the SDK contract, manifest fields and desktop schema first (groups 1–2). They are
   additive: old shells ignore `commands`/`search_types`; new shells tolerate their absence.
2. Land the shortcut registry and palette UI (groups 3–4) behind the existing launcher removal;
   no server state changes.
3. Land the search ranking and client integration (group 5). `rank` defaults to `relevance`, so
   other clients are unaffected; `make api-client` regenerates the OpenAPI document and the
   Dart/TypeScript types.
4. Land settings, mobile entry, docs and the final checks (groups 6–8).
5. Rollback: revert the client and server changes; existing desktop rows keep working because
   the property is optional and ignored. If a newer desktop row reaches an older binary whose
   schema rejects it, the shell starts from the default layout once; no session, object or
   search data is lost. There is no SQL migration to reverse.

## Open Questions

- Whether the Flutter General app should host the same palette over a shared Dart command model
  later; the web colour and keyboard contract would need a Dart counterpart.
- Whether core should index members and households for quick search; it needs an authz type and
  a privacy decision, so this change adds only Settings navigation for them.
- The exact reserved-chord list per browser engine will need a refresh when Safari or Chrome
  changes its omnibox behaviour; the list is data with a test, not a spec constant.
