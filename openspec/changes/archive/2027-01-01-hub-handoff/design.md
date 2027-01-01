## Context

Hub on iOS already holds a link from the system until the shell has the household's apps (`PrivateLinkInbox`, `IncomingLinks`), then checks it against the signed-in server. A hosted web page reports its route to `WebModuleMount`. Native modules do not report theirs, and Hub on Mac has no link intake.

## Decisions

**One address, one intake.** The activity type is `dev.stube.general.page` and carries only `webpageURL`, `<server>/app/<module><route>`. The receiving runner wraps that address as `dev.stube.general:/open?url=…` and gives it to the existing inbox. Dart keeps one reader, one queue and one set of rules for stale, repeated and superseded links. A server on plain `http` or another port works, which the tapped-link reader refuses.

**The enabled-apps list decides what is a page.** `GET /household/modules` returns each app's declared routes. Hub opens a path only when its app is enabled, has a tab and declares the route. A share target, such as Files' save page, is not a page to continue. Files folders and files keep their manifest and lookup checks. For every other page, the app itself reads the object as the signed-in account and says when it cannot.

**Only the path is offered.** A query can hold a search or a heading, so it is dropped. A route the app does not declare, such as an unsaved form, is offered as the app's start page. Home and Settings offer nothing.

**Offered only while it is true.** The shell offers after each frame that changed it and only when the address differs. It withdraws the page when sign-out or a household switch begins, when the apps cannot be read and when the shell closes.

**Native modules use `navigate`.** The module contract already has `ctx.navigate`; Hub refused it. Hub now records the path a native module reports. It does not echo the path through `routeChanges`, because the module already shows it. This implements an existing member, so the contract version stays.

**No indexing.** The activity is not eligible for search, prediction or public indexing, and has no title.

**Shared Swift.** The Mac target compiles the iOS runner's inbox and activity files, so both platforms have one implementation.

## Data and portability

No schema, event or file changes. Nothing is stored.

## Risks / Trade-offs

- A device signed in to another server or household gets a refusal, not a prompt to switch.
- A photo opened from Photos search is offered as the start page.
- An event open in Calendar has no address of its own, so Calendar is offered at its start page.
- CI has no job that runs the native tests, so they run on a Mac before each merge that changes Swift. Only two real devices prove the transfer.

## Rollback

Revert the pull requests. No data depends on them.
