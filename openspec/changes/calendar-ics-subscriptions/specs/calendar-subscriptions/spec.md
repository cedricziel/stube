# Spec Delta

## Purpose

A person follows a calendar that a school, a club or another service publishes at an HTTPS
address. Stube keeps it current, shows it beside their own events and never changes it.

## ADDED Requirements

### Requirement: Subscribe to a published calendar

`POST /api/calendar/v1/subscriptions` SHALL make an added calendar from an address, a name
and an optional colour, and SHALL ask a background job to read the address. Only its owner
SHALL see the calendar until they share it. It SHALL count for the 20 added calendars of a
person.

#### Scenario: See a school event

- **WHEN** a member subscribes to a synthetic feed with one school event in the form on the web or in Hub
- **THEN** the answer is a calendar with `subscription.state` `waiting`, and after the job it has the event, with the same fields in `GET /calendars` and `calendar_list_calendars`

#### Scenario: Nobody else finds it

- **WHEN** the household owner, an admin, another member, a guest or a member of another household uses the ID of that calendar or of its event through REST, MCP, CalDAV, search or `POST /api/v1/objects/resolve`
- **THEN** each answer is the one for an unknown ID

#### Scenario: Retried request

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and one calendar exists
- **AND** a person who has lost the calendar since gets 404 `urn:stube:problem:not-found`

#### Scenario: Refused

- **WHEN** a guest or a caller without `calendar:write` and `calendar:read` subscribes
- **THEN** the answer is 403 `urn:stube:problem:forbidden` and no request leaves the server
- **AND** the 21st added calendar gets 507 `urn:stube:problem:insufficient-storage`

### Requirement: Only a person enters an address

Only the signed-in web session of a person, on the web or in Hub, SHALL be able to subscribe
or to enter a new address. Every other authenticated caller SHALL get 403 before anything is
read or changed. No MCP tool SHALL take an address. This exemption from parity is deliberate:
an address is a secret, and a chosen one makes Stube send a request. An assistant SHALL name the
form at `/app/calendar/subscribe` on the person's own Stube server and nothing more. No link SHALL
fill in the form.

#### Scenario: Web and Hub

- **WHEN** a member subscribes and later enters a new address with the session of the web, and with the session that Hub hands to its module view
- **THEN** each request is accepted

#### Scenario: Every delegated caller

- **WHEN** an API grant of a registered client or of one with a metadata document, a token that such a client exchanged, a personal access token, a service account, a share link, the TV or an app's own token sends either request, with full Calendar scopes where it can have them and also with a malformed body or an unknown calendar
- **THEN** each answer is 403 `urn:stube:problem:forbidden`
- **AND** no calendar, address, request of the hour or job is stored, and the feed receives no request
- **AND** no header that names a client, an origin or the web changes that

#### Scenario: Credentials that the gateway refuses

- **WHEN** a token for `/mcp`, an expired token or an app password is sent to either route
- **THEN** the answer is 401 `urn:stube:problem:unauthenticated`, as on every other REST route of Calendar

#### Scenario: Ask an assistant

- **WHEN** a member asks an assistant to subscribe to a calendar or to change an address
- **THEN** no tool in `tools/list` takes an address, and the descriptions of the calendar tools tell the assistant to send the person to `/app/calendar/subscribe` on their own Stube server, or to the menu of the calendar in Calendar for a new address, without a name, an address or a query
- **AND** the assistant can still list the calendar with its state, refresh, rename, recolour, hide, share, unsubscribe and restore it

#### Scenario: A link with an address

- **WHEN** a person opens `/app/calendar/subscribe` with an address, a name or a colour in the query or the fragment
- **THEN** the form is empty, nothing is sent, and the address bar shows `/app/calendar/subscribe` alone

### Requirement: Limit what one person can cause

Subscribing, entering a new address, restoring a subscription and refreshing by hand SHALL
share one limit: at most 10 requests that ask for a read in any 60 minutes, for each person in
a household, over all their subscriptions and all clients. The next one SHALL get 429 with
`Retry-After` before anything is changed or queued. Ending a subscription SHALL give nothing
back and SHALL never be limited.

#### Scenario: Eleventh request

- **WHEN** a member has subscribed, changed an address, restored and refreshed 10 times within the hour, over several calendars, with refreshes and restores through an assistant among them, and tries each of the four once more, the last two through REST and MCP
- **THEN** each answer is 429 `urn:stube:problem:rate-limited` with the seconds until the oldest of the 10 is an hour old in `Retry-After`, and an assistant reads the same time in the text
- **AND** no calendar, address or restore is stored, no job is queued and the feed receives no request

#### Scenario: Delete and subscribe again

- **WHEN** that member ends all their subscriptions and subscribes again
- **THEN** the subscriptions end and the new one gets 429

#### Scenario: The hour rolls

- **WHEN** the oldest of the 10 requests is an hour old
- **THEN** one more request is accepted, also with the `Idempotency-Key` that got 429

#### Scenario: What counts once and what does not

- **WHEN** an accepted request is repeated with the same `Idempotency-Key`, a request is refused, a refresh by hand causes no read because the last one was less than a minute ago, or a calendar without an address is restored
- **THEN** the repetition counts no second time and the other three count nothing, also when the 10 are used up

#### Scenario: Two at the same moment

- **WHEN** 9 are used and two requests arrive together
- **THEN** one is accepted and the other gets 429

#### Scenario: Other people and the hourly read

- **WHEN** one member has used up their 10
- **THEN** another member, and a member of another household, can still subscribe, and the hourly reads of every calendar go on
- **AND** a person who may not refresh a calendar gets 403 or 404 as before, and never 429

### Requirement: Only public HTTPS addresses

Stube SHALL read a feed only over HTTPS on port 443 and only from public internet addresses.
It SHALL check the address and every redirect, and SHALL connect only to a network address
that it checked. It SHALL refuse private, local and other special addresses, the networks that
the server process sees on its own interfaces, and ranges that the operator denies. A
`webcal:` address SHALL be read as `https:`.

#### Scenario: Refused at once

- **WHEN** a member subscribes to an `http:` address, one with a user name or password, one on port 8443, `https://127.0.0.1/a.ics`, `https://[::1]/a.ics`, or one above 2,048 characters
- **THEN** the answer is 400 `urn:stube:problem:validation` at `/address`, without the address in it, and nothing is stored
- **AND** a body that is not object JSON or carries an unknown field gets the same 400 without the sent text, also in a kept answer

#### Scenario: Name in the home network

- **WHEN** the name in an address resolves only to `192.168.1.10`, to a public IPv6 address in the /64 of an interface that the server process sees, or to an address in a range that the operator denies
- **THEN** no connection is made, and the owner sees that Stube does not read this address

#### Scenario: Server in a container

- **WHEN** an operator reads how to run Stube in a container
- **THEN** the guide says that the container may not see the home's public IPv6 network, that Stube then cannot refuse it by itself, and how to deny the prefix of the home

#### Scenario: Redirect

- **WHEN** a feed redirects to another public HTTPS address, to `http:`, to `https://10.0.0.5/` or four times in a row
- **THEN** only the first is followed, and for the others no request reaches the target and the last good events stay

### Requirement: Say where a feed leads

Stube SHALL follow at most three redirects, also to another server. A request SHALL carry
nothing of an earlier address: no `Referer`, cookie, credential, path or query. The form and the
guide SHALL say that a feed can lead to another server. A final answer SHALL be a complete HTTP
response within the limits, including `4xx` or `5xx`. When the final answer comes from another
server than the one in the address, its owner SHALL see its name, and nobody SHALL see its address.

#### Scenario: Another server

- **WHEN** a feed with a secret in its path and query redirects to a public address on another server
- **THEN** the second server gets only the address that the redirect names, and no `Referer`, `Cookie`, `Authorization` or `Origin`, and nothing of the first path or query

#### Scenario: Who sees it

- **WHEN** the other server answered last, well or with a complete HTTP error response within the limits
- **THEN** `subscription.answered_by` is its name for the owner over REST and MCP, web and Hub show it beside the server of the address, and it is in no log line, no export and no answer to anyone else
- **AND** every answer to a change leaves `server` and `answered_by` out over REST and MCP; only the lists carry them

#### Scenario: No longer true

- **WHEN** a later answer comes from the server in the address, or the owner enters a new address, or the address is deleted because another person takes the calendar over
- **THEN** `subscription.answered_by` is gone

#### Scenario: No answer

- **WHEN** a later read is aborted, oversized or timed out before a complete answer, or gets no answer at all
- **THEN** the name of the last server that answered stays

#### Scenario: Read it before subscribing

- **WHEN** a person opens the form to subscribe or to enter a new address
- **THEN** it says that the server can pass Stube on to another public server, which then learns the home's internet address

### Requirement: Read a feed in the background only

A feed SHALL be read about once an hour and when its owner asks through
`POST /api/calendar/v1/calendars/{id}/refresh`, `calendar_refresh_calendar` or the screen.
Every read SHALL happen in a job. Showing a page, listing events and a request from a phone
SHALL cause no read. A request to refresh SHALL answer 202 before the feed is read.

#### Scenario: Pages cause no request

- **WHEN** a person lists calendars and events, opens an event, searches, and their phone refreshes over CalDAV
- **THEN** the synthetic feed receives no request

#### Scenario: Owner asks for a refresh

- **WHEN** the owner asks once through REST and once through MCP
- **THEN** both get the same calendar, and the job reads the feed
- **AND** a request within a minute of the last attempt, or with the same `Idempotency-Key`, causes no second read

#### Scenario: Too many requests

- **WHEN** the owner has used up the 10 requests of the hour and the last attempt is more than a minute ago
- **THEN** the answer is 429 `urn:stube:problem:rate-limited` with `Retry-After`, and no job is queued

#### Scenario: Others cannot ask

- **WHEN** a person with whom the calendar is shared asks for a refresh
- **THEN** the answer is 403 `urn:stube:problem:forbidden`, and for someone who cannot see it, or of another household, 404 `urn:stube:problem:not-found`, and the feed receives no request

### Requirement: Follow changes without duplicates

A refresh SHALL match an event by its `UID` and a changed day by its `RECURRENCE-ID`. It SHALL
keep the ID of an event that is still in the feed, change only what differs and remove what a
complete feed no longer has. A refresh SHALL take effect as a whole or not at all, and
repeating it SHALL change nothing.

#### Scenario: Changed start time

- **WHEN** the feed moves the school event from 9:00 to 11:00 and a refresh ends
- **THEN** the calendar has the event once, at 11:00, with the ID from before and a new revision

#### Scenario: One day of a series

- **WHEN** the feed moves one day of a weekly series, and moves it again later
- **THEN** that day is shown once, at the last time, and the other days are unchanged

#### Scenario: Removed event

- **WHEN** a feed that still has other events no longer has an event
- **THEN** the event is gone from REST, MCP, CalDAV, web, Hub and search

#### Scenario: Repeated event or day

- **WHEN** a feed has the same event or changed day twice
- **THEN** the first one is stored and the repeated one counts in `skipped`

#### Scenario: Interrupted or overlapping refresh

- **WHEN** a job stops in the middle and runs again, or an older read ends after a newer one
- **THEN** each event exists once and the events are those of the newer read

#### Scenario: Other calendars stay as they are

- **WHEN** a feed has an event with a `UID` that the household's calendar or somebody else's calendar has too
- **THEN** that other event does not change, and nothing tells that it exists

### Requirement: A late read changes nothing

A read SHALL store its result only while it is the current one. Entering a new address,
deleting, restoring, taking over and deleting an address SHALL end every read under way in the
same transaction. The result of an ended read, good or bad, SHALL change no event, state,
time, reason, count or server name, also when no new read has begun.

#### Scenario: New address during a read

- **WHEN** a read of the old address is under way, the owner enters a new one, and the old read ends well or fails before the new one begins
- **THEN** no event of the old feed is stored or removed, and state, reason, last success, counts and `answered_by` are as the change left them

#### Scenario: Deleted and restored during a read

- **WHEN** the owner deletes and restores the calendar while a read is under way, and that read ends well or fails before the new one begins
- **THEN** it stores nothing, and only the read after the restore changes the calendar

#### Scenario: Taken over during a read

- **WHEN** another person takes the calendar over, or its address is deleted, while a read is under way
- **THEN** that read stores nothing, also after the new owner has entered an address

### Requirement: Every event of a feed needs a UID

When a closed event of a feed has no `UID`, an empty or otherwise unusable one, or two different
`UID` lines, the whole refresh SHALL fail with `no_uid`. An event without an end is structure
damage and SHALL fail as `damaged`, before `no_uid`. Stube cannot tell which stored event it
is, so it SHALL change, add and remove nothing and SHALL make up no `UID`. This SHALL hold for
feeds and not for the import of a file.

#### Scenario: Good events and one without a UID

- **WHEN** a feed with stored events now has one of them moved, one missing, one new and one event without a `UID`
- **THEN** every stored event stays as it was, the new one is not there, `refreshed_at` is still the last success, and `private` and `skipped` are unchanged
- **AND** the state is `failing` for everyone, and the owner reads that the feed has an event without a usable ID, without its title or text

#### Scenario: No usable UID

- **WHEN** a closed event has a missing, empty or otherwise unusable `UID`, or two different `UID` lines
- **THEN** the refresh fails with `no_uid` in the same way

#### Scenario: An event without an end

- **WHEN** an event has no end
- **THEN** the refresh fails as `damaged`, not `no_uid`

#### Scenario: A closed event with a UID that cannot be used

- **WHEN** a closed event has a line fault, invalid text or is too large, and its one `UID` can be read
- **THEN** the refresh goes on, the last good version of that event stays and it counts in `skipped`

#### Scenario: A UID that is no longer there

- **WHEN** every event of a feed whose structure is sound has one `UID`, and a stored `UID` is not among them
- **THEN** that event is removed

#### Scenario: Repaired

- **WHEN** the next read has a `UID` for every event
- **THEN** the events follow the feed and the state is `current`

#### Scenario: Import of a file

- **WHEN** a person imports a file with an event without a `UID`
- **THEN** it is imported as before

### Requirement: Never store private events of a feed

Stube SHALL store no part of an event whose `CLASS` is anything but `PUBLIC`: `PRIVATE`,
`CONFIDENTIAL` and unknown values. A missing `CLASS` SHALL mean public. When any part of a
`UID` is private, its whole series SHALL be left out. This SHALL hold for every subscription,
shared or not. Only the owner SHALL learn how many events are left out for this reason, each
`UID` counted once and apart from events that could not be read.

#### Scenario: Private events in a new subscription

- **WHEN** a member who shares with nobody subscribes to a feed with one event without `CLASS`, one `PUBLIC`, one `PRIVATE`, one `CONFIDENTIAL` and one `X-SECRET`
- **THEN** the first two are there, `subscription.private` is 3 and `subscription.skipped` is 0 for the owner over REST and MCP, and web and Hub say "3 private events are not shown"
- **AND** no title, text, time or `UID` of the three is in any table, log line, answer or export

#### Scenario: One private day

- **WHEN** a weekly series is public and two of its changed days are `PRIVATE`, or the feed repeats a part of it as `PRIVATE`
- **THEN** no day of the series is stored and `private` is 1

#### Scenario: A public event becomes private

- **WHEN** an event that was visible, found by search and copied to a phone is `PRIVATE` in the next good read
- **THEN** it is gone from REST, MCP, web, Hub and search, a new export does not have it, its CalDAV address is 404, and the calendar's tag changes so that the phone drops its copy
- **AND** a person with whom the calendar is shared, and the owner, get the answer for an unknown event

#### Scenario: Private and damaged

- **WHEN** an event that was visible comes back marked `PRIVATE` and, in a sound feed, is too large or cannot be used
- **THEN** its stored version is removed and it counts in `private` only

#### Scenario: Only private events remain

- **WHEN** a calendar has events and the feed now has only private ones
- **THEN** the read is a success: every stored event is removed, the state is `current`, `refreshed_at` is new, and the owner sees how many are not shown

#### Scenario: Public again

- **WHEN** the event is public in a later read
- **THEN** it is there once

#### Scenario: Others do not learn of them

- **WHEN** a person with whom the calendar is shared lists calendars through REST, MCP, web and Hub
- **THEN** neither the number nor a hint of private events is in the answer, and someone who cannot see the calendar, or is in another household, gets the answer for an unknown one

### Requirement: Show cancelled events as cancelled

An event or a day with `STATUS:CANCELLED` SHALL stay in the list and carry `cancelled: true`
over REST and MCP. Web and Hub SHALL show it crossed out with the word "Cancelled". This
SHALL hold for every calendar. The answer for other events SHALL not change.

#### Scenario: The school cancels

- **WHEN** the feed marks the school event as cancelled
- **THEN** it is shown once, crossed out and called cancelled for a screen reader too, and REST and MCP return `cancelled: true`

#### Scenario: One cancelled day

- **WHEN** one day of a series is cancelled
- **THEN** only that day is shown as cancelled

#### Scenario: Not the next event

- **WHEN** the next event of today is cancelled
- **THEN** the watch shows the next one that takes place

#### Scenario: Without access

- **WHEN** a person who cannot see the calendar asks for the days
- **THEN** the cancelled event is not in the answer

### Requirement: Keep the last good events

When a read fails or its answer cannot be used, the stored events SHALL stay as they are.
Everyone who sees the calendar SHALL learn that it is not current and when it was last
refreshed. Only the owner SHALL learn the reason. The next good read SHALL end this state.

#### Scenario: Source fails

- **WHEN** the feed answers 500 or 404, does not answer in time, has a wrong certificate, or answers with a web page or half a file
- **THEN** all events stay, and `subscription` has `state` `failing` and the time of the last success in `refreshed_at`, on REST, MCP, web and Hub

#### Scenario: Suddenly empty

- **WHEN** a calendar has events and the feed is a complete calendar without any event, not even a private one
- **THEN** all events stay and the state is `failing` with the reason `empty` for the owner
- **AND** a new subscription to an empty calendar is `current` with no events

#### Scenario: One bad line

- **WHEN** one event of the feed has a line fault or cannot be used, and the others can be read
- **THEN** the others are refreshed, the last good version of that event stays, and the owner sees a skipped event

#### Scenario: Structure damaged

- **WHEN** a line cannot be tied to one event, as decision 5 of `calendar-ics-subscriptions` defines
- **THEN** nothing is stored, changed or deleted, the last good events and their time stay, and the owner sees the reason `damaged` and "This calendar cannot be read fully"
- **AND** a damaged file with a private mark fails as `private` before `damaged`, which comes before `no_uid`

#### Scenario: A read that never finishes

- **WHEN** a read fails inside Stube and its job is dead, or a first read never ended, and the greater of the last success and the time the address was asked to be read is more than three hours old
- **THEN** everyone sees `state` `failing` and the time of the last success, and the owner sees the reason `delayed` and that Stube could not read the calendar for some time and tries again every hour, over REST and MCP
- **AND** at two hours and 59 minutes it is still `current`, or `waiting` when no read succeeded yet
- **AND** a stored reason takes precedence, and the next good read clears it

#### Scenario: Working again

- **WHEN** the feed answers well after a failure
- **THEN** the events follow the feed and the state is `current`

### Requirement: Bounded work

A feed SHALL have at most 5 MiB and 5,000 events, and one read SHALL take at most 10 seconds,
redirects included. A feed above a limit SHALL be refused as a whole. An event that repeats
very often SHALL cost no more than one that was imported. A slow feed SHALL delay no other job.

#### Scenario: Too large

- **WHEN** a feed announces 6 MiB, sends 6 MiB without announcing it, has 5,001 events, or sends one byte each second
- **THEN** the read ends at the limit, the last good events stay, and the owner sees the reason

#### Scenario: Endless repetition

- **WHEN** a feed has an event that repeats each second without an end
- **THEN** it is shown as an event that repeats too often, and the other events of the week are listed

### Requirement: Nobody changes a subscribed calendar

No surface SHALL create, change, move, import or delete an event in a subscribed calendar, for
any person. The owner SHALL keep what they can do with an added calendar itself: rename,
recolour, share, hide and end it. `can_change` SHALL be false.

#### Scenario: Every way to write

- **WHEN** the owner, or a person with whom it is shared as "can change", creates, changes, deletes, imports or moves an event there or out of there through REST or MCP
- **THEN** the answer is 403 `urn:stube:problem:forbidden` and nothing changes

#### Scenario: On the phone

- **WHEN** the owner's phone lists calendars and then saves and deletes an event there
- **THEN** the calendar has only the privileges to read, each write gets 403 with `DAV:need-privileges`, and nothing changes

#### Scenario: On the screens

- **WHEN** the owner opens an event of the feed on the web or in Hub
- **THEN** its fields are text, nothing offers to save, delete or move it, and the calendar is no choice for a new event or an import

#### Scenario: Another household

- **WHEN** a member of another household uses the same IDs
- **THEN** the answer is 404 `urn:stube:problem:not-found`

### Requirement: The address is a secret

The address SHALL be stored only in sealed form. No answer, question, log line, trace, error,
job, event, audit entry, search entry or export SHALL contain it, its path or its query. Only
the owner SHALL learn the names of the servers, and nobody SHALL be able to read the address
again.

#### Scenario: Look for a secret

- **WHEN** a feed whose address has a secret in the path and in the query is subscribed to, read, redirected, fails, is shared and is exported, with logs at the finest level
- **THEN** neither secret is in any table, log line, trace, answer, question or export

#### Scenario: What others learn

- **WHEN** a person with whom the calendar is shared lists calendars through REST and MCP
- **THEN** they get its state and the time of the last success, and neither a server nor the reason of a failure

#### Scenario: Another key

- **WHEN** the sealed address can no longer be opened
- **THEN** the events stay, no request leaves the server, and the owner is asked to enter the address again

### Requirement: No alarms from a feed

Alarms in a feed SHALL not be stored. An event of a subscribed calendar SHALL have no reminder
on REST, MCP, web, Hub, CalDAV and in an export.

#### Scenario: Feed with alarms

- **WHEN** a shared feed has an event with an alarm, and every person's phone reads the calendar over CalDAV
- **THEN** the text of the event has no `VALARM`, and its other lines are those of the feed

#### Scenario: Reminder on a subscribed event

- **WHEN** the owner sets a reminder on the event through REST, MCP or their phone
- **THEN** the answer is 403 and nobody is reminded

### Requirement: Follow a change of access

Sharing, ending a share and hiding SHALL work as for every added calendar. A feed SHALL be
read only while its owner is a member who can see the calendar. When the calendar loses its
owner, its subscription SHALL lose the address, the server that answered, the problem, the
attempt and both counts at once, also while Calendar is switched off; the events SHALL stay.
The same reset SHALL apply when another person takes the calendar over.

#### Scenario: Share and stop sharing

- **WHEN** the owner shares the calendar and later ends the share
- **THEN** the other person sees its events and later changes of the feed, and afterwards gets the answer for an unknown calendar on REST, MCP and CalDAV

#### Scenario: What the owner is asked before sharing

- **WHEN** the owner shares the calendar on the web, in Hub or through an assistant
- **THEN** the question says that all events can be seen, also those that the feed adds later, and offers or names only "can see"
- **AND** it does not say that events marked private can be seen, because none is there, and says nothing of their number

#### Scenario: Owner leaves or becomes a guest

- **WHEN** the owner of a shared subscription leaves, is removed or becomes a guest
- **THEN** the feed receives no request, the others keep the events with the state `stopped`, and the reads begin again when the owner is a member again

#### Scenario: Someone takes it over

- **WHEN** the owner's account is deleted and another person takes the calendar over
- **THEN** the old address is gone, that person learns neither it nor a server, and the calendar stays `stopped` until they enter an address

#### Scenario: The owner's account is deleted while Calendar is off

- **WHEN** the owner's account is deleted while the calendar is shared with somebody and Calendar is switched off
- **THEN** the address, the server that answered, the problem, the attempt and both counts are gone at once, the events stay, and no hourly job runs

#### Scenario: Calendar app switched off

- **WHEN** the household switches Calendar off
- **THEN** the feed receives no request until it is on again

### Requirement: End a subscription

Deleting a subscribed calendar SHALL end the reads at once and SHALL remove only that calendar
and its events in Stube. The source and every other calendar SHALL stay as they are. The owner
SHALL be able to bring it back for 30 days. After that the sealed address SHALL be gone with it.

#### Scenario: Unsubscribe

- **WHEN** the owner ends the subscription through REST, MCP, web or Hub while a read is under way
- **THEN** the calendar is unknown everywhere, the read stores nothing, the feed receives no further request, and an event with the same `UID` in Private stays

#### Scenario: Bring it back

- **WHEN** the owner restores it within 30 days
- **THEN** only they see it, with the events and IDs from before, and the feed is read again
- **AND** when their 10 requests of the hour are used up, the answer is 429 `urn:stube:problem:rate-limited` and it stays deleted and restorable

#### Scenario: Not the owner

- **WHEN** a person with whom it is shared ends it
- **THEN** the answer is 403 `urn:stube:problem:forbidden`, and someone who cannot see it or is in another household gets 404 `urn:stube:problem:not-found`, and it stays

#### Scenario: Retried end

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned

### Requirement: Enter a new address

`PUT /api/calendar/v1/calendars/{id}/address` SHALL let the owner replace the address in the
form of Calendar and SHALL ask for a read. Name, colour and shares SHALL stay. Until the first
good read of the new address, the stored events SHALL stay; after it, they SHALL be those of the
new address. The rules for an address and for who may send it SHALL be those of subscribing.

#### Scenario: The school sends a new address

- **WHEN** the owner enters the new address on the web or in Hub, and the feed has the same events
- **THEN** each event keeps its ID, the old address receives no further request, and the people who see the calendar stay the same

#### Scenario: Retried change

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and the feed is read once

#### Scenario: Too many requests

- **WHEN** the owner has used up the 10 requests of the hour
- **THEN** the answer is 429 `urn:stube:problem:rate-limited` with `Retry-After`, and the old address stays in use

#### Scenario: Not the owner

- **WHEN** a person who only sees the calendar, or a member of another household, sends an address with their web session
- **THEN** the answer is 403 `urn:stube:problem:forbidden` for the first and 404 `urn:stube:problem:not-found` for the second, and the address stays

#### Scenario: A calendar that is no subscription

- **WHEN** the owner sends an address or a refresh for a calendar with their own events
- **THEN** the answer is 400 `urn:stube:problem:validation` and nothing changes

### Requirement: Take a subscribed calendar out

Exports SHALL contain the last good events of a subscribed calendar as `.ics` files, under the
rules for added calendars. They SHALL say that it is a subscription and when it was last
refreshed. They SHALL contain neither the address nor the server.

#### Scenario: Account export

- **WHEN** the owner exports their account
- **THEN** the archive has one file for each stored event, without alarms and without a word or number about private events, and `calendar.json` with name, colour, `subscribed` and the time of the last success

#### Scenario: Somebody else's export

- **WHEN** another member exports their account, or the household is exported while only the owner sees the calendar
- **THEN** nothing in the archive names it
