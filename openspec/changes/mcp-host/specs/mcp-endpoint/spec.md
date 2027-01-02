# Spec Delta

## Purpose

Defines the Streamable HTTP endpoint at `/mcp`: which MCP protocol revisions it speaks, how it validates requests, how legacy sessions and streams behave, and how progress, cancellation, rate limits and protocol errors reach the client.

## ADDED Requirements

### Requirement: Streamable HTTP endpoint

The server SHALL expose a single MCP endpoint at `<public_url>/mcp` that accepts one JSON-RPC request or notification per HTTP POST. It SHALL answer a request with `application/json` when no notification precedes the response, and with `text/event-stream` otherwise. An accepted notification SHALL receive `202 Accepted` with no body.

#### Scenario: Simple request gets a JSON response

- **WHEN** an authorized client POSTs a `tools/list` request with protocol version `2026-07-28`
- **THEN** the server responds `200` with `Content-Type: application/json` and a JSON-RPC result whose `resultType` is `complete`

#### Scenario: Request with progress gets an SSE stream

- **WHEN** an authorized client POSTs a `tools/call` with a `progressToken` and the tool reports progress
- **THEN** the server responds with `Content-Type: text/event-stream` and `X-Accel-Buffering: no`, sends the progress notifications, and ends the stream with the JSON-RPC response

#### Scenario: Notification is accepted

- **WHEN** a legacy-session client POSTs `notifications/initialized`
- **THEN** the server responds `202 Accepted` with an empty body

### Requirement: Supported protocol versions

The server SHALL serve protocol versions `2026-07-28` and `2025-11-25`. A non-`initialize` request that names any other version SHALL be rejected with HTTP `400` and JSON-RPC error `-32022`. Its `data.supported` SHALL list both versions, and its `data.requested` SHALL echo the version sent.

#### Scenario: Unknown version is rejected with the supported list

- **WHEN** a client POSTs `tools/list` with `MCP-Protocol-Version: 2025-03-26` and matching `_meta`
- **THEN** the server responds `400` with JSON-RPC error `-32022` and `data.supported` equal to `["2026-07-28", "2025-11-25"]`

#### Scenario: Missing version header is rejected

- **WHEN** a client POSTs a non-`initialize` request without an `MCP-Protocol-Version` header
- **THEN** the server responds `400` with JSON-RPC error `-32020` and processes nothing

### Requirement: Legacy initialize negotiation

An `initialize` request SHALL be answered per the 2025-11-25 lifecycle rules: a requested `2025-11-25` is accepted as is, and any other requested version is answered with `protocolVersion` `2025-11-25` instead of an error.

#### Scenario: Older client is offered 2025-11-25

- **WHEN** an authorized client sends `initialize` with `protocolVersion` `2025-06-18`
- **THEN** the server returns an `InitializeResult` with `protocolVersion` `2025-11-25` and an `Mcp-Session-Id`

### Requirement: Stateless requests carry their own metadata

For protocol version `2026-07-28`, the server SHALL take the protocol version, client capabilities and client info from each request's `_meta` and SHALL keep no per-connection state between requests. Every result SHALL carry `io.modelcontextprotocol/serverInfo` in `_meta`.

#### Scenario: Capabilities are read per request

- **WHEN** a client sends one `tools/call` declaring the `elicitation` capability and then a second one without it
- **THEN** the server treats only the first request as able to receive elicitation input requests

#### Scenario: Results identify the server

- **WHEN** a client sends any `2026-07-28` request that succeeds
- **THEN** the result's `_meta` contains `io.modelcontextprotocol/serverInfo` with `name` `stube` and the server version

### Requirement: Request metadata headers match the body

For protocol version `2026-07-28`, the server SHALL require the `Mcp-Method` header on every request, and the `Mcp-Name` header on `tools/call`, `resources/read` and `prompts/get`, decoding the `=?base64?…?=` form. A missing header, or one that differs from the body, SHALL be rejected with HTTP `400` and JSON-RPC error `-32020`.

#### Scenario: Mismatched tool name is rejected

- **WHEN** a client POSTs `tools/call` with `Mcp-Name: core_whoami` and body `params.name` `core_resolve`
- **THEN** the server responds `400` with JSON-RPC error `-32020` and does not run either tool

#### Scenario: Base64-encoded resource URI is accepted

- **WHEN** a client sends `resources/read` with the `Mcp-Name` value base64-encoded in the sentinel form and the decoded value equals `params.uri`
- **THEN** the server processes the request

### Requirement: Server discovery RPC

The server SHALL implement `server/discover`, returning the supported protocol versions, server capabilities, `serverInfo`, `ttlMs` and `cacheScope`. The capabilities SHALL declare `tools`, `prompts`, and `resources` with `subscribe` true.

#### Scenario: Discover lists versions and capabilities

- **WHEN** an authorized client sends `server/discover`
- **THEN** the result lists `2026-07-28` and `2025-11-25`, declares `tools`, `resources` (with `subscribe` true) and `prompts`, and carries `cacheScope` `private`

#### Scenario: Discover without credentials is challenged

- **WHEN** a client sends `server/discover` without an `Authorization` header
- **THEN** the server responds `401` as defined by the `mcp-auth` capability

### Requirement: Legacy session establishment

For clients that open with `initialize`, the server SHALL create a session, return its ID in `Mcp-Session-Id`, and bind it to the token's account, client and household. A request that presents a session ID bound to a different account, client or household SHALL be treated as an unknown session.

#### Scenario: Initialize creates a session

- **WHEN** an authorized client POSTs `initialize` with `protocolVersion` `2025-11-25`
- **THEN** the response carries an `Mcp-Session-Id` header of at least 128 bits of randomness and an `InitializeResult` with protocol version `2025-11-25`

#### Scenario: Session presented by another client is unknown

- **WHEN** client B presents client A's `Mcp-Session-Id` with B's valid token
- **THEN** the server responds `404` with problem type `urn:stube:problem:not-found` and does not process the request

### Requirement: Legacy session lifetime

A legacy session SHALL expire after 60 minutes without requests and SHALL end on HTTP `DELETE /mcp` with its ID. Sessions SHALL be held in memory only, so a restart ends them. Requests that present an expired, deleted, unknown or pre-restart session ID SHALL receive HTTP `404`, which tells the client to `initialize` again.

#### Scenario: Deleted session is gone

- **WHEN** a client sends `DELETE /mcp` with its `Mcp-Session-Id` and then POSTs `tools/list` with the same ID
- **THEN** the DELETE returns `204` and the POST returns `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Restart ends sessions

- **WHEN** the server restarts and a client POSTs `tools/list` with a session ID issued before the restart
- **THEN** the server responds `404` with problem type `urn:stube:problem:not-found`, and a new `initialize` succeeds

### Requirement: Legacy stream resumability

For legacy sessions, the server SHALL assign SSE event IDs on response and GET streams and SHALL replay events after the `Last-Event-ID` a client presents when reconnecting with GET. It SHALL keep replayable events for 5 minutes or 1000 events per session, whichever is smaller.

#### Scenario: Reconnect replays missed events

- **WHEN** a legacy client's GET stream drops after event `e5` and the client reconnects with `Last-Event-ID: e5` within 5 minutes
- **THEN** the server sends the events after `e5` on that stream in their original order

#### Scenario: Stale event ID replays nothing

- **WHEN** a legacy client reconnects with a `Last-Event-ID` older than the retained window
- **THEN** the server opens the stream without replaying and the client sees only new events

### Requirement: Modern requests ignore legacy mechanisms

For protocol version `2026-07-28`, the server SHALL ignore `Mcp-Session-Id` and `Last-Event-ID` headers and SHALL never mint or echo a session ID. `GET` or `DELETE` on `/mcp` without a legacy session ID SHALL receive HTTP `405` with problem type `urn:stube:problem:method-not-allowed`.

#### Scenario: Session header on a modern request is ignored

- **WHEN** a `2026-07-28` client sends `tools/list` with an arbitrary `Mcp-Session-Id`
- **THEN** the server answers normally and the response has no `Mcp-Session-Id` header

#### Scenario: GET without session

- **WHEN** a client sends `GET /mcp` without an `Mcp-Session-Id`
- **THEN** the server responds `405` with an `Allow: POST` header and problem type `urn:stube:problem:method-not-allowed`

### Requirement: Origin and host validation

The server SHALL reject any `/mcp` request that has a disallowed `Origin` header or `Host`. Allowed origins are the origin of `public_url` plus `mcp.allowed_origins`; allowed hosts are the host of `public_url` and the configured listen addresses. A rejection SHALL be HTTP `403` with problem type `urn:stube:problem:forbidden`, sent before reading credentials or the body.

#### Scenario: DNS-rebinding origin is refused

- **WHEN** a browser page at `http://attacker.example` sends a POST to `/mcp` with `Origin: http://attacker.example`
- **THEN** the server responds `403` with problem type `urn:stube:problem:forbidden` and runs no handler

#### Scenario: Request without Origin passes the check

- **WHEN** a native client POSTs to `/mcp` with no `Origin` header and a valid `Host`
- **THEN** the request proceeds to authentication

### Requirement: No body processing before authentication

The server SHALL apply the gateway's per-IP rate limit and authenticate the bearer token from headers alone before reading or parsing the request body. An unauthenticated request's body SHALL never be read.

#### Scenario: Unauthenticated flood is cut off before parsing

- **WHEN** an unauthenticated client sends large POST bodies to `/mcp` from one IP faster than the per-IP limit
- **THEN** requests within the limit receive `401` without their bodies being read, and excess requests receive `429` with problem type `urn:stube:problem:rate-limited`

### Requirement: Request size limit

The server SHALL reject a POST body larger than `mcp.max_request_bytes` (default 4 MiB) with HTTP `413` and problem type `urn:stube:problem:payload-too-large`, enforcing the limit while streaming regardless of `Content-Length`.

#### Scenario: Oversized body is refused

- **WHEN** an authenticated client POSTs a 5 MiB body using chunked encoding
- **THEN** the server responds `413` with problem type `urn:stube:problem:payload-too-large`

### Requirement: Progress notifications

When a request carries a `progressToken` in `_meta`, the server SHALL forward progress reported by the tool as `notifications/progress` on that request's response stream, with progress values that strictly increase. Without a `progressToken` it SHALL send no progress notifications.

#### Scenario: Progress reaches the caller

- **WHEN** a client calls a tool with `progressToken` `p1` and the tool reports 1 of 3, then 2 of 3
- **THEN** the client receives two `notifications/progress` with `progressToken` `p1` and progress 1 then 2, before the result

#### Scenario: No token, no progress

- **WHEN** a client calls the same tool without a `progressToken`
- **THEN** the server responds with `application/json` and sends no progress notifications

### Requirement: Cancellation

The server SHALL treat as cancellation the client closing a request's SSE response stream (any version), or a `notifications/cancelled` for that request (legacy sessions). It SHALL signal the tool to stop, roll back the tool's uncommitted transaction, send nothing further for the request, and audit the call as `cancelled`.

#### Scenario: Closing the stream cancels the call

- **WHEN** a client closes the SSE stream of a running `tools/call` before the tool commits
- **THEN** the tool observes cancellation, its writes are rolled back, and the audit entry's outcome is `cancelled`

#### Scenario: Legacy cancel notification

- **WHEN** a legacy-session client sends `notifications/cancelled` naming an in-flight request ID
- **THEN** the server stops that call, returns `202` for the notification, and sends no response for the cancelled request

### Requirement: Per-client and per-account rate limits

After authentication and before any scope check, the server SHALL rate-limit requests per (household, client ID). Defaults: 600 requests/min, and 120 `tools/call`/min with a burst of 30. It SHALL also cap `tools/call` per account across all clients (default 300/min). A request over a limit SHALL get HTTP `429` with `Retry-After` and problem type `urn:stube:problem:rate-limited`, and SHALL NOT run.

#### Scenario: Tool-call burst is throttled

- **WHEN** one client sends 31 `tools/call` requests within one second in one household
- **THEN** the 31st receives `429` with a `Retry-After` header and problem type `urn:stube:problem:rate-limited`

#### Scenario: Limits are per client

- **WHEN** client A is throttled and client B of another account, in the same household, sends a `tools/call`
- **THEN** client B's request is processed

#### Scenario: Account cap spans clients

- **WHEN** one account spreads 301 `tools/call` within a minute across three clients, none over its own client limit
- **THEN** the 301st receives `429` with problem type `urn:stube:problem:rate-limited`

### Requirement: Protocol error codes

The server SHALL report protocol failures with these JSON-RPC codes:

- `-32700` for malformed JSON.
- `-32600` for an invalid request.
- `-32601` with HTTP `404` for an unknown method.
- `-32602` for an unknown tool, prompt or resource, and for invalid params.
- `-32603`, without internal detail, for an unexpected failure.

Legacy sessions SHALL receive `-32002` instead of `-32602` for unknown resources.

#### Scenario: Unknown method

- **WHEN** a `2026-07-28` client sends method `files/explode`
- **THEN** the server responds `404` with JSON-RPC error `-32601`

#### Scenario: Unknown tool

- **WHEN** an authorized client calls tool `photos_unknown`
- **THEN** the server responds `200` with JSON-RPC error `-32602` whose message names the tool

#### Scenario: Internal failure hides detail

- **WHEN** a tool handler panics
- **THEN** the server responds with JSON-RPC error `-32603` whose message contains no stack trace or SQL, and the audit outcome is `internal_error`

### Requirement: Problems the caller can act on

A problem that the caller can act on SHALL be a tool error with the problem's type and detail, not a protocol error. This includes `not-ready`, `insufficient-storage` and `search:semantic-unavailable`. Every other problem with a server status SHALL be `-32603`. An `insufficient-storage` without a detail of its own SHALL say in words which storage is full.

#### Scenario: No room for a write

- **WHEN** a tool refuses a write with `insufficient-storage`, and the client repeats the call with the same idempotency key after room was made
- **THEN** the first call is a tool error with the type `urn:stube:problem:insufficient-storage` and its detail, and the second call succeeds

#### Scenario: Which storage is full

- **WHEN** a tool refuses a write with `insufficient-storage`, `scope` `household` and no detail
- **THEN** the text of the tool error says that this household's storage is full

#### Scenario: Search by content while the worker is away

- **WHEN** a client calls `core_search` with `mode: semantic` and the worker does not answer
- **THEN** the call is a tool error with the type `urn:stube:problem:search:semantic-unavailable`, whose detail says that a search by words still works

### Requirement: Discovery document advertises MCP

The discovery document at `/.well-known/stube` SHALL include a top-level `mcp` object with `endpoint` (`<public_url>/mcp`), `protocol_versions` and `resource_metadata` (the Protected Resource Metadata URL).

#### Scenario: Discovery lists the endpoint

- **WHEN** a client fetches `/.well-known/stube`
- **THEN** the body contains `mcp.endpoint` equal to `<public_url>/mcp` and `mcp.protocol_versions` equal to `["2026-07-28", "2025-11-25"]`
