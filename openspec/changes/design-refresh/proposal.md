# Proposal

## Why

The designer's round 4 delivery, Stube-Journey.html (an interactive journey plus 10 boards), covers more of the product than earlier rounds: the Photos phone journey, the Photos web album, the shell's windows, dock and search, and a General app Home. It leaves many surfaces without a board, and some boards describe screens that are not built.

Nothing records which surface is built, which has a board, and what each depends on. Without that record, a screen can be started on assumptions, or a team can treat every older screen as a blocker for unrelated work. This change is a roadmap and a small process spec. It records the facts per surface, orders the work against the task groups that already own each screen, and writes down the rules that new visual work follows. It claims nothing as built that the source and the ticked tasks do not show.

## What Changes

- **A register** in `docs/design/README.md` (section "Boards") that gives each surface three separate facts: implementation (shipped, partly built, not built), board (a named round 4 board, the journey, or none) and dependencies (references and blockers). Every combination is allowed.
- **A `design-process` capability** with six rules: the three facts, evidence for an implementation label, no blanket design gate, the token path for new motifs, stated visual targets, and the privacy and truthfulness invariants.
- **A task list** that names, per surface group, the existing group it reads from or waits on and the check that proves the work. It adds no feature work of its own.

## Roadmap

The register has one row per surface and holds the evidence. In short:

- **Built in part:** Photos web timeline, viewer and albums; the shell's windows, dock and launcher; Settings and Admin web; the web login pages; Files web; and the Photos phone connect, sign-in step and signed-in screen.
- **Boards for what is not built yet:** Photos phone Library, Backup, interrupted backup, set cover, compact and tablet albums; General app Home; phone Music playlist.
- **No board yet:** the rest of the Photos phone and web surfaces, most of the shell, the public share page, and the General app's index, switcher and share intents.
- **Deferred:** Files web retrofit, with no starts.

The groups named here exist in their own changes; this change does not renumber or amend them.

## Impact

- **Core or module:** neither. This change touches `docs/design/README.md` and `openspec/changes/design-refresh/` only. It adds no crate, route, migration or token.
- **REST and MCP:** adds none.
- **Standard followed:** none applies to a process spec. Where a rule points at a standard (WCAG 2.2 AA, W3C DTCG tokens), it points at the decision in `docs/design/README.md` that adopted it.
- **Spec rules:** the capability has no data scenarios and no error responses, so the denied-authorization and RFC 9457 rules of `openspec/config.yaml` do not apply to it. Its privacy scenarios state the denied case for each invariant.

## Non-goals

- No UI, token, component or app code, and no change to any existing change's tasks.
- No design gate for work that uses existing components and tokens.
- No new server capability, and no sharing UI ahead of its backend.
- No design work itself: boards come from the designer.
- No Files visual work in this change.
