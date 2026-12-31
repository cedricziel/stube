## Purpose

How a person asks for the actions of an item in any Stube app, and what is offered.

## ADDED Requirements

### Requirement: Asking for the menu of an item

A right click on an item, or the menu key or Shift+F10 on the item that has the focus, SHALL open the menu of that item in Photos, Files, Notes, Calendar, Contacts, Tasks and Music. Press and hold SHALL open it as well, except on an item of Files on the web and on a photo in the Photos app, where it SHALL select the item and the selection SHALL offer the same actions. An album in the Photos app cannot be selected, so press and hold SHALL open its menu.

#### Scenario: Right click

- **WHEN** a member right-clicks an item
- **THEN** the menu opens at the pointer with that item's actions, and its first action has the focus

#### Scenario: Keyboard

- **WHEN** a member moves to an item with the keyboard and presses Shift+F10
- **THEN** the menu opens beside that item

#### Scenario: Press and hold

- **WHEN** a member rests a finger on an item for half a second and then lifts it
- **THEN** the menu opens and stays open, and the item itself does not open

#### Scenario: Press and hold in the Photos app

- **WHEN** a member rests a finger on a photo, and then on an album, in the Photos app
- **THEN** the photo is selected, and the album's menu opens

#### Scenario: Scrolling by touch

- **WHEN** the finger moves before half a second has passed
- **THEN** no menu opens

### Requirement: What the menu offers

The menu SHALL offer the actions the person may do with the item, from the same list the toolbar draws. An action that deletes or removes something SHALL come last, after a line, in the danger colour. An action that has a key SHALL show it where a pointer can hover. Every action SHALL also be reachable without the menu.

#### Scenario: A person who may only look

- **WHEN** a person who may only look at an item asks for its menu
- **THEN** no action that changes the item is offered

#### Scenario: Access ends while the menu is open

- **WHEN** a person's right to change an item ends and they then choose an action that changes it
- **THEN** the server refuses it as it does from the toolbar, with the same problem type and status, and the screen says so

#### Scenario: Nothing to offer

- **WHEN** a person asks for the menu where they may do nothing and no permission check is waiting or failed
- **THEN** no Stube menu opens and the system's own menu is not suppressed

#### Scenario: Permission is waiting, denied or failed

- **WHEN** a person asks for the menu of a trashed item while its delete check is waiting, failed or has answered false
- **THEN** the application may open its menu with a disabled `Checking…` or denial item, or **Try again** after a failed check, while a refusal known before asking still leaves the system menu

### Requirement: Selections

The menu of an item inside a selection SHALL act on the whole selection and SHALL say how many items that is. The menu of any other item SHALL act on that item alone and SHALL NOT change the selection.

#### Scenario: Inside the selection

- **WHEN** a member has three items selected and asks for the menu of one of them
- **THEN** the menu is named for three items and an action applies to all three

#### Scenario: Outside the selection

- **WHEN** a member has items selected and chooses an action from the menu of another item
- **THEN** it applies to that item, and the selected items stay selected

### Requirement: Focus and screen readers

The menu SHALL have the role `menu` and a name that says what it acts on, and its actions the role `menuitem`. The arrow keys SHALL walk the actions. After Escape or an action, focus SHALL return to the item, or to its list, or to the list's focusable container when the list is empty, unless the action moves it on purpose. Escape SHALL close the menu alone and SHALL NOT end a selection.

#### Scenario: Escape

- **WHEN** a member closes the menu with Escape while items are selected
- **THEN** the item, its list, or the list's container when empty has the focus and the selection is kept

### Requirement: What the system keeps

A text field, a link inside an item and selected text SHALL keep the menu of the system.

#### Scenario: Selected text

- **WHEN** a person selects text in an item and right-clicks it
- **THEN** the system's menu opens, with Copy

### Requirement: An empty time in the calendar

The menu of an empty time in the calendar SHALL offer "New event here" to a person who may add an event, and SHALL start the event at that time. Among the hours of a day that is the half hour under the pointer.

#### Scenario: Someone may add events

- **WHEN** a member right-clicks an empty day and chooses "New event here"
- **THEN** the form for a new event opens with that day

#### Scenario: A time among the hours

- **WHEN** a member right-clicks at 13:45 in the week view, where no event is, and chooses "New event here"
- **THEN** the form for a new event opens with that day and 13:30

#### Scenario: Someone may add none

- **WHEN** a person who may add events to no calendar right-clicks an empty day
- **THEN** no Stube menu opens
