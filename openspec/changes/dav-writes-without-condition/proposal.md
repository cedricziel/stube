# Keep what a person types in Thunderbird

## Why

Thunderbird sends contact changes without saying which version they replace, and new contacts
as vCard 4.0. Stube refuses both, and Thunderbird does not always show it
([#3681](https://github.com/cedricziel/stube/issues/3681)):

| | What a person does in Thunderbird | Today |
| --- | --- | --- |
| A | Changes or deletes a contact | 428, and the change is lost. One made offline also stops the rest of that book from syncing |
| B | Adds a contact | 403, and the contact is never in Stube |
| C | Chooses "Submit my changes anyway" for an event | 428, and the change is lost |

Accepting these writes alone would move the loss: an old copy on a laptop could replace a
newer contact without a trace. So Stube accepts them and keeps what they replaced.

**Who benefits:** a member who keeps contacts and events in Thunderbird on a computer, and
everyone who shares a book or calendar with them.

**Smallest useful outcome:** a contact added in Thunderbird is in Stube (group 1).

**Proof:** with Thunderbird 153 and synthetic data, a person adds, changes and deletes a
contact, online and offline, and finds each change on the web. Under **Recently deleted** they
bring back the version that Thunderbird replaced and the contact that it deleted. The same
for an event after "Submit my changes anyway".

## What Changes

- CardDAV and CalDAV `PUT` and `DELETE` without `If-Match` and `If-None-Match` are accepted.
  With either header every answer stays as it is today.
- CardDAV accepts a vCard 4.0 card in such a `PUT` and stores it as 3.0, as the file import does.
- Contacts and Calendar keep for 30 days: each contact and event that was deleted, whichever
  way, and each version that a write without a condition replaced.
- **Recently deleted** for each address book and calendar, on web, in Hub, over REST and MCP.

| REST | MCP |
| --- | --- |
| `GET /api/contacts/v1/books/{id}/deletions` | `contacts_list_deletions` |
| `POST /api/contacts/v1/books/{id}/deletions/{deletion}/restore` | `contacts_restore_card` |
| `GET /api/calendar/v1/calendars/{id}/deletions` | `calendar_list_deletions` |
| `POST /api/calendar/v1/calendars/{id}/deletions/{deletion}/restore` | `calendar_restore_event` |

## Capabilities

### New Capabilities

- `contacts-without-condition`: CardDAV and CalDAV writes that name no version.
- `recently-deleted-contacts`: what is kept of contacts, who sees it, and restoring it.
- `recently-deleted-events`: the same for events.

### Modified Capabilities

The unarchived changes `shared-address-book`, `member-calendars` and `household-calendar` are
amended in place, see [Spec amendments](design.md#spec-amendments).

## Impact

A module change in Contacts and Calendar with one migration each. The SDK gains one additive
helper that Tasks has today and that Contacts and Calendar need: who saw a deletion. No core
change. Standards: RFC 4918, 4791, 6352, 9110, 6350 and 2426. HTTP does not require a
condition on `PUT`; RFC 6585 lets a server ask for one.

## Non-goals

- Versions of ordinary edits on web, in Hub, by an assistant or by a phone that names the
  version. They refuse to overwrite a newer version, so nothing is lost there.
- Undoing a deletion of single days of a series. The series stays and is an ordinary edit.
- Merging two versions of a contact, restoring many at once, and emptying **Recently deleted**.
- Sending vCard 4.0 to clients, and accepting it in a write that names a version.
- A setting to switch any of this off.
