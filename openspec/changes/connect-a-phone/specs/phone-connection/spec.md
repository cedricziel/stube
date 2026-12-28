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

#### Scenario: Access denied

- **WHEN** the server answers the app's reads with 403 `urn:stube:problem:forbidden`, as for a guest
- **THEN** the app does not offer **Connect a phone**

### Requirement: Show what the phone asks for

The setup SHALL show the server address ending in a slash and the account's username, each with a copy action, and short steps for iPhone and Android. The Android steps SHALL say that Android needs an extra app for this.

#### Scenario: Contacts address

- **WHEN** a member opens the setup for Contacts on a server whose public URL is `https://home.example`
- **THEN** it shows `https://home.example/dav/contacts/` on the web and in Hub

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

### Requirement: Review and disconnect phones

The setup SHALL list the account's app passwords of the current household that can read the app, with their last use, and SHALL revoke one on request.

#### Scenario: Only this app and household

- **WHEN** the account also has a music password and a calendar password of another household
- **THEN** the Calendar setup lists neither

#### Scenario: Disconnect one

- **WHEN** a member disconnects a listed phone
- **THEN** its app password is deleted through `DELETE /api/v1/me/app-passwords/{id}`, the row goes, and the others stay

#### Scenario: Disconnect refused

- **WHEN** the server refuses the deletion
- **THEN** the row stays and the setup says that it failed
