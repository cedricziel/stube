---
name: stube-module
description: Build a new Stube feature module (Files, Photos, Calendar, Contacts, Notes, …) or add a capability to an existing one, using only the public SDK. Use when a task adds or changes a module crate, its endpoints, MCP tools, jobs, events, permissions, search, sync protocol or export. Not for changing the core itself; use stube-core-extension for that.
---

# Build or extend a Stube module

A module is a Rust crate that implements `Module` from `stube-sdk` and reaches the core only through `ModuleCtx`. First-party modules get no more access than third-party ones, so if the SDK lacks something you need, stop and use the `stube-core-extension` skill instead of reaching into a core crate.

Module web UIs use the shared `@stube/sdk` and `@stube/ui` contracts. They must
not import another module's source; `make architecture` checks package and
source import boundaries across the web workspace.

The contract lives in the core-foundation change (`openspec/changes/core-foundation/`, or `openspec/specs/` once archived): `design.md` D1 to D18 for the types, and the "Module walkthroughs" appendix for worked examples of Files, Photos, Calendar, Contacts, Notes and Music. Read the walkthrough closest to your module first.

## Steps

1. **Propose before coding.** New behaviour starts as an OpenSpec change (the `openspec-propose` skill). `openspec/config.yaml` lists what each artifact must contain.
2. **Create the crate** at `server/crates/stube-<module>` with `[package.metadata.stube] kind = "module"`. Depend only on `stube-sdk` and crates declared `kind = "helper"`; `make check` fails otherwise. Never enable the `core-mint` feature. A module that must run a program over an untrusted file (an image or video decoder, a document text extractor) never does it in its own process: it starts it through the helper crate `stube-sandbox`, whose launcher confines the program (Landlock, seccomp, resource limits), and lists the program's Debian package in `deploy/image/runtime-packages.txt`. Declare the `scratch` capability for its working files, take new stages into the launcher's `STAGES`, and set `Request::quiet` when the program's own messages could quote a document (a text extractor): then only the stage, exit code and signal are logged. Files' `files.pdf-text` job is the example.
3. **Write the manifest.** Choose an id (lowercase, no reserved core ids), the contract range, and declare every capability the module uses (`db`, `blobs`, `search`, `activity`, `jobs`, `events`, `mcp`, `authz`, `records`, `record-comparisons`, …). An undeclared capability's `ModuleCtx` accessor returns an error.
4. **Own your data.** Tables live in the module's own schema (`m_<module>`), every tenant row carries `household_id` under row-level security, and migrations are forward-only and schema-only. Open transactions with `ctx.begin(&TxScope::from_principal(&principal))`; never build a scope from a raw household id.
   For runtime-defined collections, declare `Capability::Records` (contract 1.36) and call `ctx.records()?` with the verified principal. The host binds your namespace and transaction. Pass the gateway completion on mutations. Before returning a stored result call `open` and recheck the required role. Only owners can inspect `grants` or call `grant` with the current revision. Pass `None` to revoke. Hidden IDs return 404 and visible collections with insufficient rights return 403. Use `alter` with the current collection revision. Key cells by field ID and render fields in the returned order. Renames preserve IDs. See `FieldKind::accepts` for value bounds.
   For row writes, use `insert`, `patch` and `delete`. Pass the row revision for edits and deletion. An omitted patch key stays unchanged and `None` clears the cell. The host already publishes record events.
   Pass the same typed filter, sort field and direction on each `query` page. Use `next_cursor` unchanged. The default is 50 rows and the maximum is 100. Start over when schema or access changes invalidate a cursor.
   Call `export` with the verified principal on every download. Write `schema()` to schema.json and concatenate `next()` chunks into rows.jsonl until EOF. Drop the snapshot on cancellation. Keep consumer code on the public SDK and join schema.json and rows.jsonl by stable field ID.
   Without an `Exporter` of your own, the core writes the collections that the member owns into their account export, under `<module>/<collection>/`, and a fixed note into a household export (`export_owned` in `stube-db/src/records/export.rs`). An `Exporter` replaces this, collections included, and has no way to read them for an account. So give a module with Records none, or extend the core first.
   To let the host bind comparisons on your user-managed collections, declare `records` and `record-comparisons` (contract 1.52) in the manifest. Only a provider that declares both opts into host-owned comparison checks; records stays free of raw cells or row queries. The host resolves and validates the four global IDs in `ComparisonSource` (`comparison-source` in `records.wit`: `collection`, `row`, `stock`, `minimum`) under the collection lock and current grants, requiring a live row in a user-managed collection and two distinct decimal fields. With `record-comparisons` a module may submit a confirmed `ComparisonApproval` under the current authenticated request through `ctx.comparison_approvals()?.confirm(principal, &mut tx, approval)` (contract 1.57). The host owns confirmation, execution keys, scopes, callers, parents and approvals; `ComparisonApproval` Debug is redacted. Contract 1.64 adds `check`, `bind` and `disable` on the same service with the redacted `ComparisonCheck`; each runs in your household transaction, takes the collection lock first (call before locking your own rule), refuses by default, and `disable` also works after source access is lost. The host serves every module declaring `record-comparisons`, routes a source to the store of the module owning its collection, accepts only your `.record_matches()` subscriber and your rule, and requires the action and target to belong to the action's module with input naming only that target; check and confirm need read scope on the source and write scope on the action's module, while `disable` needs only a signed-in member. An action input must name objects by their full global IDs, call `check` before `bind`, and call `confirm` last. No raw cells are handed to the module for comparisons.
5. **Contribute, don't call.** Register everything through `contribute()`:

   | Need                          | Contribution                                                                   | Defined in                   |
   | ----------------------------- | ------------------------------------------------------------------------------ | ---------------------------- |
   | REST endpoints                | `RouteSpec` (with `RouteMeta`; extract `HouseholdPrincipal`)                   | api-gateway                  |
   | CalDAV, CardDAV, WebDAV       | `ProtocolSpec`, `WellKnownClaim`                                               | api-gateway, core-foundation |
   | MCP tools, resources, prompts | `ToolSpec`, `ResourceSpec`, `PromptSpec`                                       | mcp-host                     |
   | Object types and permissions  | `AuthzTypeDef`                                                                 | authorization                |
   | Host-dispatched actions       | `Box<dyn ActionHandler>` with `ActionDescriptor` (capability `actions`, contract 1.50) | household-workflows         |
   | Background work               | `JobKind`, `RecurringJob`                                                      | jobs-and-events              |
   | Emit or react to changes      | `EventType`, `EventSubscriber` (with `backfill: true` to see existing objects; a handler that must wait for older open transactions answers `ErrorCode::NOT_SETTLED`) | jobs-and-events              |
   | Search results                | `SearchSource`                                                                 | search-and-activity          |
   | Search-only hit summaries     | `SearchSource::summaries` (`SearchSummaries`; search only, no resolve)         | photos-online-search         |
   | A result's date and names in the reader's language | `ObjectSummary::with_line`: the parts of the English subtitle, from the same values (contract 1.61) | interface-language |
   | Something computed later for an unchanged object, such as a vector | `Search::refresh` (module contract 1.49): replaces the document at the same revision, so no client loads the object again | photo-intelligence D1 |
   | New words in indexed documents | `SearchSource::version`: raise it and the core rebuilds that type once per household, after what people change | search-source-versions       |
   | Search of objects without an access rule of their own | `SearchSource::audience` and `IndexDocument::audience` (see private collections below) | search-everywhere |
   | Links to your objects         | `ObjectResolver` (`with_by_others` when someone else added or changed it: the question before a deletion says so), `ClientSurface` | core-foundation              |
   | The same tags on your object and on what it is made from | `TagSubject` (contract 1.69), as Photos and Music do for the file. Without one your object has tags of its own, and every object that an `ObjectResolver` names can have them | object-tags D4 |
   | A further app with its own icon | `ClientSurface::app` with an `AppEntry` (contract 1.29): the same bundle and switch, `ctx.module.id` says which app to show | notes-app D1 |
   | Your name in another language | `ClientSurface::nav_entry` with `NavEntry::new(…).named("de", …)` (contract 1.35), also on an `AppEntry`; first-party modules give a German name | interface-language D6 |
   | A few of your own words in an answer, in the reader's language | `ctx.reader_language(&principal, &headers)` (contract 1.65): `Language::English`, `German` ("du") or `GermanFormal` ("Sie"). Ask once per request, answer with `language::VARY_BY_LANGUAGE`, and mark the value you replace instead of comparing its text. A tool gets English | interface-language |
   | Something in another member's own space | `ObjectSummary::with_shared_space(SharedSpace::new(owner, folders))` (contract 1.66). The host adds the owner's name for readers who may see it and words the title and the subtitle; never put a name there yourself | object-resolution |
   | Household launcher entries filtered by current access | `ClientSurface::dynamic_apps()` (contract 1.37) on the provider. Keep names and links out of the manifest. | household-apps |
   | Settings forms                | `SettingsSchema`                                                               | core-foundation              |
   | Instance-wide administration  | `RouteSpec` with `with_instance_admin()`, `InstanceSettingsSchema`             | files (D25)                  |
   | Portability                   | `Exporter`, `Importer`, `PurgeHook`, `SnapshotSource`                          | core-foundation              |
   | Your objects' bytes to others | `ContentSource` (one per object type of your module; never checks authz; override `presence` so others can catch up, and `open_for` to serve people, share links and jobs differently) | files (D15)                  |
   | Your objects' days to others | `DateSource` (contract 1.51, one per kind `<module>/<name>`, such as `contacts/birthday`). It runs as the caller and **checks access itself**; answer `None` to a caller without your scope. Read others' with `ctx.dates()` and the `dates` capability, after your own transaction ended | calendar-birthdays (2) |
   | Web UI on the desktop         | `WebBundle`, from `stube_web_embed::bundle!("web/dist")`                       | client-architecture          |
   | Server work shown in shell    | `BackgroundActivityProvider` (at most one per module)                          | shell-background-activity    |

To serve another module's bytes (audio, video), see Music’s `src/stream.rs`: check your own object's `view`, read through `ctx.content()` with the caller's scope on every request, and send the same `nosniff`, sandbox CSP, `same-origin` resource policy and `private, no-cache` headers as Files.

For read-only list and detail tools, see Music’s `src/mcp.rs` and `stube/tests/music_parity.rs`. Keep the module context on the started instance, begin with the tool call’s scope and use the same transaction-level reads as REST. Treat tag text as user-controlled. Compare both clients before and after the source file’s viewer grant is removed.

A route that accepts a secret in its body (a link password, a pairing code) sets `RouteMeta::counted_per_address()` (module contract 1.11), so that a caller cannot leave the per-address limit by attaching a valid token.

A module needs no `PurgeHook` when its household data lives only in Records and in its own `m_<id>` tables: the default purge deletes that household's rows from every table with a `household_id` column, referencing tables first. Contribute a `PurgeHook` (module contract 1.10, `db` capability) only for state outside those tables, such as scratch files; call `stube_sdk::default_purge(tx, ctx.module_id())` for the rest, write through the given transaction and make outside effects repeatable. The core deletes the module's settings and its Records collections either way, and blob references, tuples and search documents belong to the core's `dev.stube.core.module.purged` subscribers. When a household is deleted, the core removes its rows after 30 days from every table with a `household_id` column, also for a module that is off or no longer installed. So give every table with a household's data that column, and keep what a hook removes outside the tables repeatable.

For jobs, prefer a typed `JobKind::typed` payload and set the queue, lease and attempt limit to the work's needs. Household managers do not see a job unless its kind calls `household_visible()`; do that only for work a person starts as such, never for work that follows from saving an entry. `JobCtx` deliberately carries no `ModuleCtx`. A module whose job handler needs core services retains the context passed to `Module::worker_context_ready`; the host calls it for modules that own kinds on the worker's selected queues without calling `start` or `stop`. Fence writes against current row versions and make retries idempotent.

For dynamic apps, serve authenticated `GET /api/<module>/v1/apps` and its MCP list tool from the same authorized service. Return only readable entries with a global `stube:<module>:app:<uuid>` ID, text name and shared icon. Resolve the local UUID again on launch. Never accept a URL from a launcher entry. The declaration advertises support only. Static child apps do not inherit it and older clients ignore it.

To keep server work visible after its window closes, contribute one `BackgroundActivityProvider` (module contract 1.9). It names an id `<module>.<slug>`, a plain-text label, an icon from `icons::NAMES`, an `Audience`, the full path of a parameter-free `GET` `RouteSpec` that the web session may call and that requires no query, header or cookie parameter or body, and the read-only `ToolSpec` mirroring it. It may add a parameter-free `ClientSurface` route for details and a dictionary of phase labels. Both paths take unreserved URL characters only, with no `.` or `..` segment. The operation returns a `BackgroundActivitySnapshot` (version 1, at most 4 KiB) as `background_activity`, from the same service and authorization check as the tool. Filter to what the caller may inspect before counting, report only the phases, counts and wait reasons you have evidence for, and send `Cache-Control: no-store`. A bad provider does not stop the server: the registry leaves out an invalid one, a module's second one and any beyond 16 providers or 8 KiB, and the server logs a warning naming your module. Check that yours appears in `GET /api/v1/ui/manifest`.

To let the host dispatch an action, declare `actions` (contract 1.50, dispatch 1.56), contribute a `Box<dyn ActionHandler>` whose `ActionDescriptor` names `<module>.<name>` and is unique across the instance, and give valid JSON Schema 2020-12 object input with no external `$ref`. The host validates descriptors at startup; only a host-bound household Job with its host-stamped automation parent may call `JobCtx::dispatch_action()`, which takes no inputs and denies a missing dispatcher, household or parent. Dispatch passes an opaque `ActionCall` carrying the verified actor, the actor's household, execution key and input. A bound call supplies the host-prepared transaction once through `take_transaction()`: ordinary calls return `None` every time, clones cannot take a second transaction, and the transaction carries the verified principal and private automation parent. Modules never mint an `ActionCall`, attach a transaction, accept an actor ID from a caller or put private data in `ActionError` or logs. Check live access and commit the item, its search document and its receipt inside the supplied transaction; never fall back to a new transaction after it fails. Return a JSON result string. An action handler needs no Records access.

For user-visible history, declare `activity` and call `ctx.activity()?.record(&mut tx, activity)` in the same transaction as the object mutation. The core validates the ActivityStreams vocabulary, clamps `published` to transaction time and writes `dev.stube.core.activity.created` through its outbox. Object-deletion cleanup removes non-`Delete` history; retained `Delete` activities are tombstones, and the household retention job removes rows older than `[search] activity_retention_days` (default 365, minimum 30).

To tell a person something, declare `notify` (contract 1.24), contribute a `NotificationKind` named `<module>.<name>` with its category, and call `ctx.notify()?.send(&mut tx, notification)` in the transaction that makes it true. Write the title from a `Sentence` that the kind declares (contract 1.60), with its German in `in_language` or `counted_in` and the category in `category_in`; the core translates it on reading. When the English words change, keep the old sentence on the kind, and test per kind that the written title is one it can say. Title and body name no object and no person: put the object in `subject` and the person in `actor`. When the person looks at the object, call `mark_subject_read` in that transaction. The recipient reads it through `GET /api/v1/notifications` or `core_list_notifications`, only while they may view the subject and its module is on; the subject type needs an `ObjectResolver`. A recipient can dismiss a notice; its `dedup_key` still holds, so give one to anything an event or a retried job may send twice.

To read a public document from another server, declare `http_outbound` (contract 1.59) and call `ctx.http_outbound()?` with `check(url)` and `send(OutboundRequest::get(url, accept))`. `accept` takes any `impl Into<Cow<'static, str>>`, including an owned WIT string without a leak. `Reason::Invalid` covers malformed or hostless URLs, a private redirect destination is `Address`, and a malformed `Location` is `Redirect`; each hop is checked before it is sent, so earlier hops may already have run. `Hosts::Allow` stops startup until host patterns are enforced; the server registers the `Hosts::Any` provider, and tests that build their own host context provide one. The host enforces the scheme, port, address, redirect and size rules, and no `Debug` or `Display` of a request, response or `EgressError` prints the URL, `Accept`, body or host. A complete response within limits, including `4xx`/`5xx`, carries its ASCII answering `host`; an aborted, oversized or timed-out transfer gives no new host, so keep the earlier name. Keep the URL out of your own logs and errors too.

   A web UI lives in the crate's own `web/` directory: a Vite project using `@stube/sdk`, `@stube/vite-plugin` and optionally `@stube/ui`, built into `web/dist/` by `pnpm --filter <package> build` (`make web` only installs the workspace's dependencies). Add `stube-web-embed` (a `helper` crate) as a dependency and build-dependency, call `stube_web_embed::track("web/dist")` from `build.rs`, and add `stube_web_embed::bundle!("web/dist")` in `contribute()`. Without a build the macro yields an unbuilt bundle, so Rust-only work needs no Node; the release sets `STUBE_WEB_REQUIRED=1`, which makes a missing build a compile error. Until `stube-web` registers the `WebBundle` validator (client-architecture group 9), a `WebBundle` contribution aborts startup, so wait for it before contributing one. `WebBundle` is part of module contract 1.2.0 (`MODULE_CONTRACT_VERSION`).

   Choices that are instance-wide rather than per household — which households may use a mount, a global limit — are not settings rows: mark the routes `with_instance_admin()` (they serve `/api/v1/admin/<module>/…` to an `instance:admin` principal with no household, with step-up on unsafe methods and `Idempotency-Key` in a key space of its own) and keep the choice in your module's `InstanceSettingsSchema` document, read with `ctx.instance_settings().get()` (cached 5 s) and written with `put(&principal, &document)` for a full document or `patch(&principal, &merge_patch)` for an atomic member update. Where two admins may edit at once, or a server admin must be able to see later who did it, use `change` (contract 1.38) with the request's `IfMatch` and an `InstanceAuditEntry`, and answer with the version as `ETag`. A `null` member means the default, as for household settings, and what a household member may then do with the choice still needs your own authorization check.

   A module that offers a folder of the server's disks opens it first and asks `ctx.overlaps_server_folders(&folder)` off the async threads, for each use. `true` means refuse: the folder holds the server's own data, or nobody can tell (module contract 1.33).
6. **Store file content as blobs.** With `blobs` declared, `ctx.blobs()` gives a handle bound to your module (blob-storage design decision 1). Attach content to your own objects with `reference(tx, principal, hash, owner, grant, hint)` in the same transaction that writes the object, and detach it with `release`. The grant is `Claim` (the caller uploaded or checked it), `Via(object)` (the caller can `view` an object that already references it) or `Receipt` (your handle just `put` it). Check `view` on the owner before `read`. A denied grant is `NotFound`, exactly like an unknown hash. `BlobError::Unavailable` (contract 1.54) means that storage cannot be read now, not that the content is gone: pass it on as it is (503 with a sentence for people), and in a job try again. To read another module's object (e.g. a `files/file`), call `ctx.content().read(scope, object, range)` (also `blobs`): the core finds the owner's `ContentSource`, refuses objects of modules the household turned off (`not-found`) and authorizes the read: a principal scope needs `view` on the object (`not-found` otherwise), a job or event scope a household `EventSubscriber` of your module matching the object type's events (`forbidden` otherwise). If you keep data about another module's objects, you miss its events while a household has your module off. Use `stube_sdk::catch_up` (module contract 1.46), as Photos and Music do: implement `Follow`, add its table `file_catch_up` and contribute the `CatchUp`. It asks the owner with `ctx.content().presence`, once per household and after each time your module is turned on, and lets you delete only what is gone. Key derived data on `ContentRead.meta.etag`. Managed Files validators encode the file’s `content_version` and BLAKE3 prefix (Files D15). Workers prepare source contexts for the types their selected job owners declare in `content_reads`.
   A protocol route that reads an upload off the connection itself (`streaming()`, no request time limit) must end a silent or endless body: bound the stream and use `Blobs::upload_expiry` (contract 1.18) as the total, as Files' WebDAV `PUT` does.
   A download a share link's guest saves to disk (contract 1.30) is a `POST` route with `RouteMeta::link_download()`: the gateway takes the link token from a form body and answers every refusal with a page that says why, so return the plain problem. Reuse the `GET` handler's permission checks, as Files' `link_download` does, and add no other credential to it.
   A change that stores many small contents uses `Blobs::put_all` (contract 1.39), at most 50 and 16 MiB at a time, and refers to them in one transaction afterwards. Never loop over `put` for that: each one holds up the household's other writes.
   A transaction that attaches or releases more than one content, such as a save, calls `Blobs::lock` (contract 1.40) once with all of them, after its own rows and before the first `reference`, `keep`, `retain` or `release`. Otherwise two of them can end in a deadlock.
   A protocol that shows free space asks `Blobs::space` (contract 1.19) for the bytes used and still writable, as Files does for `quota-available-bytes`.
   A module that shows pictures of its files declares `thumbnails` and asks `ctx.thumbnails()?.request(scope, owner, hash, media_type)` (contract 1.20) after its own `view` check on `owner`; the answer is the preview, `Pending` or `Unavailable`. `request_sized(…, ThumbnailSize::Large)` (contract 1.34) asks for at most 2048 pixels instead of 512, for one picture on the whole screen; never for a list. A job or event handler that already made a preview hands it over with `ctx.thumbnails()?.offer(scope, grant, preview)` (contract 1.21), where `grant` is `ContentRead::grant` of the content it read. `owner` must be the module's own object referencing `hash`. Never key or share previews by content across objects: one file's preview must tell nothing about another's.
   For a private retained copy, `Blobs::retain` (contract 1.16) verifies the actor can view the source and the paying account holds both `own` and `view` there. It returns authoritative metadata in the write transaction. An ordinary `Via` reference lets the acting account renew a claim on those bytes. To keep what an object held before your actor displaced it, `Blobs::keep` (contract 1.25) charges the actor, who gets no claim on the bytes by paying.
   Files keeps earlier saves under `files/history`: every one of a Markdown note, one of any other Home file. Release them through `history::purge` on permanent deletion, and leave a space through `history::leave_space`. Never copy history or attach its bytes to the live file for listing.
   What a person writes about a file (supplier, date and amount) is a row beside it, in Files' `paperwork.rs`, and never in the file. For values that no log or error may hold, read the body field by field, because the errors of a derived reader quote what was sent, give the type a `Debug` that prints nothing, and leave the values out for `PrincipalKind::Link`.
7. **Never talk to another module directly.** React to its CloudEvents and refer to its objects by global id (`stube:<module>:<type>:<uuidv7>`).
8. **Use the delivery scope for event writes.** An event handler borrows its host-minted household scope from `DeliveryTx::household_scope()` and passes it to scoped authorization and blob operations; do not reconstruct it from event fields. Instance deliveries have no household scope. Keep `core-mint` disabled in module crates.
   To receive private Records comparison matches, opt an `EventSubscriber` in with `.record_matches()` (contract 1.55). It must declare `events` and `record-comparisons`, subscribe only to `dev.stube.records.record.updated`, use household scope and never backfill; startup refuses anything else. `DeliveryTx::record_matches()` returns host-minted read-only `RecordMatch` values (binding UUID, generation, global row ID and revision). Ordinary and instance deliveries return an empty slice; opting in grants no access to any binding. Pass a match from the current delivery back to Jobs with `ctx.jobs()?.enqueue_matched(&mut delivery, &matched, request)` (contract 1.57). It creates one Job per approved crossing. It refuses with `JobError::Forbidden`, leaving no Job, when the match is not from this delivery, was already used, has no approval, or its approval, membership or grant has ended. `Forbidden` is final for that match: skip it and handle the rest of the event, because failing the delivery repeats the refusal on every retry. Do not set `dedup_key`; matched jobs refuse it. The default implementation always refuses; modules never mint matches, choose execution authority or enqueue matched work through ordinary `enqueue`. The WIT handle is opaque.
9. **Check authorization on every path.** Each REST handler and MCP tool calls `ctx.authz()` before touching data, and both paths go through the same check. `ctx.authz()` is bound to your module: from a job or event delivery use `write_scoped(tx, scope, add, remove)` and `remove_object_scoped(tx, scope, object)`, which accept only your module's own object types and audit the change as `system` with client `module:<id>`; a request scope keeps using `write`/`remove_object` with the principal. A handler that decides for an account has no principal: ask `check_batch_as(tx, account, permission, objects)` (module contract 1.12) rather than `list_subjects` per object, or `check_removed_batch_as` for objects that are going away. A relation that guests must never gain from is declared with `AuthzTypeDef::members_only_relation` (contract 1.14): an account tuple on it grants nothing while the account is a guest. To tell that an audience is a set, not listed people, ask `has_subject(tx, object, subject)` with its relation (`core/household#edit`; contract 1.13). A blob your job stored attaches with `ctx.blobs().reference_scoped(tx, scope, hash, owner, receipt, hint)`, which takes only this handle's `PutReceipt`, records no account and charges the household. A role that must reach share links alone, never a person, group or household, is declared with `link_share_role` on a relation that accepts only `S::LINK` (contract 1.49). A type whose household shares a member may leave says `.leavable()` on its `AuthzTypeDef`; subscribe to `dev.stube.core.share.left` if anything derived depends on who can view.
   See Files `versions::list` for a shared REST and MCP read that rechecks live membership after the gateway and returns no history to share recipients.
10. **Page lists with cursors.** A list operation takes `PageRequest` and returns `Page<T>`. Seal the keyset of the last item returned with `ctx.cursors().seal(principal, op, query_fp, keyset)` and open an incoming cursor with `open` (a cursor from another caller, household, module, operation or filter, or a tampered one, is `400 validation`). Compute `query_fp` with `stube_sdk::query_fingerprint(&query)?` over the operation's filter parameters (`PageRequest` flattened in or left out, ordered collections only), so a cursor never opens under another filter.
11. **Sync collections with `/changes`.** A module declaring `db` gets `ctx.changes()`, bound to its own collections (`<module>/<type>:<uuid>` or `<module>/<name>`). In each write transaction, `record` what was created, updated or destroyed (several collections in sorted order). List responses carry `state(tx, principal, collection)`, taken before reading the rows. `GET …/changes?since=&max_changes=` checks `view` on the collection (404 otherwise) and returns `since(tx, principal, collection, state, max, &AuthzChangeFilter::new(ctx.authz()?))`, or the module's own `ChangeFilter` when its deletes keep tuples. Commit the transaction that took a state or delta, even on a read, and in writes do tuple writes and `state` before `record`, recording last. Record only ids of authz types the module declares. States are opaque: clients never compare them and resync on 410.
12. **Errors** are `Problem`s: core slugs, or `Problem::module("<module>", "<slug>", status, title)`, which renders as `urn:stube:problem:<module>:<slug>`.

The default server build registers CardDAV at `/dav/contacts/`. The public well-known redirect gives only that location. `/dav/contacts/household/` is the shared book and `/dav/contacts/private/` the caller’s own. Contacts accepts one explicitly selected vCard per resource. Keep the original bytes for export and validate the envelope before writing. Never enumerate a phone’s other accounts or log card contents.
Use GET /api/contacts/v1/cards and contacts_list_cards to list and search contacts from the `summary` column, without reading cards or photos. Write it with every card. GET /cards/{name} and contacts_get_card return one whole contact through `stube-vcard`, which reads fields from the stored lines. GET /cards/{name}/photo serves only a picture inside the card, typed by its first bytes, and never fetches a picture’s address. Every path finds its book through `Books` in `books.rs`: no `book` means the shared one, `all` in a list means each one of the caller, and a foreign, unknown or moved book or contact gets the same 404. A new surface goes into the comparison in `server/crates/stube/tests/contacts_private.rs`.
Expose /contacts/cards through ClientSurface and the same embedded module on web and in Hub. Clear names, numbers and search input when access ends.
Create via POST /cards or contacts_create_card, which need `book`, move with POST /cards/{name}/move or contacts_move_card (`always_confirm`), change with PATCH /cards/{name} or contacts_update_card, and delete with DELETE /cards/{name} or contacts_delete_card. PUT /cards/phone and contacts_update_phone are deprecated. Change a card only through `stube_vcard::Card::changed`, which keeps the bytes of every line that the change does not name; prove a new field in `change_keeps_every_other_line`. A photo is base64 in the same change, at most `MAX_PHOTO_BYTES`; above that it answers 413. Require the current revision, and approval for overwrites. Recheck access on replay. An answer that shows a contact, or tells whether one exists, needs `contacts:read` too (`Book::readable`).
People add address books with POST /books or contacts_create_book, and rename, delete (`always_confirm`) and restore them through `manage.rs`, on `collections::added`. Only the person who adds one sees it. A restored book goes back into search through the job `contacts.search`. A phone finds it at `/dav/contacts/<uuid>/`.
Import a file via POST /books/{id}/import or contacts_import_cards (`always_confirm`). A route that takes a large body uses `IdempotencyMode::None`, so that access is checked before the body is read, and makes repeats safe by content. Take a slot, read under a size and a time limit, and parse on a blocking thread (`import.rs`). `stube_vcard::cards` turns every card of a file into vCard 3.0 or says why not. GET /books/{id}/export streams the stored cards in parts (`save.rs`), and Hub saves the same file through the `contacts/book` resolver.

For blind submissions, declare a link-only relation implying `submit` and use
`ScopeLevel::Submit` on a bearer-only route. Check the link principal and the
exact destination in the service. Never grant view or edit to the link.

Discover, create and rename shared lists with GET and POST `/api/tasks/v1/lists` and PUT `/api/tasks/v1/lists/{id}` (`tasks_list_lists`, `tasks_create_list`, `tasks_rename_list`). Use the current revision for rename. Pass the local UUID as `list_id` when reading or adding either kind of task. Omission selects the original default even after rename.
The default Tasks feature exposes GET and POST `/api/tasks/v1/shopping` alongside `tasks_list_shopping` and `tasks_add_item`. Use `Shopping::open` before returning a stored reply. Run `cargo test -p stube --test shopping` for parity and demotion checks.
Declare corrections once in `stube-tasks/src/corrections.rs`, which pairs each REST route with its tool: rename an item with PUT `/api/tasks/v1/shopping/{id}` (`tasks_rename_item`), and set a chore's name, due date and assignee with PUT `/api/tasks/v1/chores/{id}` (`tasks_edit_chore`). Both need the current revision. Deleting an item or chore (`tasks_delete_item`, `tasks_delete_chore`) and clearing completed items (`tasks_clear_completed`) live in `deletions.rs`: rows are marked, not removed, `tasks_undo_delete` restores them for 30 days, and the daily per-household `tasks.purge-deleted` job removes them after that. Every new read of items, chores or lists filters `deleted_at IS NULL`. Only an empty named list can be deleted (`tasks_delete_list`); undoing one of its tasks brings the list back. `search.rs` documents list names, item labels and chore titles: a new write that changes a name, or deletes or restores a row, calls `search::sync` or `search::sync_deletion` in its transaction. Moving a task to another list (POST `/api/tasks/v1/shopping/{id}/move` and `/chores/{id}/move`, `tasks_move_item`, `tasks_move_chore`) is in `moves.rs`: the task gets a new ID, the old one leaves search in the same transaction, and an assistant asks the person before every move.
Mark or correct purchases with PUT `/api/tasks/v1/shopping/{id}/checked` or `tasks_set_checked`. Send the revision from the current list and refresh on conflict. Reuse the same idempotency key for an interrupted request.

Tasks uses the SDK default purge for its household tables. Export names and legacy keys in `tasks/lists.json`. A null list_id in a task file denotes that file’s original default. Shared shopping data goes only in owner-authorized household exports under `tasks/shopping.json`. Account exports must omit it, including for members who can edit the list. The host checks `view` before object resolution and the module queries only the supplied IDs under forced RLS.
Calendar exports each shared event as stored in `calendar/<id>.ics`, with a fixed note that private calendars are left out, and an account's private ones in `calendar/private/<id>.ics`. Contacts exports the shared book as `contacts/household.vcf` with the same kind of note, and an account’s private book as `contacts/private.vcf`.
Weekly chores use the same edit check. Resolve `tasks/chore` only after host authorization. List eligible accounts through household edit, hide former assignees and export `tasks/chores.json` only for the household.
Pair GET and POST `/api/tasks/v1/chores` with `tasks_list_chores` and `tasks_add_chore`. GET `/api/tasks/v1/chores/due?by=` (`tasks_list_due_chores`) reads what is due up to a day across every list the caller can see, with the list's ID and name. Supply the global account ID from the household member list and a YYYY-MM-DD date. Both writes use authorized transactional replay.
Use POST `/api/tasks/v1/chores/{id}/complete` or `tasks_complete_chore` with the displayed due date and explicit `take_over` flag. Refresh on conflict.

### Household Workflows

The optional Workflows module keeps owner-only rules in `m_workflows.rules` under forced household RLS and the default purge. `workflows/rule` grants `view` and `manage` to its `owner`; the resolver requires `workflows:read`, filters to the caller's account and rechecks ownership through `ctx.authz()`, using the same availability check and the fixed title `Workflow rule` when unavailable. `list_id` and the stored collection, row, stock and minimum field IDs are global IDs and no bearer token is stored. A rule starts off with generation 1, revision 1 and empty approved scopes; `binding_id` stays null and no binding, approval, run or effect is created. `GET`/`POST /api/workflows/v1/rules`, `GET`/`PUT`/`DELETE /rules/{id}`, `POST /rules/{id}/enable` and `POST /rules/{id}/disable` share one service with `workflows_list`, `workflows_create`, `workflows_get`, `workflows_update`, `workflows_enable`, `workflows_disable` and `workflows_delete`, using `workflows:read` and `workflows:write`; create validates the trimmed 1 to 200 character label and calls `ComparisonApprovals::check` before inserting and writing the owner tuple. Every change names the revision seen (REST `If-Match`, MCP `revision`), raises it by one, and answers a stale revision with 409 `urn:stube:problem:conflict`. Edit checks the new source and list first, locks the rule `FOR UPDATE`, refuses a rule that is on with 409, and starts a new generation only when the definition changes. Turning off reads the binding and generation without a lock, calls `ComparisonApprovals::disable` before locking the rule, rechecks revision, binding and generation in the same transaction, clears the binding and works after source access ended; an already off rule with the current revision is a no-op. Delete works after access ended and on a rule that is on, disables its binding, removes the rule, its cascading runs and its owner tuples, and answers REST 204. Create, edit, turn off and delete complete the gateway `Idempotency-Key` or MCP replay inside their transaction with only the rule ID, and edit and turn off replay by reading the rule again after a fresh authorization check, so a replay after access ended reveals no label or IDs; a delete replay by the same caller returns the original 204 without revealing anything to others, and a replay after deletion for an edit or turn off is 404. Reading, listing and exporting show only the caller's own rules (owner account plus `manage`); after view on the collection or the list ends, or either module is off or its type undeclared, they return only ID, revision, state and `available: false`, omitting label and every reference. Read the household's enabled set once before the transaction and use one `check_batch` per page in the read transaction, never `check`, which locks; rules without a source still check their list. Account export pages by half the batch limit, writes available definitions with the new source fields under `workflows/rules/` without binding, generation or approved scopes, and omits the label and references when unavailable; household export leaves private labels out with a fixed note. Purge removes the module's rules, runs, bindings, approvals and crossings; an account deletion removes that account's rules, runs, tuples and comparison bindings, while a member who leaves keeps the hidden rule for a rejoin without reviving its approval. The module contributes its web bundle and a `ClientSurface` with the launcher entry `Workflows` (`Abläufe` in German) and routes `/workflows` and `/workflows/new`, so the launcher offers it only while the household has Workflows on; its web UI lives in `server/crates/stube-workflows/web` and uses only the generated client for Workflows, Tables and Tasks. For G11 d10b9bd4b, hand off private matches transactionally through `workflows.pantry`. Enforce durable uniqueness independently of queue dedup, and treat the `workflows.purchase` run ID as opaque. The purchase job runs the approved Tasks action without an open transaction, records the safe outcome on the run (`succeeded`, `stopped`, `failed` or `cancelled`) fenced by the run's retry count so an answer from before a retry changes nothing, retries transient failures with the same host execution key within five attempts, and marks a run uncertain when it stops, fails or is cancelled after an earlier attempt may have committed the item, including an exhausted final attempt; opening a run keeps a stored uncertain mark or adds one when the run was running, and only success clears it. The remaining gap is an attempt stalled between its claim and `open_run`: it reads the newer retry count, and the worst result is a run shown as failed that can be retried again, never a second item. Schema-only migration 0005 records the rule's collection and list on each run at handoff, or neither for an old-style rule without a collection, and migration 0006 stores the Job ID returned by handoff, a non-negative retry count and a refused mark; rollbacks run newest first before 0004. `GET /rules/{id}/runs` and `GET /runs/{id}` share one read-only service with `workflows_list_runs` and `workflows_get_run` under `workflows:read`, requiring the owned rule's `manage`; another member's, another household's and a missing rule or run are the same 404. The run list is newest first (limit 1 to 100, default 50) with cursors bound to caller, operation and rule. Answers give the global run and rule IDs, `available`, status, a closed safe `reason` (`rule_changed`, `access_ended`, `temporary_failure`, `interrupted`, `not_accepted`, or null while waiting or succeeded), `uncertain` (true means the item may already be on the list; false on a succeeded run means it was added, on any other run it was not added), `can_retry` (true only when shown as failed for `temporary_failure` or `interrupted`, the run has a Job ID and its rule is on with the same generation; a retry can still be refused, for example when the Job is no longer kept; omitted when hidden) and RFC 3339 times. For a visible pending or running run with a Job ID, the read asks `Jobs::execution_states` once per page in the page transaction; if the Job ended it re-reads those runs once and, only if the retry count is unchanged and it is still pending or running, shows `failed` with reason `interrupted` (uncertain when it was running or has the stored mark, not for one that never started) without writing; a concurrent retry's newer count shows what the re-read says. A final refusal sets `refused`, so it stays `not_accepted` even while keeping its stored uncertain mark and cannot be retried. Availability is decided per run from its stored collection and list with one `check_batch` per page over the distinct pairs in the transaction that reads the page, after reading the enabled module set once; a run without stored IDs is hidden, and when access ends every run keeps only its ID, rule ID, `available: false` and the generic `stopped` status, omitting reason, uncertainty and times, while restored access shows them again. Reasons come only from stored status and uncertainty, never raw errors, host codes, row IDs, revisions, action inputs or keys. The account export writes each owned rule's runs as JSON under `workflows/runs/` by the same per-run hiding rule in bounded pages, checking each page so access that ends hides later pages; household export stays without them; runs stay through rule generations and go with a deleted rule. Turning a rule on through `POST /rules/{id}/enable` and `workflows_enable` names the revision reviewed and the four source IDs, list ID and label. It requires `workflows:write` and the host `tables:read` and `tasks:write` scopes; it reads the owned rule without a lock, checks owner, revision, off state and the stored definition, calls `ComparisonApprovals::check`, `bind` with a new binding UUID and the next generation, and `confirm` with only `tasks:write` approved, then locks the rule and writes it on with revision + 1 in the same transaction, so every refusal rolls back the binding and approval. A stale revision, a rule already on, a different definition or a rule without a stored source is 409 `urn:stube:problem:conflict` after the ownership check. The MCP tool uses `always_confirm` and says the rule adds an item to a list others in the household see; `call_target` builds the words from the parsed arguments only (the label through `clean_label`, no database read). A keyed replay stores only the rule ID, rebuilds the view after a fresh check, hides values once access ends and never turns the rule on again. `POST /runs/{id}/retry` and `workflows_retry_run` share one retry service under `workflows:write`: read the owned run and rule without locks, answering 404 for an unknown or hidden run and 403 when its stored source or list is unavailable; refuse 409 when the rule is off or another generation, or the run is not failed for a temporary reason or interrupted; call `Jobs::repeat_execution` (NotEnded and NotFound are 409, Forbidden is 403); lock the rule `FOR SHARE`, then the run `FOR UPDATE`, and recheck that eligibility without asking Job state again; then set the run to `pending`, `retries + 1` and `uncertain = stored OR was running`. The answer is the run view, and a keyed replay stores only the run ID and reads the run again after a fresh check. A retry keeps the Job ID and execution key, so an item already on the list is not added twice. If access to the source was removed and given back, the ended approval makes retry answer 403. Turning the rule off and on again starts a new generation; the run keeps the old one, has `can_retry` false and answers 409, and the rule works for later additions only. The `can_retry`, route 403 and tool texts say so in plain words without exposing Job, generation or execution terms.

### Household Tables

The optional Tables module uses Records for user-defined collections and declares `record-comparisons` beside `records` so the host can bind comparisons to its user-managed collections without exposing raw cells. Its one `ObjectResolver` for `tables/collection` names a visible table for callers with `tables:read` by title, with the `grid` icon and `/tables/table/{id}` link and no subtitle; rows and fields stay IDs, and missing, hidden, foreign, deleted or disabled tables resolve as not found. Keep the REST routes under `/api/tables/v1/tables` and their `tables_*` tools paired in `stube-tables/src/routes.rs`. Both dispatch to the same operation with the verified principal. For keyed writes pass the completion into Records. Before returning stored data, reopen the collection and verify ownership for schema and grant changes or editor or owner access for row changes. Owners list direct grants with GET `/api/tables/v1/tables/{id}/members` and `tables_list_members`, and share or revoke with PUT or DELETE `/api/tables/v1/tables/{id}/members/{account}` and `tables_share` or `tables_revoke` using the account's global `stube:core:account:<uuid>` ID and the current collection revision. Hidden tables return 404 for every member operation, visible non-owners return 403, and retries recheck live ownership. Row edits use the row revision. Omitted cell IDs stay unchanged and null clears a cell. Keep query filters, sort and continuation inputs identical across REST and MCP. Run `cargo test -p stube --test tables` for enablement, privacy and transport parity.

Tables owns only launcher metadata in `m_tables.apps`. The unique household and collection key prevents two publications of the same table. Use Records to determine access and keep the original collection and its grants intact when removing a publication. Advertise `ClientSurface::dynamic_apps()` and serve `/api/tables/v1/apps` with GET and POST, plus `/apps/{id}` with GET and DELETE, paired with `tables_list_apps`, `tables_publish_app`, `tables_get_app` and `tables_unpublish_app`. Both mutations replay a stored answer only while the caller still owns the table. Run `cargo test -p stube --test tables_apps --test tables_publications` for concurrent publication, tenant isolation, access changes and link removal.

Serve `GET /api/tables/v1/tables/{id}/export` through `streaming()` from one `Records::export` snapshot: `schema.json` then `rows.jsonl` written with `stube_zip_stream` (`write_stream` uses a ZIP64 local header and 64-bit descriptor for unknown lengths, so memory stays bounded and cancellation drops the snapshot). `schema.json` carries format version, table ID, title, revision and typed fields. `rows.jsonl` has one JSON row per line keyed by field ID with its row ID and revision. Pair the read-only `tables_read` tool with the route; it reopens the table and returns `{"uri":"stube:tables:collection:<uuid>"}`. Register the non-listable `collection` resource with MIME type `application/zip`; `Module::read_resource` takes a fresh snapshot, returns an `application/zip` blob, and caps it at 4 MiB with `413 payload-too-large` naming the REST route, because the MCP host holds and base64-encodes the blob in memory. Hidden, revoked and missing links all answer `-32602` with `data.type` `urn:stube:problem:not-found`. Run `cargo test -p stube --test tables` for archive parity, revocations and resource reads.

The Tables web bundle in `stube-tables/web` uses the generated client for JSON and `ctx.api.fetch` for the binary ZIP export. The module advertises `/tables/app/{id}` so launcher links reach the bundle. `Root.svelte` discovers tables at `/` and resolves authenticated app links through the app detail route, validates the global app ID and local table ID, and opens `/table/<local UUID>` in one shared grid fetch and generation check. Recheck the link on visibility, focus and resync; clear list, detail, rows and dialogs on denial or session end. Owner publication lookup stays unknown or failed until checked, validates provider IDs, reads details one at a time without stale replies overwriting newer results, and offers retry. `TableView.svelte` receives the authorized detail, owns owner actions and keeps readers read-only; it owns the owner publication states in its actions row beside Share: a visible quiet `Publish as app` Button, checking and retry states, or a `Remove app` Button whose accessible name carries the chosen app name and whose confirmation shows its full name, retaining the table and sharing. Publication changes fire the no-payload `stube:dynamic-apps-changed` window event for the authorized shell to refetch launcher entries, never a synthetic `visibilitychange`. The shared `@stube/ui` `Table` renders the typed grid with responsive priority columns; row detail uses typed controls, conditional `If-Match` writes and cursor paging. Run `pnpm exec vitest run --project tables` for the web behavior and `cargo test -p stube --test tables` for the server.

Prove the owner and editor round trip against one disposable server with `STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 STUBE_LIVE_TABLES=1 python3 scripts/live-server.py target/debug/stube -- pnpm exec vitest run --project module-host-page-e2e clients/packages/stube_module/web/e2e/tables-live.test.ts`. The web test drives the real web shell in Playwright and spawns `flutter test test/tables_live_test.dart` from `clients/apps/general` with `STUBE_TABLES_HUB_SIGNALS`. That Dart test mounts the native `TablesModule` with a `HubNativeContext`, not the full Hub app or a device. The combined run covers shared schema and rows across web, Hub, REST and MCP, editor and reader denials, and revocation. Retries, conflict recovery, scope denial and successful ZIP exports stay in `cargo test -p stube --test tables`, `pnpm exec vitest run --project tables`, and `flutter test test/tables_hub_test.dart`. Keep the user workflow in `docs/tables.md`.

Hub mounts Tables through `hubNativeModules` and `NativeModuleContext`. Resolve an authenticated `/app/<global app ID>` route through the Tables app detail endpoint into `/table/<local UUID>` in the original native grid; validate the global app ID and local table ID before loading the table, recheck the link on visibility and resume, and clear rows, drafts and dialogs on denial or removal while direct table links keep working. Keep readers read-only. Run `flutter test test/hub_published_link_test.dart` in `clients/apps/general`.

In Hub, the owner sees publication controls beside Share on the table header: `Publish as app` opens a name and built-in icon dialog, checking shows a spinner or retry, and `Remove app` names the chosen app in its accessible label and confirmation while keeping the table and sharing. Reuse idempotency keys across unanswered publish and removal, validate provider IDs without stale replies, keep readers read-only, and prove compact and wide layouts with English and German texts. Run `flutter test test/hub_household_apps_test.dart` in `clients/apps/general`.

## Tests a module change needs

The spec rules in `openspec/config.yaml` turn into tests: a denied-authorization variant for every read or write of user data, REST/MCP parity for each capability exposed both ways, the problem `type` and status for each error, and a retry with the same `Idempotency-Key` for each mutation. Write each test first and watch it fail.

When a `Replay` route commits a mutation with its response, extract
`Option<Extension<IdempotencyCompletion>>`. If present, call
`completion.complete(tx.conn(), &response)` before `tx.commit()`. The shared SDK policy
rejects invalid HTTP statuses and 5xx responses and stores only `Content-Type`,
`Location` and `ETag` for replay. The gateway omits the extension when the request has no
`Idempotency-Key`, so keep that path working too. Use
`IdempotencyMode::ReplayAuthorized` when replay disclosure depends on permission that
can change after the original request; accept the stored response extension, repeat the
same live authorization check, and return it only after that check succeeds. The gateway
adds the replay marker only when the handler returns the stored response.

## Before you report done

Run the focused local checks for what changed and the `verify` skill before opening the PR, then make every applicable required CI check pass. If the OpenAPI document changed, regenerate the Dart client.

### Private creation in Files

Files accepts `private_home_only: true` for fresh file and folder creates.
Check support with `GET /api/files/v1/nodes/{id}?private_home_only=true`
and require `Stube-Private-Home: true` before transferring private content.
The server must repeat the check in the create transaction. An empty
`Authz::write` batch takes the household revision lock before reading the
Home root and expanding `view` subjects. Keep the lock through commit.
A successful preflight alone cannot protect a write racing a share.

For a separate copy, `files_write` accepts `on_conflict: "rename"` and
returns the assigned name. Keep the same `idempotency_key` for retries.
Omitting the policy means `fail`. Keep `private_home_only` on `fail` and
exclude `replace` from both the tool schema and its input type.

### Requiring confirmation for each MCP call

The approval question names objects by their global IDs. When the arguments of a tool
name an object only by a module-local ID or a protocol name, implement
`Module::call_target` (contract 1.26): return its name, read with the caller's own
authorization, or the reference in the arguments when they may not read it. The question
shows it first, whatever IDs the other arguments hold. Use it too when the call changes
only a part of the object: say the part first and the name last, as Calendar does with
"Only 9 March 2027: Choir". The host shows the ID in the argument `id` beside the text.

Name every field a tool answers in its output schema and refuse undeclared arguments in its input schema. The host publishes the output schema open, so a field you add later breaks no connected client; removing or retyping one does. A test that calls the tool fails on a field the schema does not name.

Use `ToolSpecBuilder::always_confirm()` (module contract 1.22) when a person
must approve the exact arguments even after allowing unattended writes.
Stube refuses the call if the client cannot ask. Keep annotations and
exposure accurate. Supply each target as a separate required scalar global
ID so the prompt identifies every target even if names cannot be resolved.
Test a changed target with the previous answer and check that the host
asks again before dispatch. The service still checks live access.

When only some calls of a tool must always ask, such as those that reach other people, build
it with `ToolSpecBuilder::may_always_confirm("when it …")` and implement
`Module::call_confirmation` (contract 1.41). The consent page shows the words after "Stube
always asks", so keep them fixed. Answer `CallConfirmation::Always` for such a call and
`AsTool` for the rest: `Always` asks even for a tool that only adds data, and despite allowed
unattended writes. Read as the caller, change nothing, and answer `Always` when you cannot
tell, also for an object that the caller may not see, so the answer gives nothing away. Test
both answers, the unknown object, and an app that cannot ask.

Give every tool its German consent-page title with `ToolSpecBuilder::title_in("de", …)`, and a
`may_always_confirm` clause with `may_always_confirm_in("de", "wenn es …")` (contract 1.63).
Use words that fit "du" and "Sie". `tools/list` stays English. A bundled tool without them
fails `consent_words.rs`.

### Retrying MCP writes

Opt in with `ToolSpecBuilder::transactional_replay()` only when the mutation
can save its structured output in the same transaction. The host strips
`idempotency_key` and prefers `_meta["dev.stube/idempotencyKey"]`.
On `ToolReplay::Execute`, call `replay.complete(&mut tx, &value).await?`
before commit. On `ToolReplay::Stored(value)`, recheck current object access
and any privacy conditions before returning the result without writing.

For Files, keep the host parity fixture in `stube/tests/private_import.rs`.
It exercises `files_list`, `files_create_folder` and `files_write` through
the authenticated host. Test registries using production Files must provide
`Capability::Mcp`, register `ToolValidator` and supply the unit MCP service.

Guarded REST creation uses `ReplayAuthorized`. Complete the key on the
transaction creating the node. When file settlement needs a committed blob
reference, save the exact node and content version first. Recheck privacy
on the locked path before publishing metadata, including on retries.

For one shared collection and a private one for each member, use `stube_sdk::collections`
(module contract 1.27), as Calendar does. Never copy it: it decides who reads private data. Give
it your module, object type and table with `Collections::new`, and register its `authz_type` and
`contribute`. Its documentation names the columns that the table needs and the capabilities.
A module whose household part is many objects, as the lists of Tasks are, adds `private_only()`
(module contract 1.32) and gives a view of its private rows as the table.
A collection decides who reads its items, and items get
no tuples. `Collections::open` returns the ones the caller may use, and makes what is missing
for every member at once: one for the caller alone would tell the readers of the audit who
uses the module. Every query then names one of those collections. An unknown collection or
item and somebody else's get the same 404. Keep names and limits for each collection, not
for the household. A new item needs the collection from the caller, without a default.
Keep the token scope check separate and reauthorize before replay.
The core takes a leaver's `owner` tuple away and gives it back on return. `contribute`
notes `left_at` from the membership events, and its daily job deletes the collection with
`remove_object_scoped` after 30 days, which also drops the tuple that the core kept. An export
asks `private_of` for the collection of its account.
An `open` that will write calls `collections::hold_access` (module contract 1.53) after
`Collections::open` and before any other right is read, so that a change that waits is checked
against the access that applies when it is saved. A request that changes access itself first
calls `ctx.authz()?.write(tx, principal, &[], &[])`, and every other lock comes later.
Test with an owner, an admin, a guest, a former member and another household, as in
`stube/tests/calendar_private.rs`.
For collections that people add themselves, each with a name, use `collections::added::Added`
(module contract 1.42) beside it, as Calendar does. It makes, changes, deletes and restores
them, keeps the limit for each person and follows who leaves. The module refuses guests before
`create`, and passes columns of its own, such as a colour, as `Columns`. Check each name with
`added::valid_name` (module contract 1.44), which says why it refuses one; the words for a
person are the module's.
To keep deletions and who saw them, use `collections::added::Deletions` (module contract 1.68):
give it the event subscriber's name, the `Added`, and `DeletionTable { table, collection, time,
people }` entries. `seen_by` answers the audience of an added collection, owner included,
`None` for a private or household one, and `not-found` for an unknown or deleted collection.
`contribute` adds the subscriber that hides older rows from people whose access ended, was
given anew, or who left. When the module deletes rows from that table itself, such as in a
purge or a per-collection limit, select them with `FOR UPDATE SKIP LOCKED`: the subscriber
updates rows in no fixed order, so waiting could deadlock, and a skipped row goes next time.
To make the items of a collection searchable, name the collection types with
`SearchSource::audience` (module contract 1.28) and the collection of each document with
`IndexDocument::audience`. An item without one is a mistake and an error, so index the items
of the shared collection under its ID. Summaries are required: open the collection with the
caller's access and read the item again, since the core checks no single item. Raise the
revision when an item changes its collection. Call `Search::remove_audience` in the
transaction that deletes a collection, also when it can come back, and after
`restore_audience` index its items again. When one request can write thousands of items, mark
them and tell search from a job, as Calendar does after an import (`Store::search_later`).
GET /events and `calendar_list_events` list the shared calendar. Return global IDs only. Use the UUID segment for
the module's REST event path and the complete ID for MCP. `Store::delete` serves
REST, `calendar_delete_event` and conditional CalDAV `DELETE` with the current revision;
`Store::delete_without_condition` serves CalDAV `DELETE` without a condition. Both keep a
whole deleted event for 30 days through `kept.rs`; a CalDAV `PUT` without a condition replaces
through `Store::replace_over_current`, which keeps the version before, while deleting days
through `Store::put` keeps nothing, and a move uses `delete_moved`. `deletions.rs` lists and restores what was kept
over `/calendars/{id}/deletions` and the `calendar_list_deletions` and `calendar_restore_event`
tools; a kept event that cannot be read answers 409 `urn:stube:problem:calendar:unreadable`. `Store::scan` serves
`GET /occurrences`, `calendar_list_occurrences` and the CalDAV `time-range`, and works
off the request threads within one budget of time and bytes. Do the same for any other
answer that has to read untrusted files. `POST /events` and `calendar_create_event` write
a file from fields with `stube_ical::create`, which also writes the time zone. Take a
calendar from the caller through `Store::named`, which answers 404 for one that they
cannot use, also before a stored answer is replayed. `PATCH` and `calendar_update_event`
edit the stored text with `stube_ical::change`, line by line: never write an event again
from parsed values, or a phone loses what we do not know. `recurrence_id` names one day, and with
`and_following` that day and all later ones, which then become an event of their own.
A file import (`import.rs`) checks the collection, takes a slot, reads the body with a time
limit, parses off the request threads, then locks the collection and compares inside the
storing transaction. Matching by content makes a repeat safe, so the route uses
`IdempotencyMode::None`: with a key the gateway buffers the body before the handler's check.
A whole collection as one file (`save.rs`) is a streaming route that reads in steps with an
access check and a transaction each, and an `ObjectResolver` names it so that Hub can save it.
A move (`transfer.rs`) makes a new object in the other collection and deletes the old one
in one transaction, so no object changes its audience in place. Give a tool that changes
who sees something `always_confirm`, and let `call_target` say where it goes before the title.
A tool that saves a new object asks the same way (`target.rs`): the collection and its
audience first, since the arguments hold only an ID, and one text for every ID that the
caller cannot use. `call_target` is only read for tools that ask.

### Connecting a phone

A module never creates or reads app passwords. A module whose manifest lists `caldav` or `carddav` offers **Connect a phone** with `ctx.openModule("system:settings", "/app-passwords?connect=<module id>")`. Settings shows the address, username, steps and connected phones for that app. Hub answers the same call with its own page, and only for the module that asks. An older Hub rejects the call, so catch it and name the place in web Settings.

### Mac pairing observations

Files POST `/folders/{id}/sync-pairings/{pairing}/contact` has a documented
`ParityExemption` as a client observation. Only a user bearer can register,
check in or acknowledge local disconnect. Keep agents out of contact and
recheck live managed Home ownership, membership, view and edit before replay.
Accept only a UUIDv7 and fixed presets. Late registration must preserve the
original label and any stop. A 204 acknowledges receipt and grants no transfer.

GET `/folders/{id}/sync-pairings` returns the owner’s `items` for a live managed
Home folder. GET `/{pairing}` under it returns one row and also checks live edit
permission. A stopped pairing is still a 200: a client may transfer only while
`state` is `reported`, and must block on any other or unknown value and on any
error. Keep both reads `no-store`. Use local UUIDs for REST and global Files
IDs for `files_sync_pairings` (`id` and optional `pairing`). The tool always
returns `items` with global pairing IDs. A missing target is a 404. Treat
`received_at` as contact time and mark contacts stale at two minutes.

Only the signed-in owner can POST `/{pairing}/stop` under that collection.
Send an empty body and a quoted `Idempotency-Key`. Agents use
`files_stop_sync_pairing` with global `id` and `pairing` plus `idempotency_key`.
Require `always_confirm` and current Files write approval. Lock just the target
pairing and preserve its contact time. Return `state` as `stop_requested` until
the Mac reports `stopped`. Recheck membership, ownership, view, edit and the
pairing on replay. Refresh with GET for current state after a retry.

### Phone backup reports

Photos reads the caller's latest per-enrollment summaries through GET `/api/photos/v1/phone-backups` and `photos_list_phone_backups`. POST is a device observation restricted to a user session and the ledger's household. Keep it free of names, media identifiers and permission state. An agent can read counts but cannot attest to a scan or start one.

### Reading a Files original

Pass the global file ID to `files_read` with Files read access. Encode
`content` as UTF-8 or decode `content_base64` and compare the bytes with
the BLAKE3 hash from `files_list`. The 1 MiB limit applies before encoding.
Use `resources/read` with the same URI through 4 MiB. Larger downloads use the authorized REST content path in the 413 problem.
Leave encrypted bytes intact and keep the key on the member's device.

The original of an office document (DOCX, XLSX, PPTX, ODT, ODS, ODP) is a ZIP file. `files_read_text` and
GET `/files/{id}/text` give its headings, paragraphs, lists and tables; a sheet is a heading with
its name and a table. A
`{"waiting": true}` answer (`202` over REST) means another document is
being read. Ask again after `Retry-After`; an MCP client, which gets no
interval, waits a few seconds. Only `stube-document-text` parses such
files, in the sandbox launcher; extend it instead of parsing in the server.
The job `files.pdf-text` runs it too, so search finds a document by its words.
A new type goes into `TYPES` and `EXTENSIONS` of `document_text.rs`; raise
`OFFICE_VERSION` in `content_text.rs` when stored words must be read again.

### MCP resource reads

Register a `ResourceSpec` and implement `Module::read_resource` for the
same global object type. Module content currently requires an approved
read-only `<module>_read` tool. The host checks scope, enablement and
`view`. Use the same live read service as REST and return the requested
URI with exactly one of text or blob. The host marks both untrusted.

### Native Photos downloads

For album handoff, use photos_suggest_album (photos:write) with only the global album ID. A pending result waits for member review in Photos. Use getAlbumSuggestion (photos:read) on explicit review and again before opening. Compare the active server, household, account, album ID and expiry. Keep download addresses out of suggestions and request a ZIP only on a separate save action.

Use OwnerAlbumContentsClient.albumArchive for an authenticated Photos album ZIP. For Library selections use selectionArchive with 2–500 distinct accepted asset IDs. A smaller plan requires a fresh selection. Keep the download address inside the client. Cancel the transfer when the album or session changes. A null result means the server found nothing to download. Planned bytes are an estimate because access is checked again during streaming.

In Hub on iOS, pass the host SaveDialog through PhotosSendCopyService.archiveDialog to both the album browser and search results. The embedded Photos view handles confirmation and staging. Keep the web bridge out of native album saving.
