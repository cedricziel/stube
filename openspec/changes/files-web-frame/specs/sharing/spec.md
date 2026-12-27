## ADDED Requirements

### Requirement: List shares of several objects

`GET /api/v1/shares?objects=<id>,<id>,…` SHALL return, cursor-paginated, the direct shares of each named object the caller holds `share` on. An object the caller does not hold `share` on SHALL be left out without an error, so that nothing tells it from an object that does not exist. At most 100 objects SHALL be named; more, none, a malformed ID, or `objects` beside `object` or `subject` SHALL be 400 `urn:stube:problem:validation`. `?object=<id>` SHALL answer as before.

#### Scenario: One of them is not the caller's to share

- **WHEN** a person asks for a folder they may share and one they may only view
- **THEN** the response lists the first one's shares, the same as if the second did not exist

#### Scenario: Too many

- **WHEN** 101 objects are named
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`
