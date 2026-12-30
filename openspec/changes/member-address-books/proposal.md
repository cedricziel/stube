# Whole contacts, private and shared

## Why

Contacts shows a name and the first phone number. A person who keeps an address, a
birthday or two email addresses sees none of them in Stube, cannot delete anyone and
cannot bring in an existing address book except through a phone. Every contact is
visible to the whole household, so a therapist's or an employer's number has no
place here ([#2231](https://github.com/cedricziel/stube/issues/2231), part of
[#1828](https://github.com/cedricziel/stube/issues/1828)).

**Who benefits:** each member of a household, and first the one who wants to stop
keeping contacts with another service.

**Smallest useful outcome:** a contact saved by a phone shows all its numbers, email
addresses, address, birthday, company, notes and photo on web and in Hub (groups 1
and 2).

**Proof:** a member imports a complete contact export, reads why anything was left
out, finds a contact by any number or email address, corrects it, keeps a private
contact that no other member can find, sees both books on the phone, and takes
everything out again in one file that another address book opens.

## What Changes

- Show and edit several phones and emails, addresses, birthday, company, notes and a
  photo. Delete a contact.
- One private address book for each member beside the shared one, on web, in Hub, on
  the phone, over REST and MCP. The form says who can see a new contact. Move a
  contact between the books.
- Keep every property that Stube does not know, byte for byte.
- Import a complete `.vcf` export with many cards, in vCard 2.1, 3.0 or 4.0, with a
  preview and a report. Save one book as one `.vcf` file.

## Capabilities

### New Capabilities

- `member-address-books`: private and shared books, who can read them, and what
  happens when someone leaves.
- `contact-details`: the fields people see, change and search, and deleting.
- `contact-import`: import and export of a complete book.

### Modified Capabilities

None in `openspec/specs`. The unarchived change
[`shared-address-book`](../shared-address-book/proposal.md) is amended in place where
it says that private books stay outside Stube and that Contacts has one book and
one number for each contact.

## Impact

This is a module change in Contacts, plus one addition to the SDK:
`stube_sdk::collections`, the private and shared collections that
[`member-calendars`](../member-calendars/design.md) builds first. Two modules need
it, Calendar and Contacts. It is additive.

| REST under `/api/contacts/v1` | MCP tool |
| --- | --- |
| `GET /books` | `contacts_list_books` |
| `GET /cards` (more fields, `book`, `q`) | `contacts_list_cards` |
| `GET /cards/{name}` | `contacts_get_card` |
| `POST /cards` (all fields, `book`) | `contacts_create_card` |
| `PATCH /cards/{name}` | `contacts_update_card` |
| `DELETE /cards/{name}` | `contacts_delete_card` |
| `POST /cards/{name}/move` | `contacts_move_card` |
| `POST /books/{id}/import` | `contacts_import_cards` |
| `GET /cards/{name}/photo` | none, a documented `ParityExemption` for a binary file |
| `GET /books/{id}/export` | none, a documented `ParityExemption` for a file download |

`PUT /cards/phone` and `contacts_update_phone` stay and are marked deprecated. Web
and Hub use the same bundle, at `/contacts/cards`. Household and account exports
change. Unfinished paths stay listed in #1828.

Standards: RFC 2426 (vCard 3.0), RFC 6350 (vCard 4.0, import only), RFC 6352
(CardDAV), RFC 4918 (WebDAV), RFC 9457 (problems).

## Non-goals

Later steps, each needing its own decision:

- Finding and merging duplicates.
- Showing birthdays in Calendar. That is the change
  [`calendar-birthdays`](../calendar-birthdays/proposal.md).
- Contacts in household search.
- Editing contact groups. Cards that describe a group are kept and synced.
- More books for a member, and sharing one with chosen people. They come with
  [`several-lists`](../several-lists/proposal.md).
- Several versions of vCard on the phone connection, and incremental sync.

Connecting a phone from inside the app is
[#2230](https://github.com/cedricziel/stube/issues/2230).
