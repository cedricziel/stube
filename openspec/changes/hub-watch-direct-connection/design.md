# Design

## Context

See proposal.md for the reason. What the code does today shapes the approach:

- Hub's Dart code on the iPhone holds the Watch rules (`watch_shopping.dart`, `watch_chores.dart`, `watch_today.dart`). The Watch sends it small requests over WatchConnectivity.
- The device grant that the Apple TV uses allows only `photos:read` and `music:read`, for all clients. Its comment gives the reason: anybody can start a request and send the link to somebody else, so the scopes limit what a wrong answer gives away.
- Hub already hands its web pages a sign-in of their own with a one-time code (`POST /bff/handoff`, `oauth/token/handoff.rs`). That refresh family is linked to Hub's and ends with it.
- A refresh token works once. After a lost reply it can be retried for 60 seconds. Later use counts as theft and ends the sign-in.
- An `Idempotency-Key` counts per household, person and client.
- The generated Swift client supports only reads and has no watchOS platform.

## Goals / Non-Goals

**Goals:** one sign-in for the Watch that a wrong tap cannot give away, one set of rules for both paths, and no duplicate items after a lost reply.

**Non-Goals:** removing the path through the iPhone, sharing code between Dart and Swift, and a general way for other devices to change data.

## Decisions

### Hub hands over the sign-in

The member turns it on in Hub. Hub asks for a code and passes it to the paired Watch over WatchConnectivity, and the Watch redeems it. This follows the handoff to Hub's web pages. It needs no code to compare and gives an attacker nothing to send around.

The alternative is the TV's way: a code on the Watch that the member approves on a page. It would need `tasks:write` in the list of what any device may ask for, so a link sent by a stranger could allow changes to a household's lists. Rejected.

There is no step-up, as with the web handoff: the Watch gets less than Hub already has, and no longer than Hub has it.

### The code is a device code that is already approved

`POST /api/v1/me/watch-sign-ins` stores a row in `core.device_authorizations` for `stube-watch`, approved for this account and household, with a 60 second life. The Watch redeems it with the standard device grant. That reuses hashing, single use, expiry and the check that the member still has access. `stube-watch` is a preregistered public client that `/oauth/device_authorization` refuses. `DEVICE_SCOPES` stays as it is, and the Watch's scopes are a list of their own.

A new column links the row to Hub's refresh family, so the family it becomes is linked as the web pages' is. `revoke_children` then ends it on sign-out, household switch and token theft. A second column keeps when the access token that asked was issued, as `core.web_handoffs` does: a refresh retry ends the codes of earlier tokens too. The Watch's tokens carry `amr: ["device"]`, so they never count as a recent sign-in.

Any code that is not good is `invalid_grant`, also an expired one. The device grant's `expired_token` stays for devices that wait for a person's answer.

The row has no user code. `user_code` is required today, so the migration makes it optional, with a check that only a linked row goes without one.

### No automatic reconnection

After `invalid_grant` the Watch cannot tell a lost reply from a member ending a stolen Watch's access. Hub therefore never reconnects it by itself. The member turns it on again, which takes one tap.

### Renew access only when needed, in one place

Only the Watch app renews access, never the widget, and one renewal runs at a time. It happens just before a request when the ten-minute access token has expired, not on a timer. The app stores the new refresh token in the Keychain, on this device only, before it uses the new access token. A lost reply is retried within 60 seconds. After that the app does not send the old token again, and treats the sign-in as ended. The Watch notes in the Keychain when it first sent a token, because the app may close before the answer comes. A request that never left the Watch, or that the server answered with an error other than `invalid_grant`, does not count as lost, so a Watch without reception keeps its sign-in.

A longer retry window on the server would help a Watch in bad reception. It would also weaken theft detection for every app. Group 4 measures how often this happens before anybody changes it.

### An action stays on its path

The Watch chooses the path when an action starts and keeps it for retries. The key belongs to the client that sent it, so repeating an add through Hub could add the item twice. Reads may change paths freely. Only a connection failure leads to the iPhone, never an answer from the server.

A change counts as sent as soon as a byte of its body may have left the Watch. Until then the iPhone may still take it. A lost reply, 429 or 5xx leaves the result unknown, because a proxy can answer 502 or 504 after the server made the change. The Watch then keeps the key, reads the list again and offers a retry. So does a 409 for an added item: it has no revision that could be out of date, so the server means that the first copy of the request still runs. Asking for a new decision there would use a new key and could add the item twice.

For a completion a 409 has two meanings: the first copy still runs, or the due date has moved on. On the first try only the second is possible, so the Watch reads the chores again and asks for a new decision. On a retry it cannot tell. It keeps the key and the date, and reads again: if the date has moved on, the completion is settled, and if not, the same request can be repeated. The server moves a chore only from the date that the request names, so no retry can complete a second week. A chore that is more than a week late stays in its row with the new date, so the Watch offers no retry while it reads again. Otherwise the date could change under the finger.

### The same rules, tested with the same examples

The Watch gets Swift versions of the three Dart files. Shared JSON examples in `clients/fixtures/watch` hold server answers and the expected rows, and both test suites read them. Moving the rules to the server was considered. It would add an endpoint that knows about both Tasks and Calendar, which the module rules forbid.

The Swift generator learns `POST` and `PUT` with a JSON body and `Idempotency-Key`, for the operations in the proposal only.

### Today has two parts

The Watch reads the tasks and the calendar at the same time. Each part fails alone, as in Hub. An answer 401 ends both, and so does 410. A lost connection in one part only makes that part unavailable, because the other one shows that the server can be reached. If both parts lose it, the iPhone is asked.

The age of a page counts from the moment the Watch asks, not from the answer. So an answer that arrives after midnight is not taken for the new day, and the Watch asks again. Without the iPhone nobody reports a new time zone or a changed clock, so a Watch with its own sign-in listens for both itself.

### What stays on the Watch

- Keychain: server address, household with its name, account ID, refresh token and when it was first sent without an answer, readable only while the Watch is unlocked. Hub passes the name and the account ID with the code, because the Watch's scopes do not open them. The account ID tells which weekly tasks the member can complete.
- The Watch reports the household and account of its sign-in to Hub over WatchConnectivity. Hub shows that as the state, and ends a sign-in of another account or household.
- One file: the list opened last and its refresh time, with complete file protection and excluded from backups. Deleted after four hours, when access ends, and when Hub signs out or switches households. A closed app cannot delete it, so that happens when the app next runs. Replies through the iPhone name their account and household, so that a list of another one is never stored.
- While it shows that list, the Watch asks every 30 seconds without a token whether the server is back. Renewing the sign-in just to find out could lose a reply and end it.
- The shared group for the watch face keeps only the count and its expiry.

Four hours cover a shopping trip including the way there. Someone holding the unlocked Watch can read one shopping list for that long.

### Watch face

The app asks the system for a background refresh about every 30 minutes and writes the count for the widget. watchOS decides when it runs. The count disappears after one hour instead of five minutes, only with a direct connection.

### Data, events and portability

One migration in `core`: the link and token time columns on `device_authorizations` and its optional `user_code`. No new events, no module schema, no change to `Module`, `ModuleCtx` or the Dart SDK contract. Exports do not change, because the Watch stores only a copy.

## Risks / Trade-offs

- [The server's public address may work only at home or through a VPN] → Hub checks the address when the member turns this on, and the Watch falls back to the iPhone.
- [Reception drops during a renewal and ends the sign-in on the road] → The stored list stays readable, and one tap in Hub reconnects later. Measured in group 4.
- [Two versions of the same rules drift apart] → Shared examples run in both test suites.
- [Direct requests cost battery] → Requests run only while the app is open, plus the background refresh the system grants.
- [Apple may delay background refreshes for hours] → The face shows no number rather than an old one. The guide says so.

## Migration Plan

The server ships first. An older server answers 404 and the Watch keeps using the iPhone. An older Hub never sends a code. To roll back, remove the switch from Hub and end the `stube-watch` sign-ins. An older server refuses to start on the changed database, as after any migration: restore the backup taken before the upgrade.
