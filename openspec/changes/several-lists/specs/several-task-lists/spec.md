# Spec Delta

## Purpose

A person keeps private tasks, adds lists of their own, moves tasks between lists, adds many
items at once and uses all lists on the phone.

## ADDED Requirements

### Requirement: A private list for each member

Each member SHALL have one list **Private** that only they can read and change. It SHALL
always exist, and nobody SHALL rename, delete or share it.

#### Scenario: Same tasks on both surfaces

- **WHEN** a member adds "Present" to Private through REST and a weekly "Practice" through MCP
- **THEN** both surfaces return Private with `kind` `private` and the same two tasks

#### Scenario: Nobody else finds it

- **WHEN** the household owner, an admin or another member uses the ID of that list, of a task in it or of a deletion there, through any route, tool, search or `POST /api/v1/objects/resolve`
- **THEN** each answer is the one for an unknown ID, and nothing changes

#### Scenario: Who does a weekly task

- **WHEN** a member adds a weekly task to Private for someone else
- **THEN** the answer is 400 `urn:stube:problem:validation`

#### Scenario: Retried task

- **WHEN** the request is repeated with the same `Idempotency-Key`
- **THEN** the first answer is returned and one task exists

#### Scenario: Someone leaves

- **WHEN** a member leaves the household
- **THEN** nobody can read their private list, it is theirs again when they return within 30 days, and it is deleted after that or with the account

#### Scenario: Guest

- **WHEN** a member becomes a guest
- **THEN** they read and change their private list, and every household list answers 404 `urn:stube:problem:not-found`

### Requirement: Task lists of one's own

`POST /api/tasks/v1/lists` and `tasks_create_list` SHALL make a list that only its owner sees
when `kind` is `added`. A person SHALL have at most 20, deleted ones included. The owner alone
SHALL rename, delete and restore it.

#### Scenario: Add a list

- **WHEN** a member adds "Move house" through REST and "Garden" through MCP
- **THEN** both surfaces return the same lists with ID, `kind`, name and number of tasks, and nobody else finds either

#### Scenario: Refused

- **WHEN** the name is empty, "Private" or "household", or hides text, or `kind` is unknown
- **THEN** the answer is 400 `urn:stube:problem:validation` and names the field
- **AND** the 21st list answers 507 `urn:stube:problem:insufficient-storage`, and a guest gets 403 `urn:stube:problem:forbidden`

#### Scenario: Delete and restore

- **WHEN** the owner confirms the deletion of a list with tasks, and restores it within 30 days
- **THEN** in between the list and its tasks are unknown everywhere, and afterwards each task is there with its ID and state
- **AND** repeating either request with the same `Idempotency-Key` changes nothing else

#### Scenario: Someone else deletes

- **WHEN** another member deletes or restores the list
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

### Requirement: Recently deleted tasks

`GET /api/tasks/v1/lists/{id}/deletions` and `tasks_list_deletions` SHALL show what was deleted
from a list in the last 30 days, the newest first, to whoever can use that list. One deletion
SHALL be one row with the names of up to three of its tasks, their number and the end of its
30 days. Web and Hub SHALL offer to restore each row.

#### Scenario: Deleted on the phone

- **WHEN** a phone deletes "Present" and the owner restores it under "Recently deleted"
- **THEN** it is in the same list again, and the phone gets it back with its notes and reminders

#### Scenario: Cleared together

- **WHEN** a member clears four completed tasks
- **THEN** they are one row that names three and says four, and restoring it brings all four back

#### Scenario: Someone else's list

- **WHEN** a member asks for the deletions of a private or added list of someone else, or of a deleted list
- **THEN** the answer is 404 `urn:stube:problem:not-found`, as for an unknown list

#### Scenario: A moved task

- **WHEN** a task moves to another list
- **THEN** it is in neither list's deletions, and a deletion made in the old list never appears in the new one

#### Scenario: A phone moves by deleting and adding

- **WHEN** a phone deletes a task and adds it with the same UID to another list
- **THEN** the deletion is not shown to anyone who can use the list where it is now
- **AND** anyone else sees it as deleted, because it is gone for them

#### Scenario: Too late

- **WHEN** the 30 days of a row end while it is shown, and the person restores it
- **THEN** the screen says that it cannot be restored any more, and the row is gone

### Requirement: Who sees an older deletion

Only the owner of an added list and those who could see it when a task was deleted, and since,
SHALL see that deletion. To others it SHALL be unknown, also when the list is shared with the
whole household and they join it later. A deletion without stored viewers SHALL be its owner's
alone.

#### Scenario: Deleted before the list was shared

- **WHEN** the owner deletes "Gift" and then lets Ben change the list
- **THEN** Ben does not see it under "Recently deleted", and restoring it answers 404 `urn:stube:problem:not-found`
- **AND** what is deleted from then on, both see and can restore

#### Scenario: Joined the household later

- **WHEN** a list is shared with the household, a member deletes "Rope", and then Dora joins the household
- **THEN** Dora sees and can change the list, and "Rope" is unknown to Dora under "Recently deleted"
- **AND** Dora sees what is deleted from then on

#### Scenario: Access that ended and was given back

- **WHEN** Ben's share ends and the owner shares the list with Ben again
- **THEN** Ben does not see what was deleted before

#### Scenario: Left the household and came back

- **WHEN** Ben leaves the household and joins it again
- **THEN** Ben does not see what was deleted before in the lists of others
- **AND** what Ben deleted in Ben's own lists is there again

### Requirement: Move a task

A person SHALL move a task to another list that they can change. It SHALL get a new ID, and the
old one SHALL be unknown afterwards.

#### Scenario: Out of a household list

- **WHEN** a member moves "Present" from Shopping to Private through REST or MCP
- **THEN** others find it neither in the list, nor by its old ID, nor in search
- **AND** the screen asked first and said who no longer sees it, and the tool asks each time

#### Scenario: A weekly task of someone else

- **WHEN** a member moves a weekly task to a list that its person cannot use
- **THEN** the task belongs to the one who moved it, with the same date

#### Scenario: Denied

- **WHEN** the task or the new list is foreign or unknown
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Stale or retried

- **WHEN** the revision is old
- **THEN** the answer is 409 `urn:stube:problem:conflict`
- **AND** repeating a move with its `Idempotency-Key` returns the first answer, and one task exists

### Requirement: Add many items at once

`POST /api/tasks/v1/shopping/batch` and `tasks_add_items` SHALL add 1 to 100 items to one list,
all or none, in the given order.

#### Scenario: Paste a shopping list

- **WHEN** a member pastes twelve lines, some with a mark at the start or empty
- **THEN** the screen says how many items it will add, and adds the text of each line that is not empty

#### Scenario: One line is too long

- **WHEN** one of the items has more than 200 characters, or there are 101
- **THEN** the answer is 400 `urn:stube:problem:validation`, it names the item, and nothing is added

#### Scenario: Denied and retried

- **WHEN** the list is foreign
- **THEN** the answer is 404 `urn:stube:problem:not-found`
- **AND** repeating a request with its `Idempotency-Key` adds nothing twice, on both surfaces

### Requirement: Decide who sees an added list

The owner alone SHALL share an added list with chosen members or the household except guests,
to see or to change it, after a question that names who gains it and how many tasks. The end of
a share SHALL take effect with the next request.

#### Scenario: A chosen person

- **WHEN** the owner shares "Move house" with B through the screen, `POST /api/v1/shares` or `core_share`
- **THEN** B finds it on REST, MCP, web, Hub and the phone, and other members and admins get 404 `urn:stube:problem:not-found`

#### Scenario: Can see only

- **WHEN** B can only see it and adds, ticks, changes, moves or deletes a task
- **THEN** the answer is 403 `urn:stube:problem:forbidden` and nothing changes

#### Scenario: The share ends, or the owner leaves

- **WHEN** the share ends
- **THEN** B's next request answers 404 on REST, MCP and CalDAV
- **AND** when the owner leaves instead, B keeps the list, and someone who can change it can take it over once after 30 days, or anyone who sees it when nobody can change it
- **AND** what was deleted before then stays unknown to the new owner, unless they could see the list at that time

#### Scenario: The access changes while a task is being saved

- **WHEN** a request that saves a task waits while the owner ends or lowers the share
- **THEN** the access that applies when the task is saved decides
- **AND** nothing is saved after the share has ended

### Requirement: Task lists on the phone

CalDAV SHALL show every list that the caller can see under `/dav/tasks/` with its name, and its
tasks as `VTODO`. A change in Stube SHALL keep every line that Stube does not show.

#### Scenario: Tick off in the shop

- **WHEN** a member ticks "Milk" in the phone's app and adds "Bread" with a note
- **THEN** both are so on REST, MCP, web and in Hub, and renaming "Bread" there keeps the note

#### Scenario: A weekly task

- **WHEN** a phone completes a weekly task
- **THEN** its date is one week later and the same person does it

#### Scenario: One week of a weekly task

- **WHEN** a program keeps a weekly task open and says that the week of its date is done, in a `VTODO` with that `RECURRENCE-ID`
- **THEN** the task moves on to the next week that is neither done nor left out by `EXDATE`, its ID, person, notes and unknown lines stay, the `VTODO` of that week goes, and the answer has no `ETag`
- **AND** the same request again moves it no further, and one with an older version gets 412

#### Scenario: Another week that is done or left out

- **WHEN** a program ticks off a later week, or leaves one out
- **THEN** the task keeps its date and person, and **Complete** in Stube or a tick on the phone later skips that week
- **AND** leaving out the week of the date moves the task on and gives it to nobody else

#### Scenario: One week that differs

- **WHEN** a program gives one week from the date on another name, date or note and leaves it open
- **THEN** the task stays weekly with its ID, name, date and person, says "Tick it off in your reminders or calendar app." on the web, in Hub and on the Watch, and **Complete** is refused with that answer over REST and MCP
- **AND** if it is the week of the date and has another date, the task shows that date
- **AND** the person can change in Stube, and another name or date is refused with "Change its name and date in your reminders or calendar app."
- **AND** when that week is done or says the same as the task again, the task goes on as before with the same person

#### Scenario: Weeks that Stube cannot show

- **WHEN** a program changes all weeks from one on, or one that the rule does not have
- **THEN** the task is shown as one that only the phone can tick off, without a date and a person

#### Scenario: Unknown, foreign, deleted or no longer shared

- **WHEN** a phone uses the address of such a list
- **THEN** the answer is 404, the same in each case
- **AND** a removed member or a revoked app password gets 401

#### Scenario: Name or new list from the phone

- **WHEN** a phone changes `displayname` or sends `MKCALENDAR`
- **THEN** the answer is 403 and nothing changes

### Requirement: Connect the reminders

Web and Hub SHALL offer **Connect a phone** in Tasks, by code, on the device itself and by hand.
The setup SHALL add Tasks as an account of its own beside Calendar and Contacts.

#### Scenario: Calendar, Contacts and Tasks on an Apple device

- **WHEN** a member sets up a device with all three apps
- **THEN** the setup file holds three accounts with the same app password, and the one for Tasks opens the member's lists

#### Scenario: Tasks added to a device that was set up before

- **WHEN** a member sets up the same Apple device again, now with Tasks
- **THEN** the new file has the identifiers of the old one and one more account, so the device replaces the old one
- **AND** what is installed keeps syncing until the new file is used, and gets 401 after that

#### Scenario: An app left out on an Apple device

- **WHEN** a person sets up an Apple device, also one that was set up before
- **THEN** every app that is on is selected
- **AND** when the person deselects one, a line says that it is removed from the device if a setup added it before

#### Scenario: Tasks is off in the household

- **WHEN** a member sets up a device
- **THEN** Tasks is not offered, and a link that was made before Tasks was turned off does not work

#### Scenario: Tasks on Android

- **WHEN** Tasks is among the chosen apps
- **THEN** the page has a button of its own for Tasks, whose link starts at `/dav/tasks/`

#### Scenario: Tasks not chosen, or a member who left

- **WHEN** a device was set up without Tasks
- **THEN** its app password gets 403 at `/dav/tasks/`
- **AND** a device of a person who left the household gets 401

#### Scenario: A server without lists for phones

- **WHEN** a person opens **Connect a phone** in Hub on an older server
- **THEN** Hub says that the server needs an update

### Requirement: Take lists out

An account export SHALL hold the private list and the added lists that the account owns. A
household export SHALL hold the household's lists, those that the whole household can see, and a
fixed note that others are left out.

#### Scenario: Both exports

- **WHEN** a member exports the account and the owner exports the household
- **THEN** "Present" is only in the first, and the second has the same note as a household without private tasks
