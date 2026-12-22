# Design

## Context

Audited at `ae71bf27` on `main`.

| Area | In the checkout | Planned or deferred |
| --- | --- | --- |
| Desktop and launch | `web/shell/src/App.svelte` hosts `EmptyDesktop`, the dock, launcher, windows, and compact `BottomBar`. `desktop/persist.ts` owns desktop preferences. | The launcher opens apps. There is no launch dashboard or desktop widget area in the checkout or in the active shell and launcher plans reviewed. [Desktop shell D1–D2](../desktop-shell/design.md) plans the status bar and expressly defers module status items. [Command palette](../command-palette/design.md) owns launcher discovery and navigation. |
| Interactive progress | `@stube/sdk` defines `ctx.progress`. Files uploads report from module scope. The web host's `context/services.ts` feeds progress to the shell's task tray (group 25.2) and still implements event subscriptions as no-ops. | [Client architecture D3, D9–D10 and groups 22, 25 and 35](../client-architecture/tasks.md) own the shared stream, client task tray, and notification hookup. The mini-player has its own slot. |
| Server work | Jobs persists queue states, leases, retry timing and terminal outcomes. `JobCtx` exposes attempt and cancellation primitives. Files' `scan.rs` enqueues `files.mount-scan`, records an attempt lease in `m_files.mounts`, and writes the final scan report. | [Jobs and events D5–D8](../jobs-and-events/design.md) plans admin job reads, retry and cancel, and SSE. Neither `JobCtx` nor the planned admin job view has item progress. Dead letters are admin-only and excluded from client SSE. |
| Provider APIs | `server/openapi.json` lists Files mount routes and the UI manifest and desktop routes. The Files web bundle declares `/files/mounts`. | Photos' derivative jobs and status route and Music's index job and library status are pending in their owning plans. The checked-in API has no general job, activity feed, notification, or browser metrics route. |
| History and attention | The activity SDK and storage exist. Operational metrics are on the admin listener. | [Search and activity groups 12–15](../search-and-activity/tasks.md) own object history and its feed. [Notifications and outbound groups 17–20 and 27](../notifications-and-outbound/tasks.md) own durable per-recipient messages, unread counts, and delivery. [Desktop notifications](../desktop-shell/specs/desktop-notifications/spec.md) owns the one notification centre. |

## Goals and non-goals

A person can see the server work they may inspect, leave the module, and return to the same work after reload. A module can register a provider without importing or patching the shell. The first release is read-only in shell chrome. Module screens continue to own decisions that change job or domain state.

## Decisions

### D1. Three lifetimes

| Surface | Source | Lifetime |
| --- | --- | --- |
| Transfers | `ctx.progress` from the web bundle | Survives window close in the same page. Ends on `null` or page unload. Shown in the client task tray section. |
| Background work | Authorized provider snapshots from persisted server state | Survives window close and reload while the work remains live. Leaves the status bar when the current snapshot reports no work. |
| Notifications | Per-recipient notification service | Survives sessions and job completion. The bell, unread badge, and read and dismiss actions come from the notification centre. |

Keep the client task section of client-architecture group 25.2 and the single notification centre from desktop-shell. Background work can be present without either. A job finishing removes its live row. A durable alert requires an existing notification policy. The object activity feed records domain history and contributes no job ticks.

### D2. Discover providers through the manifest

Add a typed `BackgroundActivityProvider` contribution to `stube-sdk`, using the existing contribution registry. It does not depend on the command palette. The authenticated UI manifest lists `background_activity` descriptors on each eligible module. Each descriptor has a stable module-qualified ID such as `files.mount-scan`, a short static label, a token icon, an audience of `module_reader` or `household_manager`, a registered GET operation, and one optional registered module route for **Open details**. The GET operation returns the versioned payload under `background_activity`, including when the operation also returns existing status fields.

Validate ownership of IDs, GET operations, and navigation routes at registration. Allow only parameter-free module API paths and declared same-module app routes. Both use unreserved URL characters only, with no `.` or `..` segment, so a client cannot resolve a reference to another route. The read operation requires no query, header or cookie parameter and no request body; optional ones are allowed. Resolve both from the owning module's registered metadata. The descriptor names the REST operation and its MCP parity tool. The shell reads it before any module bundle loads. The shell accepts at most one descriptor per module and at most 16 per enabled configuration, with at most 8 KiB of descriptor data in total. An invalid or over-budget provider is dropped, and only it: the server logs the module ID and the reason without descriptor contents and keeps starting. The rest of that module and every other module stay as they were. Other contribution kinds keep aborting startup when invalid. Dynamic fields never supply markup, icons, executable code, URLs, or arbitrary labels.

The request is a normal session-scoped module read. Route and tool use one module service. The manifest filters with existing enablement and read-scope rules and omits the Files descriptor for callers without household `manage`. Descriptor presence confers no permission. The request service checks again, including object visibility where applicable.

The Rust and TypeScript additions are additive. The module contract takes the next free minor on `main` when this lands; the command palette takes the next free one when it lands. The web contract moves only when `@stube/sdk` changes, so discovery alone leaves it. Version the optional snapshot field at `1`. Existing clients ignore the field and new hosts skip unknown versions. Keep `Module` and `ModuleCtx` signatures. The descriptor is plain data: its JSON payload under contribution kind `background-activity` round-trips, so a WASM component can return it without a WIT record of its own. Normal module route and MCP registration carry the read operations.

### D3. Report what the provider knows

The snapshot contains schema version, server observation time, ACL epoch, and at most four rows keyed by stable phase IDs. V1 phases are `queued`, `running`, `retry_wait`, and `blocked` for current work that can still proceed. A row's phase is its ID, so a snapshot has one row per phase. Providers select a phase label by key from a fixed, bounded dictionary in the descriptor. The shell localizes standard states and treats contributed labels as plain text. Optional typed fields carry `backlog` with a unit, a scheduler or module-confirmed wait reason, and progress. Progress is absent, indeterminate with an optional processed count, or determinate with a known positive total and `0 <= done <= total` for the same finite work set. V1 units are mounts, photos, and tracks plus a generic items unit. Use a typed wait reason such as `retry_backoff`, `source_unavailable`, or `review_required`. A retry time is the earliest scheduled retry, rather than a prediction. Unknown values stay absent. Known zero is a value.

Aggregate in the provider after authorization. Cap summary JSON at 4 KiB and use indexed queries with a workload limit. When an exact authorized count exceeds the query budget, return a documented lower bound such as `1000+` or omit the count. Sort rows by blocked, retry wait, running, queued, then phase ID. Keep counts for each visible phase, using one row per phase, and label them by unit. Never combine retry attempts with unique objects or backlog with total work. No counts appear on the service icons. The service panel can display an indeterminate bar and explain that the total is unknown. A pending domain row can show **Waiting to process**. Workers, run timing, and inventories can change independently of that row.

Files starts with `files:read` and `core/household#manage`, using eligible attachments and the existing mount scan generation and unexpired lease. A live lease is evidence of a reported scan attempt. A mount marked `scanning` without a valid lease provides no such evidence. Check eligibility using the owning Files mount service. The initial view shows a bounded aggregate such as **Scanning mounts · 2 active · Total unknown**. It omits queued work, retry timing, algorithm stages, and per-file counts until Files can obtain those facts from an authorized durable source. `last_scan` is a prior report and can also contain an in-flight marker. Neither form supplies a current total. If the lease expires or a fenced attempt ends, the next read drops it. The snapshot can lag a worker crash until lease expiry. Release and expiry need tests.

Photos should add its thumbnail summary to the planned status API after derivation and the asset visibility query land. Music should extend its planned library status after indexing and source visibility land. Both can show authorized pending counts before their jobs expose worker phases. A truthful **Generating thumbnails** or **Reading tags** label needs provider evidence of that phase. The [Music library status plan](../music/specs/music-library/spec.md) describes household-wide pending and failed counts alongside visible library counts. Amend that requirement in the Music integration PR so ordinary member counts filter by source visibility and any household-wide diagnostics require `manage`. Keep that change with the Music service and its parity tests.

### D4. Scope and clear the snapshots

Bind snapshots to the current account, household, session generation, and ACL epoch. Check module scope and enablement, then apply the provider's domain permissions inside the household before aggregation. Members see only work on objects they can read, or work explicitly granted to that household. Household management grants the Files view. It confers no blanket access to personal Photos or Music items. A standalone instance-admin token carries no household and grants no shell status. Share links have no provider manifest or status access.

Send `Cache-Control: no-store`. Keep snapshots in memory. Publish no filenames, storage paths, source IDs, actor names, job payloads, or raw errors. Drop the cache and abort requests on lock, logout, switch, module disable, known authorization change, or session failure. Ignore completions from an earlier generation or epoch. A newer ACL epoch clears every provider snapshot before reloading. An older response cannot overwrite it. The foreground fallback detects changes on the next authorized read or expiry, so revocation without a client hint has a bounded display window.

### D5. Bound refresh, icons, and layout

Use one shell-owned scheduler and one store for the bar, details, and sidebar. Read on boot and return to foreground or reconnect. Refresh visible tabs every 20 seconds per provider with staggered starts, at most two concurrent reads, a four-second deadline, and one pending refresh per provider. Pause in hidden, locked, or offline tabs. Respect `Retry-After` and back off errors to at most two minutes between attempts, except when the server asks for longer. On a network failure or once a snapshot is 45 seconds old, replace values with **Status unavailable** in an open detail view. If the server refuses access, remove the provider's state and close its detail view. Validate response data before rendering. An oversized or malformed summary fails that provider's read. The shell never falls back to its unfiltered fields.

Emit no new CloudEvents in the first release. Future refresh hints can use client-architecture's shared SSE connection after the event contract is available, with normal visibility checks and no job details in hints. Coalesce hints into the same polling budget. Use existing module and session refresh signals when available. Boot, reconnect, stream reset, and return to foreground always reconcile from snapshots. No per-job stream or progress event outbox is needed.

Show one token icon per active provider, ordered by provider ID for visual stability. At most three appear on desktop. More open through a labelled **More background work** button, and all active providers appear under one **Background work** button in compact layout. Keep the button's name stable through updates and use one polite announcement for a meaningful state change, at most once per 20 seconds. Reuse desktop-shell's F6 region and arrow key toolbar navigation, `IconButton`, `Tooltip`, `Popover` or `Dialog`, and `ProgressBar`. Use a labelled dialog in compact mode, with 44 px targets. Closing with Escape returns focus to the originating button, then to the next surviving toolbar control if that button disappeared. While status is refreshing, keep the open detail view and its focus. A finished task in an already open view shows **No background work** with a close action. State is conveyed in text and respects reduced motion and 200% zoom.

The sidebar is an opt-in region of the desktop work area. Reuse desktop-shell's context menu or quick settings for **Show widgets** and the existing resize/re-clamp mechanism. V1 has one **Background work** widget composed from the same details renderer and store. Any eligible provider appears automatically. Collapse the sidebar at the existing compact breakpoint or if the usable window area cannot fit it. Use the same details dialog in compact mode. Save the optional `preferences.show_widgets` preference per account and household via existing desktop state persistence and its ETag and idempotency behavior.

### D6. Mock states

| Situation | Shell detail or widget | Available action |
| --- | --- | --- |
| Household manager reloads during a Files scan | **Scanning mounts** · 2 active · Total unknown | **Open Files mounts**. The existing Files banner provides recovery or removal-confirmation actions when supported and authorized for the chosen mount. |
| Photos has a measured thumbnail batch | **Generating thumbnails** · 240 of 800 photos · 35 waiting in a separate queue, when both sets are authorized and measured | **Open Photos**. Without a fixed batch denominator show **240 processed** and indeterminate progress. |
| Music reports source recovery and a retry schedule | **Waiting for source** · 18 tracks pending · Retry at or after 14:32 | **Open Music**. Show a rescan control in Music only once the planned action exists and the caller has `manage`. |
| Compact screen after a disconnect | An open **Background work** dialog says **Status unavailable**. Previous counts disappear. | **Close**. Refresh on reconnect. |
| Upload finishes while thumbnails are active | The client transfer row disappears. The Photos button stays. The unread count follows the notification store. | Independent entry points. |

Photos and Music values are mock data. If a module exposes a supported retry, cancel, or review action, its screen makes the authorized call and handles any confirmation, gateway replay, or step-up. V1 providers advertise navigation only. Generic jobs controls remain in the Jobs admin UI when it lands.

### D7. Storage, metrics, and rollback

The change owns no table or migration. Files reads `m_files.mounts`; follow-up modules read their own RLS data. Jobs retains its existing schema and lifecycle. The sidebar field lives in the existing desktop JSON in `core.web_desktops`. Presentation preferences stay out of portable exports. There are no new files or export formats. Roll back by removing the provider registration and shell reader and stripping the optional preference before reverting the desktop validator. Missing or older layout data defaults to the sidebar off.

Task status measures work, backlog, and declared waits. It does not measure CPU, RAM, disk throughput, or network use. Existing operational metrics remain on the admin listener. A later resource widget requires a separate authorized measurements API with units, scope, sample age, and an unavailable state. Host load or queue depth alone cannot attribute a task's delay to a hardware bottleneck.

## Risks and trade-offs

- A per-provider read adds bounded periodic traffic even when idle. Snapshots permit reload and recovery without new event streams or Jobs endpoints. Add event hints only if measurements show the need.
- Files starts with a lease-backed active count and no denominator. This keeps the first provider small and gives Photos and Music a contract they can extend with verified facts.
- A module's normal status response can contain fields unsuitable for chrome. The shell validates and reads only the common summary, and each integration must preserve the owning API's permission checks before that summary is assembled.
