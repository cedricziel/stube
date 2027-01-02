# Spec Delta

## Purpose

A person sees a day, a work week, a week or a month of the calendars that they chose, on
a wide screen and on a phone, with eyes, keyboard or screen reader.

## ADDED Requirements

### Requirement: List of calendars

Web and Hub SHALL list the caller's calendars as checkboxes in their colours, in the groups
"Only you", "Shared with the household" and "Shared with chosen people", and SHALL keep what
is hidden.

#### Scenario: Hide and come back

- **WHEN** a member hides "Work", closes the window and opens Calendar on another device
- **THEN** "Work" is listed there as hidden, and no view shows its events

#### Scenario: Something new in a hidden calendar

- **WHEN** a member saves, moves or imports an event into a hidden calendar
- **THEN** that calendar is shown again, and the other hidden ones stay hidden

#### Scenario: A link into a hidden calendar

- **WHEN** a member opens an event of a hidden calendar from the search or a link
- **THEN** its calendar is shown on that page, and hidden again when Calendar is opened the next time

#### Scenario: The choice cannot be saved

- **WHEN** the server does not take the choice
- **THEN** the switch and the events go back to what they were, and the page says so

#### Scenario: Without colour

- **WHEN** a member cannot tell the colours apart or uses a screen reader
- **THEN** each event says its calendar's name, and a calendar of someone else says whose it is

#### Scenario: A calendar that is gone

- **WHEN** a calendar was deleted or is no longer shared with the member
- **THEN** the next refresh drops it from the list with its events, and a form that was open for it says so and keeps what was typed
- **AND** a 403 `urn:stube:problem:forbidden` for the whole list clears everything, as today

### Requirement: Say who sees an event

The form SHALL offer each calendar that the caller can change, SHALL start in Private and
SHALL name who sees the chosen one before saving.

#### Scenario: Calendar of someone else

- **WHEN** B adds an event to A's calendar, which B can change
- **THEN** the form names who sees it and says that A can share it with more people

#### Scenario: Can see only

- **WHEN** B opens an event of a calendar that B can only see
- **THEN** its details are shown without Edit, Delete or Move, and the calendar is not offered for new events

### Requirement: Read an event before changing it

An event that a person opens, or its address, SHALL show its title, when it is, its calendar and
who sees it, and its place, repeat, reminders and notes when they are set. What is not set SHALL
be left out. A time zone SHALL be named only when its clock differs from the device. Edit SHALL
open the form, and saving or cancelling the form SHALL lead back to the event.

#### Scenario: Open an event

- **WHEN** a member chooses an event without a place and with a reminder
- **THEN** it shows its time, its calendar and the reminder, says nothing about a place, and offers Edit, Close and Delete event

#### Scenario: Another time zone

- **WHEN** a member in Berlin opens an event that is set in New York time
- **THEN** it shows the time in Berlin and below it the time in New York with that zone

#### Scenario: One day of a repeating event

- **WHEN** a member chooses a day of a repeating event
- **THEN** that day opens at once and says how the event repeats, and Edit asks which days to change

#### Scenario: After the form

- **WHEN** a member saves, moves or cancels in the form, or goes Back from it
- **THEN** the event is shown again with what is stored now, and Close or Back leads to the calendar

#### Scenario: An event that Stube cannot read

- **WHEN** a member opens an event whose fields cannot be read, in a calendar that they can change
- **THEN** the page opens that offers only deletion

### Requirement: Choose a view

Calendar SHALL offer Day, Work week, Week and Month with Today, previous and next, and SHALL
open with the last view that was used in that browser. Without one it SHALL open with Day
below 560 pixels and Week from there on. Below 560 pixels it SHALL NOT offer Work week: a kept
Work week shows as Week there, and stays kept for a wide window.

#### Scenario: A kept work week on a phone

- **WHEN** a member who uses Work week opens Calendar at 390 pixels, and later in a wide window
- **THEN** the phone shows Week without a choice for Work week, and the wide window shows Work week

#### Scenario: The choice keeps its place

- **WHEN** a member switches between the views in a window of a given width of 560 pixels or more
- **THEN** the choice of view stays where it is, however long the title is

#### Scenario: Move through time

- **WHEN** a member chooses Next in each view
- **THEN** the shown time moves by a day, a week, a week and a month, and the title names the days in view in the member's language

#### Scenario: Weeks where the person lives

- **WHEN** the locale starts its week on Sunday, or has its weekend on Friday and Saturday
- **THEN** Week starts on the locale's first day, and Work week shows the days that are not its weekend

### Requirement: Hours of a day

Day, Work week and Week SHALL place each event by its local time, SHALL show overlapping
events beside each other and SHALL show all-day events in a row above the hours.

#### Scenario: Three events at once

- **WHEN** three events overlap and a fourth follows
- **THEN** the three are side by side and readable, and the fourth has the full width

#### Scenario: More than fit

- **WHEN** ten events overlap in Week
- **THEN** a button says how many are not drawn and opens the list of that day with all ten

#### Scenario: Over midnight and several days

- **WHEN** an event lasts from 22:00 to 02:00, one is all day for three days, and one lasts 30 hours
- **THEN** the first is in both columns and marked as going on, and the other two are bars above all their days

#### Scenario: Night of a clock change

- **WHEN** the view shows March 28, 2027 or October 31, 2027 in Berlin
- **THEN** each event is at its time on the clock, no event is missing or doubled, and two events in the repeated hour each say their offset

#### Scenario: Not everything could be read

- **WHEN** the server answers `incomplete`, or the range has more days than the screen loads
- **THEN** every view says that events are missing and that hiding a calendar can help, and none says "No events"

### Requirement: Begin at the present time

Day, Work week and Week SHALL open an hour before the present time when today is one of their
days. Otherwise they SHALL open an hour before the first event that starts on one of them, and
shortly before 07:00 when none does. A person who has the page open SHALL be left where they
are, until they choose **Today**.

#### Scenario: Afternoon

- **WHEN** a member opens Day at 14:20
- **THEN** the hours start at 13:20
- **AND** a line marks the present time without crossing the words of an event

#### Scenario: Another day

- **WHEN** a member moves to a day whose first event starts at 15:00, and on to a day without events
- **THEN** the first opens at 14:00 and the second shortly before 07:00

#### Scenario: Back after hours

- **WHEN** a member comes back at 20:00 to a page that is open since the morning
- **THEN** the hours do not move by themselves, and **Today** brings the present time into view, also when today is chosen already

### Requirement: Say what lies above and below

While timed events are wholly above or below the hours in view, Day, Work week and Week SHALL
say at that edge how many there are, with a button that brings the nearest one into view and
moves the focus to it.

#### Scenario: An evening event in the morning

- **WHEN** a member opens today's Day at 10:00, and an event is at 20:00
- **THEN** a button at the lower edge says that one more event is later
- **AND** choosing it shows the event with the focus on it, and the button is gone

#### Scenario: Scrolled past the morning

- **WHEN** two events lie above the hours in view
- **THEN** a button at the upper edge says so, and it goes when they are scrolled into view

#### Scenario: Events that the member cannot see

- **WHEN** an event of a calendar that was not shared with the member lies outside the hours in view
- **THEN** it is not counted, as it is not among the member's events

### Requirement: Add an event at an empty hour

Choosing an empty hour in Day, Work week or Week by pointer or touch SHALL open the form for
a new event on that day at that hour, one hour long. **New event** SHALL start on the chosen
day: today at the next full hour, at the latest at 23:00, and on another day at 09:00.

#### Scenario: Tap an hour

- **WHEN** a member taps the empty place at 15:00 on a Thursday in Week
- **THEN** the form opens with that Thursday from 15:00 to 16:00 in Private, and nothing is saved before Save

#### Scenario: An event is there

- **WHEN** the member taps an event, or the button that says how many are not drawn
- **THEN** that opens, and no form for a new event

#### Scenario: Keyboard

- **WHEN** a member moves to a day with the arrow keys and chooses New event
- **THEN** the form starts on that day, and no empty hour is a tab stop

#### Scenario: Late in the evening

- **WHEN** a member chooses New event for today at 14:20, and again at 23:40
- **THEN** the form starts at 15:00, and at 23:00 of the same day

### Requirement: Views for everyone

Each view SHALL work with keyboard only, with a screen reader, by touch and at 360 pixels
without sideways scrolling of the page.

#### Scenario: Keyboard

- **WHEN** a member uses only the keyboard in Week
- **THEN** one Tab reaches the days, Left and Right move between them, Enter opens the day, and further Tabs reach the events in order of time

#### Scenario: Screen reader

- **WHEN** a screen reader reads a day
- **THEN** it finds a list named after the day, and each event says title, time, calendar and place, and whether it goes on

#### Scenario: Phone

- **WHEN** Calendar opens at 360 pixels for the first time
- **THEN** it shows Day, a button opens the calendars as a panel, Escape or Close returns to that button, and what was hidden there counts at once
- **AND** all this is the same in Hub

#### Scenario: Room for the hours

- **WHEN** a member opens Day at 320 or 390 pixels with more than one calendar
- **THEN** a short date, **Calendars** and the menu share a line, with one line for moving and one for the views below it
- **AND** the time zone is named only when the device has changed it since the page opened

#### Scenario: New event beside the steps

- **WHEN** the words of **New event** do not fit on the line for moving, at any text size, as in German on a phone of 320 pixels
- **THEN** a plus on that line takes their place, which a screen reader still calls New event, and the words are back where they fit, as at 390 pixels

#### Scenario: Large text

- **WHEN** the browser or the phone shows text at twice its size
- **THEN** a phone of 320 pixels has the date in one line of its own, and Save and Cancel at the end of the form
- **AND** the column of the hours grows only as much as its words, and the calendars are beside the week only where the text leaves room for them

#### Scenario: Save on a phone

- **WHEN** a member opens the form at 390 or 320 pixels, or the keyboard of the phone opens over it
- **THEN** Save and Cancel are in view above the keyboard, the field with the focus is not behind them, and Tab reaches them last

#### Scenario: Which calendar

- **WHEN** a member with several calendars makes a new event
- **THEN** the calendar is chosen right below the times, and the page says there who sees the event

#### Scenario: Week on a phone

- **WHEN** a member opens Week at 360 pixels
- **THEN** there is no hour grid: the seven days are in one row, each with the number of its events and a dot in the colour of up to three calendars, and the list of the chosen day is below
- **AND** choosing a day lists it, and choosing an event in the list opens it

#### Scenario: Keyboard in the week of a phone

- **WHEN** a member uses the keyboard in that row
- **THEN** one Tab reaches it, Left and Right move by a day and into the next week, Page Up and Page Down move by a week, and Up and Down are left to the page

#### Scenario: Day on a phone

- **WHEN** a member opens Day at 390 pixels
- **THEN** the list of that day is below the hours, as below the week and the month, and choosing an event in the hours marks it in the list

#### Scenario: Import and Refresh

- **WHEN** a member opens Calendar at any width
- **THEN** Import and Refresh are the first actions of **More actions**, and Import is unavailable when the member can change no calendar

#### Scenario: A month in the window

- **WHEN** a month of six weeks is shown in a window of 960 by 720 pixels
- **THEN** no row is cut off, and beside the list of the day the month takes the height of the window; where the window is too low for the rows, the page scrolls

#### Scenario: Whose events in Month

- **WHEN** a day in Month at 360 pixels has events of four calendars
- **THEN** three dots in their colours are beside the number of events, and a screen reader hears the names of all four
