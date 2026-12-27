## Context

Hub already retrieves the active household and its role. HouseholdMembersClient calls the generated membership endpoint.

## Goals / Non-Goals

Identify who belongs to the selected household and what their role means, and remove a member who left. No instance permissions, email directory or role changes.

## Decisions

Open the list from the active household in Settings. Share route cleanup with Sessions, keeping the request bound to the selected household. Show the household name and explicitly separate household roles from server administration. No schema, files, events or contract changes.

Offer removal by the viewer's role in the roster, not the one the page opened with: owners for everyone else, admins for members and guests. Confirm on a separate step. Read the roster again before the request, and stop if the member is gone or their role changed. The request path names no household, so never send it once the session is in another one. After a lost reply, claim only what the roster shows.

## Risks / Trade-offs

Drop stale rows while reloading and on denial. A household switch or sign-out must retire the route.
