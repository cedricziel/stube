# Proposal

## Why

A member remembers a word and not the app it is in. The dentist's name may be in the calendar, in the contacts, in a note or on a letter. Today the launcher on the web and **Search** in Hub find files, notes, photos, albums, music and tasks. They never find an event or a contact, and nothing says so ([#1832](https://github.com/cedricziel/stube/issues/1832)).

Events and contacts were left out on purpose. Each member has a private calendar and a private address book, and nobody else may learn that an item in them exists. One search for everything is only acceptable when it keeps that promise.

## What Changes

Who benefits: every member who looks for something. The smallest usable outcome is group 1: whatever search finds today says what it is and opens in Hub too. The proof at the end is one search for a synthetic dentist, by two members, on the web and in Hub. Each sees the shared event, the shared contact and their own private items, and nothing hints at the other's.

- **Notes:** a note is called a note and opens in Files.
- **Contacts:** a member finds a person by name, company, number, address or note, and opens the contact.
- **Events:** a member finds an event by title, place or note, sees its next day, and opens that day in Calendar.
- **Privacy:** an event or a contact takes its audience from its calendar or address book, at the moment of the search. Items the person may not see are left out before anything is ranked, counted or shown.

### What is indexed today

| Kind | Found by | Web | Hub |
| --- | --- | --- | --- |
| Files and folders | name, text of text files and PDFs, words on scanned PDFs | opens | opens |
| Notes (`.md` files) | name and text, as files | opens as a file | opens as a file |
| Photos and photo albums | names, dates, places, titles | opens | opens |
| Tracks, albums, artists | names | opens | opens |
| Playlists | name; nobody can make one yet (`music` groups 16 and 17) | no page | "Some results can't be opened in Hub." |
| Lists, tasks, chores | title | opens | opens |
| Events, calendars | not indexed | – | – |
| Contacts, address books | not indexed | – | – |

## Core or module

Calendar and Contacts each index their own items. The core and `stube-sdk` gain one thing: a search source whose items take their audience from a collection. Two modules need it, Calendar and Contacts, and it serves a cross-cutting concern, authorization in search.

## REST and MCP

No route and no tool is added. `GET /api/v1/search` and `core_search` return the new types `calendar/event` and `contacts/card`, from one service and one check. A caller needs `core:read` and `calendar:read` or `contacts:read`, as for the other modules. An assistant that a member lets read the calendar finds that member's private events, as it can read them today.

No standard exists for a search across apps. The stored items stay iCalendar (RFC 5545) and vCard (RFC 6350), and errors stay RFC 9457 problems.

## Non-goals

- Search without a connection, and words in photos.
- Hiding the text from whoever runs the server. See design D8.
- A search field inside Calendar. The launcher and Hub's **Search** are the entry points.
- People named in an event as participants, and attachments of events.
- Finding events by date words such as "next Tuesday".
- Saved searches, suggestions while typing beyond today's, and a history of searches.

## Capabilities

### New Capabilities

- `household-search`: what one search finds, how a result opens, and who never learns of it.

### Modified Capabilities

None archived. This change amends open changes in the pull requests that change the rule:

- `member-calendars` design decisions 1 to 5 and the requirement "Only the owner reads a private calendar". See design D7.
- `member-address-books`, which refers to those decisions.
- `search-and-activity` design D1 and D5: sources with an audience.
- `several-calendars`: an added calendar is an audience too.

## Impact

`stube-search` (one migration), `stube-sdk` (module contract, additive), Calendar and Contacts (one migration each), the launcher, Hub's search page, and the guides.
