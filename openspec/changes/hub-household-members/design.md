## Context

Hub already retrieves the active household and its role. HouseholdMembersClient calls the generated membership endpoint.

## Goals / Non-Goals

Identify who belongs to the selected household and what their role means, and remove a member who left. No instance permissions, email directory or role changes.

## Decisions

Open the list from the active household in Settings. Share route cleanup with Sessions, keeping the request bound to the selected household. Show the household name and explicitly separate household roles from server administration. No schema, files, events or contract changes.

Offer removal by the viewer's role in the roster, not the one the page opened with: owners for everyone else, admins for members and guests. Confirm on a separate step. Read the roster again before the request, and stop if the member is gone or their role changed. The request path names no household, so never send it once the session is in another one. After a lost reply, claim only what the roster shows.

Leaving uses the same route with the own id. The server ends every sign-in for that household, Hub's included, so Hub signs out after the confirmed reply and cannot switch households in place as the web app does. The only owner is told why instead of being offered the action.

Signing out uses the rule and words of web Admin, including the unticked choice about app passwords and access tokens. It is not offered for service accounts, which never sign in. The confirmation comes first. The first request uses the current session, so a recent sign-in opens no browser. Only `step-up-required` starts one, and only once per confirmation. The roster is read again before every request. After a lost reply the roster cannot show whether the person was signed out, so Hub says they may still be signed in, also when the retry is then cancelled.

### A fresh sign-in serves one action and replaces nothing

The fresh tokens do not become the app's session. Replacing it would revoke the old grant, and with it the module pages handed over from it, so uploads running there would stop. It would also leave the app with recent authentication for longer than the one action. So the step-up keeps its access token in memory for that action, then revokes its grant. The stored refresh token, the account record and the token lock are never touched.

The request names the open household and `max_age=0`. The verified `sub` and the token's household must match the session. Otherwise the grant is revoked and the person is told.

The fresh refresh token is written to its own keystore entry before anything else, because an app closed at that moment could not revoke it later. The entry is per server, is only ever sent to that server's revocation endpoint, and is cleared once the server confirms. Signing out ends it too. Every app start tries each saved server, signed in or not, without holding up the first page. A new step-up first clears an old entry and stops if it cannot, so at most one is left. Without a revocation endpoint on the server's own origin no step-up starts.

A fresh sign-in waits at most 20 seconds for each reply, so a stalled connection cannot leave the page waiting. Its code exchange is sent a second time when the reply is lost, late or a 5xx: the server revokes the grant of a replayed code. If both replies are lost, a grant may remain. It is listed under Sessions and devices.

The browser keeps whoever signed in there last, as after any sign-in.

## Risks / Trade-offs

Drop stale rows while reloading and on denial. A household switch or sign-out must retire the route.
