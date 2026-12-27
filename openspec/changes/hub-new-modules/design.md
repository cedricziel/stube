## Context

`OAuthClient` builds its scopes from the stored discovery document. The server
refuses a scope of a module it does not serve, so the client cannot simply ask
for every module it hosts. `GET /household/modules` lists off modules only to a
caller who may manage them.

## Goals / Non-Goals

Reach an added module after an upgrade without reinstalling Hub. No scope
upgrade without a new sign-in, no module settings, no data deletion.

## Decisions

- In Hub only, read `/.well-known/stube` just before the authorization request,
  without redirects, within 5 seconds and 256 KiB. Use the stored module list when it
  cannot be read. Nothing is written to the saved server.
- Show **Sign in again** when a hosted module is refused and the session holds
  no `<module>:read` scope. A refusal with the scope stays "No access".
- List off modules under the enabled ones with a **Turn on** button. Their
  presence in the list is the server's statement that the caller may manage
  them; the server checks again on the write.
- No schema, CloudEvents, files on disk or SDK contract change.

## Risks / Trade-offs

A Hub sign-in waits for one extra request. An off module has no surface, so Hub shows
its id, capitalised, as its name.
