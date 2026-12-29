# Design

## Context

Contacts stores one vCard 3.0 in each row of `m_contacts.cards`, exactly as it was
sent, addressed by its CardDAV name (`href`). All rows belong to the household. The
list reads each whole card, which may hold a photo of up to 1 MiB, and so returns 15
at a time.

## Goals / Non-Goals

Goals: a person can move their real address book in, use it daily and take it out
without loss, and private contacts stay private on every path inside the product.
Non-goals are in the proposal.

## Decisions

### 1. Private and shared books follow Calendar's design

Decisions 1 to 5 of [`member-calendars`](../member-calendars/design.md) apply with
"book" for "calendar" and "contact" for "event":

- The type `contacts/book` has an `owner` relation for a private book and a `member`
  relation for the shared one. No household role leads to a private book.
- `book_id IS NULL` means the shared book, so existing contacts stay shared and
  connected phones keep `/dav/contacts/household/`, its names and ETags. The private
  book appears as `/dav/contacts/private/`.
- Unknown, foreign and moved contacts get the same 404. UIDs, names, limits and
  counts are for each book. Contacts emits no CloudEvents, writes no activity or
  notification, and logs no names or numbers. It writes one search document for each
  contact, with the book as its audience, and search leaves out other people's before it
  ranks, counts or cuts a page (`search-everywhere` D1 and D2).
- Private books are created for every current member except guests at once, or on
  joining, so the authorization audit does not show who uses Contacts.
- Moving makes a new contact with a new name and ETag. The MCP tool uses
  `always_confirm`, and so does `contacts_import_cards`, whose prompt names the
  target book: a standing approval must not fill the shared book.
- A guest keeps a private book they have. After someone leaves, nobody can read it,
  it returns to the same account within 30 days, and is then deleted.
- Whoever runs the server can reach the stored data outside the product.

### 2. The common part moves into the SDK

`stube_sdk::collections` takes over Calendar's `collections.rs`: the authorization
type, creating the shared row and every member's private one with their tuples, opening one
with a permission check, and the handler and daily job for members who leave. A module
names its table and type. The table needs the columns `household_id`, `id`,
`account_id` and `left_at`, as the SDK's default purge already relies on
`household_id`.

It is a library on top of `ctx.authz()`, transactions and events. It adds no host
service, so the WIT interface does not change; a component would compile it in. The
module contract gets a new minor version. Calendar switches to it in the same pull
request, and its tests stay as they are.

Alternative: a copy in Contacts. Rejected. This code decides who reads private data,
and a fix would have to reach both copies.

### 3. Contacts keep their CardDAV name as address

The name is unique in a book and safe in a path. REST uses `/cards/{name}?book={id}`
and MCP the fields `card` and `book`, with the global ID of the book in MCP. `POST
/cards` needs `book` once private books exist (group 8): a contact is never shared
because a field was left out. Reading without `book` means the shared book, as today.
The list also takes `book=all` for every book of the caller, so that one search and one
cursor cover both; the web and Hub screens use it. A screen link names the book and the
contact, and a link from before private books, with the name alone, opens a shared one.

### 4. vCard 3.0 is stored and served. 4.0 and 2.1 are converted on import

CardDAV requires 3.0, and phones that know only 3.0 cannot read a 4.0 card. Serving
both means converting on each request, with ETags for each version. So:

- CardDAV keeps advertising 3.0 only and refuses others with
  `supported-address-data`.
- Import reads 2.1, 3.0 and 4.0. A 3.0 card keeps its content lines. `stube-vcard` writes
  the others as 3.0, one line at a time. Only lines that 3.0 writes in another way change:
  quoted-printable, character sets, bare types and escapes of 2.1, `data:` photos, `tel:`
  addresses, quoted lists of types and `PREF=1` of 4.0. Every other line keeps its content,
  also one that Stube does not know. Properties that 3.0 does not define, such as `GENDER`,
  stay as extension lines, which RFC 2426 allows. A second `FN` or `N`, which only 4.0
  allows, becomes `X-ALTERNATE-FN` or `X-ALTERNATE-N`. The report says how many cards were
  converted.
- A birthday without a year uses the form phones already write in 3.0.
- Where a line is folded may change in converted cards. Line ends become CRLF in all.
- Text is never guessed. A card with an unknown character set, or whose bytes do not fit
  the one it names, is left out and reported. Decoded text cannot start a line or a
  property, because its line breaks are escaped.

- The import route takes no `Idempotency-Key`. A repeat is safe by content: the book is
  locked, each card is compared by its UID and lines, and a card without a UID gets the
  same one every time. The key would make the gateway read the file before anyone checked
  the book. The tool keeps the key, because its text arrives with the call.
- One import holds at most 64 MiB, and the server reads two files at a time.
- A file can take minutes to arrive. So access is asked again from the current membership
  before anything is stored, and not from the role that the request began with.

Revisit when common phones offer 4.0 over CardDAV.

**Why not `calcard-next`.** The design planned to convert with it. A trial of version 4.0.0
on December 28, 2026 lost data: `TZ:+0030` became `Z`, a line break in a 2.1 note became
the text `\r\n`, an unknown escape lost its backslash, and the parts of a structured `X-`
property were joined into one text. It is also a fork of seven weeks with one maintainer.
The converter needs `encoding_rs` for character sets, which the server already contained.

### 5. Fields are a projection. A change replaces only its lines

A new helper crate `stube-vcard` reads the fields from the lines that
`stube-content-lines`, from `member-calendars`, finds. The parser moves out of the
module. Only stored 3.0 cards are read here, and an edit needs the exact line of each
value, which a general parser does not give. Group 11 adds the converter of decision 4.

| Field | Property |
| --- | --- |
| Name parts and display name | `N`, `FN` |
| Phones, emails with label | `TEL`, `EMAIL`, `TYPE`, grouped `X-ABLabel` |
| Addresses with label | `ADR` |
| Birthday, with or without year | `BDAY` |
| Company, job title | `ORG`, `TITLE` |
| Notes | `NOTE` |
| Photo | `PHOTO` with inline data |
| Shown only: nickname, role, department, websites, messengers, profiles, other dates, related people | `extras` |

Each phone, email and address is returned with an `id`, its position in this
revision. `PATCH` with `If-Match` takes the whole list of a kind: an entry with an `id`
keeps its line unless its value or label changed, one without is added, a missing one
is removed with its group lines. Fields that the request does not name keep their
bytes. A value that Stube cannot read safely is named in `unreadable`, shown as "Saved
by another app" and cannot be edited.

The answer to a change shows the whole contact, and its conditions tell which contacts
exist. So `PATCH`, the older phone route, a CardDAV `PUT` and their replays need
`contacts:read` as well as `contacts:write`. Creating and deleting need only
`contacts:write`: a new contact gets a name of its own, and a deletion says no more than
that its condition failed. A change that leaves the card as it was keeps the revision.

`REV`, the time of the last change, is updated when the card has one, because phones may
take the older time as the older contact. A card without one gets none. With an address
also goes what described it before: a formatted `LABEL`, and `X-ABADR` when the country
changes.

An approval question names the contact, not only its CardDAV name. The core asks the
module through `Module::call_target` with the caller's own authorization, because
contacts have no global ID that an `ObjectResolver` could name. A caller who may not read
contacts sees the CardDAV name.

Cards that describe a group are kept, synced and exported, and left out of the list.

### 6. Photos

Only JPEG, PNG, GIF and WebP by their first bytes are shown, with `nosniff`, a
sandbox policy, `same-origin` and `private, no-cache`. A photo that is only an address
is kept and never fetched. The form scales a chosen picture to 512 pixels in the
browser and sends it in `PATCH`, at most 512 KiB, so that a card with a photo stays
below its 1 MiB limit.

### 7. A list that is fast with many contacts

A `summary` column holds name, phones, emails, company and whether there is a photo. It
is written with the card. The first list or search fills it for older rows, 15 cards in
each transaction and for at most 10 seconds. If more are left, the list shows the
contacts read so far, and the next one goes on, so that a request never reaches the
30-second limit. A release build read 5,000 cards, 499 of them with a photo of 500 KB,
in 1.8 seconds. A card that cannot be read counts as "Unreadable contact". A
daily job would leave the first list as slow and need a new capability for work that
happens once. The list returns up to 200 contacts in a page, sorted by name without its title, and
`q` finds text in any of these fields, with numbers compared by digits.

A book holds 10,000 contacts instead of 2,000. A full CardDAV list is then about 3 MB,
which needs no incremental sync.

### 8. Import and export

As in `member-calendars` decisions 10 and 11: a dry run that stores nothing, then the
same request again, one transaction, a report with line, name and reason, and existing
contacts kept unless the person chooses to replace them. A contact without a UID gets
one derived from its bytes. A missing `FN` or `N` is filled from the other, the
company or the email address, and reported. A file has at most 64 MiB, 10,000 cards,
1 MiB for each card and 5,000 content lines in a card, where a folded line such as a photo is one. MCP takes up to 1 MiB.

`GET /books/{id}/export` returns the stored cards in one `.vcf`. The account export
holds the private book as `contacts/private.vcf`. The household export holds the
shared book and the fixed note that private books are left out. Hub saves the file
with the system dialog, through an `ObjectResolver` for `contacts/book`.

## Data

Schema `m_contacts`, schema-only migrations:

```sql
CREATE TABLE books (household_id uuid, id uuid, account_id uuid, left_at timestamptz,
    PRIMARY KEY (household_id, id), UNIQUE NULLS NOT DISTINCT (household_id, account_id));
ALTER TABLE cards ADD COLUMN summary jsonb, ADD COLUMN book_id uuid;  -- null: the shared book
-- PRIMARY KEY (household_id, href) and UNIQUE (household_id, uid) become
-- UNIQUE NULLS NOT DISTINCT (household_id, href, book_id) and (household_id, uid, book_id),
-- so that a lookup by name or UID uses the index in either book
```

Every table has forced row-level security.

**Rollback.** Restore the pre-upgrade backup and start the previous binary. Do not
start the previous binary on the new data: it would treat private contacts as shared.
It refuses to start on a migration it does not know. Export what was added since
first.

**Events.** Emits none. Consumes the three membership and account events that
Calendar consumes. **On disk.** Exports hold vCard 3.0 files. **Capabilities.** The
manifest adds `events` and `jobs` with private books (group 9).

## Problems

| Type | Status | When |
| --- | --- | --- |
| `urn:stube:problem:validation` | 400 | Unreadable card, bad fields, no `book` on creation, missing `If-Match` |
| `urn:stube:problem:forbidden` | 403 | Missing scope, or a guest without a private book |
| `urn:stube:problem:not-found` | 404 | Unknown, foreign or moved book or contact, or no photo |
| `urn:stube:problem:conflict` | 409 | The book already holds this UID |
| `urn:stube:problem:precondition-failed` | 412 | Someone saved a newer version |
| `urn:stube:problem:payload-too-large` | 413 | Card, photo or file above its limit |
| `urn:stube:problem:insufficient-storage` | 507 | The book holds 10,000 contacts |

A CardDAV resource that a program named `phone` cannot be read, changed or deleted
through REST, because `/cards/phone` is the older route. The list, MCP and CardDAV
show it. Stube's own names end in `.vcf`, and so do those of known phones.

CardDAV answers with its own status codes and XML preconditions.

## Risks / Trade-offs

- A person may save a private contact to the shared book. New contacts start in the
  private book, and the form names the audience next to Save. Phones choose their own
  default account, which the guide covers.
- Converted cards are not byte for byte those of the file. Tests compare every
  property, and the person keeps their original file.
- Requiring `book` on creation breaks callers that relied on the shared default. They
  get a 400 instead of publishing.
- Compatibility with real phones is shown only by the open two-phone check.
