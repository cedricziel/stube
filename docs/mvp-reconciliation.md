# MVP cross-change reconciliation (binding)

This document settles the conflicts that an independent review found between the eight MVP spec changes. Its decisions are binding in the same way as `mvp-brief.md`. The review's full findings, with evidence, are in Part B. Where a decision below differs from the review's proposed resolution, the decision wins.

## Part A. Decisions

Findings that are not listed take the review's proposed resolution and owner unchanged.

- **F1, public share page.** Client-architecture owns it, as the review proposes. The link token stays in memory only.
- **F2, persons and faces.** Photo-intelligence owns the data, the API, the authorization type, the resolver, the events, the MCP tools and the search source for `photos/person`, faces and embeddings. Photos owns the people UI, the route `/photos/person/{id}`, the `person=` filter, the MWG export and the in-crate `PhotoIntelligence` hook, which is the only coupling between the two (photo-intelligence implements `preview_ready()` and drops `preview_ready` from event data). The REST prefix is `/persons`. The event set is `created|updated|merged|deleted`. Guests do not see persons (`view = household:edit`). The opt-out is `DELETE /faces` (REST only) in photo-intelligence. There is one status endpoint, `GET /api/v1/photos/status`, owned by Photos, with an `intelligence` section that photo-intelligence fills through the hook.
- **F3, writes from jobs and events.** Files owns a new core-amendment group: `Authz::write` and `Authz::remove_object` accept a job or event `TxScope`, but only for object types of the calling module, and the audit records `actor_type = 'system'`. `Blobs::reference` accepts `Grant::Receipt` in job and event scopes. `Grant::Source` is not added. Photos and Music cite this group with `Requires:` lines.
- **F4, ML worker.** Photo-intelligence owns the image and adopts the command names `serve`, `fetch-models` and `healthcheck`, and the endpoints `/healthz`, `/readyz` and `/v1/info` (keeping `/v1/models`). The bearer token stays. Distribution generates `ml_token`, mounts it, wires the URL, and adds the TrueNAS question "Photo intelligence: off / default / quality". CUDA is out of the MVP.
- **F5, webview handoff.** Client-architecture adds the handoff that the review proposes: the code lives at most 60 s, is single use and is stored hashed, and is exchanged for a new, linked `stube-web` token family, so refresh tokens are never shared between app and web session. The manifest gains the import map. Mobile implements every `ModuleContext` member, with `contractVersion` as a string. A host may answer "unsupported" only for `dnd.draggable` and `dnd.dropTarget`. Mobile adds a CSP meta tag equal to that of `index.html`.
- **F6, routes.** `ClientSurface.routes` are module-qualified. `ctx.route` and `navigate` are module-relative. `deep_link` is the route itself, and `web_url` is `<public_url>/app<deep_link>`.
- **F7, upload queue.** Uploads run in module scope, which survives closing the window because the bundle is imported once per page. They report progress through a new `ctx.progress(taskId, {label, done, total})`, which the shell renders in the tray. The `mini-player` slot stays exclusive to playback.
- **F8, F9.** Music handles `trashed` and `restored`. Files specifies folder event data, including `path`, `old_path` and `old_parent`.
- **F10.** Files adds `Content::read_for(scope, object, via)`, which checks `view` on the `via` object.
- **F11.** The invitation email follows notifications-and-outbound's version: 503 with `urn:stube:problem:mail:not-configured`. Client-architecture drops task 33.1 and amendment I6.
- **F12.** Client-architecture handles `/?open=` and `/?notifications=` and subscribes the shared event stream to `dev.stube.core.notification.*`.
- **F13.** BLAKE3 everywhere, and SHA-256 is dropped. Music reads every file's content through `ctx.content()` and stores only `file_id`.
- **F14.** As the review proposes. The mount id regex is `^[a-z0-9][a-z0-9-]{0,23}$` in both Files and distribution.
- **F19.** Mobile adopts bucket-ETag sync. Photos adds link sharing for a single asset: `viewer` with `core/link` on `photos/asset`, which strips location data in the same way as album links.
- **F21.** Content access requires an explicit manifest declaration, `content_reads: ["files/file"]`, which the household Apps admin shows.
- **F22.** Client-architecture adds an optional `autostart` to `BackgroundDecl`, so that a restored music queue shows the mini-player.
- **F25.** The first change to land takes contract version 1.1.0. Each design says "next minor" and each module requires the minor that contains what it needs.
- **F29.** "Open in app", the server QR code and household nav order are out of the MVP. Mobile drops them.
- **F36.** Mobile app signing and store release are a non-goal for the MVP. Builds come from CI artifacts.
- **Part C gaps.** Client-architecture adds a member-facing storage-usage indicator in Settings. Files contributes the notification kinds "mount unavailable" and "shared with you", and Photos contributes "album shared with you".
- **Requires lines.** Every change converts its informal dependency lines ("Also requires", "Needs", "Depends on") into checked `Requires:` lines, and `make spec-check` must pass.

## Part B. Review findings


Reviewed: brief `origin/docs/mvp-brief` (b038b89), core changes and `openspec/config.yaml` on `origin/main` (39b3d92), and the MVP branches `specs/client-architecture` (ccbc3b6, PR #26), `specs/mobile-apps` (f451884, #29), `specs/notifications-and-outbound` (47972a5, #21), `specs/files` (aad7ba2, #23), `specs/photos` (f105738, #24), `specs/photo-intelligence` (93885da, #19), `specs/music` (703d9d7, #25), `specs/distribution` (0c71cd4, #27).

Evidence paths are relative to `openspec/changes/` on the change's own branch (core changes: `origin/main`). Abbreviations: CA = client-architecture, N&O = notifications-and-outbound, PI = photo-intelligence.

Severity: **blocker** = an MVP must-have cannot work as specified, or two changes will implement incompatible versions of the same thing; **major** = an integration breaks or a cross-change need has no owner; **minor** = naming or documentation drift with an obvious fix.

---

## Part A. Findings

### Blockers

**1. [blocker] Nobody owns the public share page `/s/#<token>`; share links are dead on arrival.**

- Authorization produces link URLs `<public_url>/s/#<token>` (`authorization/design.md:304`, `authorization/specs/sharing/spec.md:147`).
- Files and Photos both assume CA renders it: `files/design.md:268` ("rendered by client-architecture's shell, which redeems the token and mounts the Files bundle in link mode"), `photos/design.md:494` (N5), `photos/design.md:453` (public shared album). Files' "Also requires" names a CA group "Public share page and mobile collapse" (`files/tasks.md:226`).
- CA serves only `/`, `/app/*`, `/assets/*`, `/ui/modules/*`, `/manifest.webmanifest`, `/sw.js`, `/bff/*` (`client-architecture/design.md:63-70`); it has no share route, no link-mode `ModuleContext`, and no task group for it (CA tasks 1–37). Worse, CA explicitly refuses link principals on the manifest and desktop (`client-architecture/specs/web-module-contract/spec.md:181-184`, `client-architecture/specs/web-desktop/spec.md:163-166`), so a module bundle cannot even be located by a link visitor.
- Brief must-have: "share links" (Files) and sharing (Photos).
- **Resolution (owner: client-architecture).** Add a requirement and task group "Public share page": `GET /s/` serves a chrome-less page (same CSP as `index.html`); it reads the fragment, calls `POST /api/v1/share-links/redeem` (password prompt, attempt-limit problem rendering), holds the 10-minute link token in memory only (never a cookie, never `localStorage`), fetches a link-scoped manifest entry for the owning module (new `GET /api/v1/ui/manifest?link` variant or a public `GET /ui/modules/{id}/entry` returning only the bundle metadata), and mounts it with a `ModuleContext` whose `session.kind = "link"`, `window.presentation = "fullscreen"`, `api.fetch` sends the bearer link token (no CSRF needed), `objects.open` restricted to the linked subtree, and no `dnd`/`background`/`openModule`. Files (`files/tasks.md:226`) and Photos (`photos/tasks.md:163`) then cite it with a `Requires:` line.

**2. [blocker] Photos and photo-intelligence both define persons, faces and embeddings, with different tables, endpoints, permissions, events and integration models.**

| aspect                     | photos                                                                                                                                                                                                         | photo-intelligence                                                                                                                                                                                                                       |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| tables                     | `persons`, `faces` (with `embedding real[]`), `person_account_state`, `person_crops`, `asset_embeddings` (`photos/design.md:400-418`)                                                                          | `ml_persons`, `ml_faces`, `ml_asset_embeddings`, `ml_face_rejections`, … (`photo-intelligence/design.md:187-263`), "Schema (`m_photos`, owned by this change)" (`:154`)                                                                  |
| `photos/person` authz type | `view = household:view` (guests see people), `edit = household:edit` (`photos/design.md:169-172`)                                                                                                              | `view = household:edit` ("not guest"), `delete = household:manage` (`photo-intelligence/design.md:333-337`); PI says photos "must not define its own `AuthzTypeDef`, `ObjectResolver`, `id_kind!` or events for `person`" (`:473`)       |
| REST                       | `/people`, `/people/{id}`, `PATCH /people/{id}`, `POST …/merge`, `GET /people/{id}/thumbnail`, `PUT /faces/{id}/person`, `GET /assets/{id}/faces`, `DELETE /faces`, `GET /status` (`photos/design.md:296-306`) | `/persons`, `/persons/{id}`, `…/merge`, `…/split`, `…/faces`, `PUT /faces/{id}/person`, `GET /assets/{id}/faces`, `/faces/{id}/thumbnail`, `/intelligence` (`photo-intelligence/design.md:346-359`) — two route sets, two colliding ones |
| events                     | `dev.stube.photos.person.created                                                                                                                                                                               | updated                                                                                                                                                                                                                                  | merged | deleted`, data `{revision, into?}` (`photos/design.md:327`) | `created | updated | deleted`, data `{revision, hidden}`/`{merged_into?}`, no `merged` (`photo-intelligence/design.md:393`) |
| resolver                   | photos D19 (`photos/design.md:430`)                                                                                                                                                                            | PI D12 (`photo-intelligence/design.md:342`)                                                                                                                                                                                              |
| search                     | "persons are not a search source" (`photos/design.md:271`)                                                                                                                                                     | `SearchSource` for `photos/person` (`photo-intelligence/design.md:320`)                                                                                                                                                                  |
| opt-out purge              | `DELETE /faces` → job `photos.faces-purge` (`photos/design.md:104,220`)                                                                                                                                        | reconcile job → `photos.faces-purge` on queue `default` (`photo-intelligence/design.md:398`)                                                                                                                                             |
| integration                | in-crate trait `PhotoIntelligence::preview_ready` + `PhotosStore` writing into photos' tables (`photos/design.md:232-262`)                                                                                     | subscribes to `dev.stube.photos.asset.*` and expects `data.preview_ready` (`photo-intelligence/design.md:470-472`, `:403-404`); photos' `asset.updated` carries `{revision, change}` only (`photos/design.md:325`)                       |

- Brief: photos owns "face UI surfaces"; PI owns "face detection + embedding + clustering + naming".
- **Resolution.** Owner of the data and API for persons, faces and embeddings: **photo-intelligence** (naming is in its brief row). Photos removes D7's `person` type, D12's tables and endpoints, `DELETE /faces`, the person resolver and person events, and keeps: the people UI, route `/photos/person/{id}`, the `person=` filter on `GET /assets` (backed by `ml_faces`), MWG export, and the `PhotoIntelligence` hook as the only coupling (it is the better integration point, so PI drops its dependency on `preview_ready` event data and implements `preview_ready()` instead). Both changes adopt one route prefix (`/persons`), one event set (include `merged`, or document `deleted{merged_into}`; pick one), one guest rule (recommend PI's: guests do not see biometric groupings), and one opt-out path (`DELETE /faces` REST-only in PI). Photos' `GET /status` and PI's `GET /intelligence` merge into one.

**3. [blocker] Module writes from job and event scopes (authz tuples, blob references) are needed by Files, Photos and Music and owned by no change.**

- `Authz::write` and `Authz::remove_object` take `actor: &Principal` (`authorization/design.md:36-37`); `TxScope` actors in jobs and deliveries are `Job`/`Event`, not principals (`core-foundation/design.md:150,159`).
- Callers that need it: Files' scan job writes `parent` tuples for external entries and its purge/detach jobs call `remove_object` (`files/design.md:300-320`, `:220`); Photos' ingestion subscriber writes `source`/`owner` tuples in the delivery transaction (`photos/design.md:80`) and deletes assets in it (`:85`); Music's subscriber writes `music/track#source@files/file` (`music/design.md:243`, amendment A3 `:588`).
- Blob side: Music needs `Grant::Source` for event scopes (A2, `music/design.md:587`); Photos needs `Grant::Receipt` from a job without a principal (N9, `photos/design.md:498`). Blob-storage defines only `Via` (principal-based) and `Receipt` (`blob-storage/design.md:60-61,334-335`).
- Music lists A2/A3 as "Also needs" (`music/tasks.md:37`), Photos as a need, Files not at all; no task group in any change implements them.
- **Resolution (owner: files, as the first module, in a new group next to its groups 1–2 that already amend the core; or a new core group in authorization/blob-storage).** Add: `Authz::write`/`remove_object` accept a `&TxScope` whose actor is `Job`/`Event`, restricted to tuples whose object type belongs to the calling module, audited with `actor_type = 'system'` and the module id; `Blobs::reference` accepts `Grant::Receipt` in job/event scopes (receipt provenance already binds module and household). Decide whether `Grant::Source` is needed at all (see 13: Music can read managed bytes through `ctx.content()` like Photos and drop its blob reference). Photos, Music and Files then carry `Requires:` lines to that group.

**4. [blocker] The `stube-ml` container is built by nobody, and the worker contract in distribution contradicts photo-intelligence.**

- Distribution: "the Dockerfile path, runtime … and lock-file format belong to photo-intelligence" (`distribution/design.md:77`); PI's tasks have no Dockerfile or image task (`photo-intelligence/tasks.md`, groups 1–23).
- Contract mismatches:

| item                | distribution                                                                                             | photo-intelligence                                                                                                                                                              |
| ------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| model fetch command | `stube-ml fetch-models` (`distribution/design.md:54`, `distribution/specs/container-images/spec.md:137`) | `stube-ml fetch [--models <profile                                                                                                                                              | keys>]` (`photo-intelligence/design.md:152`) |
| health              | `GET /healthz`, `/readyz`, `/v1/info` (`distribution/specs/container-images/spec.md:156`)                | `GET /v1/health/live`, `/v1/health/ready`, `/v1/models` (`photo-intelligence/design.md:70-72`)                                                                                  |
| healthcheck command | `healthcheck` (`distribution/design.md:540`)                                                             | none (`serve`, `fetch`, `bench`)                                                                                                                                                |
| auth                | `ml` and `stube` hold no ML credential (`distribution/design.md:49-55`)                                  | bearer token on every route; `ml_token` required when a model is enabled, ≥ 32 bytes, file mounted `0600` in both containers (`photo-intelligence/design.md:66,80,442`, `:490`) |
| model selection     | lock file in the image, fetch all                                                                        | profiles `default`/`quality`, TrueNAS question "off/default/quality" (`photo-intelligence/design.md:488`); distribution has no such question (`distribution/design.md:450-459`) |
| GPU                 | non-goal (`distribution/design.md:34`)                                                                   | optional CUDA variant (`photo-intelligence/design.md:488`)                                                                                                                      |

- With distribution as written, photos' `validate_config` refuses to start (no `ml_token`) or the worker is unauthenticated.
- **Resolution.** PI owns the image (add a task group "Container image": `server/crates/stube-ml/Dockerfile` or `deploy/image/ml.Dockerfile`, non-root, no weights) and adopts distribution's command names (`serve`, `fetch-models`, `healthcheck`) and paths (`/healthz`, `/readyz`, keep `/v1/models` and add `/v1/info` as an alias or rename). Distribution owns: generating `ml_token` at provisioning into `/keys/ml.token`, mounting it into `stube` (`STUBE_MODULES__PHOTOS__ML_TOKEN_FILE`) and `ml`, setting `STUBE_MODULES__PHOTOS__ML_URL=http://ml:8091`, the "Photo intelligence: off / default / quality" question mapped to `clip_model`/`face_model` and `fetch-models --models <profile>`, and PI's default limits. Fix distribution's `Requires: photo-intelligence group 1 ("`stube-ml` worker contract")` (see 17).

### Majors

**5. [major] Mobile webview authentication: the handoff endpoint is unowned, CA describes a different mechanism, and the bridge does not implement the contract CA expects.**

- Mobile needs a bearer → single-use code → `GET /auth/handoff?code&next` cookie handoff (amendment A3, `mobile-apps/design.md:283`; `:187`; spec `mobile-apps/specs/mobile-module-hosting/spec.md:30-35`). CA has no handoff (grep finds none) and instead asks the General app for "bearer-token `api.fetch`" (`client-architecture/design.md:555`), which would put a token in webview JavaScript, contradicting mobile's "JavaScript never sees a token" and CA's own "No credentials in module code" scenario (`client-architecture/specs/web-module-contract/spec.md:86-89`).
- Mobile wants the web session "bound to the token's refresh family (`sid`)". CA's BFF stores and rotates its own refresh token per session and documents that concurrent use of one refresh token makes identity revoke the family (`client-architecture/design.md:416`). If the handoff stores the app's refresh token, the app and the BFF race and identity revokes the family, signing the user out of both.
- The bridge implements only `navigate`, `onRouteChange`, `setTitle`, `setBadge`, `open`, `theme` and answers drag and drop with "unsupported" (`mobile-apps/design.md:165-177,189`). CA expects full 1.0.0 with `presentation = "fullscreen"`, "Send to…", a mini-player host (`client-architecture/design.md:555`). Missing `session`, `events`, `objects`, `background`, `toast`, `openModule`, `signal`, `route`, `intent` break Files (`events`, `objects.open`) and Music (`events`, `background`) bundles in the General app. `NativeModuleContext.contractVersion` is an `int` (`mobile-apps/design.md:169`) where CA's is the string `"1.0.0"`.
- The host page needs the import map (N-CA1, `mobile-apps/design.md:188`), but CA's manifest carries only `runtime.svelte`, not the import map (`client-architecture/design.md:198-245`).
- **Resolution (owner: client-architecture).** Add "Webview session handoff" to browser-sessions: `POST /bff/handoff` (bearer, `stube-app` client only, scope `core:read`) mints a code (≤ 60 s, single use, hashed at rest, bound to account, household and the caller's `sid`); `GET /bff/handoff?code&return_to` performs a token exchange through `WebTokenService` to a new `stube-web` family linked to the parent `sid` (so revoking the app family cascades, but refresh tokens are never shared), sets `__Host-stube_web`, and redirects only to validated same-origin paths. Add `import_map` (or `/assets/rt/importmap.json`) to the manifest. State in the web-module-contract spec which members a host may answer "unsupported" (only `dnd.draggable`/`dropTarget`; `dnd.offer` must work). Mobile then implements the full member list with a string `contractVersion` and cites CA groups 10, 13–15, 17.

**6. [major] Three incompatible route and deep-link conventions.**

- CA: routes are module-relative (`/folder/<id>`), manifest example `"routes": ["/folder/{id}", "/file/{id}"]`, deep link = `basePath + route` (`client-architecture/design.md:151,211`); amendment C3 checks `deep_link = /<module>/<route>` against the surface (`:533`); web URL `<public_url>/app<deep_link>`.
- Core-foundation's example is module-qualified (`/calendar/event/{id}`, `core-foundation/design.md:473`), and Files, Photos and Music all declare module-qualified routes (`/files/folder/{id}`, `files/design.md:370`; `/photos/asset/{id}`, `photos/design.md:431`; `/music/album/{id}`, `music/design.md:495`). Under C3 these become `/files/files/folder/…` or fail the C3 test helper.
- Files' resolver sets `web_url` to `<public_url>/#/files/…` (`files/design.md:369`), a hash route CA does not have.
- Mobile treats `<public_url><route>` (no `/app`) as canonical (`mobile-apps/design.md:197`) and navigates with module-qualified paths (`mobile-apps/specs/mobile-module-hosting/spec.md:53`).
- **Resolution (owner: client-architecture, with core-foundation C3).** Pick module-qualified `ClientSurface.routes` (matches core-foundation and all three modules); `ctx.route.path`/`navigate` stay module-relative with the prefix stripped; `deep_link` = the route itself; `web_url` = `<public_url>/app<deep_link>`. Fix CA D3/D6 and C3; Files fixes `web_url`; mobile maps `/app/<route>` URLs.

**7. [major] Files' upload queue as a background surface would stop the music player.**

- Files: "the queue is a background surface that keeps running when the window closes and shows progress in the shell's notification tray" (`files/design.md:412`).
- CA: the only slot is `mini-player`; "One surface occupies the slot; a start from another module replaces the current surface" (`client-architecture/design.md:332`); the validator refuses other slots (`:190`). CA has no progress API for the tray.
- Brief decision 4 and must-have: "music keeps playing while browsing files".
- **Resolution (owner: client-architecture).** Either add a second slot kind `task` (several allowed, rendered as tray entries with `setProgress`, not in the mini-player host), or specify that uploads run in module scope (CA already imports a bundle once per page) and report via a new `ctx.progress(taskId, {label, done, total})` shown in the tray. Files then states which one it uses.

**8. [major] Music ignores Files' trash events, and trashed files stay visible to Music.**

- Files emits `trashed`/`restored`, never `created` on restore (`files/design.md:236`) and keeps the `parent` tuple on trash, so `files/file#view` stays true (`files/design.md:217`).
- Music subscribes to `created|updated|moved|deleted`, assumes `deleted` on trash and `created` on restore (`music/design.md:249`, N1 `:572`), and derives track visibility from `source->view` (`music/design.md:317`). Trashed tracks stay listed and streamable; restored ones are never re-added.
- Files says so in its own cross-change needs: "treat `trashed` and `deleted` as removal and `restored` as (re)appearance" (`files/design.md:467`).
- **Resolution (owner: music).** Handle `trashed` like Photos does (hide, keep row; `trashed_at` column excluded from every listing, Subsonic and search) and `restored` as reappearance; drop N1's trash wording.

**9. [major] Folder renames and moves are invisible to Photos and Music.**

- Files: "an ancestor's rename or move emits no per-file event" and subtree-sync re-indexes search only (`files/design.md:249,251`); folder event data is not specified (only file data, `files/specs/files-sync/spec.md:87`).
- Photos stores `folder_path` and rewrites it on `folder.moved {old_path, path}` (`photos/design.md:84,490`); Music stores `folder_path` for folder-based album grouping and expects `folder.moved {old_path, new_path}` (`music/design.md:251`, N1 `:572`). The two even disagree on the key name.
- **Resolution (owner: files).** Specify folder event data: `{id, space, parent, name, path, old_path (moved), old_parent (moved)}` and add a scenario; Photos and Music key on that. Alternatively publish per-file `moved` from subtree-sync; either way, state it in files-sync.

**10. [major] Shared-album viewers and link visitors cannot download originals or play videos.**

- Files' content service authorizes a `Principal` actor with `Authz::check(view)` on the `files/file` (`files/design.md:344`).
- Photos serves `GET /assets/{id}/original` and `/motion` (video playback) to anyone with asset `view`, including album viewers who have no access to the source file and link principals with `link_allow_download` (`photos/design.md:288-289`, `:166-175`). Photos coded against a different contract where "the caller authorizes its own principal" (`photos/design.md:52`). Under Files' rule, these requests get 403.
- **Resolution (owner: files, D15).** Add `Content::read_for(scope, object, via: &GlobalId)`: allowed when the calling module declares a content subscription for the type, `via` is an object of the calling module, the principal has `view` on `via`, and `via` holds a relation to `object` (`photos/asset#source`). Photos uses it for originals and motion; audit it.

**11. [major] Invitation-by-email amendment is claimed by two changes with incompatible outcomes.**

- CA I6 and task 33.1: without mail, 409 `conflict` "mail is not configured" (`client-architecture/design.md:545`, `client-architecture/tasks.md:239`).
- N&O identity amendment (2) and task 14.2: 503 `urn:stube:problem:mail:not-configured`, response gains `email: "queued"` (`notifications-and-outbound/design.md:472`, `:460`; `notifications-and-outbound/tasks.md:106`).
- **Resolution (owner: notifications-and-outbound).** Keep N&O's version (problem type in the `mail` namespace, 503, `email: "queued"`). CA deletes task 33.1 and amendment I6, keeps 33.2 (the form field), and adds `Requires: notifications-and-outbound group 14 ("Identity: \`AccountContacts\` and invitation email")`.

**12. [major] Notification links and the tray's live updates do not match between N&O and CA.**

- N&O: `open_url` is `<public_url>/?open=<global id>` or `/?notifications=<id>` and the shell must handle both (`notifications-and-outbound/design.md:260,480`); push payload `url` is that path (`:298`).
- CA's service worker "opens only same-origin paths under `/app/`" (`client-architecture/design.md:328`); CA has no `?open=` or `?notifications=` handling. Push clicks and email links do nothing.
- CA expects a `StateChange` collection for notifications (`client-architecture/design.md:326`, D25 `:554`); N&O publishes CloudEvent types `dev.stube.core.notification.*` and defines no collection (`notifications-and-outbound/design.md:272-277`). CA's single `EventSource("/api/v1/events")` opens without `types=` (`client-architecture/design.md:320`).
- **Resolution (owner: client-architecture).** Handle `/?open=` (resolve via `POST /api/v1/objects/resolve`, open the window) and `/?notifications=` (open tray), allow those two root paths in the service worker, and subscribe the shared stream with `types=dev.stube.core.notification.*` in addition to state entries. (Alternatively N&O emits `/app/system/notifications?open=…`; one side must change, CA is cheaper.)

**13. [major] Content hashes and object-content contract disagree across Files, Photos, Music and mobile.**

- Mobile hashes BLAKE3 only (`mobile-apps/design.md:125`); Photos' dedupe lookup takes SHA-256 and wants the app to send it (`photos/design.md:286,459,497`), and expects `sha256?` in Files' event data (N2, `:489`) which Files does not emit (`files/design.md:240-244`). Photos would compute SHA-256 by a full read (`photos/design.md:459`).
- Music expects external content as `{kind: "external", mount, rel_path, mtime}` and reads by `{mount, rel_path}` (`music/design.md:88,572-573`); Files exposes neither `rel_path` nor `mtime` and reads only by global ID through `ctx.content()` (`files/design.md:248,326-338`). Photos' expected `ContentError`/`version` shape (`photos/design.md:48-56`) differs from Files' `Problem`/`etag` (`files/design.md:330-336`).
- Music references managed blobs itself (needs A2, finding 3), Photos reads all bytes through `ctx.content()`; Files' event note still suggests `Grant::Via` in event scopes (`files/design.md:248`), which Photos correctly says cannot work (`photos/design.md:41`).
- **Resolution.** Photos (owner) keys `/assets/lookup` and `content_sha256` on BLAKE3 from the event's `blake3` (external files: computed on full read), dropping SHA-256. Music (owner) reads both managed and external content through `ctx.content().read(file_gid)` and stores only `file_id`, removing `SourceRef::External` and amendment A2. Files (owner) deletes the `Grant::Via` sentence and adds `ContentRead.meta.etag` as the version Photos keys on.

**14. [major] External mounts cannot be enabled for any household on TrueNAS, and no admin UI exists.**

- Files: `households` is set only in config (`files/design.md:290`); there is no runtime instance-admin API (grep finds no `instance:admin` route in Files).
- Distribution maps only `{id, host_path}` (`distribution/specs/truenas-app/spec.md:169`) and specifies "no household can use the mount until an instance admin allows it (files module), and the mount appears in the instance admin's configuration view" (`:193-196`); neither exists.
- CA's Admin app has no mounts section (`client-architecture/design.md:489-499`). Mount ids: Files `[a-z0-9][a-z0-9-]{0,31}` (`files/design.md:296`) vs distribution `^[a-z0-9]{1,24}$`.
- Brief decision 3: "an instance admin configures mounts (… which households may use it)".
- **Resolution (owner: files).** Add `GET /api/v1/admin/files/mounts` and `PUT /api/v1/admin/files/mounts/{id}/households` (`instance:admin`, REST-only, stored in `m_files`, union with config); CA adds an "External storage" section to the instance Admin app; distribution maps an optional `households` list (JSON env). Files narrows the id regex to distribution's, or distribution documents the subset.

**15. [major] OpenSubsonic authentication depends on two core amendments that no change implements.**

- Music needs `AuthMethods::Delegated` + `ProtocolAuth` (api-gateway A1) and `AppPasswordVerifier::verify_key` (identity A4) (`music/design.md:586,589`); its group 21 only "Also needs" them (`music/tasks.md:142`).
- Brief decision 8 makes OpenSubsonic a must-have.
- **Resolution (owner: music).** Add a group before 21 ("Delegated protocol authentication") implementing A1 and A4 in `stube-gateway`/`stube-identity` with tests, as Files does for its SDK additions.

**16. [major] Server image contents and photo datasets have no owner.**

- Photos needs `vips` (libheif, libde265, libavif, libwebp, libjpeg-turbo, optional libraw), `ffmpeg`/`ffprobe`, the GeoNames extract and the Natural Earth basemap fetched at install with pinned SHA-256 (N6, `photos/design.md:495`; `photos/tasks.md:49,64`). Music needs pinned `ffmpeg` (N10).
- Distribution only offers a mechanism: owners add lines to `deploy/image/runtime-packages.txt` (`distribution/design.md:543-544`, `distribution/specs/container-images/spec.md:39`), and has no dataset step. No Photos or Music task edits `runtime-packages.txt` (grep finds none).
- The `scratch` provider Photos needs is built by Music groups 1–2 (`music/tasks.md:5-17`), while Photos names distribution and calls it "unowned" (`photos/design.md:495`).
- **Resolution.** Photos and Music each add a task writing their `runtime-packages.txt` lines (with the image-build test). Distribution adds a one-shot `photos-data` fetch (or extends `ml-models`) for GeoNames and Natural Earth with pinned hashes into `/data/photos-geo`, mapped to `[modules.photos.geocoding] dataset`. Photos cites `Requires: music group 1 ("Scratch contract in stube-sdk")` and `group 2 ("Scratch provider in stube")`, or the scratch groups move to a core change.

**17. [major] Distribution's `Requires:` lines cite group numbers and titles that do not exist.**
`make spec-check` fails on these:

| line                        | cited                                                                | actual                                                                                          |
| --------------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `distribution/tasks.md:69`  | client-architecture group 1 ("Web build entry point")                | group 1 is "Web workspace and toolchain"                                                        |
| `distribution/tasks.md:77`  | photo-intelligence group 1 ("`stube-ml` worker contract")            | group 1 is "Model catalog and wire types (`stube-ml-proto`)"; serve is group 2, fetch group 3   |
| `distribution/tasks.md:90`  | files group 1 ("External storage mounts")                            | group 1 is "SDK: object content contract"; mounts are groups 24–27                              |
| `distribution/tasks.md:119` | files group 2 ("Resumable upload and download")                      | group 2 is "Core: object content service"; uploads/downloads are groups 8–9                     |
| `distribution/tasks.md:119` | photo-intelligence group 5 ("Semantic search job")                   | group 5 is "Face detection and face embeddings (`stube-ml`)"; semantic work is groups 4, 10, 12 |
| `distribution/tasks.md:148` | api-gateway group 17 ("Client generation, \`stube_core\` switch, …") | actual title has no backticks around `stube_core`                                               |

All other `Requires:` lines in the eight MVP changes (148 lines) match existing groups and titles. However, every MVP change except CA and N&O expresses its MVP dependencies in unchecked forms: "Also requires" (`files/tasks.md:210,218,226`), "Needs (MVP)" (photos), "Needs (photos)" (PI), "Also needs (MVP)" (music), "Depends on (cross-change)" (mobile). Now that all tasks.md files exist, these should become checked `Requires:` lines. Files' planned CA titles map to: "Module UI contract and TypeScript SDK" → CA 4 + 17; "Module bundle serving and manifest endpoint" → CA 9 + 10 (+ 7); "Window manager, dock and notifications tray" → CA 19, 20, 35; "Public share page and mobile collapse" → no group (finding 1) + CA 26.

- **Resolution (owner: each change).** Distribution fixes the six lines; the others convert their informal lines.

**18. [major] PI's search-and-activity amendments are unowned, so unified search can fail when the ML worker is down.**

- PI needs hybrid search to degrade to lexical on embedder error/timeout with `semantic: false`, and stale space cleanup (`photo-intelligence/design.md:477-481`); today search-and-activity defines `semantic-unavailable` as 400 for a missing embedder only (`search-and-activity/design.md:367`). No PI task implements the amendment (grep `photo-intelligence/tasks.md`).
- The CA launcher and Search app call `GET /api/v1/search` in default (hybrid) mode (`client-architecture/design.md:315`); a down worker would surface as an error across Files and Music results too.
- **Resolution (owner: photo-intelligence).** Add a group amending search-and-activity (degrade, flag, stale-space job) with `Requires: search-and-activity group 7 ("Semantic search and fusion")`.

**19. [major] Mobile Photos app assumptions Photos does not meet.**

- `/changes` sync for `photos/asset` and `photos/album` (N-P1, N-P3, `mobile-apps/design.md:299,301`): Photos refuses `/changes` collections and offers bucket ETags instead (`photos/design.md:201,460`). Mobile's sync engine (`mobile-apps/design.md:92-95`) is built around `/changes`.
- Sharing a single photo or video as a link (N-P4; `mobile-apps/specs/photos-app/spec.md:101`): `photos/asset` has "no share roles: share via albums or Files" (`photos/design.md:157`).
- **Resolution.** Mobile-apps (owner) adopts bucket-ETag sync for the timeline and albums, and shares a single item by creating a one-item album link or a Files link on the source file (`source.file`); its spec changes accordingly. If a single-asset link is wanted, Photos adds `viewer` with `core/link` to `photos/asset`.

**20. [major] The Admin app is missing instance surfaces that other changes depend on.**

- Distribution: Admin app shows the master-key-backup banner, status panel and `rollback_window_ends_at` from `GET /api/v1/admin/system` and sends `POST …/key-backup-acknowledgement` (`distribution/design.md:539`, `:274-316`). The key acknowledgement is the only key-backup nudge besides logs (`distribution/design.md:521-523`).
- N&O: admin mail status and test button (`GET /api/v1/admin/mail`, `POST /api/v1/admin/mail/test`, `notifications-and-outbound/design.md:403-404,480`).
- CA's Admin (instance) lists accounts, households, identity providers and clients only (`client-architecture/design.md:496-498`); no task covers system status or mail.
- **Resolution (owner: client-architecture).** Add "System" (status, key banner, acknowledgement with step-up) and "Mail" (status, test) sections to instance Admin and a task group with `Requires:` on distribution group 10 ("Admin system endpoints") and N&O group 13 ("`stube-mail`: admin REST").

**21. [major] (security/privacy) Any module subscribing to Files events can read every file in the household.**

- Files' content service allows `Job`/`Event` actors when the calling module merely declares an `EventSubscriber` matching `dev.stube.files.file.*` (`files/design.md:344`). That includes members' private home spaces. Photos asked for an explicit, admin-visible `reads_content: true` flag (`photos/design.md:52,58,70`).
- With third-party modules on the public SDK (config.yaml "SDK only"), an innocuous-looking event subscription becomes full read access.
- **Resolution (owner: files).** Make content access an explicit manifest declaration (`content_reads: ["files/file"]`), shown in the household Apps admin (CA) and required in addition to the subscriber; Photos' `reads_content` flag is the same idea.

### Minors

**22. [minor] `ModuleContext` member names drift.** Photos uses `ctx.open(globalId)`, top-level `setTitle`/`setBadge`/`windowId` (`photos/design.md:443,446`); CA defines `ctx.objects.open`, `ctx.window.setTitle`, `ctx.window.id` (`client-architecture/design.md:99-125`). Owner: photos (rename in D21). Music's mini-player is "registered when the shell loads" (`music/design.md:499`), but CA only starts a background via `ctx.background.start` from a window (`client-architecture/design.md:332`), so a restored queue cannot show the mini-player until a Music window opens. Owner: CA (optional `autostart` in `BackgroundDecl`) or music (state the limit).

**23. [minor] Token pipeline output path.** Mobile expects `clients/packages/stube_ui/lib/src/tokens/tokens.g.dart` (`mobile-apps/design.md:311`, `mobile-apps/tasks.md:15`); CA generates `clients/packages/stube_tokens/lib/src/tokens.g.dart` (`client-architecture/design.md:464`). Owner: mobile-apps (depend on `stube_tokens`).

**24. [minor] Web build entry and release flag.** Distribution calls `make web-build` (`distribution/design.md:69,539`); CA provides `make web` (`client-architecture/tasks.md:8`) and asks distribution to set `STUBE_WEB_REQUIRED=1` (`client-architecture/design.md:559`), which distribution never sets, so a broken web stage ships a binary with `built: false` bundles. Owner: distribution (use `make web`, set the flag).

**25. [minor] Module contract minor bumps collide.** Files sets `MODULE_CONTRACT_VERSION` 1.1.0 and modules range `^1.1` (`files/design.md:340`, `:463`); Music's scratch (`music/tasks.md:10`), CA's `WebBundle` (`client-architecture/design.md:524`) and N&O (`notifications-and-outbound/design.md:471`) each claim "a minor bump". Owner: whichever lands first takes 1.1.0; state in each design that the bump is "next minor" and modules require the minor that contains their need.

**26. [minor] Problem namespace `ml-worker` reservation is unowned** (`photo-intelligence/design.md:495`). Owner: photo-intelligence (add to its core-foundation amendment task, like CA's `web` and N&O's `egress|mail|notify`).

**27. [minor] Operator options missing from TrueNAS.** N&O asks for `[notify.web_push] enabled/contact`, `[http_outbound] extra_ca_file`, `private_allow` (`notifications-and-outbound/design.md:482`); distribution maps only `smtp.*` (`distribution/design.md:452-459`), and `private_allow` is TOML-only (`notifications-and-outbound/design.md:448`). Owner: distribution (questions for web push; document `stube.toml` mount for `private_allow`).

**28. [minor] Map under the shell CSP.** MapLibre GL creates its worker from a `blob:` URL by default; CA's CSP has `worker-src 'self'` (`client-architecture/design.md:79-80`), and its CSS must load inside the window's shadow root. Owner: photos (use the CSP build with a same-origin worker URL; add a test).

**29. [minor] Remaining mobile asks to CA unmet.** "Open in app" (N-CA3), server URL QR in Settings (N-CA4), household nav order (N-CA5; CA sorts by name, `client-architecture/design.md:239`). Owner: client-architecture (or mobile drops them from MVP).

**30. [minor] Files event lacks `owner`; Photos writes an `owner` tuple the asset type does not declare** (`photos/design.md:80` vs D7 `:151-158`; Files data `files/design.md:240-244`). Owner: photos (drop the tuple; use `owner_account_id` from the space root if needed).

**31. [minor] Backup folder layout.** Mobile uploads into `Photos/<device>/<yyyy>/<mm>/` (`mobile-apps/design.md:128`); brief decision 2 and Files say `Photos/<device name>/` (`files/design.md:468`). Allowed by the brief's wording, but state it in Files' and Photos' scenarios. Owner: mobile-apps.

**32. [minor] Files cannot list content hashes or mark backup roots.** Mobile N-F2 (folder listing with BLAKE3) and N-F3 (device marker) are not in Files' listing (`files/specs/files-tree/spec.md:106`); N-F1's "return existing when name and content match" is not a conflict mode (`files/design.md:129`: `fail|rename|replace`). Owner: files (add `blake3` to file items, and either a `skip_if_same` mode or document the `fail` + `existing` path).

**33. [minor] Export paths.** Music's M3U8 needs `files/<path>` (`music/design.md:577`); Files exports `files/<space dir>/<path>` (`files/design.md:398`). Owner: music (prefix the space dir).

**34. [minor] Household hard-delete of module rows is unowned** (Files `files/design.md:471`, Photos `photos/design.md:439`). Owner: core-foundation amendment, carried by files group 17 ("Export and purge").

**35. [minor] Photos drop targets for `files/file` images** (CA ask, `client-architecture/design.md:557`) are not in Photos (album add accepts `photos/asset` only, `photos/design.md:448`). Owner: photos (accept `files/file`, map via `GET /assets/by-file/{id}`).

**36. [minor] Mobile app release has no pipeline owner.** Distribution's release pipeline covers images and the TrueNAS app only; mobile-apps has "Store readiness" (group 24) but no signing/release workflow. Owner: mobile-apps (state it as a non-goal or add a group).

---

## Part B. Cross-change needs ledger

Status: MET / PARTIAL / UNMET; "→ n" points to the finding above.

### client-architecture D25 (`client-architecture/design.md:552-559`)

| from         | need                                                                                          | status                                               |
| ------------ | --------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| N&O          | notifications list/read/unread count                                                          | MET (`notifications-and-outbound/design.md:266-268`) |
| N&O          | `StateChange` collection for notifications                                                    | UNMET → 12                                           |
| N&O          | push subscription endpoints, VAPID key in discovery, preferences endpoint                     | MET (`:292-293,397-402`)                             |
| N&O          | `mail` provider for invitation email (I6)                                                     | MET, but I6 duplicated → 11                          |
| mobile-apps  | bridge implements full `ModuleContext` 1.0.0, bearer `api.fetch`                              | PARTIAL / contradictory → 5                          |
| files        | `WebBundle`, drag sources/targets, `open_with */*`, `share_targets`, upload UI, C3 deep links | PARTIAL (deep links → 6)                             |
| photos       | `WebBundle`, `files/file` drop targets, own tile routes                                       | PARTIAL → 35 (tiles MET via `/map/basemap`)          |
| music        | background `player` in `mini-player`, Media Session, Settings app passwords                   | MET                                                  |
| distribution | `make web` + `STUBE_WEB_REQUIRED=1`, pinned Node/pnpm                                         | PARTIAL → 24                                         |

### mobile-apps Amends and needs (`mobile-apps/design.md:277-319`)

| item                                                      | provider        | status                                                                                                                 |
| --------------------------------------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------- |
| A1 redirect URIs                                          | identity (core) | UNMET (no task in any change; only a `Requires` annotation, `mobile-apps/tasks.md:39`); owner: mobile-apps adds a task |
| A2 app-link files                                         | core-foundation | UNMET (optional); owner: mobile-apps                                                                                   |
| A3 / N-CA2 handoff, CSRF header                           | CA              | UNMET (CSRF header MET, `client-architecture/design.md:420`) → 5                                                       |
| N-F1 create from claim, ensure path, conflict policy      | files           | PARTIAL → 32                                                                                                           |
| N-F2 listing with BLAKE3                                  | files           | UNMET → 32                                                                                                             |
| N-F3 backup-root marker, home root                        | files           | PARTIAL (home space via `space: "home"`; no marker) → 32                                                               |
| N-F4 private home, `file.created`                         | files           | MET                                                                                                                    |
| N-P1 timeline + `/changes`                                | photos          | PARTIAL → 19                                                                                                           |
| N-P2 renditions, original Range                           | photos          | MET (`photos/design.md:287-289`)                                                                                       |
| N-P3 albums + `/changes`                                  | photos          | PARTIAL → 19                                                                                                           |
| N-P4 asset/album share link                               | photos          | PARTIAL (albums via authorization) → 19                                                                                |
| N-P5 detail, backing file id, Live Photo pairing          | photos          | MET                                                                                                                    |
| N-P6 processing delay                                     | photos          | PARTIAL (`GET /status` counts, no delay figure)                                                                        |
| N-CA1 manifest, import map, ctx version, optional members | CA              | PARTIAL → 5                                                                                                            |
| N-CA3 Open in app, N-CA4 QR, N-CA5 nav order              | CA              | UNMET → 29                                                                                                             |
| N-CA6 shared items                                        | CA              | PARTIAL (`intent: {kind: "share", files}`, `client-architecture/design.md:117,344`)                                    |
| N-CA7 Dart tokens                                         | CA              | PARTIAL (path) → 23                                                                                                    |
| N-D1 trusted HTTPS                                        | distribution    | PARTIAL (documented reverse proxy, `distribution/design.md:519`)                                                       |

### notifications-and-outbound needs (`notifications-and-outbound/design.md:476-483`)

| item                                                               | status                                                                       |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------- |
| CA tray, SSE subscription, mark read, badge                        | MET (`client-architecture/design.md:326`)                                    |
| CA service worker push + click                                     | PARTIAL (`/app/` only) → 12                                                  |
| CA `?open=` / `?notifications=` handling                           | UNMET → 12                                                                   |
| CA preferences screen, invitation email field                      | MET                                                                          |
| CA admin mail status and test                                      | UNMET → 20                                                                   |
| distribution `[mail]` options                                      | MET (`distribution/design.md:455`)                                           |
| distribution `[notify.web_push]`, `extra_ca_file`, `private_allow` | UNMET → 27                                                                   |
| distribution egress, CA certificates                               | PARTIAL (egress via `frontend` network; CA certs not stated)                 |
| N&O amendments (core-foundation, identity, authorization)          | owned by N&O tasks 3, 8, 14 — MET, except identity invitation duplicate → 11 |

### files Amends and needs (`files/design.md:454-473`)

| item                                                                                  | status                                                                    |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `ContentSource`/`Content` SDK and core service (amends core-foundation, blob-storage) | owned by files groups 1–2 — MET (shape drift → 13)                        |
| photos/music handle `trashed`/`restored`, `subjectversion`, external reads            | Photos MET; Music UNMET → 8, 13                                           |
| mobile ensure-path + `on_conflict: rename` + scopes                                   | MET (mobile uses it)                                                      |
| CA title/badge setters, open by MIME                                                  | MET                                                                       |
| CA background surface for upload queue, tray progress                                 | UNMET → 7                                                                 |
| CA `StateChange` subscription                                                         | MET (`ctx.events.subscribe`)                                              |
| CA `/s/#<token>` link mode                                                            | UNMET → 1                                                                 |
| CA resumable upload client in TS SDK                                                  | UNMET (Files falls back to its own; acceptable)                           |
| CA bundle source location and embedding                                               | MET (D1, D5)                                                              |
| distribution read-only mount mapping, inotify docs                                    | PARTIAL (mapping MET; `households` missing → 14; inotify docs not stated) |
| core: household hard-delete rows, job permission re-check, membership owner           | UNMET → 34                                                                |
| core-foundation: config visibility for overlap check                                  | UNMET (distribution's render check covers TrueNAS only)                   |

### photos needs (`photos/design.md:486-498`)

| #                                                | status                                                                                         |
| ------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| N1 object content + `reads_content` flag         | PARTIAL (service MET in files D15; flag implicit → 21; error shape → 13; principal reads → 10) |
| N2 file/folder events, snapshot                  | PARTIAL (no `owner`, `sha256`; folder data unspecified → 9, 13, 30)                            |
| N3 `files/file` `view` and `edit`                | MET (`files/design.md:153-158`)                                                                |
| N4 `ModuleContext`, step-up, embedding           | MET (naming → 22)                                                                              |
| N5 public share surface                          | UNMET → 1                                                                                      |
| N6 image libs, ffmpeg, GeoNames/basemap, scratch | UNMET (scratch is Music's) → 16                                                                |
| N7 `PhotoIntelligence` implementation            | CONTRADICTED → 2                                                                               |
| N8 mobile SHA-256, folder, lookup                | UNMET (mobile uses BLAKE3, no lookup) → 13                                                     |
| N9 job blob grant                                | UNMET → 3                                                                                      |

### photo-intelligence needs (`photo-intelligence/design.md:466-496`)

| item                                                             | status                                                                  |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------- |
| photos 1 crate and capabilities                                  | MET                                                                     |
| photos 2 asset table with preview fields                         | PARTIAL (preview via `PhotosStore::preview`; no `preview_ready` column) |
| photos 3 asset events with `preview_ready`                       | UNMET (photos uses hook) → 2                                            |
| photos 4 `photos/person` owned by PI                             | CONTRADICTED → 2                                                        |
| photos 5 `face_recognition` setting                              | MET (`photos/design.md:220`)                                            |
| photos 6 search source space, doc builder, resubmit, mode/facets | PARTIAL (photos builds from its own `asset_embeddings`) → 2             |
| photos 7 `person=` filter                                        | MET (on photos' `faces` table) → 2                                      |
| photos 8 MWG regions in export                                   | MET (`photos/design.md:129`)                                            |
| photos 9 purge covers `ml_*`                                     | MET (no `PurgeHook`, `photos/design.md:438`)                            |
| search-and-activity 1–3                                          | UNMET → 18                                                              |
| distribution 1–5                                                 | UNMET → 4                                                               |
| core-foundation `ml-worker` namespace                            | UNMET → 26                                                              |

### music needs and amendments (`music/design.md:568-590`)

| item                                                    | status                                                             |
| ------------------------------------------------------- | ------------------------------------------------------------------ |
| N1 file events shape, trash as `deleted`, folder events | CONTRADICTED → 8, 9, 13                                            |
| N2 external reads by `{mount, rel_path}`                | PARTIAL (by global id) → 13                                        |
| N3 / A2 event-scope blob grant                          | UNMET → 3                                                          |
| N4 / A3 event-scope authz writes                        | UNMET → 3                                                          |
| N5 `files/file#view`                                    | MET                                                                |
| N6 exporter path                                        | PARTIAL → 33                                                       |
| N7 / A1 Delegated auth, A4 `verify_key`                 | UNMET → 15                                                         |
| N8 module contract incl. background surfaces            | MET (autostart → 22)                                               |
| N9 General app background audio, or a statement         | MET (foreground-only statement, `mobile-apps/design.md:329`)       |
| N10 pinned ffmpeg, scratch volume                       | PARTIAL (scratch at `/data/scratch` MET; ffmpeg line unowned) → 16 |
| N11 Settings renders schema, Subsonic hint              | PARTIAL (schema MET; hint via discovery `protocols`)               |
| D16 scratch provider (core)                             | owned by music groups 1–2 — MET                                    |

### distribution needs (`distribution/design.md:533-561`)

| item                                                                      | status                                                               |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| CA single web build, Node-only stage                                      | PARTIAL (name) → 24                                                  |
| CA Admin key banner, status, rollback window                              | UNMET → 20                                                           |
| PI `stube-ml` image contract                                              | UNMET → 4                                                            |
| N&O mail via `STUBE_*`, `_FILE` password                                  | MET (`notifications-and-outbound/design.md:428,448`)                     |
| files mounts by env, deny by default, smoke sequence                      | PARTIAL (households list required; id regex) → 14                    |
| photos runtime packages                                                   | UNMET → 16                                                           |
| music ffmpeg line, `/data/scratch`                                        | PARTIAL → 16                                                         |
| core asks (`plan()`, subcommands, setup token, admin routes, blob layout) | stated as distribution's own amendments; outside this review's scope |

---

## Part C. Gaps for the MVP as a whole

- **Share links end to end** (blocker, 1): creation exists (authorization; Files and Photos share dialogs), the visitor page does not.
- **Invitations end to end:** Admin form (CA 31, 33.2) → identity invitation → optional email (N&O 14) → identity `/invite` page. Works once finding 11 is resolved; no change specifies an invitation email for a person who has no account yet beyond identity's existing join page, which is acceptable.
- **Quota surfaced in UI:** Admin sets quotas (CA `client-architecture/specs/system-apps/spec.md:94-117`), Files upload queue shows `insufficient-storage` (`files/specs/files-web-ui/spec.md:75`), mobile backup pauses (`mobile-apps/specs/photo-backup/spec.md:105-112`). Covered. Not covered: a member-facing "storage used" indicator outside Admin (Files sidebar or Settings → "My data"); recommend CA adds `GET /storage/usage` to Settings.
- **Global search wiring:** launcher and Search app on `GET /api/v1/search` (CA D9, D21); sources from Files, Photos (assets, albums), Music (tracks, albums, artists, playlists); person source disputed (2). Results open through resolver `deep_link`, broken until 6 is fixed; ML-down degradation needs 18.
- **MCP for photos and music:** both specify tool sets with parity (`photos/design.md:310-316`, `music/design.md:431-450`); PI adds person tools that collide with photos' (2).
- **Upgrade path:** distribution specifies upgrades, guard and rollback. Missing: how an installed mobile app learns of a web-contract major bump (mobile shows "needs a newer app", `mobile-apps/design.md:191`, fine) and how model changes trigger reprocessing after an upgrade (PI D9 covers it). No gap beyond 4.
- **External storage admin flow** (14).
- **Instance admin overview:** CA lists households with storage (B1) but not system health, key backup, mail (20) or mounts (14).
- **Notifications from modules:** N&O says Files, Photos and Music "may" contribute `NotificationKind`s; none does (e.g. "external mount unavailable", "shared album with you", "backup paused"). Recommend Files contributes mount-state and share-received kinds so the tray has content in the MVP.

## Part D. Security and privacy across changes

- **Webview handoff (5).** Requirements for CA's endpoint: code ≤ 60 s, single use, stored hashed; `next`/`return_to` validated with the same rules as `/bff/login` (`client-architecture/design.md:385`); never share the app's refresh token with the BFF (separate family via token exchange, linked `sid`); restrict to the `stube-app` client and to `core:read` + module scopes the app holds. Mobile's host page is loaded with `loadHtmlString`/`loadDataWithBaseURL` at the server origin (`mobile-apps/design.md:188`), so it runs with the origin's cookie but without the server's CSP; mobile should add a CSP `<meta>` equal to `index.html`'s and a test that CA's CSRF rule (`Sec-Fetch-Site`/`Origin`, `client-architecture/design.md:420`) accepts requests from that page on both platforms.
- **Share links across modules (1, 10).** Link tokens must stay in memory on the share page; Files links are view-only (`files/design.md:267`); Photos strips location and names for links (`photos/design.md:174`). Finding 10's `read_for(via)` must check the link principal's `view` on the Photos object, not on the file.
- **ML worker exposure (4).** Distribution puts `ml` on an internal network with no token while PI requires one; adopt PI's token (defence in depth against any other container on `backend`) and keep `ml` without egress. Query texts are not logged (`photo-intelligence/design.md:318`).
- **Implicit full-household content read (21).**
- **Biometric visibility (2).** Photos lets guests see persons; PI does not. Pick PI's rule; face data stays out of activities (`photos/design.md:337`) and event data (`photo-intelligence/design.md:393`).
- **Push previews.** N&O defaults `push_preview: true` (`notifications-and-outbound/design.md:318`); payloads are RFC 8291-encrypted, so push services see only metadata. Acceptable; Settings should show the toggle (CA "Notifications" section).

## Part C. Verification pass decisions

A second review checked the edits. Its decisions below are binding, and its findings (V-numbered) follow.

- **Intelligence hook.** Photos defines the `PhotoIntelligence` trait. Photo-intelligence implements Photos' definition exactly: signatures, `migrations`, `asset_deleted`, `imported_regions`, `named_regions` and `person_assets`. It deletes face data through `asset_deleted`, not through its own event subscriber.
- **Faces stay hidden from guests and link visitors.** Photo-intelligence's asset-faces and face-thumbnail endpoints require `view` on `photos/person` (`household:edit`), in addition to `view` on the asset. Asset search documents built by Photos carry no person names or ids. People are found only through photo-intelligence's person search source.
- **Renames.** Photos and Music handle folder renames (`dev.stube.files.folder.updated` with a changed name or path) and file renames, not only moves.
- **Geo data.** Distribution's one-shot fetch (group 12) is the only download step. Photos adopts its folder layout and file names, adds the config mapping, and drops any download step of its own.
- **Share notifications.** The core already notifies on every share, so Files drops "shared with you" and Photos drops "album shared with you". Files keeps "mount unavailable". This also removes the conflict over email settings between categories.
- **Routes.** Client-architecture's route validator accepts `/<module id>` itself as well as `/<module id>/…`.
- **Upload progress in the General app.** The mobile bridge implements `ctx.progress` and shows the progress in the app.
- **Naming.** The ML token path is `/keys/ml/token` (distribution's). The Photos status path is the one Photos' design defines, and other changes cite that path exactly.
- Every other V-finding takes the fix it proposes.

## Part D. Verification findings

## MVP reconciliation verification

Checked against `origin/docs/mvp-brief:docs/mvp-reconciliation.md` (Part A decisions, Part B F1–F36).
Branch heads: client-architecture 57ac65b, mobile-apps cab5b01, notifications-and-outbound 8f589fe, files bcba37d, photos d9c5985, photo-intelligence fdd754a, music 8d3b895, distribution 9b49aa6.
Paths are relative to `openspec/changes/` on the owning change's branch.

`scripts/check-requires.py`, run on a tree with all eight changes merged over origin/main, passes: no unresolved `Requires:` and no `TODO-REQUIRES:` lines are left.

### Confirmed consistent

- F1 share page (CA group 38; Files and Photos cite it). F3 writes from job and event scopes (files group 34; Photos and Music cite it; `Grant::Source` dropped). F5 handoff (CA D28 and group 39 match mobile D9 and group 24). F6 module-qualified routes, `deep_link` and `web_url` (CA, Files, Photos, Music, mobile). F7 `ctx.progress` (CA side). F8 Music handles `trashed` and `restored`. F10, F13, F21 `read_for`, BLAKE3 and `content_reads` (Files, Photos, Music, mobile, CA Apps admin). F11 invitation email (CA 33.1 and I6 removed). F12 notification URLs (`/?open=`, `/?notifications=`, service worker, `types=dev.stube.core.notification.*`). F14 mount id regex and `households` (Files, distribution, CA). F15 Music group 21. F16 runtime packages (Photos 7.4). F18 PI group 25. F19 bucket ETags and single-asset links. F20 CA group 40. F22 `autostart`. F24 `make web` and `STUBE_WEB_REQUIRED=1`. F25 "next minor". F26 `ml-worker` reserved. F29, F36 mobile non-goals.
- F4: PI and distribution agree on the commands `serve`, `fetch-models` and `healthcheck`, the endpoints `/healthz`, `/readyz`, `/v1/info` and `/v1/models`, the bearer token, the `off`/`default`/`quality` question, CPU-only operation and image ownership (PI group 24, D19).
- F2, high level: Photos no longer defines persons, faces, a person type, events, endpoints or tools. Both changes use `/persons`, `created|updated|merged|deleted`, `view = household:edit`, `DELETE /faces` as REST only in PI, and one status endpoint in Photos. The details of the hook do not match (finding 1).

---

### Blockers

#### 1. [blocker] The `PhotoIntelligence` hook differs between Photos and photo-intelligence (owner: photo-intelligence)

Photos defines the trait in `photos/design.md:217-236`. Photos' spec requires the hook to cover `asset_deleted`, named face regions and the person filter (`photos/specs/photo-search/spec.md:69`). PI implements a different, smaller set: `photo-intelligence/design.md:441-447` and `:502-503`.

| member             | photos                                                                                  | photo-intelligence                                                                                                             |
| ------------------ | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `migrations()`     | required (`photos/design.md:219`)                                                       | not listed; PI says it "appends migrations" (`:501`)                                                                           |
| `preview_ready`    | `(tx, asset, wants)` (`photos/design.md:222`)                                           | `(tx, jobs, asset, wants)` (`photo-intelligence/design.md:443`)                                                                |
| `asset_deleted`    | called in the deleting transaction (`photos/design.md:224`, `:70`)                      | not implemented; PI uses a subscriber on `dev.stube.photos.asset.deleted` (`photo-intelligence/design.md:386`, `:393`, `:504`) |
| `imported_regions` | MWG regions from XMP (`photos/design.md:226`, `:102`)                                   | not implemented; PI calls this import "a later change" (`photo-intelligence/proposal.md:47`)                                   |
| `document_extras`  | batch `&[Id<Asset>]` → `BTreeMap` (`photos/design.md:228`)                              | one asset (`photo-intelligence/design.md:445`)                                                                                 |
| `named_regions`    | required for sidecars and export (`photos/design.md:230`)                               | not implemented                                                                                                                |
| `person_assets`    | backs `person=` (`photos/design.md:232`, `:207`)                                        | not implemented; PI says `person=` is "backed by `ml_faces`" (`photo-intelligence/design.md:505`)                              |
| `status`           | `(tx, p)` (`photos/design.md:234`)                                                      | `(scope, principal)` (`photo-intelligence/design.md:444`)                                                                      |
| `PhotosStore`      | `resubmit_documents`, `sidecars_changed`, `visible_assets` (`photos/design.md:241-249`) | `resubmit_document` only (`photo-intelligence/design.md:447`, `:503`; `tasks.md:94`)                                           |

No PI task implements `migrations`, `asset_deleted`, `imported_regions`, `named_regions` or `person_assets`. As written, the `person=` filter, the person page and the MWG export have no implementation.

**Fix (photo-intelligence):**

- Rewrite the D18 table and "Needs from photos" item 2 so that they list every member of `photos/design.md:217-236` with the same signatures. If PI needs a `jobs` handle in `preview_ready`, Photos adds it to the trait in the same PR.
- Drop the `photos.ml-asset-deleted` subscriber in favour of `asset_deleted()`.
- Replace "backed by `ml_faces`" (`:505`) with "through `PhotoIntelligence::person_assets`".
- Rename `resubmit_document` to `resubmit_documents` in `design.md:319`, `:447`, `:503` and `tasks.md:94`.
- Add tasks with failing tests for `migrations`, `asset_deleted`, `imported_regions`, `named_regions` and `person_assets`. Either implement `imported_regions` or have Photos state that the method may be a no-op in the MVP. Then reword `proposal.md:47` to match.

### Majors

#### photo-intelligence / photos

##### 2. [major] Guests and link visitors can see person names and faces, which breaks the F2 guest rule (owner: photo-intelligence, with photos)

- `GET /api/photos/v1/assets/{id}/faces` needs only `view` on the asset, and "persons [are] shown only when face recognition is on" (`photo-intelligence/design.md:357`). `GET /faces/{id}/thumbnail` also needs only asset `view` (`:359`). Guests have asset `view` through `source->view`. Album and single-asset link principals have asset `view` through `in_album->view` or `viewer` (`photos/design.md:136-137`), and they hold the `photos:read` scope.
- Asset search documents carry person names in `body` and person ids in the `person` facet (`photos/design.md:260`; `photo-intelligence/design.md:319`; `photos/specs/photo-search/spec.md:11,18-21`). Search authorizes on asset `view`, so a guest can find photos by a person's name and read the person ids.
- This contradicts F2 ("Guests do not see persons") and `photos/design.md:163` ("Faces and persons are never shown to links").

**Fix:**

- PI: answer `/assets/{id}/faces` and `/faces/{id}/thumbnail` with 404 to link principals. For principals without person `view` (guests), omit `person` from each face. Add denied tests.
- Photos and PI: remove person names from the asset `body` and drop the `person` facet. The `person=` filter goes through `person_assets`, which already enforces visibility, and person hits come from PI's person search source. If the names must stay, state in both designs, explicitly, that a guest can find assets by person name. That reverses part of F2 and needs an owner decision.

##### 3. [major] Photos ignores folder renames and file renames (owner: photos)

- Files publishes a folder rename as `folder.updated` with `changed: ["name"]` and `old_path` (`files/design.md:259`, `files/specs/files-sync/spec.md:129,139`). A file rename is `file.updated` with `changed: ["name"]`.
- Photos rewrites `folder_path` only on `folder.moved` (`photos/design.md:71`). Its `file.updated` row covers only a new version (`:68`). Its only test is `folder_move_uses_old_path_and_path` (`photos/tasks.md:36`). After a rename, asset paths, "Show in Files" and search bodies go stale. Music handles both cases (`music/design.md:251`).

**Fix (photos):**

- In `design.md:71`, change the row to "`folder.moved`, and `folder.updated` with `changed` containing `name`".
- Add a `file.updated` row for `changed: ["name"]`: update `file_path`, re-pair sidecars and Live Photos, and resubmit the search document, with no re-extraction.
- Add the tests `folder_rename_rewrites_path` and `file_rename_updates_path_without_extract` to task 5.2.
- Add a scenario to `specs/photo-library/spec.md` near line 69.

##### 4. [major] Nobody writes the geo dataset entries, and the two changes describe different layouts (owner: photos)

- Distribution's `geo-data` one-shot reads `deploy/image/datasets.lock`, where "photos owns the entries", and fetches into `/data/photos/geonames/` and `/data/photos/basemap/` (`distribution/design.md:583`; `tasks.md:85`). No Photos task adds those entries (grep `photos/tasks.md`), so the fetch has nothing to download and geocoding stays off.
- Photos describes a different design: "`photos-data` fetch … into `/data/photos-geo`" (`photos/design.md:462`, N7). It also says the basemap is "bundled" (`:191`), while distribution fetches it.

**Fix (photos):**

- Add task 7.5: "Add the GeoNames (`cities1000`, `admin1CodesASCII`, `countryInfo`) and Natural Earth entries (URL with immutable revision, SHA-256, licence) to `deploy/image/datasets.lock`". It cites `distribution group 12`.
- Reword N7 to "`geo-data` one-shot (`stube data fetch`) into `/data/photos/geonames/` and `/data/photos/basemap/`".
- Make `:191` read the basemap from `/data/photos/basemap/` rather than describing it as bundled, or remove the basemap from `datasets.lock` in distribution. Pick one.

#### notifications-and-outbound / files / photos

##### 5. [major] Photos' share notification kind breaks the category rule, and every share now notifies twice (owners: photos, notifications-and-outbound)

- `photos.album-shared` joins category `sharing` with `email: false` (`photos/design.md:319`). The core `sharing` category defaults to on/on/on (`notifications-and-outbound/design.md:327`). N&O requires all kinds in a category to agree on defaults (`notifications-and-outbound/design.md:177-179`), so Photos fails startup validation.
- Core already sends `core.share-received` on every `dev.stube.core.share.created` (`notifications-and-outbound/specs/notifications/spec.md:242`). Files' `files.shared-with-you` (`files/design.md:515`) and Photos' `photos.album-shared` send on the same event, so each file or album share produces two notifications.
- Photos notifies every member for a household-wide share. Core and Files notify nobody in that case (`files/design.md:515`; N&O spec `:242`).

**Fix:**

- notifications-and-outbound: in `specs/notifications/spec.md:242` and design D7, state that `core.share-received` is skipped when the shared object's owning module contributes a `NotificationKind` that handles `share.created` for that type. The alternative is that Files and Photos drop their kinds, which reverses Part C.
- photos: set `default_channels` to on/on/on, the category's defaults. Make household-audience shares notify nobody, like Files and core, and change the test `household_audience_notifies_members` (`tasks.md:99`) accordingly.

#### client-architecture

##### 6. [major] The C3 route validator rejects the module root routes that Files, Photos and Music declare (owner: client-architecture)

- CA says routes "SHALL start with `/<module id>/`", and the validator "refuses a route that does not start with `/<module id>/`" (`client-architecture/specs/web-module-contract/spec.md:62`; `design.md:572`; test `route_without_module_prefix_is_refused`, `tasks.md:211`).
- Files declares `/files` (`files/design.md:389`), Photos declares `/photos` (`photos/design.md:395`) and Music declares `/music` (`music/design.md:497`). None of these starts with `/<id>/`, so all three modules would fail at startup.

**Fix (client-architecture):** change the rule to "equal `/<module id>` or start with `/<module id>/`", which maps to the module-relative route `/`, in spec `:62`, design `:92` and `:572`. Add `surface::tests::module_root_route_is_accepted` to task 29.2.

#### mobile-apps

##### 7. [major] The General app's bridge has no `ctx.progress` (owner: mobile-apps)

- `progress(taskId, state)` is a `BaseContext` member of contract 1.0.0 (`client-architecture/design.md:116-119`, `:163`; `tasks.md:27`). F5 requires mobile to implement every member.
- `NativeModuleContext` (`mobile-apps/design.md:180-197`) and the list of bridged methods (`:213`) leave it out. The Files bundle calls `ctx.progress` for every upload (`files/design.md:431`), so uploads from Files inside the General app would throw.

**Fix (mobile-apps):**

- Add `void progress(String taskId, TaskProgress? state)` to `NativeModuleContext` and `progress` to the bridged methods at `:213`. Render it as a native progress row or notification and remove the entry on `null`.
- Add the test `bridge_progress_shows_and_clears_task` to task 24.x.

### Minors

##### 8. [minor] The status route is spelled two ways (owners: mobile-apps, distribution)

Photos uses `GET /api/photos/v1/status` and records that the reconciliation's spelling `/api/v1/photos/status` breaks the gateway's module prefix rule (`photos/design.md:498`; `photo-intelligence/design.md:342`). Mobile (`mobile-apps/design.md:311`, `tasks.md:123`) and distribution (`distribution/design.md:583`) still use `/api/v1/photos/status`, so the mobile backup screen's request would 404.

**Fix:** replace it with `/api/photos/v1/status` in those three places. Optionally add an erratum to `docs/mvp-reconciliation.md` F2.

##### 9. [minor] ML token path and file mode do not match distribution (owner: photo-intelligence)

PI writes `/keys/ml.token` (`photo-intelligence/design.md:511`). Distribution uses `/keys/ml/token` in `stube` and `/run/ml/token` in `ml` (`distribution/design.md:581`; `specs/first-run-setup/spec.md:68`). PI also says "mode `0600`" (`design.md:84`, `:89`), but distribution writes `0400`. PI's spec only refuses files that group or others can read (`specs/ml-worker/spec.md:25`), so `0400` passes.

**Fix:** in `design.md:511`, write `/keys/ml/token` (worker: `/run/ml/token`). At `:84` and `:89`, write "no group or other permissions (e.g. `0400` or `0600`)".

##### 10. [minor] Photos still mentions the replaced `reads_content` flag (owner: photos)

`photos/design.md:52` says "subscriber … `reads_content: true`". F21 replaced this flag with the manifest field `content_reads` (`:45`, `tasks.md:9`).

**Fix:** delete `reads_content: true` from `:52`.

##### 11. [minor] Files task 29.1 still builds the upload queue as a background surface (owner: files)

Task 29.1 says "the resumable upload queue as a background surface" (`files/tasks.md:223`). Task 38.5 later moves it to `ctx.progress` (`:300`), and the design and spec forbid a background surface (`design.md:431`; `specs/files-web-ui/spec.md:82`). Group 38 also lacks a `Requires:` on CA group 25, which implements `ctx.progress` (`client-architecture/tasks.md:187`).

**Fix:**

- In 29.1, write "the resumable upload queue in module scope reporting through `ctx.progress`" and drop task 38.5.
- Add `client-architecture group 25 ("Background surfaces and mini-player host")` to group 29's `Requires:`.

##### 12. [minor] Files still describes the old backup folder layout (owner: files)

`files/design.md:538` says mobile backs up to `Photos/<device name>/<yyyy>/<mm>`. Mobile now uses a flat `Photos/<device name>` (F31; `mobile-apps/design.md:138`).

**Fix:** write `path: "Photos/<device name>"`.

##### 13. [minor] Music's list of consumed events is out of date (owner: music)

`music/design.md:476` lists `file.created|updated|moved|deleted` and `folder.moved|deleted`. The subscriber also handles `file.trashed|restored` (`:237`, `:245-247`) and the renaming `folder.updated` (`:75`, `:251`).

**Fix:** write `dev.stube.files.file.created|updated|moved|trashed|restored|deleted`, `.snapshot`, and `dev.stube.files.folder.moved|updated|deleted`.

##### 14. [minor] Mobile's proposal still mentions TODO-REQUIRES lines (owner: mobile-apps)

`mobile-apps/proposal.md:65` refers to "`TODO-REQUIRES:` lines for the two groups other writers are adding now". `tasks.md` cites CA group 39 with a checked `Requires:` line (`:165`), and no TODO lines are left.

**Fix:** replace the sentence with "checked `Requires:` lines for core and MVP changes".
