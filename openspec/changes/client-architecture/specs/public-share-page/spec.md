# Spec Delta

## Purpose

Lets a person without an account open a share link: a chrome-less page at `/s/` redeems the link token, keeps the resulting credentials in memory only, and mounts the owning module's web bundle in link mode with a restricted module context.

## ADDED Requirements

### Requirement: The share page redeems links

`GET /s/` SHALL serve the share page with the shell's CSP and `Referrer-Policy: no-referrer`. The page SHALL read the link token from the URL fragment, redeem it through `POST /api/v1/share-links/redeem` without cookies, and render password, rate-limit and not-found answers as pages.

#### Scenario: Open a link

- **WHEN** a visitor opens `<public_url>/s/#<token>` of a valid `viewer` link to a Files folder
- **THEN** the page redeems the token and mounts the Files bundle showing that folder

#### Scenario: Password required

- **WHEN** the link has a password and the redeem answers 401 with problem type `urn:stube:problem:unauthenticated` and `password_required: true`
- **THEN** the page shows a password form, and a correct password mounts the module

#### Scenario: Too many attempts

- **WHEN** the redeem answers 429 with problem type `urn:stube:problem:rate-limited` and `Retry-After: 600`
- **THEN** the form is disabled and the page says to try again in 10 minutes, counting down as they pass

#### Scenario: Revoked link

- **WHEN** the redeem answers 404 with problem type `urn:stube:problem:not-found`
- **THEN** the page says the link does not work and to ask the sender for a new one, and mounts nothing

#### Scenario: Weak signal

- **WHEN** the module's bundle does not load
- **THEN** the page says to check the connection, and "Try again" loads it anew

#### Scenario: Closed

- **WHEN** the module closes its window
- **THEN** the page says the tab can be closed and redeems no more

#### Scenario: Reload

- **WHEN** a visitor reloads the page after the token left the address
- **THEN** the page says to open the link again from the message, not that it expired, and redeems nothing

#### Scenario: Signed-in visitor

- **WHEN** a member with a web session opens a share link
- **THEN** the redeem and every module request carry the link token and no session cookie

#### Scenario: Name of what was shared

- **WHEN** a visitor opens a file or folder inside the shared folder
- **THEN** the page's header keeps the name of the shared folder

### Requirement: Link credentials stay in memory

The link token, the access token and any password SHALL be held in page memory only, never in cookies, Web Storage, IndexedDB or the URL; the page SHALL redeem again before the access token expires and SHALL unmount the module when that fails.

#### Scenario: Inspect storage

- **WHEN** a visitor has a link open for 15 minutes
- **THEN** no cookie, storage entry or URL holds a token or the password, and API calls keep succeeding

#### Scenario: Link revoked while open

- **WHEN** the owner revokes the link while the visitor has it open
- **THEN** the next module request answers 401, the page redeems at once, the redeem answers 404, and the page says the link does not work

### Requirement: A link shows nothing about the household

The Files answers a link receives SHALL carry the nil UUID as `space` and no `modified_by`, and SHALL name nothing above the linked object: no parent, path, sibling, version, comment, search result, sharing state or preview. A link SHALL see each node's `origin` on purpose, because a file on a mounted folder cannot be downloaded through it yet.

#### Scenario: Reading a linked folder

- **WHEN** a link reads the folder, its listing or a file in it
- **THEN** `space` is the nil UUID, `modified_by` is null and the folder's `parent` is null

#### Scenario: Outside the folder

- **WHEN** a link asks for the parent, a sibling, a file moved out or trashed, or a node of another household
- **THEN** return 404 urn:stube:problem:not-found

#### Scenario: Module turned off

- **WHEN** the household turns off the module of a link's object
- **THEN** redeeming the link and every read with a token already redeemed answer 404 urn:stube:problem:not-found

### Requirement: Modules run in link mode

The share page SHALL load the module's bundle from `GET /ui/link-entry/<module>` and mount it with `session.kind` `"link"`, a fullscreen window, the linked object as an `open` intent and bearer `api.fetch`; `openModule` and `background.start` SHALL reject, and `objects.open` SHALL accept only the link's module.

#### Scenario: Object outside the shared folder

- **WHEN** the Files bundle in link mode opens an id outside the shared folder
- **THEN** the API answers 404 with problem type `urn:stube:problem:not-found` and the window shows the problem's title

#### Scenario: File on a mounted folder

- **WHEN** a link shows a folder that holds a file on a mounted folder
- **THEN** the file is named "Can't be downloaded from this link" with no download button, and the page says the ZIP leaves it out

#### Scenario: The ZIP cannot be checked in full

- **WHEN** looking below the shown folder stops at its limit or cannot list a folder, or "Download folder" is pressed while it still looks
- **THEN** the page says "Some files may not be in the ZIP. The ZIP lists what was left out.", and a look that ends with nothing left out takes the line away

#### Scenario: Back to the folder

- **WHEN** a person leaves a file or a subfolder of a link for the folder that holds it
- **THEN** keyboard focus is on the list, at the entry they came from

#### Scenario: Previews without a session

- **WHEN** a link opens an audio or video file, or a PDF
- **THEN** audio and video of up to 16 MiB play from bytes the page read with the link token, larger ones are offered as "Download to watch" or "Download to listen", and a PDF is offered as a download only

#### Scenario: Other module

- **WHEN** the module calls `ctx.objects.open` with a Photos id or `ctx.openModule("photos")`
- **THEN** the call rejects and no window opens

#### Scenario: Unknown module entry

- **WHEN** a browser requests `/ui/link-entry/notes` while `notes` is not built or instance-disabled
- **THEN** the response is 404
