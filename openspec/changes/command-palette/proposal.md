# Proposal

## Why

The web shell has a launcher that filters app names and shows eight search hits, but no way to
run an action from the keyboard, no command surface a module can extend, and a hard-coded
shortcut table with no conflict detection or remapping. Members who live in the shell expect one
`Mod+K` surface that opens anything they can see and does anything they can do; module authors
expect to contribute actions without writing palette code. The search endpoint exists but is not
shaped for quick, prefix-first lookup, so the launcher's eight hits are neither predictable nor
best-in-class.

## What Changes

- **One command palette replaces the launcher as the global entry point.** `Mod+K` (⌘K on Apple
  platforms) opens it from anywhere in the shell, including inside a module window; `Escape`
  closes it and restores focus; the dock and compact bottom bar expose the same surface for
  pointer and touch users. It has one component and one implementation for desktop and narrow
  layouts.
- **Commands, objects and settings in one grouped surface.** Commands (navigation, window
  actions, module actions), objects (files, photos, music, and any other indexed type), settings
  sections and recent items are matched locally, navigated with the keyboard, and rendered from
  shared `@stube/ui` overlays and lists. A query of two or more characters adds server-ranked
  object results after a 200 ms debounce.
- **Commands are a contribution, not palette code.** `stube-sdk` gains a `Command` contribution
  (`id`, label, description, icon, keywords, scope/context, declarative `when` predicate,
  optional default keybinding, `destructive`, and an action that is either a `ClientSurface`
  navigation or a dispatch to the contributing module). The UI manifest carries each module's
  commands. At runtime a module registers selection-dependent commands, visibility/enabled
  predicates and dispatch handlers through a new optional `ctx.commands` member of the web
  contract. The shell contributes its own `core:*` commands through the same registry.
- **Every action has an addressable id and an optional shortcut.** Defaults are declared with the
  command, validated, and applied only when they do not collide with a reserved shell chord or
  another command. Conflicts are reported, shortcuts are remappable in Settings → Keyboard, and
  the existing `Mod+/` cheat sheet lists the effective bindings.
- **Search stays server-side and gains a quick-search rank.** `GET /api/v1/search` gains optional
  `rank=palette` and repeatable `boost_type` parameters. The palette never scans objects on the
  client; it asks the existing service, which keeps its authorization filtering, household scope
  and sealed-cursor rules. Exact title, title prefix and token prefix bands precede lexical or
  fused relevance; recency and type priority break ties; `updated_at` and object ID end every
  ordering deterministically. `core_search` exposes the same two arguments for parity.
- **Accessibility, performance and failure behaviour are specified, not incidental.** The palette
  is an ARIA 1.2 combobox over grouped listboxes, announces result counts and errors, never traps
  the keyboard, opens before any network round trip, cancels superseded requests, keeps stale
  results only when they are labelled, works offline for local commands, and remains usable at
  200 % text scale and at 390 px width.

Placement: core. The palette is the single web surface for every module and system app: Files,
Photos, Music and Settings all need to contribute commands and none may ship its own palette.
The ranking parameter belongs to the core search service for the same reason: one
authorization-filtered query path serves every module and the MCP tool.

### Endpoints

No new REST endpoints and no new MCP tools or resources. Changed contracts, all additive:

- `GET /api/v1/ui/manifest`: each module entry gains `commands: [Command]` and
  `search_types: ["<module>/<type>"]` (the types its search sources index).
- `GET /api/v1/search`: gains optional `rank` (`relevance` default, `palette`) and repeatable
  `boost_type` (`<module>/<type>`).
- `core_search`: gains the same `rank` and `boost_type` arguments; identical results and order
  for the same caller.
- `GET`/`PUT /api/v1/ui/desktop`: the state document accepts optional
  `preferences.keybindings` (command id → chord, at most 200 entries).

Commands are deliberately not MCP tools: they are client actions with UI state, not a new
server capability, and an agent gains nothing from executing "close this window". The palette
reuses `GET /api/v1/search`, `core_search`, `POST /api/v1/objects/resolve` and the UI manifest;
it adds no endpoint of its own.

### Standards

WAI-ARIA 1.2 combobox, listbox and dialog patterns; WCAG 2.2 AA (2.1.1 keyboard, 2.1.2 no
keyboard trap, 2.4.3 focus order, 2.4.7 focus visible, 2.5.8 target size, 1.4.4 resize text);
WHATWG HTML `dialog` and `popover`; RFC 9457 problem details; OpenAPI 3.1; JSON Schema 2020-12
for the desktop state. Keyboard chords have no RFC; the change follows platform conventions
(`Mod` = ⌘/Ctrl), reserves the browser and OS chords no page may own, and documents that
`Mod+K` is claimed by the shell exactly as browsers' own command palettes do.

## Capabilities

### New Capabilities

- `command-palette`: the global command surface, command contributions and execution, addressable
  actions and shortcut remapping, quick search over the core search service, recents, and the
  accessibility, performance, mobile and failure behaviour of all of it.

### Modified Capabilities

None in this repository yet: the base changes are unarchived, so `openspec/specs/` is empty.
Requirements that this change amends in those changes are listed in design.md, "Amendments",
and implemented by this change's task groups, following the `client-architecture` precedent.
They are: `web-shell-services` (the launcher becomes the palette), `web-accessibility` (the
palette's keyboard and screen-reader contract), `web-module-contract` and `web-sdk` (`Command`
and `ctx.commands`), `web-desktop` (keybindings in desktop state), and `search` (the
`rank=palette` ordering).

## Non-goals

- AI-generated or natural-language commands; the palette matches text, it does not interpret
  intent.
- Cross-household search, or any result from a household the caller is not currently acting in.
- Server-side command execution, command scheduling, or a command that runs without a signed-in
  browser. Commands are client actions, and every mutating one goes through the owning module's
  authorized REST API.
- New search sources for accounts, memberships or households. People and household entries
  appear as Settings navigation commands; account data is not added to the search index by this
  change.
- A Flutter command palette. The REST search and MCP parity it relies on are shared, but the
  Flutter surface is a later change.
- A plugin marketplace, third-party command signing, or per-command feature flags beyond the
  module enablement the manifest already reflects.
- Replacing the Search app's filters or its cursor-paged results page; the palette links to it
  and renders the same query.
- Offline search over a client cache. Offline means local commands and settings only.
