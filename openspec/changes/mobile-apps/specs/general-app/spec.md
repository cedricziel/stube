# Spec Delta: general-app

## Purpose

Defines the General app's shell: navigation built from the household's module surfaces, the module index required for hosted HTML5 software, household switching, links in the web URL scheme, and share intents.

## ADDED Requirements

### Requirement: Navigation comes from ClientSurface

The General app SHALL build its destinations from the `surface.nav` entries of the modules returned by `GET /api/v1/household/modules`, and SHALL refresh them when the household's module list changes. The current window width SHALL determine the layout. Compact windows SHALL use the bottom bar with the existing "More" overflow. Wide windows SHALL show the destinations in a navigation rail. Resizing SHALL preserve the selected destination, module route, and back stack.

#### Scenario: Household with three modules

- **WHEN** files, photos and music are enabled with nav entries
- **THEN** the bottom bar shows Files, Photos and Music with their icons, and Settings

#### Scenario: An iPad window changes width

- **WHEN** a signed-in person resizes the General app from wide to compact in iPad multitasking and then widens it again
- **THEN** the rail becomes the bottom bar and returns, while the same module and route remain open and Back follows the previous history

#### Scenario: Module disabled while the app is open

- **WHEN** a household admin disables music and the app receives the state change
- **THEN** the Music destination disappears; if it was open, the app moves to the first destination and shows "Music was turned off"

#### Scenario: Module list not readable

- **WHEN** `GET /api/v1/household/modules` answers 403 `urn:stube:problem:forbidden` because the token lacks `core:read`
- **THEN** the app shows the problem view and starts sign-in again with the required scopes

### Requirement: Module index

Settings SHALL contain a "Modules" screen listing every enabled module with its name, icon, version, whether it runs natively or as web content, and its link base (`<public_url>/app/<module>`).

#### Scenario: Index lists web modules

- **WHEN** files runs as web content and photos natively
- **THEN** the Modules screen lists Files as "Web" and Photos as "Native", each with its version

### Requirement: Links in the web URL scheme open in the app

The app SHALL accept a web URL `<public_url>/app<deep_link>`, where `deep_link` is a module-qualified `ClientSurface` route, as the link `dev.stube.general:/open?url=<encoded web URL>`, as a universal link in builds whose app-link domain is the instance's own, or pasted or shared by the person. It SHALL pick the account for the origin and the module whose route matches the path after `/app`, pass the module-relative route, and SHALL open other paths in the platform browser.

#### Scenario: Link to a photo

- **WHEN** the person opens `dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Fphotos%2Fasset%2Fstube%3Aphotos%3Aasset%3A0190…`
- **THEN** the app opens the photos viewer for that asset, with module-relative route `/asset/stube:photos:asset:0190…`, in the household of the account signed in to `home.example.org`

#### Scenario: Link to an object the person cannot see

- **WHEN** the linked asset is private to another member and the photos API answers 404 `urn:stube:problem:not-found`
- **THEN** the viewer shows "Not found" and nothing about the asset

#### Scenario: Unknown server

- **WHEN** a link names an origin with no signed-in account
- **THEN** the app offers to add that server and opens the link after sign-in

#### Scenario: Unknown path

- **WHEN** a link's path is `/app/system/settings` or matches no module route
- **THEN** the app opens the URL in the platform browser

#### Scenario: Link to another household

- **WHEN** a link's object belongs to household B while the app is in household A, and the API answers 404 `urn:stube:problem:not-found`
- **THEN** the app shows "Not found in <A>" and offers to switch household when the account is a member of other households

### Requirement: Household switcher

When the account belongs to more than one household, the General app SHALL show the active household and let the person switch, rebuilding navigation for the new household.

#### Scenario: Switch

- **WHEN** the person switches from "Home" to "Grandparents"
- **THEN** the destinations show Grandparents' enabled modules and no cached content of Home

### Requirement: Android share intents reach modules

On Android the General app SHALL receive `ACTION_SEND` and `ACTION_SEND_MULTIPLE` for the MIME types in the enabled modules' `share_targets`, let the person choose the module when several match, upload shared files through the resumable upload client, and open the module's share target route with the shared items. The General app SHALL NOT register for `image/*` or `video/*`; the Photos app owns those (change `photos-share-import`).

#### Scenario: Share a PDF into Files

- **WHEN** the person shares a PDF from another app to Stube and only files declares `application/pdf`
- **THEN** the app uploads the PDF and opens the files share target route, where the person picks the folder

#### Scenario: Share with no matching module

- **WHEN** a shared MIME type matches no enabled module
- **THEN** the app shows "No module accepts this type" and uploads nothing

#### Scenario: Upload rejected for quota

- **WHEN** the shared file's upload answers 507 `urn:stube:problem:insufficient-storage`
- **THEN** the app shows the problem title with the exhausted scope and does not open the module
