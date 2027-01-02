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

### Requirement: The list has room beside large text

When the share page's header takes more than a quarter of the window, as with large text on a phone, its sentence on who shared this SHALL go away once the visitor has scrolled past it in the shown content, and come back at the top. The name SHALL stay. What the visitor reads SHALL NOT move when the sentence goes, and the end of a short list SHALL stay within reach.

#### Scenario: Double text on a small phone

- **WHEN** a visitor scrolls down a shared folder at 320 px with the text at double size, and later back to the top
- **THEN** the sentence goes and the name stays; at the top the sentence shows again

### Requirement: The share page speaks the language of what it shows

The page's own words and its `lang` SHALL follow the language of the content it shows: German or English for shared files, folders, photos and upload links, English around English-only content. Before the content is known (opening, password, ended or unknown link) they SHALL follow the browser's language, with English for any language but German. The page SHALL NOT say that a photo can be downloaded, since the link may turn out to be over.

#### Scenario: German visitor of a shared photo

- **WHEN** a browser set to German opens a photo link
- **THEN** the whole page is in German and its `lang` is `de`

#### Scenario: Shared object is gone

- **WHEN** the shared object itself answers that it is gone
- **THEN** the frame does not say that somebody shared it

#### Scenario: German visitor of a shared folder

- **WHEN** a browser set to German opens a link to a Files folder or file
- **THEN** the whole page is in German and its `lang` is `de`

#### Scenario: German visitor of an upload link

- **WHEN** a browser set to German opens an upload link and sends files
- **THEN** every step and every failure is in German and the page's `lang` is `de`

#### Scenario: Short messages

- **WHEN** a German page shows a short message
- **THEN** a screen reader hears its area and its close button in German

#### Scenario: German visitor of English content

- **WHEN** a browser set to German opens a link to an object whose module has no German
- **THEN** the page asks for the password or says that the link does not work in German, and shows the open object with English words and `lang` `en`

#### Scenario: A file that may not be shown

- **WHEN** a visitor opens a link to a single file
- **THEN** the page says that it can be downloaded and does not promise that it can be looked at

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

#### Scenario: A link to a whole space

- **WHEN** a link to the top of a person's own space is opened
- **THEN** the folder and its entry in a path say `whole_space` true and name nobody, and the page's title, path and list and the ZIP say "Shared files", in German "Geteilte Dateien", instead of "Home"; a listing, a link to a folder below and a member's answer carry no `whole_space`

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
- **THEN** audio and video play as in "Large recordings play without being held in memory"; where that is not available, those of up to 16 MiB play from bytes the page read with the link token and larger ones are offered as "Download to watch" or "Download to listen"; a PDF is offered as a download only

#### Scenario: Other module

- **WHEN** the module calls `ctx.objects.open` with a Photos id or `ctx.openModule("photos")`
- **THEN** the call rejects and no window opens

#### Scenario: Unknown module entry

- **WHEN** a browser requests `/ui/link-entry/notes` while `notes` is not built or instance-disabled
- **THEN** the response is 404

### Requirement: Large recordings play without being held in memory

In browsers that support it, the share page SHALL play audio and video through a service worker scoped to `/s/`, so that the media element's own range requests carry the link token. The token SHALL NOT appear in any URL or cookie, the worker SHALL hold nothing between requests and store nothing, and the page SHALL decide in one place whether a browser gets the worker: it does not in Firefox, where the worker multiplies the memory playback uses with the size of the file.

#### Scenario: A large video

- **WHEN** a visitor opens a video over 16 MiB through a link
- **THEN** it plays and seeks, its bytes are read in ranges from the content route, and no request for it goes out without the link token

#### Scenario: Only the one address

- **WHEN** the worker sees any request other than a video or audio element's GET of its media address under `/s/`, a tab or a script asking for that address included
- **THEN** it does not answer it

#### Scenario: The answer is the content route's

- **WHEN** the worker answers a media request
- **THEN** it returns a new response with the content route's status, range and safety headers, so that later ranges are asked of the worker's address again

#### Scenario: A token for every request

- **WHEN** the worker answers a media request, also after the browser stopped and started it
- **THEN** it asks the page that owns the address for the current token; if no page answers, it answers an error and sends no request

#### Scenario: A request given up

- **WHEN** the media element gives up a request whose answer is arriving
- **THEN** the server's connection closes

#### Scenario: Two links at once

- **WHEN** two tabs of one browser hold two different links
- **THEN** neither link's token or file is ever used for the other tab's address

#### Scenario: A signed-in member

- **WHEN** a member whose browser runs the app's own worker opens a share link
- **THEN** both workers work side by side: the share page is controlled by the `/s/` worker and the app by its own

#### Scenario: No worker

- **WHEN** the worker cannot register, as in some private windows and older browsers, does not come into control within about 1.5 s, or the page does not offer it
- **THEN** the page shows no error and behaves as without it: small recordings play from memory and larger ones are offered for download

#### Scenario: Link ends while playing

- **WHEN** the link expires, is revoked or is rate limited during playback
- **THEN** the page shows its usual message for that, not a broken player

#### Scenario: The network is lost while playing

- **WHEN** the recording's bytes stop arriving and the player gives up
- **THEN** the page says the preview could not be loaded and offers a retry and the download

#### Scenario: Leaving

- **WHEN** a visitor leaves the page, or the page opens and finds a worker registration of an earlier visit
- **THEN** the page unregisters it, one that controls the page when the page goes, and another tab that plays through its own link goes on playing and seeking

#### Scenario: Another link in the same tab

- **WHEN** a visitor opens one link after another in one tab, with or without playing
- **THEN** each opens and plays, over one registration that is not removed in between

#### Scenario: Something never answers

- **WHEN** a request or a stylesheet that opening a link waits for never answers
- **THEN** after a limit the page shows the recording or says it could not be opened, and never waits for good

#### Scenario: Watching with much seeking

- **WHEN** a visitor plays a video and seeks 20 times
- **THEN** no request is refused by the rate limit

### Requirement: A guest's download is saved by the browser

The server SHALL offer a link's file and folder downloads as form posts that take the link's access token from the body, and the browser SHALL save the answer without the page holding it. A token in a body SHALL be accepted by these routes only and only for a share link. A refusal SHALL be a page that says why and names nothing the link does not open. The token SHALL reach no log, error, trace or metric.

#### Scenario: Save a large file

- **WHEN** a link's guest submits the form of a shared file with the access token of the link
- **THEN** the answer is that file as an attachment with its name, `nosniff`, a sandbox policy and `no-store`

#### Scenario: Save a folder

- **WHEN** the guest submits the form of a shared folder
- **THEN** the answer is a ZIP of what the link may see, as an attachment

#### Scenario: Press Download on the page

- **WHEN** a guest presses Download on a shared file or folder
- **THEN** the page submits the form, keeps the token in no field afterwards, reads none of the file and says the browser takes care of the download, which stays true while the browser still asks the guest or shows the file instead, and a second press within five seconds starts nothing

#### Scenario: Save several files one after another

- **WHEN** a guest downloads several files within a few seconds on a screen 320 pixels wide
- **THEN** the page says it once, renewed by each download, and covers nothing of the shared file, whose player keeps its controls in reach

#### Scenario: Ended link or missing file

- **WHEN** the file is gone or the link has ended before the press
- **THEN** the page says so and submits nothing

#### Scenario: Refused download

- **WHEN** the link has ended, the file is gone, the storage is away or the download is over a rate limit
- **THEN** a page in the browser's language, German or English, says which of these it is and how to go on, and nothing is saved

#### Scenario: Refused download of a file outside the link

- **WHEN** the file exists but is outside the shared folder
- **THEN** the page is the same as for a file that never existed

#### Scenario: Another principal or place for the token

- **WHEN** the body holds an account's or app's token, or the request has an `Authorization` header
- **THEN** the page says that the link does not work and nothing is downloaded

#### Scenario: Form from another site

- **WHEN** `Sec-Fetch-Site` names another site
- **THEN** the answer is `204` with no body and nothing is downloaded

