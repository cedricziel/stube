# Spec Delta

## Purpose

The calendar shows the birthdays of the contacts that a person can see, without anyone
entering them again and without showing a contact to anyone else.

## ADDED Requirements

### Requirement: Birthdays appear by themselves

Calendar SHALL show the birthday of every contact in the address books that the caller can see,
on its day each year, worked out from the contacts as they are at the time of the request.

#### Scenario: Same answer everywhere

- **WHEN** a member has a contact with a birthday in March in the shared address book and one in their private book, and asks for the days of March over REST, with `calendar_list_occurrences`, on web and in Hub
- **THEN** each shows both birthdays on their days, with the name of the contact and the calendar "Birthdays"

#### Scenario: Assistant that was connected before

- **WHEN** an assistant that still holds the tool list from before the update asks for the calendars and for days with birthdays
- **THEN** both answers match the schemas that it holds

#### Scenario: Corrected and removed

- **WHEN** the name or the birthday of a contact is changed on any surface or by a phone, or the birthday is removed
- **THEN** the next request shows the new name and day, or no birthday, in every year

#### Scenario: Contacts is off

- **WHEN** the household has Contacts off, or the server runs without it
- **THEN** the calendar works as before, without the entry "Birthdays" and without birthdays
- **AND** after Contacts is on again, both are back

#### Scenario: Contacts that were stored before

- **WHEN** a member with older contacts opens the calendar for the first time after the update
- **THEN** their birthdays appear, and while some are still being read the answer has `incomplete` true
- **AND** no `ETag` of a contact changes

#### Scenario: Contacts fails

- **WHEN** Contacts cannot answer
- **THEN** the events are returned with `incomplete` true, and no error text names a contact

### Requirement: Only for those who see the contact

A birthday SHALL be shown only to a caller who may see its contact at that moment, and Calendar
SHALL keep no copy of a contact's name or birthday.

#### Scenario: Private contact

- **WHEN** a member has a contact with a birthday in their private book or in a book that they added, and another member, a household owner, an admin or a guest asks for that month
- **THEN** none of them gets the birthday, over REST, over MCP or on a screen, and their number of birthdays does not count it

#### Scenario: Shared and not shared any more

- **WHEN** an address book becomes visible to a person, and later is not visible to them any more
- **THEN** its birthdays appear for them with the first change, and are gone with the second, in the next request

#### Scenario: Moved to another book

- **WHEN** a member moves a contact from the shared book to their private one
- **THEN** the birthday is gone for all others in the next request, and the member still sees it once

#### Scenario: Deleted

- **WHEN** a contact or its address book is deleted
- **THEN** its birthday is gone for everyone in the next request
- **AND** when the book is restored, the birthday is back for its owner

#### Scenario: Someone leaves

- **WHEN** a member leaves the household or is removed
- **THEN** they get no birthday of the household, and the birthdays of their private contacts are shown to nobody
- **AND** a member who becomes a guest sees only the birthdays of their own private book

#### Scenario: Another household

- **WHEN** a person belongs to two households and asks in one of them
- **THEN** they get no birthday of the other one

#### Scenario: An app that may only read the calendar

- **WHEN** a caller with `calendar:read` and without `contacts:read` asks for the calendars and the days
- **THEN** both answers are complete for the events, without the entry "Birthdays" and without any birthday
- **AND** a caller without `calendar:read` gets 403, also with `contacts:read`

#### Scenario: Nothing is left behind

- **WHEN** a member opens a month with birthdays, hides the entry and changes its colour
- **THEN** no table of Calendar, no CloudEvent, activity, audit entry or log line holds the name or the birthday of a contact, and search holds nothing beside what Contacts gave it before

### Requirement: The right day and age

Calendar SHALL give an age only when the year of birth is known, and SHALL show a birthday once
in every year from the day of birth on.

#### Scenario: Year known

- **WHEN** a contact was born on 12 April 1987 and a member asks for April 2027 and for April 1986
- **THEN** the birthday is on 12 April 2027 with `age` 40, and 1986 has none
- **AND** on 12 April 1987 itself `age` is null

#### Scenario: Year not known

- **WHEN** a contact has a birthday without a year, in any form that phones write
- **THEN** it is shown every year with `age` null, and no screen shows an age or a year

#### Scenario: 29 February

- **WHEN** a contact was born on 29 February 2000
- **THEN** the birthday is on 28 February 2027 with `age` 27 and on 29 February 2028 with `age` 28, once in each year

#### Scenario: Any time zone

- **WHEN** two people ask for the same day from different time zones
- **THEN** both get the birthday on the same date

### Requirement: One entry that each person can hide

The list of calendars SHALL have one entry "Birthdays" for each person who can read contacts,
which they can hide and give a colour for themselves only.

#### Scenario: Hide and show

- **WHEN** a member hides "Birthdays" over REST, with `calendar_set_display`, on web or in Hub
- **THEN** their screens show no birthdays on any device, and requests with `shown` leave them out
- **AND** nobody else's calendar changes

#### Scenario: Own colour

- **WHEN** a member gives "Birthdays" another colour, and repeats the request with the same `Idempotency-Key`
- **THEN** both answers are the same, and only they see that colour

#### Scenario: Somebody else's entry

- **WHEN** a member names the entry of another person in `display` or as `calendar`
- **THEN** the answer is 404 `urn:stube:problem:not-found`, as for an unknown calendar, and nothing changes

### Requirement: The contact is the place to change it

Calendar SHALL offer no way to change, move, delete, import or share a birthday, and SHALL lead
from a birthday to its contact.

#### Scenario: Open the contact

- **WHEN** a person chooses a birthday on web or in Hub
- **THEN** Contacts opens with that contact, and going back shows the calendar as it was

#### Scenario: Not offered

- **WHEN** a person creates, moves or imports an event on web or in Hub
- **THEN** "Birthdays" is not among the calendars to choose from, and with no other calendar to write into, none of the three is offered

#### Scenario: Refused changes

- **WHEN** a caller creates an event in the entry, moves one there, imports into it, exports, renames or deletes it, over REST or MCP
- **THEN** the answer is 404 `urn:stube:problem:not-found`, as for an unknown calendar, and nothing changes
- **AND** a change or deletion of an event with the ID of a contact gets the answer for an unknown event
- **AND** the core refuses a share of the entry, and nobody else gets access

#### Scenario: Phones that read the calendar

- **WHEN** a phone lists the calendars and events over CalDAV
- **THEN** it finds neither the entry "Birthdays" nor a birthday
