## ADDED Requirements

### Requirement: Choose a household list

The Tasks web client SHALL show list navigation alongside tasks in a new desktop window when space allows and use a compact picker on narrow screens. It SHALL let a household member create, rename and select shared lists and add simple and weekly tasks to the same list. Shopping and Chores links SHALL continue to open the corresponding list.

#### Scenario: Organize a trip

- **WHEN** a member creates Trip, adds Pack and a weekly assigned Water plants task and renames the list to Summer
- **THEN** both tasks appear together in Summer and are absent from unrelated lists, matching the same authorized list in Hub, REST and MCP

#### Scenario: Uncertain write

- **WHEN** a member retries a write after losing the reply
- **THEN** the client reuses its Idempotency-Key and original list and shows the confirmed result once

#### Scenario: Access revoked

- **WHEN** access is denied with HTTP 403 `urn:stube:problem:forbidden` or the matching tool denial
- **THEN** the client clears list names, tasks, member names and pending changes and late responses cannot restore them

### Requirement: Read a list at a glance

On the web and in Hub, a weekly task SHALL say when it is due: **Overdue** with the date for a past
day, **Today** and **Tomorrow** in words, and otherwise the date, with its year only when that is
neither this year nor within six weeks. Overdue and Today SHALL also differ in colour. On the web,
the actions that are about the whole list and are used now and then SHALL be in **More actions**
beside the list's name.

#### Scenario: What is due

- **WHEN** a list has weekly tasks due last week, today, tomorrow and next year
- **THEN** they say Overdue with its date, Today, Tomorrow, and a date with its year

#### Scenario: The same words in Hub

- **WHEN** a member opens a shared list in Hub with a weekly task of Sam that is due today
- **THEN** its details say "Weekly · Sam · Today"
- **AND** a list that only they see says "Weekly · Today"

#### Scenario: A phone in another time zone

- **WHEN** the device changes its time zone while Hub is open, and the member comes back to Hub
- **THEN** the words follow the day of the device, also when the list cannot be read
- **AND** where the device does not say its zone, the day is the one of Hub itself

#### Scenario: Actions of the list

- **WHEN** a member opens **More actions** with the keyboard
- **THEN** it offers Edit list where the list can be renamed, Refresh, Recently deleted where they can change the list, and Connect a phone
- **AND** nothing else stands below the tasks

#### Scenario: A list with nothing in it

- **WHEN** a member opens a list without tasks
- **THEN** the page says in its middle that the list is empty, and a screen reader is told

#### Scenario: Who sees a list on a phone

- **WHEN** a member opens a list on a phone, also with text twice the usual size
- **THEN** it says who sees the list in the few words of its group, such as "Shared with the household"
- **AND** choosing these words opens the whole sentence, which a screen reader reads with them

### Requirement: Tick off a task in its row

On the web each task SHALL be one row: a checkbox named after the task, its title with who does it
and when right below, and the button to edit it. By touch the checkbox SHALL take at least 44 by
44 px. It SHALL show the saved state again after a refused or unconfirmed change. The field for a
new task SHALL stay in sight as one line; its other choices SHALL show while somebody uses it.

#### Scenario: Tick off a weekly task

- **WHEN** a member ticks a weekly task
- **THEN** the task moves on by a week as **Complete** does, and its box is empty again

#### Scenario: A refused change

- **WHEN** the server refuses the change, or its reply is lost
- **THEN** the box shows what it showed before, and the page says what happened

#### Scenario: Several ticks over a slow connection

- **WHEN** a member ticks five tasks before the first answer arrives
- **THEN** all five boxes are ticked at once, and the changes are sent one after another, each with its own Idempotency-Key
- **AND** no row moves until the last answer, after which the list is read once and the keyboard focus stays at its place in the list

#### Scenario: One of several ticks fails

- **WHEN** the server refuses one of them
- **THEN** only that box goes back, the page names the task with the reason, and the others go on
- **AND** when a reply is lost instead, the others wait until the member chooses **Retry**

#### Scenario: Another list while changes are sent

- **WHEN** a member ticks a task and at once opens another list
- **THEN** that list opens at once, and the changes that still wait are sent

#### Scenario: The window closes while changes wait

- **WHEN** a member closes the Tasks window of the web page before every tick was sent
- **THEN** the page sends the rest, a toast names each task whose change was refused, and a lost reply offers **Retry** in its toast
- **AND** the browser asks before it leaves the page only while something is unsent, and nothing more is sent once the member has no access

#### Scenario: A task that nobody has

- **WHEN** a weekly task is unassigned
- **THEN** its row says that whoever completes it takes it over

#### Scenario: Choices of a new task

- **WHEN** a member clicks into the empty field for a new task and then on a task below
- **THEN** **Repeat weekly** appears below the field, and the click reaches the task it was aimed at before the choices close

### Requirement: Few controls above the tasks in Hub

In the native Tasks screen of Hub the field for a new task and its button SHALL be one row, and its
other choices SHALL show while somebody uses it. The actions of the list that are used now and then
SHALL be in **More actions** beside its name, and nothing SHALL stand below the tasks. Sharing the
list, or taking it over, SHALL stay in sight.

#### Scenario: A new task

- **WHEN** a member opens a list on a phone
- **THEN** **Add** stands beside the field and cannot be used while the field is empty
- **AND** **Repeat weekly** shows once they are in the field or have typed something

#### Scenario: Large text

- **WHEN** the text is at least one and a half times the usual size
- **THEN** the field has the whole row, and **Add** comes below it once somebody uses the field

#### Scenario: Actions of the list in Hub

- **WHEN** a member opens **More actions**
- **THEN** it offers only what they may do: New list, Edit list, Refresh, Recently deleted, Deleted lists, Connect a phone and, last, Leave list

#### Scenario: Who sees the list in Hub

- **WHEN** a member opens their own list or one of the household on a phone
- **THEN** it says who sees the list in a few words that open the whole sentence, which a screen reader reads with them
- **AND** for a list of somebody else the sentence stays in sight

### Requirement: Tick off a task in its row in Hub

In the native Tasks screen of Hub each task, single or weekly, SHALL be one row: a checkbox named
after the task, its name on the line of the box, its details below, and the button to edit it. By
touch the checkbox SHALL take at least 48 by 48 px. What the box and the button draw SHALL end
with the edges of the field for a new task. A list that the person may only look at SHALL show no
boxes.

#### Scenario: Both kinds of task

- **WHEN** a member opens a list with a single and a weekly task, also with text twice the usual size
- **THEN** both have the same row, and a screen reader says what each box does and offers the actions of the menu on the name

#### Scenario: A task that the phone repeats

- **WHEN** a task repeats in the app for reminders
- **THEN** its box cannot be ticked, and its row says where to tick it off

#### Scenario: A task that nobody has

- **WHEN** a weekly task is unassigned
- **THEN** its row says that whoever completes it takes it over

### Requirement: Take several ticks at once in Hub

In Hub's native Tasks a box SHALL change as soon as it is ticked. The changes SHALL be sent one
after another, each with its own Idempotency-Key, and the list SHALL be read once after the last
answer, so that no row moves under the next tick. Ticking a box again SHALL take back a change
that was not sent yet.

#### Scenario: One of several ticks fails

- **WHEN** the server refuses one of them
- **THEN** only that box goes back, Hub names the task with the reason, and the others go on
- **AND** when an answer is lost instead, the others wait until the person chooses **Retry**, which sends the lost one with its first key

#### Scenario: Another list while changes are sent

- **WHEN** a person ticks a task and at once opens another list
- **THEN** that list opens at once, and the changes that still wait are sent

#### Scenario: The person signs in again

- **WHEN** a person has to sign in again before every tick was sent, and does so with the same account
- **THEN** the page sends what was left only when they choose **Retry**

#### Scenario: Access ends

- **WHEN** the server says that the person has no access any more
- **THEN** nothing more is sent

#### Scenario: Another sign-in or household

- **WHEN** the person signs out or switches the household, the sign-in ends or Tasks is turned off while ticks wait
- **THEN** nothing more is sent, and no late answer shows the name of a task

### Requirement: German names for the first lists

With German texts the web and the Tasks screen of the Hub phone app SHALL show German names for
the first lists while nobody has renamed them, and SHALL leave the stored names as they are.

#### Scenario: German names

- **WHEN** a member with German texts opens Tasks and nobody renamed the first lists
- **THEN** they are called Einkaufen and Hausarbeit, and Private is called Privat
- **AND** a renamed list keeps its name, and other clients and tools still read the stored one

#### Scenario: Editing a first list

- **WHEN** a member with German on edits an untouched first list and saves without changing the name
- **THEN** the field shows the German name and no rename is sent

#### Scenario: Searching for a first list

- **WHEN** a member searches for Einkaufen or Hausarbeit and nobody renamed that first list
- **THEN** the search finds it, and the web launcher and Hub's household search show the German name to a member with German texts
- **AND** a list that was renamed, or added under the name Shopping or Chores, is neither found nor called by the German name
