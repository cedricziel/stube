## ADDED Requirements

### Requirement: Start from the app

Calendar and Contacts SHALL offer **Connect a phone** to a member who can read the app, on the web and in Hub. The action SHALL open the phone setup for that app without leaving the client.

#### Scenario: Open from Contacts on the web

- **WHEN** a member chooses **Connect a phone** in the Contacts window
- **THEN** Settings opens the phone setup for Contacts

#### Scenario: Open from Calendar in Hub

- **WHEN** a member chooses **Connect a phone** on Hub's Calendar tab
- **THEN** Hub shows its own setup page for Calendar

#### Scenario: A page asks for something else

- **WHEN** a hosted module asks Hub to open another app, another settings route or the setup of another module
- **THEN** the request is answered `unavailable` and Hub stays where it is

#### Scenario: Window limit

- **WHEN** a member chooses **Connect a phone** on a desktop at its window limit
- **THEN** only the message about the limit appears

#### Scenario: Hub cannot open the setup

- **WHEN** Hub does not open the setup, for example because another account page is open
- **THEN** the request is answered `unavailable` and the app names the place in web Settings

#### Scenario: Access denied

- **WHEN** the server answers the app's reads with 403 `urn:stube:problem:forbidden`, as for a guest
- **THEN** the app does not offer **Connect a phone**

### Requirement: Show what the phone asks for

The setup SHALL show the server address ending in a slash and the account's username, each with a copy action, and short steps for iPhone, Android and Mac, those for the current device first. It SHALL say whether a phone can use the address. The Android steps SHALL say that Android needs an extra app for this.

#### Scenario: Contacts address

- **WHEN** a member opens the setup for Contacts on a server whose public URL is `https://home.example`
- **THEN** it shows `https://home.example/dav/contacts/` on the web and in Hub

#### Scenario: Address a phone cannot use

- **WHEN** the server's public URL is a loopback or plain http address
- **THEN** the setup says that a phone cannot use it and that the person who runs the server can change it

#### Scenario: Server details not available

- **WHEN** the server's discovery request fails
- **THEN** the setup shows an error with a retry, and not the ordinary app password section

### Requirement: Create a password for one app

The setup SHALL create an app password with the read and write scopes of that app only, after the step-up the server asks for, and show its value once.

#### Scenario: Create for a named phone

- **WHEN** a member names a phone in the Calendar setup and creates its password
- **THEN** the request carries exactly `calendar:read` and `calendar:write`, the value is shown with the address and username, and it is gone after closing

#### Scenario: Old sign-in in Hub

- **WHEN** the server answers the creation with 401 `urn:stube:problem:step-up-required`
- **THEN** Hub asks for a fresh sign-in of the same account and household and creates the password once with it, or creates none when the person cancels

#### Scenario: Creation denied

- **WHEN** the server answers 403 `urn:stube:problem:forbidden`
- **THEN** the setup shows the refusal and no password

#### Scenario: Retry after a lost reply

- **WHEN** a creation gets no answer and the member tries again with the same name
- **THEN** the request repeats its `Idempotency-Key`, so one password exists

#### Scenario: Lost reply after a fresh sign-in

- **WHEN** the reply is lost for the attempt that followed a fresh sign-in and the member tries again
- **THEN** the request repeats the key of that attempt, not the refused one, so one password exists

#### Scenario: Close while a creation runs

- **WHEN** a member tries to close the setup while the creation has no answer
- **THEN** it stays open for up to 30 seconds, and closing it after that reloads the list and says that an unused password may exist and how to remove it

#### Scenario: Unconfirmed creation

- **WHEN** a creation ends without a final answer
- **THEN** the list is reloaded and the setup says that an unused password may exist

### Requirement: Review and disconnect phones

The setup SHALL list the account's app passwords of the current household that can read the app, with their last use, and SHALL revoke one after a confirmation. The row and the confirmation SHALL name the other apps that the password opens.

#### Scenario: Only this app and household

- **WHEN** the account also has a music password and a calendar password of another household
- **THEN** the Calendar setup lists neither

#### Scenario: Disconnect one

- **WHEN** a member disconnects a listed phone and confirms it
- **THEN** its app password is deleted through `DELETE /api/v1/me/app-passwords/{id}`, the row goes, and the others stay

#### Scenario: Password for several apps

- **WHEN** a listed password also opens Music
- **THEN** its row and the confirmation name Music

#### Scenario: Disconnect refused

- **WHEN** the server refuses the deletion
- **THEN** the row stays and the setup says that it failed
