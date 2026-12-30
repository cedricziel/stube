## ADDED Requirements

### Requirement: Create a setup link

`POST /api/v1/me/device-setups` SHALL create a link for a named device and chosen apps of the current household, after the same recent sign-in as an app password. The link SHALL hold only a random token in its fragment, work once and expire after 10 minutes. The server SHALL store the token only as a hash and SHALL NOT create a password yet. The answer SHALL carry `Cache-Control: no-store`.

#### Scenario: Create for Calendar and Contacts

- **WHEN** a member who signed in recently sends a name and both apps
- **THEN** the answer is 201 with `<public_url>/device-setup#<token>` and its expiry, and the list of app passwords is unchanged

#### Scenario: Old sign-in

- **WHEN** the sign-in is older than 10 minutes
- **THEN** the answer is 401 `urn:stube:problem:step-up-required` and no link exists

#### Scenario: Guest

- **WHEN** a guest of the household sends the request
- **THEN** the answer is 403 `urn:stube:problem:forbidden` and no link exists

#### Scenario: App that cannot be set up

- **WHEN** the request names no app, an app that is switched off, or one without CalDAV or CardDAV
- **THEN** the answer is 400 `urn:stube:problem:validation` with a pointer to the app

#### Scenario: Address that a phone cannot use

- **WHEN** the public URL is plain http or a loopback address
- **THEN** the answer is 409 `urn:stube:problem:conflict` and the connect page shows its existing message instead of the button

#### Scenario: Retry with the same key

- **WHEN** the reply is lost and the request is repeated with the same `Idempotency-Key`
- **THEN** the answer holds a new link, and the first one no longer works

#### Scenario: No assistant tool

- **WHEN** an MCP client lists the tools
- **THEN** none creates or returns a setup link, and the code documents why

### Requirement: Redeem with a tap

`GET /device-setup` SHALL answer the same page to everyone and change nothing. `POST /device-setup` with the token SHALL use up the link and create one app password with exactly the read and write scopes of the chosen apps, in one transaction. The token and the password SHALL NOT appear in a request line, log, event or activity entry.

#### Scenario: Link preview

- **WHEN** a program opens the link without the tap
- **THEN** the link still works afterwards

#### Scenario: What the link is for

- **WHEN** the page asks with a living token
- **THEN** it learns the server, household, account name, device name and apps, and the link still works

#### Scenario: Details without a living token

- **WHEN** a request for the details holds no token or a dead one
- **THEN** the answer is 404 and names nothing

#### Scenario: Nothing keeps the token

- **WHEN** the page opened with a token
- **THEN** the address bar and the history entry no longer hold it, and the page cannot be framed and sends no referrer to another site

#### Scenario: Second request for a used link

- **WHEN** a used link is requested again within a minute
- **THEN** the answer is that of a dead link, and the log records the repetition without the token

#### Scenario: Two redemptions at once

- **WHEN** the same token is sent twice at the same time
- **THEN** one answer holds a setup, the other says that the link does not work, and one password exists

#### Scenario: Dead link

- **WHEN** the token is unknown, used, replaced or older than 10 minutes
- **THEN** the answer is 404 with one page that asks for a new link, and no password is created

#### Scenario: Access ended after the link was made

- **WHEN** the member left the household (even if they returned), became a guest, signed out of the session that made the link or everywhere, was signed out, changed the password, or a chosen app was switched off
- **THEN** the answer is the same page as for a dead link

#### Scenario: Page without its link

- **WHEN** the page is reloaded, or its address is copied into another browser
- **THEN** it says to open the link again from Stube, and does not call the link dead

#### Scenario: No file arrived

- **WHEN** the connection fails after the tap and the person says that no file arrived
- **THEN** a link that still works can be sent again, and for a used one the page says where the file is and how to make a new link

#### Scenario: Request from another site

- **WHEN** a page of another origin sends the form
- **THEN** the answer is 403 and the link still works

#### Scenario: Too many wrong tokens

- **WHEN** one address sent 20 wrong tokens within 15 minutes
- **THEN** the next wrong one is answered with 429 and `Retry-After`, and a living link from the same address still works

#### Scenario: Server fails

- **WHEN** the password cannot be stored
- **THEN** the answer is 503 and the link still works

### Requirement: Apple setup file

For an iPhone, iPad or Mac the answer SHALL be a configuration profile with one CalDAV and one CardDAV account, each only for a chosen app, with address, username and password filled in and every value escaped. It SHALL be sent as `application/x-apple-aspen-config` with a `.mobileconfig` file name and `Cache-Control: no-store`.

#### Scenario: Values that work

- **WHEN** a test reads host, principal URL, username and password from the file and asks the CalDAV and CardDAV routes with them
- **THEN** both answer with the household's collection

#### Scenario: Only Contacts chosen

- **WHEN** the link was made for Contacts only
- **THEN** the file holds no calendar account, and its password gets 403 from the calendar route

#### Scenario: Names with special characters

- **WHEN** the household is called `Tom & <Anna> "Home"`
- **THEN** the file is valid XML and holds that exact name

#### Scenario: Removal

- **WHEN** a test reads the file
- **THEN** nothing in it forbids or delays removing the profile

#### Scenario: Set up again

- **WHEN** the same account makes a second file for the same household
- **THEN** its profile and payload identifiers and UUIDs equal those of the first, and those of another account or household differ

### Requirement: One password per device

Each setup SHALL appear in the existing list under the name of its device, with its last use, and SHALL be disconnected there alone. Setting up a device again under its name SHALL end its previous passwords when the new one is first used. `replaces` SHALL name only the account's own passwords of this household whose apps are all set up now.

#### Scenario: Disconnect one device

- **WHEN** a member disconnects one of two devices that they set up
- **THEN** its next request gets 401 and the other keeps syncing

#### Scenario: Set up again under the same name

- **WHEN** a member confirms that a setup replaces the listed device and the device then syncs with the new password
- **THEN** the previous password is gone, and one that was in use worked until then

#### Scenario: Connections made by hand

- **WHEN** a device has one password for Calendar and one for Contacts, and both are replaced by one setup
- **THEN** both work until the new password is first used, and are gone after that

#### Scenario: Replace a password that opens more

- **WHEN** `replaces` names a password that also opens an app which is not chosen
- **THEN** the answer is 400 `urn:stube:problem:validation` with a pointer to its ID, and the page names no such password but says that it stays

#### Scenario: Several setups before the first use

- **WHEN** a member sets up the same device two or more times and only the last one, or none, is used
- **THEN** no earlier setup that was never used stays, and the password the device used before ends when the last one is first used

#### Scenario: Replace a password of someone else

- **WHEN** `replaces` names a password of another account or household
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Left the household

- **WHEN** a member with a device that was set up leaves the household
- **THEN** its next CalDAV and CardDAV requests get 401 and no household data

### Requirement: Set up this device

The connect page SHALL offer **Set up this device** first, on the web and in Hub, and keep the manual values below. It SHALL say what is added and that Photos and Files use their own apps. The setup page SHALL say before the download that the device will call the file unsigned and why, and how to remove the setup.

#### Scenario: On the web

- **WHEN** a member names an iPhone, iPad or Mac and continues
- **THEN** the setup page opens with the steps for the install, and the member typed no address, username or password

#### Scenario: In Hub

- **WHEN** a member does the same in Hub
- **THEN** Hub asks for a fresh sign-in if the server wants one, and opens the same page in the system browser

#### Scenario: Fresh sign-in that ends at once

- **WHEN** a request with a fresh sign-in names another sign-in of the account as `session`, and the fresh one ends
- **THEN** the link works until the named sign-in ends, and a named sign-in that ended or belongs to someone else is answered with 404 `urn:stube:problem:not-found`

#### Scenario: Refused

- **WHEN** the server refuses the link
- **THEN** the page shows the refusal, opens nothing and keeps the manual values

### Requirement: Set up a phone from a computer

The web SHALL show the link as a QR code for another device, with the time until it expires.

#### Scenario: Scan

- **WHEN** a member names a phone and scans the code with it
- **THEN** the phone opens the same setup page, and the code holds no username or password

#### Scenario: Expired code

- **WHEN** 10 minutes passed
- **THEN** the code is replaced by an offer to make a new one

### Requirement: Set up Android

For Android the answer SHALL be a page with one link that hands address, username and password to DAVx5, and `Cache-Control: no-store`. An app that DAVx5 does not find from the server's address, such as Tasks, SHALL have a link of its own with the app's address. Each link SHALL name the app's package, so that no other app can take the password, and SHALL hold no fallback address. The page SHALL say that this app is needed first, and SHALL point to connecting by hand when nothing opens.

#### Scenario: One link for both apps

- **WHEN** a test takes the link apart as DAVx5 does and follows `/.well-known/caldav` and `/.well-known/carddav` from its address
- **THEN** both end at the household's collections with the values from the link

#### Scenario: No other app gets the password

- **WHEN** the Android page is answered
- **THEN** its link is an `intent:` link with the package `at.bitfire.davdroid`, and the page holds no `davx5://` link

#### Scenario: Only Calendar chosen

- **WHEN** the link was made for Calendar only
- **THEN** the same steps find the calendar, and the contacts route answers 403
