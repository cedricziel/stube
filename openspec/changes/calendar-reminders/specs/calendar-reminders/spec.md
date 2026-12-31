# Spec Delta

## Purpose

A person sets a reminder for an event in Stube, and the devices that have the calendar ring for
it.

## ADDED Requirements

### Requirement: Reminders of an event

The system SHALL let whoever can change an event read and set its reminders in the form,
through REST and through MCP, and SHALL store them in the event as alarms that calendar
programs understand. Stube itself SHALL NOT send them.

#### Scenario: A reminder from Hub reaches the phone

- **WHEN** a member adds an event with a reminder 10 minutes before in Hub, on the web, through `POST /api/calendar/v1/events` or `calendar_create_event`
- **THEN** a connected phone gets the event at its next refresh with one alarm 10 minutes before the start
- **AND** reading the event returns `minutes_before_start` 10 on every surface

#### Scenario: Whole days

- **WHEN** a member adds a whole-day event with a reminder 1 day before at 9:00
- **THEN** the alarm is 15 hours before midnight of the first day, by the clock of the device

#### Scenario: Values that cannot be stored

- **WHEN** a request names a time outside the limits, two reminders at the same time or a sixth new one
- **THEN** the answer is 400 `urn:stube:problem:validation` at that entry, and the event stays

#### Scenario: Without the right to change

- **WHEN** a member who can only see the calendar, a guest or a member of another household sets a reminder
- **THEN** the member gets 403 `urn:stube:problem:forbidden`, the others get what they get for any change of that event, and the event stays

### Requirement: Keep what another app set

The system SHALL show each reminder that rings, and SHALL keep the bytes of every alarm that a
change does not name. This SHALL NOT cover an event read from a subscription feed: Stube SHALL
read and classify the original text first, then take its alarms out of each accepted event
before it is compared and stored. An unclosed alarm SHALL stop at its event or the next
calendar part.

#### Scenario: A feed with alarms

- **WHEN** a subscription feed has an event with an alarm
- **THEN** the stored event has no `VALARM`, and its other lines are those of the feed
- **AND** an alarm without an end does not hide a private mark or the next event

#### Scenario: A time that is no choice

- **WHEN** a phone set a reminder 25 minutes before and a member opens the event
- **THEN** the form shows "25 minutes before", and saving a new title leaves the alarm byte for byte the same

#### Scenario: A reminder the form cannot say

- **WHEN** an event has an alarm at a fixed time, after its end or by email
- **THEN** the form and both APIs show it as set by another app, and it stays until the member removes it

#### Scenario: An alarm that never rings

- **WHEN** an event has only an alarm with `ACTION:NONE`
- **THEN** no reminder is shown, and the alarm stays in the file

### Requirement: Say who is reminded

The form SHALL say that the reminder rings on devices that have the calendar and not in Stube,
and SHALL say when other people are reminded too.

#### Scenario: A shared calendar

- **WHEN** a member sets a reminder for an event in Household or in a calendar that others have
- **THEN** the line below it says that it rings for everyone who has the calendar

#### Scenario: Move to a shared calendar

- **WHEN** a member moves an event with a reminder to a calendar that others have
- **THEN** the question says that its reminder will ring for them too

#### Scenario: An assistant sets one for others

- **WHEN** an assistant adds a reminder to an event in a calendar that others have
- **THEN** the person is asked before the change, and the question names the reminder and that it rings for the others too
- **AND** a reminder that gets another time asks in the same way
- **AND** removing or keeping a reminder adds no question of its own

#### Scenario: The standing choice does not cover it

- **WHEN** the person ticked "Let it delete or overwrite without asking me", and the assistant calls `calendar_create_event`, `calendar_update_event` or `calendar_put_event` so that a new reminder, or one with another time, rings for others
- **THEN** the person is asked all the same, and nothing is stored until they agree
- **AND** the same change without a reminder runs without a question

#### Scenario: An assistant sends the event as text

- **WHEN** `calendar_put_event` holds an alarm that rings and that the stored event does not have, for a calendar that others have
- **THEN** the person is asked, and the question names the reminder
- **AND** a text whose ringing alarms are all stored already asks as the tool does without them

#### Scenario: The app cannot ask

- **WHEN** an app that cannot ask sets a reminder that rings for others
- **THEN** the answer is 403 `urn:stube:problem:mcp:confirmation-required`, nothing is stored, and the text does not name the standing choice

#### Scenario: An assistant moves an event with a reminder

- **WHEN** an assistant calls `calendar_move_event` for an event with a reminder, to a calendar that others have
- **THEN** the question, which this tool always asks, says that the reminder will ring for them too

#### Scenario: An assistant adds an event with a reminder for others

- **WHEN** an assistant calls `calendar_create_event` with a reminder in Household or in a calendar that others have
- **THEN** the person is asked first, and nothing is stored until they agree
- **AND** without a reminder, or in a calendar that only the caller has, the event is added without a question
- **AND** an unknown calendar and one that the caller may not see get the same answer, so it does not tell whether the calendar exists

#### Scenario: The calendar is shared while the question waits

- **WHEN** the person agrees to a change, a text or a move that sets a reminder, and others got the calendar after the question was asked
- **THEN** that yes does not count, nothing is stored, and the next question says that the reminder rings for them too

### Requirement: Reminders of a repeating event

The reminders of a series SHALL be for every day of it, and one day SHALL be able to have its
own.

#### Scenario: Only this day

- **WHEN** a member changes the reminder of one day of a weekly event
- **THEN** only that day has the new one, and the alarms of the series keep their bytes

#### Scenario: All days

- **WHEN** a member changes the reminder of a series in which two days were changed one by one
- **THEN** those two days keep their own reminders, and the form says that there are two

#### Scenario: Whole day switched on

- **WHEN** a member turns an event with a reminder 10 minutes before into a whole-day event
- **THEN** the form shows that it now rings the day before at 23:50, and saves nothing else without being asked

#### Scenario: Whole day switched off

- **WHEN** a member turns a whole-day event with a reminder on the day at 9:00 into an event with a time
- **THEN** the form says that it would ring 9 hours after the start, and asks for another time or its removal before it saves

#### Scenario: An app changes the kind of event

- **WHEN** a request through REST or MCP makes the same change and gives that reminder no other time, or does not name it at all
- **THEN** the answer is 400 `urn:stube:problem:validation` at that reminder, as `/reminders/N` in the list of the request or, without one, in the list of the event, and the event stays
- **AND** a request whose list leaves the reminder out removes it and is stored

#### Scenario: A phone changes the kind of event

- **WHEN** a phone stores the same change
- **THEN** the event is stored as sent, and the form and both APIs show a reminder 9 hours after the start
