---
title: Move a calendar in
description: Bring all events of another calendar into Stube with one file, or save yours as one.
slug: calendar-import
---

# Move a calendar in

Most calendars can save all their events as one file that ends in **.ics**. Stube shows you
what such a file would add, and imports it when you agree.

## Save the file

In your other calendar, look in the settings for **Export**. Save the calendar as an .ics
file on the device where you use Stube. Some calendars give you a .zip file: open it
first and use the .ics file inside. If you have several calendars, you get one file for
each.

The file holds everything that is in the calendar. Delete it when you are done.

## Import it

1. Open **Calendar** on the web or in Hub. Choose **More actions**, the button with three
   dots, and then **Import**.
2. Choose where the events go:
   - **Private:** only you see them in Stube. Whoever runs the server can reach the stored
     data.
   - **Household:** everyone in the household except guests can see and change them.
3. Select **Choose file** and pick the .ics file. Nothing is saved yet.
4. Read what the file would add and what is left out.
5. Select **Import**. The page says what was added. A large file can take a minute.

![The import page with Private chosen: 4,988 new events, 10 already there, 2 that differ with the choice to keep or replace them, and what is left out with the lines of three tasks](calendar/import.png)

Stube imports all these events or, if something goes wrong, none.

![After the import: 4,988 events added to Private, 10 already there, 2 kept as in Stube, and the tasks and one damaged entry that were left out](calendar/imported.png)

## What the page asks and says

- **Events that are already there** are not added twice. You can import a newer file of the
  same calendar later, and only new events are added.
- **Events that are already there, but the file differs:** they stay as they are in Stube.
  Choose **Replace them with the file** if the file is newer.
- **Events marked private:** another calendar can mark a single event as private or
  confidential. Stube leaves these out of **Household** and tells you how many there are.
  Select **Also import** to share them too. In **Private** they are imported like the others.
  If Stube cannot tell which events in the file are private, it treats every event as
  possibly private and leaves all of them out of **Household** unless you include them.
- **Left out:** choose a line to see which entries these are, and where they are in the
  file. Tasks and journal entries are not events. A damaged entry has to be repaired in the
  other calendar, or added by hand.

Changed days, reminders and time zones come along. Stube does not contact invited people,
and does not open any address in the file.

## If something goes wrong

- **The connection drops:** choose **Try again**, or choose the same file again later. Events
  that were already added are not added twice.
- **The file is too large:** a file can have 32 MiB and 50,000 entries, and a calendar holds
  20,000 events. Save a shorter time from the other calendar, for example without the oldest
  years.
- **The file is damaged:** Stube may not be able to read all of it. Repair it in the other
  calendar, or add the missing events by hand.
- **This is not a calendar file:** check that the file ends in .ics and that it is not a .zip.
- **Stube is reading other calendar files:** wait a moment and choose **Try again**.

## Save a calendar from Stube

You can take your events out in the same way, to keep a copy or to move to another
calendar.

1. Open **Calendar** on the web or in Hub.
2. Use the button with three dots beside the name of the calendar, then **Save as a file**. In
   a narrow window, choose **Calendars** first. A guest finds **Save Private as a file** in
   **More actions**.
3. In Hub, choose where the file goes. On the web, your browser downloads it.

The file ends in .ics and holds every event of that calendar with its days, changes, reminders
and time zones. Other calendars can import it, and so can Stube. Anyone who has the file can
read it, also the events of your private calendar.

If a program says that the end of the file is missing, the download was cut off. Save the
calendar again.

## See the events on your phone

To see the events on your phone, [connect it to Stube](calendar/README.md#connect-a-phone).
Remove the old calendar from the phone afterwards, or you see every event twice.

<!-- contributors -->

## Render the pictures again

The pictures are the real page in Hub's window with a synthetic file of 5,000 events. To
render them again, run `make web`, then this from the repository root. Copy
`import-light.png` to `docs/calendar/import.png` and `imported-light.png` to
`docs/calendar/imported.png`. `make web-check` walks through the same steps without saving
pictures.

```sh
CALENDAR_SHOTS=/tmp pnpm exec vitest run clients/packages/stube_module/web/e2e/calendar-import.test.ts
```

The server's own checks are `cargo test -p stube --test calendar_import` and
`cargo test -p stube-ical file_tests`. `calendar/README.md` describes the request for other
programs.

<!-- /contributors -->
