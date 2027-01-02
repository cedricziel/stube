# Spec Delta

## Purpose

Gives every HTTP error from the core and from modules one machine-readable shape (RFC 9457), with stable type URIs clients can branch on.

## ADDED Requirements

### Requirement: Errors are RFC 9457 problem documents

Every HTTP error response (status 400 to 599) SHALL have content type `application/problem+json` and a JSON body with `type`, `title` and `status`, where `status` equals the HTTP status code. `detail` SHALL be present only when it adds information beyond `title`. A response to a `HEAD` request carries the same status and headers (content type and `Content-Length` of the body a `GET` would return) and no body (RFC 9110).

#### Scenario: Error body shape

- **WHEN** a handler fails with the core `conflict` problem
- **THEN** the response is `409` with content type `application/problem+json` and body fields `type` = `urn:stube:problem:conflict`, a non-empty `title` and `status` = 409

### Requirement: Core problem types map to fixed statuses

The core problem types SHALL be exactly these, with these statuses: `validation` 400, `unauthenticated` 401, `step-up-required` 401, `household-required` 403, `forbidden` 403, `not-found` 404, `method-not-allowed` 405, `conflict` 409, `cannot-calculate-changes` 410, `precondition-failed` 412, `payload-too-large` 413, `idempotency-key-reused` 422, `rate-limited` 429, `internal` 500, `not-ready` 503, `insufficient-storage` 507. Other changes SHALL NOT add slugs to the core namespace.

#### Scenario: Precondition failed

- **WHEN** a handler fails with the core `precondition-failed` problem
- **THEN** the response status is `412` and `type` is `urn:stube:problem:precondition-failed`

#### Scenario: Step-up required

- **WHEN** a handler fails with the core `step-up-required` problem
- **THEN** the response status is `401` and `type` is `urn:stube:problem:step-up-required`

#### Scenario: Insufficient storage

- **WHEN** a handler fails with the core `insufficient-storage` problem
- **THEN** the response status is `507` and `type` is `urn:stube:problem:insufficient-storage`

#### Scenario: A guest is not told which storage is full

- **WHEN** a request without a credential, or with a link's token, would answer `insufficient-storage` with a `scope`
- **THEN** the answer has no `scope`, on every route

#### Scenario: A database with no room

- **WHEN** PostgreSQL reports `disk_full` (SQLSTATE 53100) while a request or tool call runs and it would answer `internal`
- **THEN** it answers `insufficient-storage` with `scope` `instance`, nothing is saved, and the same request with the same idempotency key runs again once there is room

#### Scenario: Idempotency key reused

- **WHEN** a handler fails with the core `idempotency-key-reused` problem
- **THEN** the response status is `422` and `type` is `urn:stube:problem:idempotency-key-reused`

### Requirement: Unknown routes and methods return problems

A request to a path no route matches SHALL get `404` with type `urn:stube:problem:not-found`. A request to a known path with an unsupported method SHALL get `405` with type `urn:stube:problem:method-not-allowed` and an `Allow` header.

#### Scenario: Unknown path

- **WHEN** a client sends `GET /api/v1/does-not-exist`
- **THEN** the response is `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Wrong method

- **WHEN** a client sends `DELETE /healthz`
- **THEN** the response is `405` with problem type `urn:stube:problem:method-not-allowed` and header `Allow: GET,HEAD`

### Requirement: Internal failures do not leak details

An unexpected error or a panic in a handler SHALL produce `500` with type `urn:stube:problem:internal`, no `detail` derived from the error, and a `trace_id` extension member matching the trace ID in the server log entry for the failure. The log entry SHALL carry the error or panic message with every configured secret value and every URL credential replaced by `[redacted]`.

#### Scenario: Handler panics

- **WHEN** a handler panics with the message "query failed"
- **THEN** the response is `500` with problem type `urn:stube:problem:internal`, the body does not contain the panic message, and the server log has the message under the same `trace_id`

#### Scenario: Panic message contains a secret

- **WHEN** `database.url` is `postgres://u:p@db` and a handler panics with the message "connection string postgres://u:p@db"
- **THEN** the response is `500` with problem type `urn:stube:problem:internal` and no panic message, and the server log entry under the same `trace_id` reads "connection string postgres://[redacted]@db" and contains neither `u:p` nor the configured URL

### Requirement: Validation problems point at the invalid fields

A `validation` problem SHALL carry an `errors` extension member listing each invalid field as an object with a JSON Pointer (RFC 6901) in `pointer` and a human-readable `detail`.

#### Scenario: Two invalid fields

- **WHEN** a request body has an empty `name` and a negative `size`
- **THEN** the response is `400` with problem type `urn:stube:problem:validation` and `errors` containing entries with pointers `/name` and `/size`

### Requirement: Module problem types are namespaced

A module SHALL define its own problem types only as `urn:stube:problem:<module>:<slug>`, with `<slug>` matching `[a-z][a-z0-9-]*`; core crates use their reserved ids (`blobs`, `mcp`, `search`, …) the same way. Nobody else SHALL define types in the core namespace.

#### Scenario: Module problem

- **WHEN** the `files` module fails a request with its `quota-exceeded` problem and status 507
- **THEN** the response is `507` with problem type `urn:stube:problem:files:quota-exceeded`

### Requirement: Standard-registered problem types are used verbatim

When an IETF or IANA specification registers a problem type for a condition, the server SHALL use that type URI unchanged instead of a `urn:stube:problem:` type.

#### Scenario: Problem type defined by a standard

- **WHEN** a handler reports a condition for which the resumable-upload draft defines the `mismatching-upload-offset` problem type
- **THEN** the response `type` is the draft's URI, not a `urn:stube:problem:` URN, and `status` is the status the draft prescribes
