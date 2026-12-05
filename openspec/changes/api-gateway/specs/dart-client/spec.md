# Spec Delta

## Purpose

Provides the Flutter apps with a typed Dart API client, `stube_api`, generated from the committed OpenAPI document, that applies Stube's error, retry, pagination and concurrency conventions so apps never hand-write HTTP calls.

## ADDED Requirements

### Requirement: stube_api is generated from the committed document

The package `clients/packages/stube_api` SHALL contain, for every operation in `server/openapi.json`, a typed Dart method and typed request and response models, generated from that file. Generated sources SHALL be committed and formatted with `dart format`.

#### Scenario: New operation appears in the client

- **WHEN** a core operation `getFoo` is added to `server/openapi.json` and the client is regenerated
- **THEN** `stube_api` exposes a method for `getFoo` whose parameters and return type match the document

### Requirement: The client is regenerated with one command

`make api-client` SHALL regenerate `server/openapi.json` and then `stube_api`'s generated sources from it, using only the Rust and Dart toolchains.

#### Scenario: Regeneration on a clean checkout

- **WHEN** a developer with Rust and Dart installed, and no Java, runs `make api-client` on a clean checkout
- **THEN** the command succeeds and leaves the working tree unchanged

### Requirement: CI fails when the client drifts from the document

`make api-check` and the CI `api` job SHALL fail when the committed generated sources differ from what the generator produces for the committed `server/openapi.json`.

#### Scenario: Document regenerated but client not

- **WHEN** a pull request updates `server/openapi.json` but not `stube_api`
- **THEN** the CI `api` job fails and names the differing files

### Requirement: The generator handles the schemas the server emits

The generator SHALL produce typed Dart for the schema shapes the server's OpenAPI generator emits, including nullable references written as `oneOf` of `{"type":"null"}` and a `$ref`, nullable primitives written as type arrays with `"null"`, externally tagged enums written as `oneOf` of single-property objects without a discriminator, and internally tagged enums with a discriminator.

#### Scenario: Optional reference field

- **WHEN** a response schema has a property `parent` with `oneOf: [{"type":"null"}, {"$ref":"#/components/schemas/Folder"}]`
- **THEN** the generated model has a nullable `Folder? parent` field that round-trips through JSON

#### Scenario: Externally tagged enum

- **WHEN** a schema is a `oneOf` of objects each with exactly one required property (`{"Created":{…}}`, `{"Deleted":{…}}`)
- **THEN** the generated Dart is a sealed class with one subclass per variant, and decoding a `{"Deleted":{…}}` value yields the `Deleted` subclass

### Requirement: The generator rejects unsupported schema constructs

The generator SHALL fail with a message naming the JSON pointer of the construct when the document uses a schema feature outside its supported set, instead of emitting untyped or partial code.

#### Scenario: Unsupported construct

- **WHEN** an operation's schema uses `allOf` with conflicting property types
- **THEN** generation exits non-zero and prints the JSON pointer of that schema

### Requirement: API errors surface as typed problems

Every non-2xx response with `application/problem+json` SHALL surface as a `StubeProblem` exception carrying `type`, `title`, `status`, `detail` and extension members; other non-2xx responses SHALL surface as a `StubeProblem` with type `about:blank` and the HTTP status.

#### Scenario: Denied access

- **WHEN** the server answers a call with 404 and problem type `urn:stube:problem:not-found`
- **THEN** the method throws a `StubeProblem` with `status` 404 and `type` `urn:stube:problem:not-found`

#### Scenario: Rate limited

- **WHEN** the server answers with 429, problem type `urn:stube:problem:rate-limited` and `Retry-After: 30`
- **THEN** the thrown `StubeProblem` exposes a retry-after of 30 seconds

### Requirement: Mutations send an Idempotency-Key and reuse it on retry

Each call to a `POST`, `PUT`, `PATCH` or `DELETE` method SHALL send an `Idempotency-Key`, generated as a UUIDv4 unless the caller passes one. The client's automatic retries after network failures or 409 `urn:stube:problem:conflict` SHALL reuse that key.

#### Scenario: Retry after a dropped connection

- **WHEN** a create call's connection drops before the response arrives and the client retries
- **THEN** both attempts carry the same `Idempotency-Key` and the server creates one object

#### Scenario: Caller-supplied key

- **WHEN** an app passes key `k1` to a mutation method
- **THEN** the request carries `Idempotency-Key: "k1"`

### Requirement: Paginated operations are iterable

For every operation returning `{ items, next_cursor }`, the client SHALL offer a stream that yields items across pages by following `next_cursor` until it is null.

#### Scenario: Iterating all pages

- **WHEN** an app iterates the stream of a collection with 120 visible items and page size 50
- **THEN** it receives 120 items and the client made 3 requests

### Requirement: Versioned resources carry their ETag

Response models of operations that return an `ETag` SHALL expose it, and mutation methods on such resources SHALL accept an `ifMatch` argument sent as `If-Match`.

#### Scenario: Stale update

- **WHEN** an app updates a resource with the ETag from an older read
- **THEN** the call throws a `StubeProblem` with `status` 412 and `type` `urn:stube:problem:precondition-failed`

### Requirement: stube_core reads discovery through stube_api

`stube_core` SHALL depend on `stube_api` and obtain `ServerInfo` from the generated discovery operation, not from its own JSON parsing.

#### Scenario: Discovering a server

- **WHEN** an app calls `stube_core`'s discovery for a server whose `/.well-known/stube` lists module `files`
- **THEN** the returned `ServerInfo` reports the server version and `hasModule('files')` is true
