# interface-language Specification

## Purpose

People in a household read Stube in English or German, choose which, and keep that choice
on every device.

## Requirements

### Requirement: Follow the device's language

Stube SHALL show its own texts in the best match for the languages of the person's browser
or phone, unless the person chose a language. It SHALL use English if none matches, and
"du" for German.

#### Scenario: Join with a German browser

- **WHEN** a person whose browser asks for `de-AT, en` opens a valid invitation
- **THEN** the page is in German with "du", and its `lang` attribute is `de`
- **AND** every page up to the first app is in German

#### Scenario: A language that Stube does not have

- **WHEN** a person whose browser asks only for `fr` opens the same invitation
- **THEN** the page is in English, and its `lang` attribute is `en`

#### Scenario: Region decides only on formats

- **WHEN** a signed-in person with "Same as this device" uses a device set to `en-GB`
- **THEN** the texts are the English ones, and dates are written as in the United Kingdom

#### Scenario: German does not arrive

- **WHEN** a German member opens a window on the web and its German texts fail to load, or
  have not arrived after 10 seconds
- **THEN** the window opens in English, and texts that arrive later do not change it

### Requirement: Choose a language

A signed-in person SHALL be able to choose **Same as this device**, **English**,
**Deutsch (du)** or **Deutsch (Sie)** on the web and in each app. The choice SHALL belong
to the account and apply on each device where the person is signed in, at the latest when
the client starts again.

#### Scenario: Choose the formal address

- **WHEN** a member chooses "Deutsch (Sie)" in Settings on the web
- **THEN** the shell shows its texts with "Sie"
- **AND** Hub on the member's phone does the same after it starts again

#### Scenario: Go back to the device's language

- **WHEN** the member chooses "Same as this device"
- **THEN** the stored language is `null`, and each device follows its own language

#### Scenario: Start without a connection

- **WHEN** the member starts Hub offline after the choice reached it once
- **THEN** Hub starts in the chosen language

#### Scenario: Unsaved work

- **WHEN** a window with unsaved changes refuses to close after a new choice
- **THEN** the page does not reload, and the choice applies at the next load

### Requirement: Change the language through REST and MCP

`PATCH /api/v1/me` and the tool `core_set_language` SHALL store the same value through one
service and one check. `GET /api/v1/me`, `GET /api/v1/me/session` and
`core_whoami` SHALL return it.

#### Scenario: Same result on both paths

- **WHEN** a member sets `de-x-formal` through REST, and another member does so through MCP
- **THEN** `GET /api/v1/me` returns `de-x-formal` for both

#### Scenario: Unknown language

- **WHEN** a member sets `language` to `xx`
- **THEN** the answer is `urn:stube:problem:validation` with status 400 and the pointer
  `/language`, and the stored value stays

#### Scenario: Changed on another device meanwhile

- **WHEN** `PATCH /api/v1/me` has an `If-Match` that is out of date
- **THEN** the answer is `urn:stube:problem:precondition-failed` with status 412, and the
  stored value stays

#### Scenario: Retried change

- **WHEN** the same request is sent twice with one `Idempotency-Key`
- **THEN** both answers are the same, and the account changes once

#### Scenario: Not allowed

- **WHEN** a caller without a signed-in person, such as a service account or a share link,
  or a token without the needed scope tries to change the language on either path
- **THEN** the change is refused with status 403, and no account changes

### Requirement: Modules translate themselves

A module SHALL be able to translate its screens and its name in the launcher with the
public SDK only.

#### Scenario: Name in the launcher

- **WHEN** a module declares "Files" with the German name "Dateien", and a member uses
  German
- **THEN** the launcher and the dock show "Dateien" on the web and in Hub

#### Scenario: Module without a translation

- **WHEN** a module declares only one name
- **THEN** the launcher shows that name in each language, and the module opens as before

#### Scenario: Module that the member may not use

- **WHEN** the member has no access to the module
- **THEN** its translated name is shown only where its English name is shown today

### Requirement: No text goes missing

A part of Stube that is translated SHALL have each of its texts in each language that it
offers. A missing text SHALL fail the checks.

#### Scenario: New English text only

- **WHEN** a contributor adds an English text to a translated part without a German one
- **THEN** a required CI check fails and names the text

#### Scenario: Error that a screen does not know

- **WHEN** a German screen gets a problem `type` without a German text
- **THEN** it shows a general German sentence together with the server's text

### Requirement: Leave people's own words alone

Stube SHALL NOT translate or change what people wrote, such as names of files, albums,
events and households.

#### Scenario: Album named in English

- **WHEN** a member who uses German opens an album that another member named "Files"
- **THEN** the album is still called "Files"

### Requirement: Notices are read in the reader's language

The list of notifications and their switches SHALL say each title and category name in the
reader's language where the sending module declares it, and SHALL show a title that matches
no declared sentence as it was stored.

#### Scenario: A German phone

- **WHEN** a member without a chosen language lists their notifications, asking for `de-AT`,
  after 13 photos arrived in an album that is shared with them
- **THEN** the title is "13 neue Fotos" and the switch is "Neue Fotos in geteilten Alben"

#### Scenario: The choice comes first

- **WHEN** a member who chose "Deutsch (Sie)" lists them from a device that asks for English
- **THEN** the titles are German with "Sie"

#### Scenario: Another member's notices

- **WHEN** a member lists notifications
- **THEN** they see only their own, in any language

### Requirement: Words that a module writes into an answer follow the reader

A module SHALL be able to ask for the reader's language with the public SDK: the choice of the
account, else the most wanted language of the request, else English. Not knowing the choice
SHALL NOT fail a request. A tool gets the stored English.

#### Scenario: A contact that cannot be read

- **WHEN** a member who chose German opens a list with a contact that Stube cannot read, on a
  device that asks for English
- **THEN** the contact is called "Nicht lesbarer Kontakt"

#### Scenario: Somebody with that name

- **WHEN** the same list holds a person whose name is "Unreadable contact"
- **THEN** that name stays as it is

#### Scenario: A contact of somebody else

- **WHEN** another member lists the contacts of a book that they may not see
- **THEN** they get no contact, in any language

#### Scenario: The place of a photo

- **WHEN** a member reads Stube in German and opens the details of a photo taken in Munich
- **THEN** the place is "München, Bayern, Deutschland", and a part that the shipped place data
  does not know keeps its stored name

#### Scenario: The place of somebody else's photo

- **WHEN** a member asks for the details of a photo that they may not view
- **THEN** they get no place, in any language

### Requirement: Name MCP tools in the person's language on the consent page

The consent page SHALL show the title of an MCP tool, and when Stube always asks before it,
in the person's language if the module gives those words. Otherwise it SHALL show the
English words and mark an English title with `lang="en"`. `tools/list` SHALL stay English.

#### Scenario: A German person allows an assistant

- **WHEN** a person who reads German opens the consent page of an MCP client
- **THEN** every bundled tool is named in German

#### Scenario: A module without German words

- **WHEN** a tool of a module gives no German title
- **THEN** the page shows its English title, marked as English
