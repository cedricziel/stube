# Spec Delta

## Purpose

Makes the desktop background a real surface: a context menu for the shell's common actions and a small, token-derived wallpaper choice persisted with the desktop's existing preferences. It adds no window behaviour, no image hosting and no second settings store.

## ADDED Requirements

### Requirement: The desktop surface has a context menu

Right-clicking the desktop background, or pressing `Shift+F10`/the context-menu key while the desktop surface has focus, SHALL open a context menu at the pointer or the surface's centre. The menu SHALL offer "Search or run a command", "Change wallpaper", "Appearance settings" and "Keyboard shortcuts". It SHALL NOT open over a window, a dock item or a popover, and it SHALL NOT offer window operations that the window menu owns.

#### Scenario: Right-click the background

- **WHEN** the member right-clicks an empty part of the desktop
- **THEN** the context menu opens at the pointer with the four actions

#### Scenario: Right-click inside a window

- **WHEN** the member right-clicks a Files window's body
- **THEN** the desktop context menu does not open and the module keeps the event

#### Scenario: Keyboard menu

- **WHEN** focus is on the desktop surface and the member presses Shift+F10 or the context-menu key
- **THEN** the menu opens at the surface's centre with its first item focused

#### Scenario: Escape

- **WHEN** the menu is open and the member presses Escape
- **THEN** it closes and focus returns to the desktop surface or the control that opened it

#### Scenario: Command palette action

- **WHEN** the member chooses "Search or run a command"
- **THEN** the command palette opens through its own `Mod+K` entry, not a second launcher

#### Scenario: Keyboard shortcuts action

- **WHEN** the member chooses "Keyboard shortcuts"
- **THEN** the command palette's `Mod+/` overview opens and no local shortcut list is shown

### Requirement: The background is a small token-derived choice

The desktop SHALL support the backgrounds `glazed` (the default, `--desktop` with the decorative `--desktop-tile` pattern), `plain` (`--desktop` solid) and `sunken` (`--surface-sunken` solid). The choice SHALL be stored as `preferences.background` in the existing `GET`/`PUT /api/v1/ui/desktop` state, SHALL apply immediately, and SHALL be reflected in Settings → Appearance. The change SHALL NOT upload, fetch or store an image, and SHALL NOT add a table or migration.

#### Scenario: Choose a background

- **WHEN** the member chooses "Sunken" in the context menu or Settings → Appearance
- **THEN** the desktop applies it immediately and the same choice is shown in both places

#### Scenario: Persist

- **WHEN** the member chooses "Plain", waits for the save and reloads
- **THEN** the desktop loads `plain` and no other preference is lost

#### Scenario: Default

- **WHEN** a stored desktop state has no `background` field
- **THEN** the shell uses `glazed` and does not rewrite the state until the member changes something

#### Scenario: Invalid stored value

- **WHEN** a `PUT /api/v1/ui/desktop` body carries `{"preferences":{"background":"photo"}}`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and a pointer to `/preferences/background`

#### Scenario: Denied save

- **WHEN** a link principal or an instance-admin token without a household saves a background
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` or `urn:stube:problem:household-required`, and the stored desktop is unchanged

#### Scenario: Retried save

- **WHEN** the same background `PUT` is retried with the same `Idempotency-Key`
- **THEN** the stored response is returned and the desktop version advances once

#### Scenario: Oversized state

- **WHEN** the desktop state still exceeds 64 KiB after the preference is added
- **THEN** the response is 413 with problem type `urn:stube:problem:payload-too-large` and the previous state remains

### Requirement: The background choice is accessible and offline-safe

Every background SHALL keep text and controls readable at the token's contrast ratios, and the decorative pattern SHALL be `aria-hidden`. The menu and the background picker SHALL be keyboard operable, SHALL close on Escape with focus restored, and SHALL remain usable at 200 % text. Offline, a choice SHALL apply for the session, the shell SHALL say it will be saved when back online, and it SHALL NOT report a failed `PUT` as saved.

#### Scenario: Contrast

- **WHEN** the shell uses any of the three backgrounds in the light and dark themes
- **THEN** the contrast checker accepts body text and focus rings against that ground

#### Scenario: 200 % text

- **WHEN** the member opens the context menu at 200 % text on a 1280×800 viewport
- **THEN** every label wraps or the menu scrolls, and no item is clipped

#### Scenario: Offline choice

- **WHEN** the member chooses "Plain" while offline
- **THEN** the desktop changes for the session, quick settings or the menu says it will be saved when back online, and no success is claimed

#### Scenario: Save after reconnect

- **WHEN** the browser comes back online after an offline choice
- **THEN** the existing desktop persistence saves the current choice without a full reload

#### Scenario: Axe

- **WHEN** axe-core scans the desktop context menu and the Appearance background control
- **THEN** it reports zero violations of WCAG 2.2 A and AA rules
