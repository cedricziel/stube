# Spec Delta

## Purpose

Adds a window overview to the existing desktop: every open window in one keyboard-navigable dialog, with its app, title and state, so a person can find and restore a window without hunting through the dock. It renders cards rather than live thumbnails and owns no window state.

## ADDED Requirements

### Requirement: The overview lists every open window

The shell SHALL provide a window overview reachable from a status-bar "Windows" item and from quick settings. The item's accessible name SHALL include the number of open windows. The overview SHALL list every open window with its app icon, window title, app name and state (`Normal`, `Minimised`, `Maximised`, `Snapped left`, and so on), mark the focused window, and show an empty state with a command-palette action when no window is open.

#### Scenario: Several windows

- **WHEN** three Files windows and one Photos window are open
- **THEN** the overview shows four cards, each with its own title, and the focused window is marked

#### Scenario: Minimised window

- **WHEN** a Music window is minimised
- **THEN** its card says "Minimised" and activating it restores and focuses the window

#### Scenario: Empty desktop

- **WHEN** no window is open and the member opens the overview
- **THEN** it says that no windows are open and offers the command palette

#### Scenario: State changes while open

- **WHEN** a notification or another tab changes the window set while the overview is open
- **THEN** the overview reflects the current windows when it next renders and does not act on a closed window

### Requirement: The overview is keyboard and screen-reader complete

The overview SHALL be a modal dialog with a labelled heading and one roving tab stop over the cards. Arrow keys SHALL move between cards, Home/End SHALL jump to the ends, Enter or Space SHALL focus and restore the chosen window and close the overview, and Escape SHALL close it and return focus to the element that opened it. Each card SHALL expose its title, app, state and focused state in its accessible name and description.

#### Scenario: Keyboard open and choose

- **WHEN** a keyboard-only member opens the overview from the status bar, presses ArrowRight and Enter
- **THEN** the next window is focused, restored if minimised, and the overview closes

#### Scenario: Escape returns focus

- **WHEN** the overview was opened from quick settings and the member presses Escape
- **THEN** focus returns to the quick-settings control that opened it

#### Scenario: Screen reader card

- **WHEN** a screen reader reads a minimised Files card
- **THEN** it announces "Files, <title>, minimised, not focused" and the available action

#### Scenario: No hidden windows

- **WHEN** a window is minimised
- **THEN** it is still listed; the overview never hides a window from the list

### Requirement: The overview does not change window state by itself

Opening or closing the overview SHALL NOT focus, raise, minimise, restore or close any window. Only activating a card SHALL focus and restore that window, using the existing window actions. The overview SHALL NOT add a close button.

#### Scenario: Open and close without choosing

- **WHEN** the member opens the overview and presses Escape without choosing
- **THEN** the focused window, stacking order and window states are exactly as before

#### Scenario: Close from the overview

- **WHEN** the member wants to close a window while the overview is open
- **THEN** no close action is offered there; the window menu and its shortcut remain the place to close

### Requirement: The overview is accessible at every size

The overview SHALL remain usable at 200 % text and at 390 px width, using one column on narrow layouts and a scrollable grid otherwise. It SHALL honour reduced motion, keep every card reachable by keyboard, and have no axe-core WCAG 2.2 A/AA violations in populated and empty states.

#### Scenario: Phone width

- **WHEN** the viewport is 390×844 with five windows
- **THEN** the overview is full screen, one card per row, and every card is reachable by touch and keyboard

#### Scenario: 200 % text

- **WHEN** the browser zoom is 200 % at 1280×800
- **THEN** cards wrap and the dialog scrolls without clipping a title or action

#### Scenario: Axe

- **WHEN** axe-core scans the overview with windows and empty
- **THEN** it reports zero violations of WCAG 2.2 A and AA rules
