# Spec Delta

## Purpose

Lets any part of the system render an object of any module from its global ID (search results, activity, notifications, shares, a calendar event linking a contact), without modules calling each other.

## ADDED Requirements

### Requirement: Modules resolve their own object types

A module SHALL be able to contribute one resolver per object type it owns that turns global IDs into summaries with `id`, `type`, `title`, optional `subtitle`, `icon` (a name from the shared icon set), optional `mime`, `updated_at`, `deep_link` (a client route) and optional `web_url`. Only one resolver per type SHALL exist.

#### Scenario: Summary of a contact

- **WHEN** a resolver for `stube:contacts:contact` resolves a contact named "Ada Lovelace"
- **THEN** the summary has that `id`, `type` = `contacts/contact`, `title` = "Ada Lovelace", an `icon` name and a `deep_link`

### Requirement: A summary says when its path starts in the person's own space

A summary SHALL carry `in_own_space` with the value `true` when its `subtitle` is a path that starts in the own space of the person asking, and SHALL leave it out otherwise, so that a client can name that space in the person's language. `subtitle` itself SHALL NOT change with the language.

#### Scenario: One file, two people

- **WHEN** a member resolves a file in their own space, and another member whom that whole space is shared with resolves the same file
- **THEN** only the first summary has `in_own_space`

### Requirement: A summary says whose space somebody else's files are in

A summary of an object in the own space of somebody else SHALL carry `shared_space` with the `folders` down to the object and, for the whole space, `itself`. It SHALL carry `owner_name` only when the reader may see the names of the household's members and the owner is one, and never for the visitor of a link. Without it `title` and `subtitle` SHALL say `Shared files`.

#### Scenario: A file in the space of another member

- **WHEN** Robin shares their whole space with another member, who resolves a file in its folder `Contracts`
- **THEN** the `subtitle` is `Robin › Contracts`, `owner_name` is `Robin` and `folders` is `["Contracts"]`

#### Scenario: The owner is gone or unknown

- **WHEN** the account of the owner is deleted, or is not a member of the household
- **THEN** the `subtitle` is `Shared files › Contracts` and there is no `owner_name`

#### Scenario: A link's visitor

- **WHEN** the visitor of a link to the whole space resolves an object in it
- **THEN** neither the name nor the ID of the owner is in the answer

### Requirement: Clients word somebody else's space from its parts

A client SHALL name the space in the reader's language from `shared_space` and SHALL NOT take `subtitle` apart.

#### Scenario: A name that looks like a path

- **WHEN** the owner is called `Robin › K/S` and a German reader sees a file in the folder `Contracts` of their space
- **THEN** the line is `Robin › K/S › Contracts`, and the folder is `Contracts`

### Requirement: A summary can carry the parts of its subtitle

A summary MAY carry `line` with the parts its `subtitle` shows: `day`, `time`, `zone`, `about`, `place` (`private`, `household` or `named`), `place_name`, and `untitled` when `title` is the module's own word. A client can then say them in the reader's language. Parts and `subtitle` SHALL come from the same values. A part that the subtitle does not show SHALL be left out. `title` and `subtitle` SHALL NOT change with the language.

#### Scenario: An event at a time

- **WHEN** a member finds an event on 5 January 2027 at 14:00 in the household's calendar
- **THEN** `line` has `day` = "2027-01-05", `time` = "14:00" and `place` = "household", and the English `subtitle` stays

#### Scenario: A module that sends no parts

- **WHEN** a module does not set `line`
- **THEN** the summary has no `line`, and clients show its `subtitle`

#### Scenario: Somebody without access

- **WHEN** a member searches for an event in a calendar they cannot view
- **THEN** they get neither its `subtitle` nor its `line`

### Requirement: Clients resolve mixed global IDs in one call

`POST /api/v1/objects/resolve` with `{"ids": [...]}` (1 to 100 global IDs, any modules) SHALL return `200` with `items` in request order for objects the caller may view, and `not_found` listing every other ID. The call changes nothing.

#### Scenario: Mixed modules

- **WHEN** a member resolves a file ID and a contact ID they can both view
- **THEN** `items` holds the file summary and the contact summary in that order and `not_found` is empty

#### Scenario: Object the caller cannot view

- **WHEN** a member resolves the ID of a note shared with nobody but its author
- **THEN** the ID is in `not_found`, exactly as for an ID that does not exist

#### Scenario: Module off for the household

- **WHEN** a member resolves a `notes` ID while `notes` is off for the household
- **THEN** the ID is in `not_found`

#### Scenario: Too many or malformed IDs

- **WHEN** the request has 101 IDs, or `ids[3]` is `stube:notes:note:xyz`
- **THEN** the response is `400` with problem type `urn:stube:problem:validation` and a pointer to `/ids` or `/ids/3`

### Requirement: Resolution has the same result over MCP

The MCP tool `core_resolve` SHALL take the same `ids` and return the same `items` and `not_found` as the REST call for the same principal.

#### Scenario: REST and MCP agree

- **WHEN** the same user resolves the same three IDs over REST and with `core_resolve`
- **THEN** both return identical `items` and `not_found`

#### Scenario: Denied over MCP

- **WHEN** an agent resolves an ID its user cannot view
- **THEN** `core_resolve` lists it in `not_found`
