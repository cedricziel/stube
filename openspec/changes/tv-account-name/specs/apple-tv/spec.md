## ADDED Requirements

### Requirement: Whose sign-in the TV has

Account SHALL show the name of the signed-in person and the household when the server gives them. The TV SHALL work without them, and SHALL remove them on sign-out.

#### Scenario: Name and household

- **WHEN** a person signs in on the TV and opens **Account**
- **THEN** it shows their name and the household they chose

#### Scenario: Server without names

- **WHEN** the server refuses `openid profile` for a TV
- **THEN** the TV signs in for the libraries alone, and **Account** shows the server and the libraries
