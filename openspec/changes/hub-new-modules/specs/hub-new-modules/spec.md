## ADDED Requirements

### Requirement: Sign in for the modules the server serves now

Hub SHALL ask for the scopes of the modules the server's discovery document
lists at sign-in, not only those it listed when the server was added. An app
with a fixed set of modules, such as Photos, signs in from the saved document.

#### Scenario: Server gained a module

- **WHEN** a person signs in again after the server added Calendar
- **THEN** the authorization request includes `calendar:read` and `calendar:write`

#### Scenario: Discovery unreachable

- **WHEN** the current discovery document cannot be read
- **THEN** sign-in proceeds with the modules of the saved document

#### Scenario: Person leaves during discovery

- **WHEN** a person leaves the sign-in page while the current document is read
- **THEN** no browser is opened

### Requirement: Explain a sign-in older than a module

Hub SHALL ask a person to sign in again when their session lacks the read
scope of a web-hosted module. Native module pages keep their current refusal.

#### Scenario: Older sign-in

- **WHEN** a session without `calendar:read` is refused Calendar
- **THEN** Hub offers **Sign in again** and no calendar content

#### Scenario: Access denied

- **WHEN** a session with `calendar:read` is refused Calendar
- **THEN** Hub shows that the person has no access, and offers no new sign-in

### Requirement: Turn a module on in Hub

Hub SHALL let a household owner or admin turn on a module in Settings → Modules.

#### Scenario: Owner turns Calendar on

- **WHEN** an owner chooses **Turn on** for Calendar
- **THEN** Calendar appears among Hub's modules without a browser handoff, and
  web and `GET /household/modules` show it on

#### Scenario: Member

- **WHEN** a member opens Settings → Modules
- **THEN** no off module and no **Turn on** button is shown

#### Scenario: Refused write

- **WHEN** the server refuses the write with 403 `urn:stube:problem:forbidden`
- **THEN** Hub says so and Calendar stays off

#### Scenario: Lost response

- **WHEN** the connection drops and the client repeats the write with the same
  `Idempotency-Key`
- **THEN** the module is turned on once and the stored response is returned
