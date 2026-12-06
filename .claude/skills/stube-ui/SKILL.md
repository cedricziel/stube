---
name: stube-ui
description: Build Stube user interface, including Flutter screens and widgets in `clients/`, shared design-system components, server-rendered login and share pages, and the UI metadata a module declares. Use when a task adds or changes anything a person sees. Not for server-only module work; use stube-module for that.
---

# Build Stube UI

Stube has several clients that must feel like one product:

- **Specialized Flutter apps** (Photos, Files) for best-in-class native experiences.
- **A general Flutter app** that hosts the other modules.
- **One web shell** that hosts every module's web UI.
- **Server-rendered pages** for login, consent and public shares.

The web shell, the general app and how modules ship UI to them are defined by the `client-architecture` change. Check `openspec/changes/client-architecture/` (or `openspec/specs/`) before building web module UI or module hosting. If the change is not there yet, don't invent a contract; ask.

## Where things go

| UI                               | Location                              | Rules                                                                                               |
| -------------------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Design tokens and shared widgets | `clients/packages/stube_ui`           | The only source of colours, type, spacing and icons. Apps and modules never hard-code them.         |
| Auth, sync, server discovery     | `clients/packages/stube_core`         | Screens use it; they never handle tokens or cursors themselves.                                     |
| API calls                        | the generated `stube_api` package     | Regenerated from OpenAPI, never edited by hand and never bypassed with hand-written HTTP.           |
| App screens | one package per app in the `clients/` workspace (none exist yet) | Compose `stube_ui` widgets. A widget used by two apps moves into `stube_ui`.                        |
| Login, consent, share pages      | identity's `pages` (askama templates) | Server-rendered with one stylesheet and a strict CSP; forms carry CSRF tokens. No client framework. |

## What a module declares

A module never ships navigation code. It declares a `ClientSurface` (nav entry, deep-link routes, "open with" handlers by MIME type, share targets) and a `SettingsSchema` (JSON Schema). The clients render navigation and settings from these. See core-foundation design D14 and D16.

## Building a component

1. Check `stube_ui` for an existing widget before creating one.
2. Read every visual value from the theme tokens. The build reads them from `design/tokens/` (client-architecture), whose values come from the design handoff in `docs/design/tokens.json`; the design principles and component rules are in `docs/design/README.md`.
3. Give every interactive element a semantics label and full keyboard support (focus, Enter, Escape, arrow keys where a list is involved).
4. Cover the component's states (empty, loading, error, populated) and its semantics in widget tests; write each test first.
5. Show errors from the server's problem `title` and `detail`, keyed by the problem `type`, never by status code alone.

## Before you report done

Run `make check`; Dart analysis is strict and `--fatal-infos`. For changes that touch the server, also run the `verify` skill.
