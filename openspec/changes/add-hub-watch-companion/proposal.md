# Proposal

## Why

A shopper pushing a cart wants to see what their partner just added and check it off with the phone still in their pocket. A household member watering plants wants to mark this week's chore done where they stand. Track this P1 companion in [#2618](https://github.com/cedricziel/stube/issues/2618).

## What Changes

- Fix the first TestFlight reader. A shared Chores list can appear empty because it contains only weekly rows. Show those rows and their due dates, refresh when the Watch wakes and allow immediate Crown scrolling.

- Deliver the companion inside Hub’s signed iPhone release so a household can install it without a separate listing. Keep physical acceptance open until tested.

- Add a native watchOS companion to Hub on iPhone. Start with shared Shopping, then add Tasks for assigned chores and Today for the next event and due work.
- Keep sign-in and household selection in Hub. `hub-watch-direct-connection` adds a limited sign-in for the Watch that a member turns on in Hub. Show stale data briefly during an interruption and require connectivity for edits.
- Prove a partner sees the purchase after refreshing web Tasks and a completed chore advances exactly once across clients.
- Let a shopper glance at the last shared list’s unchecked one-time item count on a circular WidgetKit complication and tap to open Hub.
- Defer independent Watch accounts, queued writes, other complications and widgets, Siri shortcuts, notifications, media and administration.

## Capabilities

### New Capabilities

- `hub-watch-companion` covers paired access, shopping, weekly completion and today's summary.

### Modified Capabilities

None.

## Impact

Client only. Tasks and Calendar retain ownership. No core, SDK, REST endpoint, MCP tool or resource changes. Hub uses existing HTTP operations and RFC 9457 problems. Apple's WatchConnectivity handles the paired device link because HTTP alone has no concept of a paired Watch.

| Web and Hub entry | REST operation | MCP module action |
| --- | --- | --- |
| Tasks → shared list | listTaskLists, listShopping | tasks/list_lists, tasks/list_shopping |
| Tasks → add or check | addShoppingItem, setShoppingChecked | tasks/add_item, tasks/set_checked |
| Tasks → weekly chores | listChores, completeChore | tasks/list_chores, tasks/complete_chore |
| Calendar → agenda | listCalendarOccurrences | calendar/list_occurrences |

Track missing Hub paths and cross-client evidence in #2618 alongside #1830 and #1829. The Watch cannot establish phone coverage on its own.
