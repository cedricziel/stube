## Context

Hub already retrieves the active household and its role. HouseholdMembersClient calls the generated membership endpoint.

## Goals / Non-Goals

Identify who belongs to the selected household and what their role means. No instance permissions, email directory or changes to members.

## Decisions

Open the list from the active household in Settings. Share route cleanup with Sessions, keeping the request bound to the selected household. Show the household name and explicitly separate household roles from server administration. No schema, files, events or contract changes.

## Risks / Trade-offs

Drop stale rows while reloading and on denial. A household switch or sign-out must retire the route.
