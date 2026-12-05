# Spec Delta

## Purpose

Lets clients retry mutating requests safely: a request repeated with the same `Idempotency-Key` takes effect at most once and returns the original outcome, following draft-ietf-httpapi-idempotency-key-header, for REST and for other transports that reuse the same service.

## ADDED Requirements

### Requirement: Mutations accept an Idempotency-Key

Every `POST`, `PUT`, `PATCH` and `DELETE` operation under `/api/` SHALL accept an optional `Idempotency-Key` header whose value is a Structured Field string of 1 to 255 characters. A malformed key SHALL be rejected with 400 and problem type `urn:stube:problem:validation` before the handler runs. The header SHALL be ignored on safe methods and on protocol routes.

#### Scenario: Malformed key

- **WHEN** an authenticated principal with a household sends `POST` with `Idempotency-Key: not-quoted`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and the handler is not invoked

#### Scenario: Key on a GET

- **WHEN** a client sends `GET` with `Idempotency-Key: "k1"`
- **THEN** the request is served normally and no idempotency record is created

#### Scenario: Mutation without a key

- **WHEN** a client sends `POST` without `Idempotency-Key`
- **THEN** the request is executed and no idempotency record is created

### Requirement: Only household principals get idempotency records

Idempotency handling SHALL apply only to authenticated principals that have a household. For anonymous requests and principals without a household, the header SHALL be ignored and the request executed normally.

#### Scenario: Anonymous mutation with a key

- **WHEN** an anonymous client sends `POST /api/v1/<public-operation>` twice with `Idempotency-Key: "k1"`
- **THEN** both requests are executed, neither response carries `Idempotency-Replayed`, and no record is stored

#### Scenario: Instance-admin token without a household

- **WHEN** an instance-admin principal without a household sends `POST` with `Idempotency-Key: "k1"`
- **THEN** the request is executed without an idempotency record

### Requirement: Keys are scoped per household, principal and client

A record SHALL be identified by (household, principal, client, key), where principal is the account or, for `Link` principals, the share link. The same key from a different principal, client or household SHALL be a different key and SHALL never return another principal's stored response.

#### Scenario: Same key, different account

- **WHEN** account A completed `POST` with key `"k1"` and account B then sends `POST` with key `"k1"` in the same household
- **THEN** B's request is executed on its own and B never receives A's stored response

#### Scenario: Same key, different client of one account

- **WHEN** an account's phone app and its MCP client each send a mutation with key `"k1"`
- **THEN** both requests are executed independently

### Requirement: Request fingerprint identifies a request

The server SHALL compute a fingerprint over the request method, path, query string, `Content-Type`, `If-Match` and the exact body bytes. Two requests SHALL count as the same request only when their fingerprints are equal.

#### Scenario: Header outside the fingerprint differs

- **WHEN** a retry differs from the original only in `User-Agent` or `Accept-Encoding`
- **THEN** the retry counts as the same request

#### Scenario: Body differs by one byte

- **WHEN** a retry has the same key but a body that differs by one byte
- **THEN** the retry counts as a different request

### Requirement: A completed request is replayed

When a request arrives with a key whose record is completed and whose fingerprint matches, the server SHALL return the stored status, body and response headers (`Content-Type`, `Location`, `ETag`) without invoking the handler, and SHALL add `Idempotency-Replayed: true`.

#### Scenario: Retried create

- **WHEN** a client's `POST` with key `"k1"` returned 201 with `Location: /api/files/v1/folders/X`, and the client retries the identical request
- **THEN** the response is 201 with the same body and `Location`, carries `Idempotency-Replayed: true`, and no second folder exists

#### Scenario: Retried request that was denied

- **WHEN** a `PATCH` with key `"k2"` returned 404 with problem type `urn:stube:problem:not-found` because the caller cannot see the object, and the client retries it identically
- **THEN** the replayed response is the same 404 problem and the object is unchanged

### Requirement: Responses carrying secrets are stored sealed

For operations declared as returning secrets (tokens, client secrets, share-link tokens, recovery codes, invitation URLs), the stored response body SHALL be encrypted with a key derived from the instance master key and the `Idempotency-Key` value, and the key value itself SHALL be stored only as a hash. A replay SHALL return the original body.

#### Scenario: Database dump after creating a token

- **WHEN** a client created a personal access token with key `"k1"` and an attacker reads the idempotency record from a database dump
- **THEN** the record contains neither the token nor the value `k1` in plain text

#### Scenario: Replay of a sealed response

- **WHEN** the same client retries the identical request with key `"k1"`
- **THEN** the response is the original 201 body with the same token and `Idempotency-Replayed: true`

### Requirement: A reused key with a different request is rejected

When a key's record exists with a different fingerprint, the server SHALL reject the request with 422 and problem type `urn:stube:problem:idempotency-key-reused` without invoking the handler, whether the record is completed or in flight with an expired lock.

#### Scenario: Different payload, same key

- **WHEN** a client completed `POST` with key `"k1"` and body `{"name":"a"}` and then sends `POST` with key `"k1"` and body `{"name":"b"}`
- **THEN** the response is 422 with problem type `urn:stube:problem:idempotency-key-reused` and nothing named `b` is created

#### Scenario: Different payload on an abandoned key

- **WHEN** a request with key `"k1"` and body A was abandoned in flight more than 60 seconds ago and a request with key `"k1"` and body B arrives
- **THEN** the response is 422 with problem type `urn:stube:problem:idempotency-key-reused`

### Requirement: Concurrent use of an in-flight key is rejected

While a request with a given key is in flight and its lock has not expired, another request with the same key and fingerprint SHALL be rejected with 409 and problem type `urn:stube:problem:conflict`.

#### Scenario: Retry while the original is running

- **WHEN** a client sends `POST` with key `"k1"` and, before it completes, sends the same request again
- **THEN** the second response is 409 with problem type `urn:stube:problem:conflict` and the handler runs once

### Requirement: Abandoned in-flight keys are taken over safely

An in-flight record whose 60-second lock expired SHALL be taken over by a request with the same fingerprint. Requests SHALL time out before the lock expires, and only the request holding the current lock SHALL be able to complete or discard the record.

#### Scenario: Server crashed mid-request

- **WHEN** a request with key `"k1"` was in flight when the server stopped, and the client retries the identical request after 60 seconds
- **THEN** the retry is executed and its response is stored under `"k1"`

#### Scenario: Late completion of a superseded request

- **WHEN** request R1 lost its lock to retry R2 and R1 then tries to store its response
- **THEN** R1's write is ignored and the record holds R2's outcome

### Requirement: Server errors are not stored

When the handler responds with a 5xx status, panics or times out, the server SHALL discard the record so a retry with the same key executes again. All other statuses SHALL be stored.

#### Scenario: Retry after an internal error

- **WHEN** a `POST` with key `"k1"` failed with 500 and problem type `urn:stube:problem:internal`, and the client retries it identically
- **THEN** the handler runs again and the new response is returned without `Idempotency-Replayed`

### Requirement: Records expire after 24 hours

An idempotency record SHALL be honored for 24 hours after its creation and SHALL then be treated as absent and deleted.

#### Scenario: Retry after expiry

- **WHEN** a client repeats a completed `POST` with key `"k1"` 25 hours later
- **THEN** the request is executed again as a new request

### Requirement: Other transports share the idempotency service

Transports other than REST (such as MCP tool calls) SHALL use the same records and rules through the same service, supplying their own fingerprint, so a retried tool call with the same key behaves like a retried REST request.

#### Scenario: Retried MCP tool call

- **WHEN** an MCP client calls a mutating tool with `idempotency_key` `"k1"` and retries the identical call
- **THEN** the second call returns the stored result, the mutation happened once, and the outcome equals that of a replayed REST request

#### Scenario: Tool call reusing a key with other arguments

- **WHEN** the MCP client retries key `"k1"` with different arguments
- **THEN** the call fails with problem type `urn:stube:problem:idempotency-key-reused` and status 422
