# Proposal

## Why

The designer's round 4 delivery, Stube-Journey.html (an interactive journey plus 10 boards), covers more of the product than earlier rounds: the Photos phone journey from welcome to album, the Photos web viewer and albums, the shell, and several admin surfaces. It also leaves surfaces undesigned, and it meets screens that already exist in code.

Today nothing records which surface is designed, which is built to an older look, and which still has no board. Without that record, two things go wrong. A feature can start on a screen with no design, and the first implementation becomes the design. Or a team can treat every older screen as a blocker for unrelated work, and a PR for one feature waits on a restyle of another.

This change is a roadmap and a small process spec. It sorts every surface into one of four statuses, orders the retrofit and new-design work against the task groups that already own each screen, and writes down the rules that new visual work follows. It claims nothing as built that is not.

## What Changes

- **A surface status register** in `docs/design/README.md` (section "Boards"): every surface is `designed`, `shipped-needs-retrofit`, `needs-design` or `blocked-on-implementation-prerequisite`.
- **A `design-process` capability** that fixes four rules: the statuses and what each allows, the token path for new visual motifs, the visual acceptance matrix, and the privacy and truthfulness invariants every board and screen keeps.
- **A task list** that names, for each surface group, the existing task group it depends on and the check that proves the work. It adds no feature work of its own.

## Roadmap

The tasks group the work as follows. The groups named here exist today in their own changes; this change does not renumber or amend them.

- **Photos phone.** Retrofit first: connect, sign-in, signed-in. Designed journey: welcome and permissions, backup interruption, library, select, name and album, in the order of mobile-apps groups 17, 18, 19, 21, 20. Needs design: start-date counts, continue on this device, failed, retry, processing and not-backed-up states, the pause notification, search, info and share.
- **Photos web.** Groups 22 and 23, the desktop album and the cover menu are designed. Map, people, mobile web and share need design.
- **Shell.** Window manager, keyboard and accessibility, compact mode and background surfaces, the Music mini-player and the command palette search board are designed. A desktop-shell design round is needed.
- **General app and tablet.** Home and Music, tablet Albums and Music are designed.
- **Settings, admin, sign-in and share web.** Each needs design and a retrofit.
- **Files.** Visual retrofit is deferred, with no starts.

## Impact

- **Core or module:** neither. This change touches `docs/design/README.md` and `openspec/changes/design-refresh/` only. It adds no crate, route, migration or token.
- **REST and MCP:** adds none.
- **Standard followed:** none applies to a process spec. Where a rule points at a standard (WCAG 2.2 AA, W3C DTCG tokens), it points at the decision that already adopted it in `docs/design/README.md`.
- **Spec rules:** the capability has no data scenarios and no error responses, so the denied-authorization and RFC 9457 rules of `openspec/config.yaml` do not apply to it. Its privacy requirement states the denied variant for each invariant instead.

## Non-goals

- No UI, token, component or app code, and no change to any existing change's tasks.
- No blanket PR blocker: a retrofit is tracked and does not gate a PR for another surface.
- No new server capability, and no sharing UI ahead of its backend.
- No design work itself. Boards come from the designer; this change orders and gates the work that follows them.
- No Files visual work in this change.
