# Follow a calendar that somebody else publishes

## Why

A school, a club or a town publishes its dates as a calendar address (an ICS feed). In Stube
a person can only import that file once. When the school moves the sports day, the family
still sees the old time, and a second import is work that nobody remembers. This is step 2 of
[#2635](https://github.com/cedricziel/stube/issues/2635) and belongs to
[#1609](https://github.com/cedricziel/stube/issues/1609) and
[#1829](https://github.com/cedricziel/stube/issues/1829).

**Who benefits:** the member who plans for the family, and everyone they share the school
calendar with.

**Smallest useful outcome:** a member pastes the address of the school calendar and sees its
events beside their own. A moved start time and a cancellation arrive without another step.

**Proof:** a synthetic feed on a test server has a school event. A member subscribes and sees
it. The feed moves the event, then cancels it. After each refresh the event is there once,
with the same ID, first at the new time and then marked as cancelled. The feed then fails,
and later answers with no events: the events stay and the calendar says when it was last
refreshed. Another member and another household find nothing. REST, MCP, web, Hub and CalDAV
show the same events.

## What Changes

- A member subscribes with an address, a name and a colour. The result is an added calendar
  of [`several-calendars`](../several-calendars/proposal.md): seen only by its owner until
  they share it, with a colour and a switch to hide it for each person.
- Only a person enters an address, in the form of Calendar on the web or in Hub. No assistant,
  token or link can enter or fill in one. An assistant names the form and does everything else:
  list, refresh, rename, colour, hide, share, unsubscribe and restore.
- Nobody can change its events on any surface, its owner included.
- A background job reads the address about once an hour, and when the owner presses
  **Refresh now**. Opening a page never reads it.
- A refresh changes, adds and removes only what differs. When it fails or the feed is
  suddenly empty, the last good events stay, with the time of the last success.
- A cancelled event is shown as cancelled. This is new for every calendar: today a cancelled
  event looks like any other.
- A feed may lead to another public server, at most three times. The form says so, and the owner
  sees which server answered last when it is another one.
- The address is treated as a password. It is sealed, never returned, logged or exported, and
  only the owner learns the names of the servers.
- An event that the feed marks as anything but public is never stored, also while nobody else
  sees the calendar. The owner sees only how many there are.
- Alarms in the feed are left out. No phone rings because of a subscription.
- The owner can enter a new address when the school sends one. This is in the first release.
- A person can ask for at most 10 reads in an hour, over all their subscriptions. The hourly
  reads do not count.
- The core gets the first part of the guarded client for outgoing requests that
  [`notifications-and-outbound`](../notifications-and-outbound/design.md) planned. No mail,
  push or notification comes with it.

## Capabilities

### New Capabilities

- `calendar-subscriptions`: subscribing to a published calendar, keeping it current, who sees
  what of it, what happens when the source fails or access changes, and how cancelled events
  look.

### Modified Capabilities

None in `openspec/specs`. Four unarchived changes are amended when their part is built, see
[Spec amendments](design.md#spec-amendments).

## Impact

A module change in Calendar, on one core and SDK addition.

**The core addition** serves a cross-cutting concern: one guard against requests into the home
network. Calendar is the first module that needs it. Identity already has such a guard for
sign-in providers, and its address rules move to the shared place, so there is one list. The
contract grows additively from 1.58 to 1.59.

| REST | MCP tool | |
| --- | --- | --- |
| `POST /api/calendar/v1/subscriptions` | None, on purpose | New, only for the web session |
| `POST /api/calendar/v1/calendars/{id}/refresh` | `calendar_refresh_calendar` | New |
| `PUT /api/calendar/v1/calendars/{id}/address` | None, on purpose | New, only for the web session |
| `GET /api/calendar/v1/calendars` | `calendar_list_calendars` | New field `subscription` |
| `GET /api/calendar/v1/occurrences` | `calendar_list_occurrences` | New field `cancelled` |
| `PATCH`, `DELETE`, `restore`, `take-over`, `display` of a calendar | as today | Accept a subscription |

The two routes without a tool are a documented exemption from parity: an address is a secret,
and an assistant that chooses one could make Stube send data out. Nothing is registered. See
[design decision 3](design.md#3-the-address-and-who-may-enter-it).

Web and Hub use the same bundle, at `/calendar/agenda`, and the form is at
`/app/calendar/subscribe`. Unfinished paths and device evidence
stay in #1829 and #2635.

Standards: RFC 5545 (iCalendar: `UID`, `RECURRENCE-ID`, `STATUS`), RFC 4791 and RFC 3744
(CalDAV, privileges), RFC 9110 (redirects), RFC 6890 (special addresses), RFC 9457 (problems).
`webcal:` is no standard. Publishers use it for links, and it is read as `https:`.

## Non-goals

- Addresses that need a sign-in, a password in the address, or a client certificate.
- Entering an address through an assistant, a personal access token, another client or a link
  that fills in the form, and a native form in an app.
- Publishing a calendar of Stube as a feed.
- Changing an event of a feed, answering an invitation in it, or copying single events out.
- Plain HTTP, other ports than 443, and addresses in the home network.
- Showing private events of a feed to its owner, or choosing to store them.
- Mail, Web Push, notifications about changes, and reminders for a feed.
- Conditional requests (`ETag`, `If-Modified-Since`) and intervals that the feed suggests.
- Limits and options of the guarded client that this change does not use, see design
  decision 1.
- RFC 6578 sync for CalDAV. It is step 3 of #2635.
