# Spec Delta

## Purpose

Adds a manual privacy lock to the web desktop: the shell hides every window, becomes inert and requires the existing step-up sign-in before the desktop returns. It is not a server-side session revoke, an idle timer or an operating-system lock.

## ADDED Requirements

### Requirement: The shell can be locked on demand

The account menu and quick settings SHALL offer "Lock". Locking SHALL cover the whole viewport with an opaque lock screen, focus its "Unlock" button, and make the desktop, dock, status bar, notifications and open windows inert and hidden from assistive technology. Window content SHALL stay mounted so module state and background audio continue; locking SHALL NOT close, minimise or unmount a window.

#### Scenario: Lock from quick settings

- **WHEN** the member chooses Lock in quick settings
- **THEN** the lock screen covers the desktop, the Unlock button has focus, and no window title or content is visible or reachable by keyboard

#### Scenario: Screen reader

- **WHEN** a screen reader is running when the shell locks
- **THEN** it can reach only the lock screen's heading, Unlock, Sign out and status text, and no window, notification or account content

#### Scenario: Background audio

- **WHEN** Music is playing in the mini-player and the shell locks
- **THEN** playback continues and the mini-player is not visible behind the lock

#### Scenario: Window state preserved

- **WHEN** the member unlocks after locking with three windows open
- **THEN** the same three windows are open with the same routes and geometry

### Requirement: Unlocking requires the existing step-up sign-in

Activating Unlock SHALL run the shell's existing step-up re-authentication flow (`reauth("step_up")`) and SHALL close the lock only after it succeeds and the session payload is refreshed. Cancelling the confirmation, closing the popup or a failed sign-in SHALL leave the shell locked. A blocked popup SHALL take the existing save-and-redirect sign-in path; the page reload after sign-in is a valid unlock and restores the saved desktop.

#### Scenario: Successful unlock

- **WHEN** the member activates Unlock and completes the step-up sign-in
- **THEN** the lock screen closes, the shell is interactive again and the refreshed session scopes are used

#### Scenario: Cancelled unlock

- **WHEN** the member activates Unlock and cancels the confirmation
- **THEN** the lock screen stays, focus returns to Unlock and nothing behind it is reachable

#### Scenario: Failed step-up

- **WHEN** the step-up sign-in answers with an error or the popup closes without success
- **THEN** the lock screen stays and shows the problem's title without revealing desktop content

#### Scenario: Popup blocked

- **WHEN** the browser blocks the sign-in popup
- **THEN** the shell saves the desktop, redirects to the existing sign-in flow and returns to the desktop after sign-in

#### Scenario: Unauthenticated session

- **WHEN** the session expired while the shell was locked and step-up cannot succeed
- **THEN** the lock screen offers the existing sign-in path and does not silently unlock

### Requirement: The lock is a privacy boundary, not a session revoke

The lock screen SHALL NOT claim that the account is signed out, SHALL NOT revoke the server session, and SHALL NOT alter the session cookie. The lock overlay SHALL be the only interactive surface; pointer, keyboard, notification and push targets SHALL not act on the hidden windows. A permitted notification or push target SHALL be held until a successful unlock and then opened, or discarded on sign-out or reload.

#### Scenario: Push while locked

- **WHEN** a notification is clicked while the shell is locked
- **THEN** no window opens behind the lock, and after a successful unlock the allowed target opens once

#### Scenario: Foreign push while locked

- **WHEN** a push carries a target outside the allowed same-origin paths
- **THEN** nothing is held and the shell stays locked on `/`

#### Scenario: Sign out instead

- **WHEN** the member chooses Sign out on the lock screen and confirms the warning that unsaved work is lost
- **THEN** the existing sign-out request ends the session and the browser leaves the shell, without waiting for a hidden window's close guard

#### Scenario: Other browser

- **WHEN** the member locks this browser while another browser has the same account signed in
- **THEN** the other browser is unaffected and remains signed in

### Requirement: The lock screen is accessible

The lock screen SHALL be a modal dialog with a heading, an explanation, Unlock and Sign out controls, and a status line for errors. It SHALL contain focus, return focus to Unlock after a failed attempt, announce status changes once, keep text readable at 200 % zoom and at 390 px width, honour reduced motion, and have no axe-core WCAG 2.2 A/AA violations.

#### Scenario: Focus containment

- **WHEN** the member presses Tab repeatedly on the lock screen
- **THEN** focus cycles only through the lock screen's controls and never reaches the hidden shell

#### Scenario: 200 % text

- **WHEN** the browser zoom is 200 % at 1280×800
- **THEN** the heading, explanation and controls wrap without clipping and the screen scrolls if needed

#### Scenario: Axe

- **WHEN** axe-core scans the lock screen in its normal, error and offline states
- **THEN** it reports zero violations of WCAG 2.2 A and AA rules

### Requirement: The lock screen fails closed offline

The clock and lock screen SHALL keep working offline. Unlock SHALL fail with a clear "You need a connection to unlock" message when offline and SHALL NOT unlock locally.

#### Scenario: Offline unlock

- **WHEN** the browser is offline when the member activates Unlock
- **THEN** the lock stays, the message says a connection is needed, and no local bypass exists
