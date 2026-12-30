# Birthdays from Contacts in the calendar

## Why

People keep birthdays in Contacts, where a phone or an import put them. The calendar does
not know them, so whoever wants to see a birthday there enters it a second time, and again
after each correction. This belongs to
[#1829](https://github.com/cedricziel/stube/issues/1829) (Calendar) and
[#1828](https://github.com/cedricziel/stube/issues/1828) (Contacts).

**Who benefits:** each member who has contacts with a birthday, and first the one who plans
for the family.

**Smallest useful outcome:** a person opens the calendar and sees the birthdays of the
contacts that they can see, without typing anything.

**Proof:** with synthetic data, a member saves a contact with a birthday in the shared
address book and one in their private book. They see both in the calendar, with the age
where the year is known. Another member sees only the first. After the first contact moves
to the private book, the other member sees none. An assistant gives the same answers.

## What Changes

- The calendar shows a birthday on its day each year, for every contact in the address
  books of the person who looks. It is worked out for each request from the contacts as
  they are now. Calendar stores no name and no date of a contact.
- The list of calendars has one more entry, "Birthdays". Each person can hide it and give it
  a colour, as for the other calendars. It is shown from the start.
- A birthday cannot be changed in the calendar. Choosing it opens the contact.
- `GET /occurrences` and `calendar_list_occurrences` return birthdays between the events.
- Contacts notes the birthday of each card beside its name, so that no list reads whole
  cards.
- The module SDK gets a way for one module to offer dates and for another to read them, as
  the person who asks. Neither module knows the other's code.

## Capabilities

### New Capabilities

- `calendar-birthdays`: which birthdays a person sees in the calendar, on which day, with
  which age, how they hide them, and what happens when a contact or the access changes.

### Modified Capabilities

None in `openspec/specs`. Three unarchived changes are amended in place, see
[Spec amendments](design.md#spec-amendments).

## Impact

A change of the modules Calendar and Contacts, and one addition to the core and the SDK. Two
modules need the addition: Contacts offers birthdays, and Calendar reads them. Without it one
module would have to call the other, or keep copies of private contacts.

No new REST route and no new tool. These change by added fields and values only:

| REST | MCP tool | Change |
| --- | --- | --- |
| `GET /api/calendar/v1/calendars` | `calendar_list_calendars` | The entry with the new field `birthdays` |
| `GET /api/calendar/v1/occurrences` | `calendar_list_occurrences` | Days with the new field `birthday` |
| `PATCH /api/calendar/v1/calendars/{id}/display` | `calendar_set_display` | Accepts the entry |

Web and Hub use the same bundle, at `/calendar/agenda`. A birthday opens
`/contacts/contact/{id}`, which exists.

Standards: RFC 6350 (`BDAY`), and the form without a year that phones write in vCard 3.0. No
standard says how a birthday becomes a day of a calendar, or what happens to 29 February in
other years. Design decision 5 does.

## Non-goals

- Birthdays over CalDAV, see design decision 7.
- Reminders. Stube sends none itself, and a birthday has none.
- Anniversaries and other dates of a contact, name days and dates of death.
- Birthdays in the search of the calendar. Search finds the contact.
- Birthdays in the export of the calendar. They are in the export of the contacts.
- Entering a birthday from the calendar, and events that people entered themselves before:
  they stay, and Stube does not compare them with contacts.
- Joining two cards of one person. Each card has its own entry.
- Sharing an address book with chosen people. Contacts cannot do that yet. The rule here
  covers it once it can.
- Due dates of tasks or of bills in the calendar.
