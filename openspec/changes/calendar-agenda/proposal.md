# Calendar agenda

## Why

Household members need a resource ID or a separate CalDAV client to find
shared pickups. For [#1829](https://github.com/cedricziel/stube/issues/1829), let a member open Calendar on web or inside Hub,
share a weekly pickup and see one moved occurrence on the other client.

## What Changes

Add GET /api/calendar/v1/events and calendar_list_events. Use existing
GET and PUT /api/calendar/v1/events/{id}, calendar_get_event and
calendar_put_event for RFC 5545 series. Open Calendar in the web launcher
and the Hub navigation bar. Keep personal calendars,
invitations, additional recurrence patterns and custom sharing out of scope.

## Capabilities

### New Capabilities

- `calendar-agenda` covers discovery and the two client views.

### Modified Capabilities

None.

## Impact

Calendar module only. Keep the existing opt-in and CalDAV contract.
