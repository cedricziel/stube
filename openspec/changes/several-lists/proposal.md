# Several task lists and address books

## Why

In Calendar each person will have a private calendar, the household's one and any others
they add ([`several-calendars`](../several-calendars/proposal.md)). Tasks and Contacts do
not work that way yet:

| | Today | Missing |
| --- | --- | --- |
| **Tasks**, a module of its own | Shopping, Chores and any number of named lists. Everyone except guests sees and changes all of them. Web, native Hub screens, REST and MCP | A private list, moving a task, adding many items at once, and the phone. Someone who plans a present cannot write it down here |
| **Contacts** | One private and one shared book on web, in Hub and on the phone, and moving between them | More books. The club's 80 numbers sit between the family's |

**Who benefits:** each member of a household, and first the one who shops for the others and
keeps a list of their own.

**Smallest useful outcome:** a member writes a task into **Private** on web or in Hub, and
nobody else finds it (groups 1 and 2). Each later group adds one thing a person can do.

**Proof:** with synthetic data, a member pastes twelve items into Shopping, moves one to
Private, adds a list "Move house" and a book "Club", shares each with one chosen person,
finds all of them on the phone, ends the shares, and restores a deleted list. The chosen
person then gets the answer for an unknown list or book everywhere.

## What Changes

- **Tasks:** a list **Private** for each member beside the household's lists. Up to 20 lists
  of one's own. Move a task. Add many items at once by pasting them. All lists in the
  phone's reminders app.
- **Contacts:** up to 20 books of one's own beside Private and Household, on web, in Hub and
  on the phone. Import, export and moving a person work with each.
- **Both, as in Calendar:** only you see what you add. Delete it with what is in it and
  restore it for 30 days. Share it with chosen people or the household, to see or to change.
- A shopping list is an ordinary list. Nothing marks it as one.

## Capabilities

### New Capabilities

- `several-task-lists`: private and added lists, moving, adding many items, and the phone.
- `several-address-books`: added books, moving between them, and the phone.

### Modified Capabilities

- `task-lists`: speaks of the household's lists. A person has others beside them.

The unarchived changes `member-address-books` and `tasks-corrections` are amended in place,
see [Spec amendments](design.md#spec-amendments).

## Impact

This is a module change in Tasks and Contacts, plus two additions to the SDK in
`stube_sdk::collections`. Both are additive:

- `Added`, the code that Calendar has for calendars that a person adds. Calendar, Contacts
  and Tasks need it.
- `Collections::private_only`, because the household's part in Tasks is many lists and not
  one. Tasks alone needs this option of existing shared code.

Sharing uses the core routes and tools that group 8 of `several-calendars` opens for more
modules.

| REST | MCP tool |
| --- | --- |
| `GET /api/tasks/v1/lists` (`kind`, `tasks`, `deleted`) | `tasks_list_lists` |
| `POST /api/tasks/v1/lists` (`kind`) | `tasks_create_list` |
| `PUT`, `DELETE /api/tasks/v1/lists/{id}` | `tasks_rename_list`, `tasks_delete_list` |
| `POST /api/tasks/v1/lists/{id}/restore`, `/take-over` | `tasks_restore_list`, `tasks_take_over_list` |
| `GET /api/tasks/v1/lists/{id}/deletions` | `tasks_list_deletions` |
| `POST /api/tasks/v1/shopping/batch` | `tasks_add_items` |
| `POST /api/tasks/v1/shopping/{id}/move`, `/chores/{id}/move` | `tasks_move_item`, `tasks_move_chore` |
| `GET /api/contacts/v1/books` (`name`, `contacts`, `deleted`) | `contacts_list_books` |
| `POST /api/contacts/v1/books` | `contacts_create_book` |
| `PATCH`, `DELETE /api/contacts/v1/books/{id}` | `contacts_update_book`, `contacts_delete_book` |
| `POST /api/contacts/v1/books/{id}/restore`, `/take-over` | `contacts_restore_book`, `contacts_take_over_book` |

Entry points: **Tasks** on web and the native Tasks screens in Hub; **Contacts**, one bundle
for web and Hub. Phones use `/dav/tasks/` and `/dav/contacts/`, which stay exempt from MCP
as protocols. Unfinished paths stay listed in
[#1830](https://github.com/cedricziel/stube/issues/1830) for Tasks and
[#1828](https://github.com/cedricziel/stube/issues/1828) for Contacts.

Standards: RFC 4791 (CalDAV), RFC 5545 (`VTODO`), RFC 6352 (CardDAV), RFC 3744
(privileges), RFC 4918 (WebDAV), RFC 9457 (problems).

## Non-goals

- Colours. They tell events apart that lie on one page. A task list is open alone, and a
  contact says its book.
- Renaming Private, Household, or who sees them. Turning a household list into one's own.
- Due dates, notes, reminders and other intervals for tasks on web and in Hub. What a phone
  saves of these is kept.
- Sorting tasks or lists by hand, shops, amounts and suggestions.
- Private and added lists and books in household search. Contacts and Calendar are not in it
  either.
- One contact in two books, and finding duplicates.
- Creating, renaming or deleting a list or book from the phone.
- Guests as chosen people, links, and deleting for good before 30 days are over.
