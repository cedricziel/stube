# Spec Delta

## Purpose

Makes the web desktop, its shared components and its system apps usable with a keyboard and assistive technology, and honours motion and contrast preferences, to WCAG 2.2 level AA.

## ADDED Requirements

### Requirement: Every shell action works from the keyboard

Every action available with a pointer in the shell (open, focus, move, resize, snap, minimise, maximise and close windows; dock, launcher, tray, account menu, mini-player) SHALL be available from the keyboard through the documented shortcuts or the window menu.

#### Scenario: Move a window by keyboard

- **WHEN** a keyboard user presses `Alt+Shift+Space`, chooses Move, presses the right arrow three times and Enter
- **THEN** the window has moved 30 px to the right

#### Scenario: Snap by keyboard

- **WHEN** a keyboard user presses `Alt+Shift+←` in a focused window
- **THEN** the window fills the left half of the desktop area

#### Scenario: Cycle windows

- **WHEN** three windows are open and the user presses ``Alt+` `` twice
- **THEN** focus moves to the window used two steps before the current one

### Requirement: Shell shortcuts are reserved and documented

The shell SHALL handle its shortcuts before module code, SHALL ignore them while a text field has focus except `Mod+K`, `F6`, `Shift+F6` and `Escape`, and SHALL list all of them in an overview opened with `Mod+/`.

#### Scenario: Typing in a field

- **WHEN** focus is in a text field and the user types ``Alt+` `` as part of text input
- **THEN** the character is entered and the window focus does not change

#### Scenario: Shortcut overview

- **WHEN** the user presses `Mod+/`
- **THEN** a dialog lists every shell shortcut with its action

### Requirement: Regions are reachable with F6

`F6` and `Shift+F6` SHALL move focus between the dock, the focused window, the mini-player and an open tray. Tab SHALL follow document order inside a region without wrapping, so focus never gets trapped.

#### Scenario: From a window to the dock

- **WHEN** focus is in a Files window and the user presses `F6` until the dock is reached
- **THEN** focus is on the dock's current item and a screen reader announces "Dock"

#### Scenario: Leaving the last control

- **WHEN** focus is on the last control in a window and the user presses Tab
- **THEN** focus leaves the window instead of returning to its first control

### Requirement: Focus is restored predictably

Closing a window SHALL move focus to the next window in most-recently-used order, or, when none remains, to Home's heading (to the dock where Home is not shown). Closing a dialog, menu or popover SHALL return focus to the control that opened it.

#### Scenario: Close the last window

- **WHEN** the only open window is closed with `Alt+Shift+W`
- **THEN** focus moves to the dock

#### Scenario: Close the launcher

- **WHEN** the user opens the launcher from the dock and presses Escape
- **THEN** focus returns to the launcher button

### Requirement: Text follows the browser's font size

The desktop, its modules and the share page SHALL show text and spacing at the font size set in the browser, from 0.85 to 2 times the usual 16 px, and SHALL take up a change while the page is open. At the usual font size nothing SHALL differ. Inside a Stube app the text size of the phone SHALL decide instead.

#### Scenario: Larger text in the browser

- **WHEN** a person sets the font size of the browser to 24 px and opens Files or a shared link
- **THEN** all text is one and a half times as large as usual

#### Scenario: A change while the page is open

- **WHEN** the person changes the font size in the browser's settings
- **THEN** the text has the new size without loading the page again

#### Scenario: More than the pages fit

- **WHEN** the font size of the browser is 72 px
- **THEN** text and spacing are twice as large as usual

#### Scenario: A module in the Hub

- **WHEN** the phone's text size is 1.2 and a module opens in the Hub
- **THEN** its text is 1.2 times as large, whatever font size the phone's browser has

### Requirement: Dialogs fit a phone with large text

A dialog SHALL open at its title, also when it is taller than the screen and the focus is on a button further down. At 320 px and twice the usual text size it SHALL NOT scroll sideways, and the space beside it SHALL stay as it is at the usual size.

#### Scenario: A long question

- **WHEN** a person with twice the usual text size deletes a contact on a 320 px wide phone
- **THEN** the dialog shows its title and the start of the question, and "Cancel" has the focus

#### Scenario: A field further down

- **WHEN** a dialog opens with the focus on a field below the edge of the screen, and the person types or the phone's keyboard opens
- **THEN** the field comes into view

#### Scenario: A date in a narrow field

- **WHEN** a date with its year does not fit its field at twice the usual text size
- **THEN** the year stands on a second line instead of being cut off

#### Scenario: Shortcuts on a narrow phone

- **WHEN** the same person opens the shortcut overview
- **THEN** each shortcut stands above its action and both can be read without scrolling sideways

### Requirement: Screen readers get structure and announcements

Windows SHALL be labelled regions named by their titles, the dock a labelled navigation toolbar, launcher and tray labelled dialogs, and minimised windows inert. A polite live region SHALL announce window open, close, focus and snap, and new notifications.

#### Scenario: Open a window

- **WHEN** a screen-reader user opens Photos
- **THEN** the screen reader announces that the Photos window opened

#### Scenario: Minimised window is skipped

- **WHEN** a window is minimised
- **THEN** none of its controls can receive focus or appear in the accessibility tree

### Requirement: Motion and contrast preferences apply

The shell and shared components SHALL drop window, popover and transition animations when the operating system requests reduced motion or the person chooses it, and SHALL use the high-contrast token set when more contrast is requested or chosen.

#### Scenario: Reduced motion

- **WHEN** the operating system requests reduced motion and a window is minimised
- **THEN** the window disappears without animation

#### Scenario: Preference overrides the system

- **WHEN** the system requests no contrast change and the person chooses "More contrast" in Settings
- **THEN** the shell uses the high-contrast token values

### Requirement: Focus is always visible and targets are large enough

Keyboard focus SHALL always show the `--focus-ring` indicator (a surface-coloured gap and a `focus`-coloured ring). Pointer targets SHALL be at least 24×24 CSS px, and at least 44×44 CSS px in compact mode.

#### Scenario: Focus ring

- **WHEN** a keyboard user tabs to a dock item
- **THEN** the `--focus-ring` box shadow is visible around it with at least 3:1 contrast against the dock surface

#### Scenario: Compact targets

- **WHEN** the shell runs at 390 px width
- **THEN** every bottom-bar control is at least 44×44 CSS px

### Requirement: Automated accessibility checks have no violations

Every shared component, the desktop, launcher, tray and each system-app view SHALL pass axe-core with no violations of WCAG 2.2 A and AA rules in automated tests.

#### Scenario: Settings view

- **WHEN** the end-to-end suite opens Settings → Sessions and devices and runs axe-core
- **THEN** the result has zero violations of WCAG 2.2 A and AA rules
