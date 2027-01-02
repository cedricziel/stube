---
title: Use the household calendar
description: See your days, weeks and months, change events and connect a phone.
slug: calendar
---

# Check a weekly pickup on two phones

<!-- contributors -->

These synthetic files let you try your calendar apps before connecting them
to Stube. Each contains the entire series. Importing a file makes a local
copy and cannot test synchronization.

## Try an import today

Use disposable calendars and test accounts only. Set one calendar app to
Europe/Berlin and the second to America/New_York. Use each app's calendar
import, or its account's web import if the phone cannot open .ics files.

1. Save [pickup.ics](pickup.ics) and import it into an empty test calendar
   on each account. Find **Practice pickup** on March 21, 2027. Compare all
   three half-hour events with the original columns below.
2. Import [pickup-moved.ics](pickup-moved.ics) into **different empty calendars**.
   Hide the first copies. Both files reuse the same event identifier, so
   importing over the original may skip or duplicate the change.
3. Check that March 28 appears once at the new time. Berlin starts summer
   time that morning. New York has already changed clocks.

| Sunday in 2027 | Berlin original | New York original | Berlin edited | New York edited |
| -------------- | --------------- | ----------------- | ------------- | --------------- |
| March 21       | 09:00           | 04:00             | 09:00         | 04:00           |
| March 28       | 09:00           | 03:00             | 11:00         | 05:00           |
| April 4        | 09:00           | 03:00             | 09:00         | 03:00           |

To reproduce the file check from the repository root, run
`uv run docs/calendar/test_pickup.py`. This expands both files with an
independent reader. It does not exercise a phone or contact a Stube server.

[samples](samples) holds events as common calendar programs write them, all synthetic.
`days.tsv` lists the days of each in March and April 2027. After changing a sample, run
`uv run docs/calendar/write_days.py`, which finds the days with the independent reader.
`cargo test -p stube-ical` checks that Stube finds the same ones.

## Two-phone acceptance check

Use fresh test calendars. Connect two separate test members of the same
household on the two phones. Keep the display zones above.

1. Add a synthetic private appointment to A's personal calendar. Import only
   the original pickup into the shared calendar on A. Refresh B and check
   the original columns. Stop if B sees the private appointment.
2. On A in Berlin edit **only this occurrence** on March 28 to 11:00–11:30.
   Refresh B without importing another file. Check the edited columns,
   then refresh again and check for duplicates.
3. Export the series, import it into an empty independent calendar and check
   the edited columns again. Confirm no private appointment was exported.
4. Record the server revision, phone OS and app versions, zones and pass or
   failure per step. Omit credentials and calendar contents. Remove the test
   calendars and revoke the test app passwords.

## Check a file before sharing

Run the local format check from the repository root with Rust installed.

```sh
cargo run --quiet -p stube-ical --example check-event < docs/calendar/pickup-moved.ics
```

The check reads standard input, leaves the file untouched and sends no event
data to a server. A successful check means that Calendar can store the file.
Read the event details yourself before sharing. A title can still be private.

A file holds one event: one-off or repeating by any rule, timed or all day,
with its changed, added and left-out days. Alarms, invited people, private
classifications and properties that Stube does not know are kept exactly as
sent. Stube never contacts invited people. In the shared calendar, an event
marked private is as visible as any other. [samples](samples) holds synthetic
examples in the shape that calendar programs write.

The reader needs UTF-8 with CRLF line ends and `VERSION:2.0`. It refuses:

- a second UID, a UID above 255 bytes, tasks, journals and files with a `METHOD`
- an event without a readable start, and control characters in the text
- more than 1 MiB, 20,000 lines, 2,000 changed days, 5,000 left-out or added
  days, or parts nested deeper than 8 levels

<!-- /contributors -->

## See the calendar on the web

The server image includes the web page. If you build the server yourself, run
`make web` first. When Calendar is on, choose **Calendar**.

![Calendar showing the week from March 14 to 20, 2027, with a column for each day, the hours from 9 AM at the left, a line at 10 AM on Wednesday, March 17, which is marked as today, the events of that day at their hours with two of them beside each other, three events above the hours of other days, and the list of calendars at the left](week.png)

Choose how much to see:

- **Day** shows one day by the hour.
- **Work week** shows the week without the weekend. A narrow window or a phone has no room for it
  and shows the whole week.
- **Week** shows all seven days.
- **Month** shows titles on the days, and the events of the chosen day as a list.

The page opens with the view that you used last in this browser. The first time that is
**Week**, or **Day** in a narrow window. Use the arrows beside **Today** to move by the
length of the view, and **Today** to come back.

### Days and weeks

Events that overlap are beside each other, and events of a whole day or longer are above
the hours. **+3** means that three more events are at that time: choose it to list the whole
day. The red line is the present time. Today opens an hour before it, and other days in the
morning. **Today** also brings you back to the present time. Choose the date above a column to see that day alone.
In a narrow window or on a phone, **Week** shows its seven days in one row, with the number of
events on each day, and below it the list of the chosen day. **Day** shows the hours and the same
list below them: choose an event in the hours to find it in the list, and choose it there to
open it.

### Cancelled events

An event that another calendar app marks as cancelled stays in your calendar. It is crossed
out where its title is shown, and the list of the day labels it **Cancelled**; a screen reader
hears that word too. Long titles are shortened in the month and in the hours. A cancelled
all-day bar keeps the title wide enough to stay crossed out and lets the **Cancelled** label
shrink; in narrow week columns the label itself may be shortened, while the strike-through and
the event's accessible name still say it is cancelled. The month may show only the crossed-out
title; the list of the day always has the full title and label. When only one day of a repeating
event is cancelled, only that day is marked. The watch leaves a cancelled event out when it
looks for the next one.

![Calendar showing March 2027 with the day list of Thursday, March 18 showing School trip crossed out and labelled Cancelled, the month shortening its title, and the calendars at the left](cancelled.png)

### The month

![Calendar showing March 2027 with today, March 17, marked, titles on the days that have events with the colour of their calendar at the edge, a lock at private ones, a list of the four events of that day with the name of each calendar beside the month, and at the left New event and the calendars with a checkbox each: Private and Chess club under Only you, Household under Shared with the household, and New calendar](month.png)

Today is marked. Choose a day to list its events with their times and places. On a narrow
screen each day shows the number of its events with a dot in the colour of each calendar, up
to three, and the list is below the month.

### In every view

You have two calendars. **Household** is the one that everyone except guests has, and
**Private** is only yours. A lock marks private events. You can [add more](#add-a-calendar),
[subscribe to a calendar](#subscribe-to-a-calendar) and [share them](#share-a-calendar). A calendar that someone shares with you says whose it
is, such as **from Anna**. The edge of an
event has the colour of its calendar, and the list of the day names the calendar.

Your calendars are at the side, in groups by who sees them. In a narrow window or on a phone,
choose **Calendars** to open them. The button says how many are hidden.

![The list Calendars on a phone with Private and Chess club under Only you, Household under Shared with the household, a checkbox in the colour of each calendar, a button with three dots beside each, New calendar and Close](calendars.png)

Clear a calendar to hide its events. It stays hidden for you on the web and in Hub, on all
your devices, until you select it again. Nobody else sees what you hide, and it stays visible
to them. A connected phone still shows a hidden calendar: hide it in the phone's own calendar
app too. When you save, move or import an event into a hidden calendar, that calendar shows
again. A search result or a link shows its event until you leave Calendar. A guest sees only **Private**, if they were a member before.

To see a calendar in another colour, use the button with three dots beside its name and choose
**Change colour for you**. Nobody else sees a change. Choose **Calendar’s own** to undo it: from
then on you see the colour that its owner gives it. The owner of an added calendar chooses its
colour for everyone with **Rename or change colour**.

With a keyboard, move between days with the arrow keys and to the start or end of the week
with Home and End. Page Up and Page Down move by a month in **Month** and by a week in the
week views. In a week, Enter opens the day.

Times use the device's time zone. The first day of the week and the names follow your
language. **Refresh** and **Import** are in **More actions**, the button with three
dots. **Refresh** loads the events again with current access. A note above them
says when events are missing because they need too much work. An event that repeats too
often to work out appears once, marked **Repeats too often to show**. Personal calendars
on your device stay separate.

### Birthdays of your contacts

**Birthdays**, under **From Contacts**, shows the birthdays of the people in your address books.
You enter nothing again: a birthday is there as soon as its contact has one.

![Calendar showing March 2027 with a cake beside Kim Example and Robin Example on March 17, the list of that day with Kim Example, Birthday, and Robin Example, Birthday, turns 40, and at the left Birthdays under From Contacts](birthdays.png)

- You see the birthdays of the contacts that you can see, and nobody else learns of the ones in
  your own address books. A shared book shows its birthdays to everyone it is shared with.
- The age is there when the contact has a year of birth. Someone born on February 29 is shown on
  February 28 in other years.
- Choose a birthday to open the contact. That is the place to change or remove it. **Back** in
  Hub leads to the calendar again.
- Clear **Birthdays** to hide them, or choose **Change colour for you** in its menu. Both count
  for you alone, on all your devices.
- Birthdays are not in the calendars of a connected phone. A phone that has your Stube contacts
  shows their birthdays itself.
- An assistant or app needs access to your contacts as well as to your calendar to list them.

Stube does not remind you of birthdays yet.

<!-- contributors -->

### Render the pictures again

The picture is the real page with synthetic events. To render it again, run `make web`,
then this from the repository root, and copy `week-wide-light.png` to
`docs/calendar/week.png`, `month-wide-light.png` to `docs/calendar/month.png`, `details-phone-light.png` to `docs/calendar/details.png`,
`event-wide-light.png` to `docs/calendar/event.png`,
`cancelled-wide-light.png` to `docs/calendar/cancelled.png`,
`calendar-wide-light.png` to `docs/calendar/calendar.png`, `calendars-phone-light.png` to
`docs/calendar/calendars.png`, `birthdays-wide-light.png` to `docs/calendar/birthdays.png`, `which-phone-light.png` to `docs/calendar/which.png` and
`following-phone-light.png` to `docs/calendar/following.png`:

```sh
CALENDAR_SHOTS=/tmp pnpm exec vitest run clients/packages/stube_module/web/e2e/calendar-month.test.ts
```

The picture of the subscribe form is from Hub's module view with synthetic data. To render it
again, run `make web`, then this from the repository root, and copy `subscribe-light.png` to
`docs/calendar/subscribe.png`:

```sh
CALENDAR_SHOTS=/tmp pnpm exec vitest run clients/packages/stube_module/web/e2e/calendar-subscribe.test.ts
```

<!-- /contributors -->

### Find an event

Search in the web **Launcher** (**Ctrl+K** or **Command+K**) and **Search** on Hub's Home find
events by title, place and notes. In Hub the magnifier at the top of every app opens the same search. The line under the title says the next day, or the last one for an
event that is over, and the calendar: **Tue 5 Jan, 14:00 · Private**. The time is by the clocks of
the event's own time zone.

On the web, events appear in search only after you have opened **Calendar** once and chosen
**Allow access**.

Choose the event to see it in **Calendar**, by the clocks of your device. Calendar opens
in the view that you used last, marks the event and opens it. **Close** shows it on its day. If you use the work week and the
event is on a weekend, Calendar shows the whole week this time. If the event was deleted, or you
can no longer see it, Calendar says **This event is not in the calendar any more.** The address of
the page holds the ID of the event and the day, never the title.

- Everyone in your household except guests finds the events in **Household**.
- Only you find the ones in **Private**.
- The ones in an added calendar are found by the people who can see it: you alone, until you share
  it. When you end a share, that person no longer finds them.
- Household owners and admins do not find what they cannot see, and nothing tells them that an
  event was left out.
- An assistant or app that you allow to read your calendar finds what you find.
- Nobody finds the events of a deleted calendar. Only its owner finds them again after restoring it.
- The server keeps a copy of the words for search. Whoever runs the server can reach the
  stored data, also the copy that search uses.

Events from before this version, and those of an imported file, are found after a run in the
background.

### Add a calendar

Add a calendar for events that belong together, such as those of a club. Choose **New
calendar** in the list of calendars, give it a name and a colour, and select **Add calendar**.

![The question New calendar with the name Allotment, eight colours of which Green is chosen, a line that says that only you see the calendar and what is in it, and Cancel and Add calendar](calendar.png)

- **Who sees it:** only you, until you [share it](#share-a-calendar). Owners and admins of
  the household do not see its events. Whoever runs the server can reach the stored data.
- **What others can tell:** Household owners and admins can see in the record of
  permissions that you added a calendar, when, and with whom you share it. They cannot see
  its name or what is in it.
- **On your phone:** a connected phone should find the calendar at a later refresh, with its
  name and colour. [Which calendar to use](#which-calendar-to-use) says what to do if it does
  not.
- **How many:** you can add 20. Guests cannot add any.

To change the name or the colour, or to save the calendar as a file, use the button with
three dots beside it. Its events stay as they are. **Private** and **Household** keep
their names, because they say who sees them.

### Subscribe to a calendar

Follow a calendar that a school, club or another service publishes, such as its term dates.
Choose **Subscribe to a calendar** in the list of calendars. In a narrow window or on a phone,
open **Calendars** first.

![The form Subscribe to a calendar in Hub with the address https://school.example/calendar.ics, the name School, Pink chosen, the notes that only you see the calendar in Stube and can share it afterwards, that the address can hold a secret and is not shown again, and that the server can pass Stube on to another public server, and Subscribe and Cancel](subscribe.png)

1. Copy the calendar's address from the publisher's website. It often ends in `.ics`. A `webcal:` address works too.
2. Paste it under **Address**, and give the calendar a name and a colour.
3. Select **Subscribe**. Stube reads it in the background and shows its events when they arrive.

The address is like a password. It can contain a secret, and Stube does not show it again.
Whoever runs the server can reach the stored data. Only you see the calendar until you share
it; even household owners and admins do not. People you share it with see all its events,
including ones the feed adds later, but cannot change them. They do not see the address,
server names, why a read failed, or how many events are private or unreadable. Only a person
enters an address: an assistant cannot subscribe or enter a new one. Ask an assistant and it
gives you `https://<your server>/app/calendar/subscribe` to open in your browser.

Stube reads the calendar about once an hour and with **Refresh now** in its menu. Opening the
calendar or a phone does not read it. **Last refreshed** is the time of the last good read. If
a read fails, the events stay; the entry says **Could not refresh** with that time and, only
for you, why. Before any good read it says **Waiting for the first read** or, if the first
read fails, **Could not refresh** with no time. When a calendar that has events becomes empty
or damaged, Stube keeps them and says why. If its owner leaves or becomes a guest, it says
**No longer refreshed**. After a takeover, its new owner enters an address.

To change the address, choose **New address** in the calendar's menu. Name, colour and shares
stay. A refused address changes nothing. An accepted address replaces the old one, even if
its first read fails; the old events stay until a good read, then the new ones replace them.
Stube never stores events marked private or confidential, also when you have not shared the
calendar. At the next good read, an event that becomes private is removed and search forgets
it.

To stop, choose **Unsubscribe** and confirm. Nobody sees its events any more, and Stube keeps
them and the address for 30 days so that you can restore it under **Deleted calendars**. The
publisher's calendar stays as it is.

**Good to know**

- **Other servers:** Stube can pass the request to another public server, up to three times.
  Each server on the way learns your home's internet address and that Stube reads the
  calendar. Stube sends neither the earlier address nor your sign-in to the next server.
  The list names the calendar's server to you alone, and names the other server too when that
  one answered last.
- **Ten requests an hour:** subscribing, a new address, restoring a subscription with an
  address and **Refresh now** share 10 reads in 60 minutes for each person in a household.
  The page or assistant says when to ask again. A refused request changes nothing and counts
  nothing; unsubscribing is never limited and does not give a request back.
- **Phone alerts:** Stube takes alarms out of feed events, so Stube and the feed do not make a
  phone ring. A connected phone can still add its own default alert in the phone's calendar
  app. A feed calendar is read-only on the phone.
- **Old copies:** Stube cannot call back copies outside Stube, such as an archive, a backup
  made earlier or a phone that has not been online since.
- **An event without an ID:** Stube changes nothing and tries again every hour. Ask the
  publisher to give every event an ID, or enter a new address.

### Share a calendar

Share a calendar that you added with people you choose, or with everyone in the household.
Choose the button with three dots beside it, and then **Share calendar**.

1. Under **Share with**, choose a person or **Everyone in the household**. That is everyone
   except guests, and people who join later get it too.
2. Under **Access**, choose what they can do. With **Can see** they look at the events. With
   **Can change** they also add, change, move and delete them.
3. Select **Share** and read the question. It says who gets the calendar and how many events
   they will see. They see all of them, also those marked private. Confirm with **Share**.

The calendar is in their list at the next refresh, with your name beside it. Stube does not
send them a message.

- **Change or stop it:** open **Share calendar** again. Choose another access beside a name,
  or the cross, **Remove access for** that person. Someone who has the calendar by name and through the household
  keeps the stronger of the two.
- **When you stop sharing:** they no longer see the calendar in Stube, and copies on their
  phones go away at the next refresh. What they exported or wrote down before stays with
  them. The events that they added stay in your calendar.
- **Only you** can share, rename or delete the calendar. Nobody else can, also with **Can
  change**. Someone who can change it sees who else has it, because what they add is shared
  with those people.
- **Guests** cannot get a calendar. If a person with a share becomes a guest, the list says
  **Guest, can’t see this now**. They see it again when they are a member again, unless you
  remove the share.
- **Private** and **Household** cannot be shared with anyone else.

#### When someone shares a calendar with you

If you can only see a calendar, its events open without **Edit**, and you cannot move or
import events there. Ask the person whose calendar it is if you need to change something.

If it was shared with you by name, choose the button with three dots and **Leave calendar**
to end that. Only its owner can share it with you again. You cannot leave a calendar that the
whole household has. Hide it instead: clear its box, or choose **Hide** in its
menu.

### Delete or restore a calendar

Choose the button with three dots beside a calendar that you added, and then **Delete
calendar**. The question says how many events go with it. After you confirm, the calendar
and its events are gone everywhere in Stube, also for the people that you share it with.

You can bring it back for 30 days: choose **More actions**, then **Deleted calendars**, and
**Restore** beside its name. All its events are there as before, and only you see it. After
30 days it is deleted for good. Until then it counts as one of the 20 calendars you can add.

**Private** and **Household** cannot be deleted. An assistant asks you each time before it
deletes a calendar, also when you allowed it to change things unattended.

### Bring in another calendar

Choose **More actions**, then **Import**, to add all events of another calendar from one file.
[Move a calendar in](../calendar-import.md) shows how.

### Add an event

Choose a day and then **New event**. For today it starts at the next full hour. Enter a title
and when it starts and ends. Moving the start keeps the length. For whole days, select **All day** and choose the first and
the last day. Times are in the time zone of your device: **Change time zone** picks
another one, for example for a flight.

In **Day**, **Work week** and **Week** you can also click or tap an empty hour: a new event of one
hour opens there. With the keyboard, go to a day with the arrow keys and then choose **New event**.

**Repeats** offers every day, week, month and year, or every few of them. A weekly event
can have several days. It goes on forever unless **Stops** names a date or a number of
times. **Place** and **Notes** are optional.

**Reminder** offers the start, 10 minutes, 1 hour or 1 day before. For whole days it offers 9:00
on the day, the day before or the week before. **Add another reminder** adds up to five. The phones and
computers that have the calendar ring, not Stube. In a calendar that others have too, the
reminder rings for everyone who has it.

A new event starts in **Private**. Choose **Household** to share it, or a calendar that you
added. The line below the choice says who sees it:

- **Private, or a calendar that you do not share:** only you see the event in Stube. Owners
  and admins of the household do not. Whoever runs the server can reach the stored data.
- **Household:** everyone in the household except guests can see and change it.
- **A shared calendar:** the line names the people who see it. If it is someone else's, that
  person can share it with more people later.

**Save** adds the event and shows its day. If the connection drops or the server is too busy, **Try again** sends
the same event, so it is added only once. After a day, the page asks you to look for the
event in the calendar first.

**Cancel** and **Back** return to the calendar, or to the event that you were changing. If you entered something that is not saved, the page asks
before it discards it. While a question is open, **Back** closes the question only.

### Look at an event

Choose its day and then the event. It shows when it is, its calendar and who sees it, and the
place, the repeat, the reminders and the notes if it has them. If the event was set in another
time zone whose clocks differ from yours, a second line says the time there. **Close** or **Back**
returns to the calendar.

![Football practice on Wednesday, March 17, 2027, from 5:30 to 7:00 PM, at the sports ground, in Household with who can see it, every week on Monday and Wednesday until June 30, 1 hour before as reminder, its notes, and Edit, Close and Delete this day](details.png)

### Change an event

Open the event and choose **Edit**. If it repeats, choose **Only this day**, **This and all
following days** or **All days**. Change what you want and select **Save**. The event is then shown with the change. Everything else stays as the phone or
another app stored it.

![The form of Football practice, a weekly event on Mondays and Wednesdays, with its start and end, a line that says it is in Household and who can see it, Move to …, its repeat, a reminder 1 hour before and for whom it rings, place and notes, and Save, Cancel and Delete event](event.png)

- **Days changed one by one:** a new start or repeat for all days, or for all following ones, replaces them. The page
  says how many there are and asks first. A new title, place, note or end keeps them.
- **Another end of the repeat**, under **Stops**, keeps every changed and left-out day that still
  belongs to the event. A day counts by the date it had at first: one from before the new end
  that you moved to after it stays, and one from after the end that you moved to before it goes.
  The page asks only when a changed day would go, and says how many.
- **A repeat that the form cannot show**, such as the first Friday of a month, is named
  **By its own rule, as before** and stays. Moving such an event to another date needs a
  new repeat. So does a new time, if the rule itself names times.
- **The last date of a repeat** stays when you move a weekly event to another weekday. If
  the new weekday comes after it, choose a later date under **Stops**.
- **The night in autumn when the clocks go back:** an hour happens twice. If a day of a
  repeating event ends in the second of them and you change only its start, the event
  ends in the first, an hour earlier. Check the end after saving, and set it to a later
  time if the event must last longer.
- **Reminders:** choose another time, or **No reminder** to remove one. One at a time that the
  form cannot say is named **Set by another app** and stays until you change it. Days that
  were changed one by one keep their own reminders.
- **All day** changes what a reminder means: 10 minutes before becomes the day before at 23:50.
  One on the day at 9:00 does not fit an event with a time, so the form asks for another.
- **A reminder from an assistant:** the devices that have the calendar ring, not Stube. If
  other people have the calendar, the assistant always asks you before it sets one or changes
  its time, also when you let it delete or overwrite without asking.
- **Someone else was faster:** nothing is saved. The form shows the newer version and
  lists what you had entered, so that you can enter it again. The list stays until you
  save. If the event is gone, the page shows what you had entered before it closes.
- **The connection drops:** **Try again** sends the same change, which is made only once.
- **You are signed out:** nothing is saved, and on the web what you entered stays on the
  page. Copy what you need, reload the page and sign in again. Hub closes the page
  when it asks you to sign in, so there you enter it again.
- **An event that Stube cannot read in full** can be deleted here and changed in the app
  that made it.

Invited people are not told about a change.

### Change an event from one day on

A class moves to another time after the holidays, and the days before stay as they were:

1. Choose the first day that is different, and then the event.
2. Choose **Edit** and then **This and all following days**.
3. Change what you want and select **Save**.

![The question for Football practice, an event that repeats, with Only this day, This and all following days, All days and Cancel](which.png)

![The form of Football practice with the line This and all following days, from Wednesday, March 17, 2027. The days before it stay as they are.](following.png)

The event then ends before that day, and a second event goes on from there, in the same
calendar and with the same reminders. Phones and other apps show both.

- **The form shows the time of the series**, also when you had moved that one day.
- **Days that you changed or left out one by one** go to the event that has their date. If
  you change the start or the repeat, the page says how many after that day would be lost and
  asks first. **Keep editing** returns to the form with everything that you entered.
- **An event that stops after a number of times** is shared out. If four of ten times are
  over, the second event has six.
- **On the first day** the choice is not there, because it would be the same as **All days**.
- **An assistant** always asks you first when the second event has a reminder and other people
  have the calendar, because it rings for them.
- **Some events cannot be changed this way**, for example when another app already changed them
  from a day on. The page says so. You can still change only this day, or all days.

There is no undo, and the two events are not connected afterwards. To go back by hand, delete the
second event and change **Stops** of the first one, with **All days**, back to what it was. Days
after the split that were changed one by one are then lost.

### Use the menu of an event, a day or a calendar

Right-click it, press and hold it, or press Shift+F10 or the menu key while it has the focus.
An event offers **Open**, **Move to** another calendar and **Delete event**; one that repeats says
whether each is about this day, this and all following days, or all days. A day offers **New event here**. In **Day**, **Work
week** and **Week**, an empty time offers it too, and the event starts at the half hour you point
at. A calendar in the list offers what the button beside it does. A menu leaves out what you
cannot do in a calendar that you can only see.

### Move an event to another calendar

Open the event, choose **Edit**, with **All days** if it repeats, and then **Move to …** and then the
calendar. With only two calendars, the button names the other one. Save your other changes
first. The question says who will see the
event or who no longer does. Confirm to move it with all its days.

After a move out of **Household** or a shared calendar, the people who do not have the other calendar lose the event at once in Stube, and on their phones
at the next refresh. What someone exported or wrote down before stays with them. One day of a
repeating event cannot move alone.

### Delete an event

Open it and choose **Delete event**, or **Delete this day** if it repeats. For more days of a repeating
event, choose **Edit** and the days first, and then **Delete this and all following days** or **Delete event**. Read the question and confirm. The day, the days from then on, or the event with all its days, goes away on connected
phones at their next refresh, and for everyone who sees the calendar that it was in. If someone changed the event in the meantime, it
stays and the form shows the newer version. If no answer arrives, the page says that it
is not known whether the event was deleted. Confirm again: it is deleted only once. A whole
event stays on the server for 30 days and can be brought back. An assistant connected to Stube
can list the deleted events of a calendar and restore one.
Deleting one day, or this and all following days, is an edit: the event stays and nothing is
kept for restoring. A calendar keeps at most 20 earlier versions of one event, and 20,000
deleted events in all. When a new one comes, the oldest goes.

### Bring back a deleted event

A deleted event can come back for 30 days. After that it is removed for good.

1. Open the **⋯** menu beside the calendar, or right-click the calendar, and choose
   **Recently deleted**. With one calendar on a phone, choose **More actions**, then
   **Recently deleted in Household**. The calendar must be one you can change.
2. Choose **Restore** beside the event. It is in the calendar again and on connected phones
   after their next refresh. If the calendar was hidden, it is shown again.

![Recently deleted for Household: Choir practice was deleted on 15 March, and for Dentist there is the version before a change, each with the event day, the last day and Restore](recently-deleted.png)

![The same window on a phone](recently-deleted-phone.png)

**Version before the change** is how an event was before another program, such as
Thunderbird, replaced it. Stube asks before it restores one. If the event is still there,
its current version is then kept in the same list.

> **Thunderbird on a computer:** if somebody changed or deleted the event in the meantime,
> Thunderbird asks when you save. **Submit my changes anyway** stores your version, and the
> other one stays under **Recently deleted** for 30 days. **Discard my changes and reload**
> keeps what is in Stube.

Everyone who can change a calendar finds there what was deleted while they could see it. Who
can only see the calendar does not find the list. Subscription calendars and the birthday
calendar have no list.

<!-- contributors -->

The pictures are the real page with synthetic events in Hub's window. To render them again,
run `make web`, then this from the repository root, and copy `recently-deleted.png` and
`recently-deleted-phone.png` to `docs/calendar/`:

```sh
CALENDAR_SHOTS=/tmp pnpm exec vitest run clients/packages/stube_module/web/e2e/calendar-recent.test.ts
```

### Check the same pickup in Hub

Open **Calendar** in Hub. If you signed in before Calendar became available,
choose **Sign in again** on its tab. The month stays in the app.

On web, create three weekly Berlin pickups starting March 21, 2027 at 09:00.
Open Hub in New York. Change only the middle day to 11:00 Berlin time in Hub,
refresh on web and compare both displays with the drill above. Revoke the
second account's access and refresh. No pickup should remain. Record the
client versions and results with synthetic data only. The Chromium test
uses Hub's host page with a simulated platform bridge. The physical phone
trial remains outstanding.

## Import and export

Calendar is off until a household owner or admin turns it on, in
**Admin → Apps** on the web or **Settings → Modules** in Hub. GET `/api/calendar/v1/events` or call
`calendar_list_events` with `{}` to find shared events with calendar:read.
Both return `ids` in ascending UUID order. Use the full global ID for MCP
and its last UUID segment for REST. Guests cannot list or open series.

A member can PUT JSON with an `ical` string and the `calendar` for it
to `/api/calendar/v1/events/{id}` using a fresh UUIDv7. A replaced event stays in its
calendar and needs no name for it. Without an If-Match
header this only creates. Keep the quoted `etag` from the response and send
it as If-Match when replacing the event. Use a fresh Idempotency-Key for
each change and reuse it only to retry that same change. GET returns the
original `ical` and current `etag`. A 412 means refresh before editing again.

To add an event without iCalendar text, send its fields to `POST /api/calendar/v1/events`
or call `calendar_create_event`. `GET /api/calendar/v1/calendars` and
`calendar_list_calendars` give the calendars' IDs: `shared` for the household and `private`
for the caller alone. Nobody else can find an event of a private calendar: its ID answers
404 like an unknown one, also for owners and admins. For each calendar, `seen_by` says who
sees it now: `you`, `household` or `people`. `can_change` says whether the caller can add,
change and delete events there. Where it is `false`, such a request answers 403.

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: "swimming-1"' https://stube.example/api/calendar/v1/events \
  -d '{"calendar": "stube:calendar:calendar:<id>", "title": "Swimming",
       "start": {"date_time": "2027-03-02T17:00:00", "time_zone": "Europe/Berlin"},
       "end": {"date_time": "2027-03-02T18:00:00", "time_zone": "Europe/Berlin"},
       "repeat": {"frequency": "weekly", "weekdays": ["tu", "th"], "until": "2027-04-08"},
       "location": "City pool", "notes": null}'
```

For an all-day event, give `{"date": "2027-03-02"}` for both. The end is the day after
the last one.

For reminders, add `"reminders": [{"minutes_before_start": 10}]`, at most five new ones. The
devices that have the calendar ring, and Stube sends nothing. For an all-day event, count from
midnight at its start: 900 is the day before at 9:00, and -540 is the day itself at 9:00.

To change an event, send the fields that differ with PATCH to
`/api/calendar/v1/events/{id}`, with the current `etag` as If-Match, or call
`calendar_update_event`. Everything else that a phone saved stays as it is. Add
`recurrence_id`, as the list below returns it, to change one day only. A new start or
repeat does not fit days that were changed one by one. The server then answers 409 with
their number until the request has `"discard_changed_days": true`. When only `until` or `count`
differs, it does so only for changed days after the new end, and the others stay.

`reminders` is the whole list. Name one that stays by the `id` from the last answer, and add
`minutes_before_start` to change its time. One that is not in the list is removed. Without
`reminders`, all stay. A reminder after the start, such as -540, does not fit an event with a
time. A change from an all-day event to one with a time therefore answers 400 until that
reminder gets another time or is left out of the list.

To delete an event with all its days, send DELETE to the same address with the
current `etag` as If-Match. Add `?recurrence_id=` to delete one day. A repeated request
with the same Idempotency-Key gets the first answer. Without a key, an event that is
already gone answers 404. A whole event stays on the server for 30 days:
`GET /api/calendar/v1/calendars/{id}/deletions` and `calendar_list_deletions` list what can
come back, and `POST /api/calendar/v1/calendars/{id}/deletions/{deletion}/restore` or
`calendar_restore_event` brings it back. Deleting one day or this and all following days is
an edit and keeps nothing. A caller with calendar:write and without calendar:read gets 412
for every deletion that finds nothing to delete, so the answer does not tell whether the
event exists.

To move an event with all its days to another calendar, send `{"calendar": "<id>"}` with
POST to `/api/calendar/v1/events/{id}/move`, with the current `etag` as If-Match, or call
`calendar_move_event`. The iCalendar text and its UID stay the same. The answer names the
new ID and `etag`, and the old ID answers 404 for everyone. A 409 means that the other
calendar already has an event with this UID. An assistant asks you before every move, also
when you allowed it to change things unattended. Moving needs calendar:read and
calendar:write.

To add a calendar that only you see, send POST with a `name` and, if you like, a `colour`
to `/api/calendar/v1/calendars`, or call `calendar_create_calendar`. The colours are teal,
blue, purple, pink, red, orange, green and grey. The answer has the calendar's ID, which
events, moves and imports take like any other. PATCH `/api/calendar/v1/calendars/{id}` or
`calendar_update_calendar` gives it another name or colour. Each person can add 20, and
gets `urn:stube:problem:insufficient-storage` for more. Guests cannot add any.

To hide a calendar on your screens, or to give it a colour that only you see, send
`{"hidden": true}` or `{"colour": "pink"}` with PATCH to
`/api/calendar/v1/calendars/{id}/display`, or call `calendar_set_display`. It works for every
calendar in your list, also **Private** and **Household**, and `null` brings back the
calendar's own colour. Nobody else can see your choice. It ends when you lose the calendar. A
connected phone still shows a hidden calendar, because the phone has its own switches.
`GET /api/calendar/v1/occurrences` and `calendar_list_occurrences` list its events too,
unless you add `shown=true`.

To share a calendar that you added, use the routes that files and albums use. Send POST to
`/api/v1/shares` with the calendar's ID as `object`, an account ID as `subject` and
`viewer` or `editor` as `role`. For the household, name its ID and add
`"audience": "members"`, which leaves guests out. PATCH and DELETE on `/api/v1/shares/{id}`
change and end a share. Only the owner can do that, and a person can end a share that names
them. An assistant calls `core_share`, `core_update_share`, `core_unshare` and
`core_list_shares`, with calendar:write to change and calendar:read to list. It asks you each
time, also when you allowed it to change things unattended. Before someone gets more, the
question says how many events become visible, and that private ones are among them. After the
end of a share, the calendar's ID answers 404 like an unknown one.

A calendar whose owner is gone has no `owner` in the list. When `can_take_over` is true, POST
`/api/calendar/v1/calendars/{id}/take-over` or `calendar_take_over_calendar` makes you its
owner. An assistant asks you each time. A calendar that has an owner answers
`urn:stube:problem:conflict`, also for the 30 days in which they can still come back.

To add a whole calendar file, send it with POST to `/api/calendar/v1/calendars/{id}/import`.
`{id}` is the last part of the calendar's ID. Ask with `dry_run=true` first: the answer
counts the events that are new, already there or different, and lists what is left out with
its line and the reason. Nothing is stored then. The same request without `dry_run` stores
all events or none.

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: text/calendar' \
  --data-binary @calendar.ics \
  'https://stube.example/api/calendar/v1/calendars/<id>/import?dry_run=true'
```

An event that is already there with other text stays as it is, unless you add
`replace=true`. Events marked private or confidential are left out of a calendar that
other people see, unless you add `include_private=true`. If Stube cannot tell which events
of a file are private, every event of that file is treated as possibly private and left out
unless you add `include_private=true`; the report gives the reason `may_be_private`. A repeated request adds nothing twice, so it needs no
Idempotency-Key, and the route ignores one. A file has at most 32 MiB and 50,000 entries, and
a calendar holds 20,000 events. A 429 means that two other files are being read: wait as
long as `Retry-After` says. Importing needs calendar:read and calendar:write.

To save a calendar as one .ics file, send GET to `/api/calendar/v1/calendars/{id}/export`.
It needs calendar:read. A file that does not end with `END:VCALENDAR` was cut off: save it
again. There is no tool for it, because the file does not fit in an answer to an assistant.

An assistant uses `calendar_import_events` for a file of at most 1 MiB. It asks you before
every import, also when you allowed it to change things unattended. The question names the
calendar and who sees it, says when private events are shared, including when Stube cannot
tell which events of a file are private, or different ones replaced, and gives the numbers. It shows no text from the file. If Stube could not check the file first,
the question says so.

To ask what happens in a time range, send GET to `/api/calendar/v1/occurrences` or call
`calendar_list_occurrences`. Both need calendar:read. `from` and `to` are dates at most
400 days apart, and `to` itself is left out. `time_zone` is an IANA name such as
`Europe/Berlin`. The dates begin at midnight there, and all-day events use it too.

```sh
curl -G -H "Authorization: Bearer $TOKEN" https://stube.example/api/calendar/v1/occurrences \
  -d from=2027-03-01 -d to=2027-04-01 -d time_zone=Europe/Berlin
```

Each item is one day of one event, in order of start. Pass `next_cursor` as `cursor` for
the next page. `incomplete: true` means that the range was too much work for one answer
and events are missing: ask for a shorter range. `too_often: true` marks an event that
repeats too often to work out, answered once. `cancelled: true` is present only when the
event, or that day, has `STATUS:CANCELLED`; other days leave the field out.

The corresponding MCP tools are `calendar_get_event`, `calendar_put_event`,
`calendar_update_event`, `calendar_move_event` and `calendar_delete_event`. Pass `stube:calendar:event:{id}` as `id` and the quoted
revision as `if_match` when replacing, changing, moving or deleting. Both interfaces require calendar:read for export and
calendar:write for import and deletion. Every member can see an event in the shared calendar.

Before an assistant saves a new event with `calendar_put_event`, it asks you and names the
calendar and who sees it: "Private, seen only by you" or "Household, seen by all but
guests". Before it replaces, changes or deletes an event, the question says which calendar
the event is in. `calendar_create_event` only adds an event and does not ask, except for a
reminder as below. If you allowed the assistant to change things unattended, it asks only
before a move, an import, the deletion or a share of a calendar, and such a reminder.

A new reminder that rings for other people always asks, and so does another time for one:
through `calendar_create_event`, `calendar_update_event` and an alarm in the text of
`calendar_put_event`. The question names the calendar, who sees it and the reminder. An app
that cannot ask gets 403, and nothing is stored. The question before a move says when the
event's reminder will ring for others. A change that makes an existing reminder ring at another
time or more often does not ask for that reason: a new start, a new repeat, or switching
between an all-day event and one with a time.

<!-- /contributors -->

## What happens when someone leaves

What you add to the household's calendar stays when you leave. So do calendars that you
share: the people who have them keep what they could do, but nobody can share, rename or
delete them while you are away. You no longer see a calendar that others shared with you.

Nobody can read your private calendar and the calendars that only you see then, not even the
owner of the household or you. They are kept for 30 days: if you join the same household again in that time, they are yours
as before. Connect your phone again, because old app passwords do not work any more. After 30
days they are deleted. If you delete your account, they are deleted at once. After 30 days, or
when you delete your account, a calendar that you share has no owner any more.

**Take over a calendar whose owner has left.** The list says "its owner has left". Open the
menu beside the calendar, choose **Take over calendar** and confirm. You become its owner, so
you can share, rename and delete it. Nobody else gets or loses access. You can do this if you
can change the calendar. If nobody can change it, everyone who sees it can. The first person
who confirms gets it. An owner who joins again after 30 days does not get it back.

To take your
events with you, [save the calendar as a file](../calendar-import.md#save-a-calendar-from-stube)
before you leave. To take everything that is yours, open **Settings → My data** on the web and
choose **Export my data**.

A guest keeps the private calendar that they had as a member, and does not see the
household's calendar. The calendars that they added wait until they are a member again. The
people with whom they share one keep it. A calendar that nobody else sees is part of **Export
my data** all the same. A shared one is not, because others can go on adding events to it.

An export of the whole household holds **Household** and the calendars that everyone in the
household can see. It says that others are left out, also where there are none.

## Connect a phone

[Deutsch](../de/connect-a-phone.md)

Your server needs HTTPS. Each person connects with their own account.

### Set up an iPhone, iPad or Mac

No one has tried this on a real device yet. The words on your device can differ. If a
step fails, connect by hand as described below.

If you added Calendar, Contacts or Tasks of this household to the device by hand before,
remove those accounts from the device first. Otherwise you see everything twice.

1. On the device itself, open **Calendar** in Hub or on the web in Safari. Choose
   **More actions**, then **Connect a phone** and **Set up this device**. Hub continues in your default
   browser, which must be Safari.
2. Check the device name and the apps, then choose **Continue**. Every app that is on is selected. The server may
   ask for a new sign-in first. If the name is already connected, the setup replaces that
   connection as soon as the device uses the new one. A connection that also opens an app
   you did not choose stays. You can disconnect it in **Connected phones**. For a name that is
   already connected, the button says **Replace and continue**.
3. The next page names the server, the account and the device. Check that the account is
   yours. With someone else's link, what you add to these apps on the device goes to
   them. Choose **Download setup file**. The link works once and for 10 minutes. It also
   ends when you sign out of Stube or change your password. If no file arrives, choose
   **No file arrived** on the same page.
4. Install the file:
   - **iPhone or iPad:** open **Settings** and tap the downloaded profile, or look under
     **General → VPN & Device Management**. Tap **Install** within 8 minutes, or the
     device deletes the file.
   - **Mac:** open the file, then **System Settings → General → Device Management**, and
     install the profile. Then delete `stube.mobileconfig` from **Downloads**. It holds a
     readable password for the apps you chose.

The device calls the file unsigned, because a home server has no certificate that Apple
knows. Check that the server address in it is yours. Photos and Files are not part of
the setup: they have their own Stube apps.

To set up a phone or tablet from a computer, open **Calendar** on the web there, choose
**More actions**, then **Connect a phone** and **Set up another device**. Name the device and choose
**Show code**. Scan the code with the device's camera, open it in Safari and go on with
step 3. The code works once and for 10 minutes. Do not show it to anyone else, because it
connects a device to your account.

### Set up an Android phone

No one has tried this on a real device yet. Android needs an extra app: install **DAVx5**
first.

1. On the phone, open **Calendar** in Hub or on the web. Choose **More actions**, then
   **Connect a phone** and **Set up this device**, or scan the code from **Set up another device**.
2. Check that the account on the next page is yours, and choose **Continue with DAVx5**.
3. Choose **Open DAVx5**. The server, username and password are filled in. Finish adding
   the account there. Then select **Private**, **Household** and the calendars that you
   added under CalDAV, and **Private** and **Household** under CardDAV.
4. Close the page. Its button holds a password for the apps you chose.

The button opens only DAVx5, so no other app gets the password. If DAVx5 is not installed,
the browser may show it in the app store: install it, go back to the page and choose the
button again. If DAVx5 is installed and nothing opens, your browser cannot open apps this
way. Disconnect the device under **Connect a phone** and connect by hand as described below.

To remove the setup, remove the account in DAVx5.

### Remove an Apple setup or stop a device

To remove the setup, remove the profile in the same place on the device. Its accounts and
their data leave the device with it. To stop a device that you do not have, choose
**Disconnect** in **Connected phones**. It then gets no new data, but what it already
downloaded stays until the profile is removed.

### Connect by hand

1. Open **Calendar** on the web or in Hub. Choose **More actions**, then
   **Connect a phone**. The page shows the server address, which ends in `/dav/calendar/`, and the
   username.
2. Choose **Create app password** and name the phone. The password opens
   Calendar only and is shown once. The server may ask for a new sign-in first.
   Create one password for each phone.
3. Add the account on the phone.
   - **iPhone:** open **Settings → Apps → Calendar → Calendar Accounts → Add
     Account → Add Other Account → Add CalDAV Account**. Before iOS 18,
     start at **Settings → Calendar → Accounts**.
   - **Mac:** open **System Settings → Internet Accounts → Add Account → Add
     Other Account → CalDAV account**. If the Mac asks for an account type,
     choose **Manual**.
   - **Android:** Android has no CalDAV account of its own. Install an app
     that syncs CalDAV and add the account there.
4. Enter the server address, username and app password. Select **Private**,
   **Household** and the calendars that you added. Leave the personal calendar as the default and decline any prompt to merge
   or upload existing calendars.

### Which calendar to use

Your device shows **Private**, **Household** and each calendar that you added. Only you see
the added ones. Events in **Private** are only for you. Everyone in the
household except guests sees and changes the events in **Household**. If you are a guest, your
device shows no **Household**, and **Private** only if you were a member before.

Check which calendar the app uses for new events, because it may choose **Household**.

If you connected the device before Stube had private calendars, **Household** keeps working and
**Private** may appear by itself. If it does not, remove the account from the device and set
it up again. Events that are saved in Stube come back. Do the same if a calendar that you
added does not appear. In DAVx5, open the account, refresh its list of calendars and select
the new one.

On the device you can add, change and delete events in all of these calendars. You can also
choose another colour there. Stube takes the nearest of its eight colours and shows it to
you everywhere; nobody else sees a change. Do the rest in Stube: the server refuses to add,
rename or delete a calendar from a device.

### See and disconnect phones

**Connected phones** on the same page lists each password with its last use.
**Disconnect** asks first and then revokes one, for example after a lost phone.
It names any other app that the password also opens. If an older Hub
cannot open the page, use **Settings → App passwords and tokens** on the web.

<!-- contributors -->

### CalDAV details

Discovery and collection refresh use CalDAV protocol requests. Their
`ParityExemption` covers client negotiation only. Event content has the
REST and MCP counterparts above. `/dav/calendar/household/` is the shared calendar and
`/dav/calendar/private/` the caller's own, so everyone uses the same address for their
own calendar. Guests cannot browse the shared one. A calendar that someone added is
`/dav/calendar/<id>/`, where the ID is the last part of its global ID. The address stays when
the calendar is renamed or restored. An unknown, deleted or foreign one is 404.
`calendar-color` holds its colour and `current-user-privilege-set` what the app password may
do there. `PROPPATCH` sets `calendar-color` for the caller only, to the nearest colour of
Stube without regard to lightness and opacity; an unreadable value is 409. Another property
is refused with `cannot-modify-protected-property`, and then nothing changes. `MKCALENDAR`
and `MKCOL` answer 403.

Refresh uses full ETag listings and whole-event calendar-multiget or
calendar-query with a VCALENDAR filter and optional VEVENT child, which may hold a
`time-range`. The answer then holds the events with a day in that range, and any that
Stube could not check. Another filter answers 403 with `supported-filter`. Clients
requiring partial components or incremental sync are unsupported. Requests use absolute paths inside the collection that they are sent to.
Each XML request is limited to 64 KiB, multiget to 200 paths and reports to
20,000 entries and 8 MiB of calendar content. Fetch larger sets in batches.

## Save one change and refresh

A CalDAV client creates a resource such as `/dav/calendar/household/pickup.ics`
with `PUT`, `Content-Type: text/calendar` and `If-None-Match: *`. For an edit,
send the whole series with the same UID and the latest quoted ETag in
`If-Match`. A `PUT` without `If-Match` and `If-None-Match` creates the event or
replaces what is there and keeps the version before for 30 days. After a 412,
fetch the current series and reconcile changes before saving. A 428 means a
condition is a wildcard, repeated, unreadable or not accepted for that request.
At 20,000 events a calendar can still edit and refresh existing entries,
but a new event returns 507.

`DELETE` with the latest quoted ETag in `If-Match` removes the event for everyone
and keeps it for 30 days. A `DELETE` without `If-Match` and `If-None-Match`
does the same. A 412 means that someone changed it since. A 404 means that it
is already gone.

Run `cargo test -p stube --test calendar` with the test database configured.
Two synthetic members use different app passwords. The test rejects a file
containing a second, private appointment, moves only the March 28 pickup,
checks both refresh methods and reimports the exact export into a fresh
household. Run `uv run docs/calendar/test_pickup.py` to expand the same bytes
in both zones. These checks cover HTTP clients and an independent file reader.
Compatibility with specific phone apps still needs the two-phone check above.

<!-- /contributors -->
