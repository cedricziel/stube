# Proposal

## Why

A shopper who leaves home with only a cellular Apple Watch cannot see what their partner just added. Hub on the Watch gets everything through the iPhone, so without the phone it shows nothing after five minutes. Stube already answers at a public address, and the Watch can reach it.

## What Changes

- In Hub on the iPhone, a member turns on **Use the Watch without iPhone**. The Watch gets its own sign-in, limited to tasks and reading the calendar. The member can end it alone under their sign-ins, and signing out of Hub ends it too.
- The Watch asks the server directly first. When it cannot reach the server, it asks the iPhone as it does today.
- Without any connection, the shared list opened last stays readable for four hours. Ticking off and adding wait until a connection is back.
- Chores, Today and the count on the watch face follow in later groups.

The smallest usable outcome is groups 1 to 5. The proof is a shopping trip with the iPhone switched off at home: a second member adds milk on the web, the shopper sees it on the Watch and ticks it off, and the second member sees that after a refresh.

Not included: changes made offline and sent later, a Watch for someone without an iPhone, Siri, notifications, music, choosing a household on the Watch, typing a server address on the Watch, and private lists.

## Capabilities

### New Capabilities

- `watch-sign-in`: a Watch gets its own limited sign-in from Hub on the iPhone, and loses it when a member ends it.
- `hub-watch-direct-connection`: Hub on the Watch reads and changes shared tasks and shows Today without the iPhone.

### Modified Capabilities

None in `openspec/specs`. The open change `add-hub-watch-companion` says that the phone keeps all credentials and that a list disappears after five minutes offline. This change replaces both rules, only for a Watch with its own sign-in. The PR that first changes the behaviour amends that change too.

## Impact

The sign-in belongs to the core, which alone issues credentials. The Tasks and Calendar modules both need it. Neither module changes.

- REST: `POST /api/v1/me/watch-sign-ins` is new. The Watch redeems its answer at the existing `POST /oauth/token`.
- MCP: none added. The new answer is a credential, and no tool returns credentials. The data operations keep the tools they have.
- Web and app entry points: Hub on the iPhone turns it on. The sign-ins page in Hub and on the web ends it.
- Clients: the Watch target, Hub's Watch bridge, and the generated Swift client, which only reads today and learns to write.
- Standards: OAuth 2.0 device grant (RFC 8628) for redeeming, refresh token rotation and revocation (RFC 7009) as before, RFC 9457 problems and `Idempotency-Key`.

| On the Watch | REST operation | MCP action |
| --- | --- | --- |
| Shared lists | `listTaskLists`, `listShopping` | `tasks/list_lists`, `tasks/list_shopping` |
| Add, tick off, undo | `addShoppingItem`, `setShoppingChecked` | `tasks/add_item`, `tasks/set_checked` |
| Chores | `listChores`, `completeChore` | `tasks/list_chores`, `tasks/complete_chore` |
| Today | `listCalendarOccurrences` | `calendar/list_occurrences` |

Evidence goes into [#2618](https://github.com/cedricziel/stube/issues/2618).
