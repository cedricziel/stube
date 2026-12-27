## Context

The Files web form exchanges a fragment for a short-lived access token and a relative submission path. Only the folder UUID is available.

## Goals / Non-Goals

Support one ordinary upload link per visit without sign-in. Leave protected links, deep links, other platforms and automatic retries outside this change.

## Decisions

Read the clipboard only on tap. Show the canonical HTTPS origin before sending the fragment in a JSON body. Use a dedicated client without redirects or account state. Accept only the Files submission route on that origin. Keep a bounded snapshot and quoted random idempotency key for manual retries. Drop credentials on denial or exit.

Use the iOS document dialog and macOS open panel. Leave originals alone. No new tables, CloudEvents, SDK contract or persistent app state. The same Files service stores the ordinary file.

## Risks / Trade-offs

A convincing host name can mislead. Ask guests to verify it independently. A lost receipt can mean success, so preserve the selection and key on uncertain outcomes. Closing the page loses retry state.
