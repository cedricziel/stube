# Spec Delta

## Purpose

Gives native Apple apps a typed Swift API client, `StubeAPI`, generated from the committed OpenAPI document, so they follow the server's API without hand-written paths or response types.

## ADDED Requirements

### Requirement: The Swift client is generated from the committed document

The package `clients/swift/StubeAPI` SHALL contain, for every operation listed in `swiftOperations`, a function that builds its request and, when it answers JSON, a function that sends it and returns its typed answer. `make api-client` SHALL regenerate these sources, and `make api-check` SHALL fail when the committed ones differ. The generator SHALL fail, naming the place in the document, for a listed operation that is missing, does more than read, or uses a schema it cannot express.

#### Scenario: Document changed, client not

- **WHEN** a pull request changes a listed operation in `server/openapi.json` but not the Swift sources
- **THEN** the CI `api` job fails and names the differing file

#### Scenario: Operation removed

- **WHEN** the document no longer has a listed operation
- **THEN** generation fails and names it

### Requirement: The token stays with its server

The client SHALL accept only an HTTPS origin, SHALL send the bearer token to that origin only, SHALL NOT follow redirects of the requests it sends, and SHALL keep a value given for a path parameter inside its path segment.

#### Scenario: Plain HTTP

- **WHEN** a client is created for `http://home.example`
- **THEN** creating it fails and no request is sent

#### Scenario: Redirect

- **WHEN** the server answers a read with a redirect to another host
- **THEN** the call fails with the redirect's status and the other host receives no request

### Requirement: A refusal keeps its status

The client SHALL report every answer other than 200 as an error with the HTTP status, and with the RFC 9457 problem when the body holds one.

#### Scenario: Denied

- **WHEN** a read answers 403 with problem type `urn:stube:problem:forbidden`
- **THEN** the error has status 403 and that type

#### Scenario: Refused by a proxy

- **WHEN** a read answers 401 with an HTML page
- **THEN** the error has status 401 and no problem
