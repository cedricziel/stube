# Spec Delta

## MODIFIED Requirements

### Requirement: Discover household events

Calendar SHALL list only the current household's shared event IDs in stable order. With
`calendar`, it SHALL list the event IDs of that calendar when the caller can read it.

#### Scenario: Equivalent discovery

- **WHEN** a member uses GET /api/calendar/v1/events and calendar_list_events
- **THEN** both return the same global IDs of shared events, including series created by CalDAV, and no calendar contents

#### Scenario: Private events are not in the shared list

- **WHEN** a member with private events lists events without naming a calendar
- **THEN** no private event ID is returned

#### Scenario: Lost access

- **WHEN** a guest or member without calendar:read lists events
- **THEN** both deny access with 403 urn:stube:problem:forbidden and return no IDs

### Requirement: Shared agenda

Web and Hub SHALL have a view of one month of the caller's calendars with today marked, controls
for the previous and next month and Today, and a list of the chosen day, in device
local time. They SHALL name who can see an event before it is saved.

#### Scenario: Look at a month

- **WHEN** a member opens the month in Calendar on web or in Hub
- **THEN** the current month is shown with today marked and today's events listed, and the title or a number of events appears on each day that has any

#### Scenario: Phone width and keyboard

- **WHEN** the window is 360 pixels wide, or the member uses only a keyboard or a screen reader
- **THEN** the month, the day list and every action work without sideways scrolling, arrow keys move between days, and each day announces its date and number of events

#### Scenario: Add an event by choosing a day

- **WHEN** the member chooses a day and then New event
- **THEN** the form has that day, no repeat, and Private chosen, and says "Only you" or "Everyone in your household except guests" beside Save

#### Scenario: One moved pickup

- **WHEN** a member creates three weekly Berlin pickups starting March 21 2027 at 09:00 and moves March 28 to 11:00
- **THEN** refreshing in New York shows 04:00, 05:00 and 03:00 with no duplicate
- **AND** retrying a save with the same Idempotency-Key creates no second revision

#### Scenario: Save without a clear answer

- **WHEN** a save ends without an answer, or with 408, 409 while the first request still runs, 425, 429 or a server error other than 507
- **THEN** the form keeps what was entered, cannot be edited, and sends only the same request with the same Idempotency-Key again, so that no second event exists
- **AND** a new event is not repeated more than 23 hours after its first request: the form says to look for it in the calendar first

#### Scenario: Permission lost or revision changed

- **WHEN** access is denied during refresh or save with 403 urn:stube:problem:forbidden
- **THEN** the client clears all events, closes an open form and shows the problem
- **AND** switching to another household or account clears them as well
- **AND** after a stale write with 412 urn:stube:problem:precondition-failed the form shows the newer event and lists what the member had entered, and nothing is saved until they enter something and save again
- **AND** the list stays until a save succeeds, also when a second write is stale, and is shown when the event or its day is gone

#### Scenario: Signed out or offline while a form is open

- **WHEN** a save or a refresh behind an open form answers 401 urn:stube:problem:unauthenticated, or a refresh fails for a reason other than 403 or 404
- **THEN** the form stays open with everything that was entered
- **AND** after a 401 it says that the member is signed out, that nothing was saved, and how to sign in again

#### Scenario: Leave a form with something entered

- **WHEN** the member uses Back or Cancel, or closes the window, while the form holds something that is not saved
- **THEN** the form asks whether to discard it and keeps it until the member confirms
- **AND** once the member confirmed, nothing asks again about what they gave up
- **AND** Back from a form without changes returns to the event, or to the month from a new one, on a phone browser and in Hub
- **AND** Back closes an open question of the form first, and the form stays
- **AND** Back from the month leaves the calendar, however many forms were open before

#### Scenario: An answer to a delete is lost

- **WHEN** the connection drops or no answer arrives within 30 seconds of a confirmed delete
- **THEN** the question stays open and says that it is not known whether the event was deleted, and a repeated request deletes it at most once

#### Scenario: Open a repeating event

- **WHEN** a member chooses Edit on a day of a repeating event on web or in Hub
- **THEN** they choose between that day and all days before the form opens, and changing or deleting acts on that choice only

#### Scenario: An event the form cannot say in full

- **WHEN** a member opens an event with a rule or a reminder that the form cannot show, or fields that cannot be read
- **THEN** the form names the rule and the reminder as kept, sends only what the member changed, and offers only deletion when the fields cannot be read
