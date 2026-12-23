# Spec Delta

## Purpose

Defines the single HTTP surface of Stube: where core APIs, module APIs and module protocol endpoints are mounted, the request pipeline every request passes through, and the shared conventions (errors, concurrency, pagination, sync, versioning) every handler follows.

## ADDED Requirements

### Requirement: Core API is mounted under /api/v1

The server SHALL serve core REST operations under the path prefix `/api/v1/`. Paths under `/api/` that match no registered operation SHALL return 404 with problem type `urn:stube:problem:not-found`.

#### Scenario: Core route is reachable

- **WHEN** a principal with scope `core:read` sends `GET /api/v1/<core-operation-path>` for a registered core operation
- **THEN** the request reaches the core handler and the response status is the handler's status

#### Scenario: Unknown API path

- **WHEN** a client sends `GET /api/v1/does-not-exist`
- **THEN** the response is 404 with `Content-Type: application/problem+json` and `type` `urn:stube:problem:not-found`

### Requirement: Module APIs are mounted under /api/<module>/v<major>

The server SHALL mount each installed module's REST operations under `/api/<module>/v<major>/`, where `<module>` is the module id. Operations of a module that is not installed SHALL NOT be reachable.

#### Scenario: Installed module route is reachable

- **WHEN** the `files` module is installed and enabled for the caller's household and a principal with scope `files:read` sends `GET /api/files/v1/<files-operation-path>`
- **THEN** the request reaches the `files` handler

#### Scenario: Module not installed

- **WHEN** the `photos` module is not installed and a client sends `GET /api/photos/v1/albums`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Module path segments that look like versions are rejected

The server SHALL refuse to start when a module id matches `v[0-9]+`, because it would collide with core version paths. Other reserved ids are enforced by the module registry.

#### Scenario: Module named like a version

- **WHEN** a module with id `v2` is registered
- **THEN** server startup fails with an error naming the module id, before any listener is bound

### Requirement: Every route has registered metadata

Every route SHALL be registered together with its metadata (required scopes, body limit, streaming, idempotency mode, deprecation, authentication and error format). A request to a known path with a method that has no registered entry SHALL get 405 `urn:stube:problem:method-not-allowed`; a matched route with no metadata at all SHALL get 500 `urn:stube:problem:internal`; neither invokes the handler. Startup SHALL fail for a route that is both streaming and replayed by idempotency.

#### Scenario: Route without metadata

- **WHEN** a request matches a route for which no metadata entry exists
- **THEN** the response is 500 with problem type `urn:stube:problem:internal` and the handler is not invoked

#### Scenario: Known path, unregistered method

- **WHEN** only `GET` is registered for `/api/files/v1/folders/{id}` and a client sends `PUT` to that path
- **THEN** the response is 405 with problem type `urn:stube:problem:method-not-allowed` and `Allow: GET, HEAD`, not 500

#### Scenario: Streaming route with replay idempotency

- **WHEN** a module registers a route with `streaming` set and idempotency mode `Replay`
- **THEN** server startup fails with an error naming the route

### Requirement: Modules are enforced per household

A module disabled for a household SHALL be unreachable for that household's principals: its REST and protocol routes SHALL return 404 with problem type `urn:stube:problem:not-found` (protocol routes: bare 404) before the handler runs. Other households SHALL be unaffected.

#### Scenario: Module disabled for the caller's household

- **WHEN** household A has disabled `files` and a principal of A with scope `files:read` sends `GET /api/files/v1/<path>`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found` and the handler is not invoked

#### Scenario: Module enabled in another household

- **WHEN** household A has disabled `files` and a principal of household B, where `files` is enabled, sends the same request
- **THEN** the request reaches the handler

### Requirement: Modules can mount protocol endpoints under /dav/<module>

A module SHALL be able to mount protocol routes under `/dav/<module>/` that accept any HTTP method, including `PROPFIND`, `PROPPATCH`, `REPORT`, `MKCOL`, `MKCALENDAR`, `COPY`, `MOVE`, `LOCK` and `UNLOCK`. Protocol routes SHALL pass through request ids, rate limiting, body limits, authentication and per-household enablement, and SHALL NOT be subject to idempotency handling.

#### Scenario: WebDAV method reaches the module

- **WHEN** a module mounts `/dav/calendar/` and an authenticated client sends `PROPFIND /dav/calendar/<path>` with `Depth: 1`
- **THEN** the request reaches the module's handler with method `PROPFIND`

#### Scenario: Protocol mount outside /dav

- **WHEN** a module registers a protocol route at `/caldav/`
- **THEN** server startup fails with an error naming the module and the path

### Requirement: Protocol routes authenticate with bearer tokens or app passwords

Protocol routes SHALL accept `Authorization: Bearer` and `Authorization: Basic` where the password is an app password. App passwords SHALL be rejected on `/api/` routes. A 401 on a protocol route SHALL carry `WWW-Authenticate` challenges for both `Basic realm="stube"` and `Bearer`.

#### Scenario: DAV client with an app password

- **WHEN** a client sends `PROPFIND /dav/calendar/<path>` with Basic credentials whose password is a valid app password for household A with scope `calendar:read`
- **THEN** the handler receives a `User` principal of household A with scope `calendar:read`

#### Scenario: App password on the REST API

- **WHEN** a client sends `GET /api/v1/<path>` with Basic credentials holding a valid app password
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Missing credentials on a protocol route

- **WHEN** a client sends `PROPFIND /dav/calendar/` without `Authorization`
- **THEN** the response is 401 with `WWW-Authenticate` challenges for `Basic realm="stube"` and `Bearer`

### Requirement: Protocol routes render their own errors

Errors returned by protocol-route handlers SHALL be passed through unchanged (for example DAV XML error bodies). Errors raised by the pipeline on protocol routes SHALL carry the correct status and headers with an empty body, never `application/problem+json`.

#### Scenario: DAV precondition error passes through

- **WHEN** a protocol handler returns 403 with a `DAV:error` XML body
- **THEN** the client receives that status and XML body unchanged

#### Scenario: Pipeline rejection on a protocol route

- **WHEN** a protocol request is rate-limited
- **THEN** the response is 429 with `Retry-After` and an empty body

### Requirement: Well-known names claimed by modules redirect to their mounts

The server SHALL answer `GET` and `PROPFIND` on a `/.well-known/<name>` path claimed by an installed module with 301 and `Location` set to the module's claimed protocol path. Unclaimed names SHALL return 404.

#### Scenario: CalDAV discovery

- **WHEN** the calendar module claims `caldav` for `/dav/calendar/` and a client sends `PROPFIND /.well-known/caldav`
- **THEN** the response is 301 with `Location: /dav/calendar/`

#### Scenario: Unclaimed name

- **WHEN** no module claims `carddav` and a client sends `GET /.well-known/carddav`
- **THEN** the response is 404

### Requirement: Every response carries a request id

The server SHALL return an `X-Request-Id` header on every response. It SHALL echo an inbound `X-Request-Id` of 1 to 128 visible ASCII characters and otherwise generate a new UUIDv7. The same id SHALL be recorded on the request's tracing span.

#### Scenario: Request id generated

- **WHEN** a client sends a request without `X-Request-Id`
- **THEN** the response carries an `X-Request-Id` holding a UUIDv7

#### Scenario: Inbound request id echoed

- **WHEN** a client sends `X-Request-Id: abc-123`
- **THEN** the response carries `X-Request-Id: abc-123`, including when the response is an error

### Requirement: Cross-origin requests follow the configured CORS policy

The server SHALL allow cross-origin requests to `/api/` only from origins in `[server.cors] allowed_origins` (default none), answer preflights without authentication, allow request headers `Authorization`, `Content-Type`, `Idempotency-Key`, `If-Match`, `If-None-Match`, `X-Request-Id`, and expose `ETag`, `Location`, `Retry-After`, `RateLimit`, `RateLimit-Policy`, `Idempotency-Replayed`, `X-Request-Id`, `Deprecation`, `Sunset`, `Link`. Credentials mode SHALL stay off.

#### Scenario: Preflight from an allowed origin

- **WHEN** `https://app.example` is allowed and a browser sends `OPTIONS /api/v1/<path>` with `Origin: https://app.example` and `Access-Control-Request-Headers: authorization, idempotency-key, if-match`
- **THEN** the response is 204 with `Access-Control-Allow-Origin: https://app.example` and all three headers allowed, without a bearer token

#### Scenario: Browser reads the ETag

- **WHEN** an allowed origin receives a response carrying `ETag`
- **THEN** the response's `Access-Control-Expose-Headers` includes `ETag` and `X-Request-Id`

#### Scenario: Request from an unlisted origin

- **WHEN** a browser sends a request with `Origin: https://evil.example` that is not allowed
- **THEN** the response carries no `Access-Control-Allow-Origin` header

### Requirement: Request bodies are size-limited

The server SHALL reject request bodies larger than the route's limit (default 1 MiB) with 413 and problem type `urn:stube:problem:payload-too-large`. When `Content-Length` exceeds the limit, the rejection SHALL happen before authentication; chunked bodies SHALL be cut off with 413 once the limit is passed. Streaming routes declare their own limit and are not buffered.

#### Scenario: Oversized body with Content-Length

- **WHEN** a client sends a 2 MiB JSON body with `Content-Length` to a route with the default limit
- **THEN** the response is 413 with problem type `urn:stube:problem:payload-too-large` and neither authentication nor the handler runs

#### Scenario: Oversized chunked body

- **WHEN** a client sends a chunked body that grows past 1 MiB to a non-streaming route
- **THEN** the response is 413 with problem type `urn:stube:problem:payload-too-large`

### Requirement: Requests have a time limit

Non-streaming requests SHALL be aborted after the route's timeout (default 30 seconds) with 500 and problem type `urn:stube:problem:internal`. Streaming routes and event streams SHALL be exempt.

#### Scenario: Slow handler

- **WHEN** a non-streaming handler takes longer than 30 seconds
- **THEN** the response is 500 with problem type `urn:stube:problem:internal` and the handler's future is dropped

### Requirement: Bearer tokens are authenticated into a principal

The server SHALL pass a bearer token (RFC 6750) to the configured token verifier, which accepts only tokens issued for audience `<public_url>/api`, and SHALL make the resulting principal available to handlers. Requests without credentials SHALL proceed as anonymous; operations that need a principal SHALL reject anonymous requests.

#### Scenario: Valid token

- **WHEN** a client sends a request with a token the verifier accepts
- **THEN** the handler receives the verifier's principal, including account (absent for `Link`), household, role, client id, scopes, kind and token id

#### Scenario: Missing token on a protected operation

- **WHEN** a client calls an operation that needs a principal without an `Authorization` header
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and `WWW-Authenticate: Bearer`

#### Scenario: Token for the MCP audience

- **WHEN** a client presents a valid token whose audience is `<public_url>/mcp`
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and `WWW-Authenticate: Bearer error="invalid_token"`

#### Scenario: Rejected token on a public route

- **WHEN** a client presents an expired or otherwise rejected token on any route, including a public one
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and `WWW-Authenticate: Bearer error="invalid_token"`

### Requirement: API routes require read or write scope

Each route SHALL require `<owner>:read` or `<owner>:write` as declared in its metadata (default: read for GET and HEAD, write otherwise), where `<owner>` is the module id or `core` for `/api/v1/…`, plus any declared extra scopes such as `core:admin`. A principal lacking a required scope SHALL receive 403 before the handler runs.

#### Scenario: Read with read scope

- **WHEN** a principal with scope `files:read` sends `GET /api/files/v1/<path>`
- **THEN** the request reaches the handler, which performs its own permission check

#### Scenario: Write without write scope

- **WHEN** a principal with only `files:read` sends `POST /api/files/v1/<path>`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and `WWW-Authenticate: Bearer error="insufficient_scope", scope="files:write"`, and the handler is not invoked

#### Scenario: Admin operation without core:admin

- **WHEN** a principal with `core:read` and `core:write` calls an operation whose extra scopes include `core:admin`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and `scope="core:admin"` in `WWW-Authenticate`

### Requirement: Core routes may require only their extra scopes

A core route MAY declare that it requires only its extra scopes (`ScopeLevel::ExtraOnly`), for tokens that carry no household scopes such as `instance:admin`; its handler then checks the rest. A module route declaring it SHALL fail startup.

#### Scenario: Instance-admin operation

- **WHEN** a principal with only `openid` and `instance:admin` calls a core operation that requires only its extra scope `instance:admin`
- **THEN** the request reaches the handler; a principal with `core:read` and `core:write` but without `instance:admin` gets 403 with `scope="instance:admin"` in `WWW-Authenticate`

#### Scenario: Module route requiring only extra scopes

- **WHEN** a module contributes a route that declares `ScopeLevel::ExtraOnly`
- **THEN** startup fails naming the route

### Requirement: Requests act in the token's household

Every authenticated request SHALL act in the household of its principal; no header, path or body value SHALL change it. Before the handler runs, the server SHALL check that the household exists and is neither deleted nor suspended and, for principals with an account, that the membership still exists; these checks MAY be cached for at most 30 seconds. Household-scoped operations called by a principal without a household SHALL be rejected.

#### Scenario: Data from another household is invisible

- **WHEN** a principal of household A requests an object that exists only in household B
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Token without a household

- **WHEN** an instance-admin principal without a household calls a household-scoped operation
- **THEN** the response is 403 with problem type `urn:stube:problem:household-required`

#### Scenario: Membership removed after token issue

- **WHEN** an account is removed from household A and, more than 30 seconds later, calls an operation with a still-unexpired token for A
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and `WWW-Authenticate: Bearer error="invalid_token"`, and the handler is not invoked

#### Scenario: Household deleted after token issue

- **WHEN** household A is soft-deleted or suspended and, more than 30 seconds later, a principal calls an operation with a still-unexpired token for A
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated` and the handler is not invoked

### Requirement: Requests are rate-limited per IP before authentication

The server SHALL apply a per-client-IP limit before authenticating, keying IPv4 addresses individually and IPv6 addresses by their /64 prefix. Excess requests SHALL receive 429 with problem type `urn:stube:problem:rate-limited`, `Retry-After` and `RateLimit-Policy`/`RateLimit` headers, without credential verification.

#### Scenario: Flood of invalid tokens

- **WHEN** one IP sends more requests with garbage bearer tokens than its IP limit allows
- **THEN** further requests get 429 with problem type `urn:stube:problem:rate-limited` and the token verifier is not called for them

#### Scenario: Several people at one address

- **WHEN** four signed-in people behind one address each request 1,000 thumbnails as fast as the network allows, with access tokens or web sessions
- **THEN** none of those requests gets 429

#### Scenario: Rotating addresses within one /64

- **WHEN** a client sends requests from many addresses inside one IPv6 /64 beyond the IP limit
- **THEN** the excess requests get 429 as if they came from one address

#### Scenario: Backup beside scrolling at one address

- **WHEN** two phones signed in to one account back up at once, each with 40 requests per second, while another person at the same address requests 1,000 thumbnails in five seconds
- **THEN** none of those requests gets 429

### Requirement: Requests without a valid credential have a stricter limit per IP

The server SHALL count requests without a credential, or with one it refuses, against a second, lower per-client-IP limit on REST, protocol and MCP routes. A valid credential and an access token that only expired SHALL cost nothing there. At the limit, further counted requests SHALL receive 429, while the signature of an access token SHALL still be checked, before any database read.

#### Scenario: Requests without a credential

- **WHEN** one IP sends more requests without a credential than this limit allows
- **THEN** further ones get 429 with problem type `urn:stube:problem:rate-limited` and `Retry-After`

#### Scenario: Forged tokens do not lock out signed-in apps

- **WHEN** one IP has used up its limit with forged access tokens and an app at that IP sends a valid access token
- **THEN** the forged tokens get 429 and the app's request is served

#### Scenario: Forged access token costs no database work

- **WHEN** a bearer token that no published key signed is verified while the published keys are cached
- **THEN** it is refused without a database read

#### Scenario: App wakes up with an expired token

- **WHEN** an app sends several requests with an access token that has expired
- **THEN** each gets 401 with `error="invalid_token"`, also when the limit is reached, and none counts against the limit

### Requirement: Refused credentials cannot lock out valid ones at the same address

The server SHALL verify a credential, except a share-link token, that it accepted in the last 10 minutes at every request, however many credentials it refused from that IP, and SHALL end this exemption when it refuses the credential. For others it SHALL count a check before making it, give the count back when the credential is accepted, and after the limit allow 60 further checks per minute, and 60 more for signed access tokens. Beyond that it SHALL answer 429 without checking them.

#### Scenario: Dead web session beside a valid one

- **WHEN** a browser tab keeps sending requests with an ended web session, more than the limit allows, and another browser at that IP uses a valid web session that the server accepted in the last 10 minutes
- **THEN** the ended session's requests get 401 and then 429, and the valid session's requests are served

#### Scenario: Flood of bad web session cookies

- **WHEN** an IP that is over the limit sends more than 60 unknown web session cookies in one minute
- **THEN** further unknown cookies, personal access tokens and app passwords from that IP get 429 without a lookup, and valid access tokens are still served, also new ones

#### Scenario: Flood with a revoked access token

- **WHEN** an IP that is over the limit keeps sending an access token that is revoked but has not expired
- **THEN** at most 60 of them a minute are looked up and get 401, the others get 429 without a database read, and credentials accepted lately are still served

#### Scenario: Revoked while exempt

- **WHEN** a personal access token that was just accepted is revoked and used again
- **THEN** it gets 401 at once and its further uses count against the limit

### Requirement: Few unknown credentials of one IP are checked at the same time

The server SHALL look up at most eight personal access tokens, app passwords and web session cookies, and at most eight signed access tokens, that it did not accept lately at the same time per IP. Others SHALL wait up to one second for their turn and then get 429. A check that fails on the server's side or times out SHALL stay counted. A check SHALL run to its end when the client gives up, and count only if the credential is not valid.

#### Scenario: Parallel bad credentials

- **WHEN** one IP sends thousands of unknown app passwords at once
- **THEN** no more of them are checked than the limit and its reserve allow

#### Scenario: Client with a valid credential hangs up early

- **WHEN** a client sends many requests with a valid credential and closes each before the credential is checked
- **THEN** none of them counts against the limit, and other credentials at that IP are still served

#### Scenario: Browser opens a page with a valid session

- **WHEN** a browser sends several hundred requests at once with a valid web session the server has not seen lately, from an IP that is below the limit
- **THEN** all of them are served

### Requirement: Share-link redemption is limited per IP whatever credential it carries

The server SHALL count every request to redeem a share link against the limit on requests without a valid credential, also when the request carries a valid one.

#### Scenario: Redemption with a token attached

- **WHEN** one IP sends more redemptions than this limit allows, each with a valid access token
- **THEN** further ones get 429 with problem type `urn:stube:problem:rate-limited`

### Requirement: Requests are rate-limited per principal after authentication

The server SHALL apply, right after authentication and before scope and household checks, a per-(account or share link, client) limit and a per-account aggregate limit across all of that account's clients. Excess requests SHALL receive 429 with problem type `urn:stube:problem:rate-limited` and `Retry-After`.

#### Scenario: Token without the scope

- **WHEN** a client keeps sending requests that its valid token has no scope for
- **THEN** they get 403 until its limit is reached, then 429

#### Scenario: Limits are independent per client

- **WHEN** one client of an account is at its per-client limit and a second client of the same account sends a request under the aggregate limit
- **THEN** the second client's request is served

#### Scenario: Many registered clients of one account

- **WHEN** one account spreads requests across many dynamically registered clients beyond its aggregate limit
- **THEN** the excess requests get 429 with problem type `urn:stube:problem:rate-limited`

### Requirement: All API errors are RFC 9457 problem documents

Every error response under `/api/` SHALL have `Content-Type: application/problem+json` with `type`, `title` and `status`. Non-problem error bodies SHALL be discarded: 5xx become `urn:stube:problem:internal` without detail, 4xx become the problem type for their status. Unmatched methods SHALL return 405 `urn:stube:problem:method-not-allowed`; malformed bodies 400 `urn:stube:problem:validation`.

#### Scenario: Handler leaks an internal error string

- **WHEN** a handler returns status 500 with a plain-text body containing an SQL error
- **THEN** the response is 500 with problem type `urn:stube:problem:internal` and the body does not contain the SQL error

#### Scenario: Handler panics

- **WHEN** a handler panics while serving a request
- **THEN** the response is 500 with problem type `urn:stube:problem:internal`, the body contains no panic message, and the server keeps serving other requests

#### Scenario: Wrong method

- **WHEN** a client sends `DELETE` to a path that only supports `GET`
- **THEN** the response is 405 with an `Allow` header and problem type `urn:stube:problem:method-not-allowed`

#### Scenario: Malformed JSON body

- **WHEN** a client sends a body that is not valid JSON to a JSON operation
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Responses are compressed on request

The server SHALL compress responses with `zstd`, `br` or `gzip` according to `Accept-Encoding`, except `text/event-stream`, images and bodies under 1 KiB. A compressed response SHALL carry a strong ETag distinct from the identity encoding's, formed by appending `-<coding>` inside the quotes.

#### Scenario: Client accepts gzip

- **WHEN** a client sends `Accept-Encoding: gzip` and the response is 10 KiB of JSON with `ETag: "8"`
- **THEN** the response has `Content-Encoding: gzip`, `Vary: Accept-Encoding` and `ETag: "8-gzip"`

#### Scenario: Event streams stay uncompressed

- **WHEN** a client with `Accept-Encoding: gzip` opens an SSE stream
- **THEN** the response has no `Content-Encoding`

### Requirement: Versioned resources support If-Match

Operations on versioned resources SHALL return a strong `ETag`. A mutation carrying `If-Match` that matches no current entity tag of the resource (any of its encodings) SHALL fail with 412 and problem type `urn:stube:problem:precondition-failed`, without side effects. `If-Match: *` SHALL match any existing resource.

#### Scenario: Stale write

- **WHEN** a client sends `PATCH` with `If-Match: "7"` and the resource's current ETag is `"8"`
- **THEN** the response is 412 with problem type `urn:stube:problem:precondition-failed` and the resource is unchanged

#### Scenario: Write with the ETag of a compressed read

- **WHEN** a client sends `PATCH` with `If-Match: "8-gzip"` and the current ETag is `"8"`
- **THEN** the update is applied and the response carries the new ETag

#### Scenario: Precondition on an object the caller cannot see

- **WHEN** a client sends `PATCH` with `If-Match: "8"` for an object it has no permission to view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, not 412

### Requirement: Versioned resources support If-None-Match

A GET on a versioned resource carrying `If-None-Match` that matches the current ETag (any encoding) SHALL return 304 with the `ETag` and no body.

#### Scenario: Unchanged resource

- **WHEN** a client sends `GET` with `If-None-Match: "8"` and the current ETag is `"8"`
- **THEN** the response is 304 with an `ETag` for version 8 and an empty body

#### Scenario: Conditional read without permission

- **WHEN** a client sends `GET` with a matching `If-None-Match` for an object it cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Collections paginate with sealed cursors

List operations SHALL accept `cursor` and `limit` (default 50, capped at 200) and respond with `{ "items": [...], "next_cursor": "<string>" | null }`. Cursors SHALL be encrypted and bound to the caller (account or share link), household, operation and query parameters, and SHALL encode only the position of an item already returned. Any other cursor SHALL be rejected with 400 `urn:stube:problem:validation`.

#### Scenario: Walking a collection

- **WHEN** a client lists a collection of 120 visible items with `limit=50` and follows `next_cursor` until it is null
- **THEN** it receives 50, 50 and 20 items, each exactly once, and the last page has `next_cursor: null`

#### Scenario: Items the caller cannot see are omitted

- **WHEN** a collection has 10 items and the caller may view 4 of them
- **THEN** the pages together contain exactly those 4 items

#### Scenario: Cursor replayed by another account

- **WHEN** account B sends a cursor issued to account A for the same operation
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

#### Scenario: Cursor with changed filters

- **WHEN** a client sends a cursor together with a query filter different from the one it was issued for
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Collections expose JMAP-style changes

A collection that supports sync SHALL return its `state` in list responses and serve `GET …/changes?since=<state>&max_changes=<n>` with `{ created, updated, destroyed, new_state, has_more }` of global IDs, in commit order. An id created and then updated since `since` SHALL appear only in `created`; one created and destroyed SHALL appear in neither. Callers need permission to view the collection.

#### Scenario: Incremental sync

- **WHEN** a client holding state S calls `/changes?since=S` after one object was created and another updated
- **THEN** the response lists the first id in `created`, the second in `updated`, an empty `destroyed`, `has_more: false` and a `new_state` that yields no changes when used as `since`

#### Scenario: Concurrent transactions are not skipped

- **WHEN** transaction T1 starts changing the collection, T2 changes it and commits, a client syncs, and then T1 commits
- **THEN** a later `/changes` from the client's new state reports T1's change

#### Scenario: Truncated change set

- **WHEN** 700 changes in separate transactions happened since S and the client calls `/changes?since=S&max_changes=500`
- **THEN** the response contains at most 500 ids, `has_more: true`, and a `new_state` from which the remaining changes follow

#### Scenario: Changes on a collection the caller cannot see

- **WHEN** a principal without permission to view the collection calls its `/changes`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Invalid max_changes

- **WHEN** a client calls `/changes?since=S&max_changes=0`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Stale sync state is rejected

`/changes` SHALL return 410 with problem type `urn:stube:problem:cannot-calculate-changes` when the state is unknown, older than the retained change log, from an earlier household permission epoch, or when the next single committed change set is larger than `max_changes`.

#### Scenario: State older than the retained change log

- **WHEN** a client calls `/changes?since=S` and S predates the oldest retained change
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes`

#### Scenario: Permissions changed since the state

- **WHEN** an object was shared with the caller after it obtained state S, and it calls `/changes?since=S`
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes`

#### Scenario: One transaction larger than max_changes

- **WHEN** a single transaction changed 30 objects after S and the client calls `/changes?since=S&max_changes=10`
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes`

### Requirement: Changes are filtered by object visibility

`created` and `updated` in a `/changes` response SHALL contain only ids the caller may view under the same per-object check that list pagination and object resolution use, and `destroyed` SHALL contain only ids the caller could view immediately before their deletion.

#### Scenario: Objects the caller cannot view are left out of the delta

- **WHEN** since state S another member created object A, updated object B and destroyed object C in a collection the caller may view, and the caller may view none of A, B or C
- **THEN** `/changes?since=S` returns empty `created`, `updated` and `destroyed`, exactly as a list page omits those objects and object resolution answers 404 with problem type `urn:stube:problem:not-found`

#### Scenario: Visible and hidden changes in one delta

- **WHEN** since state S object A, which the caller may view, and object H, which it may not, were both updated
- **THEN** `updated` contains A and not H

#### Scenario: Destroyed object the caller could view

- **WHEN** since state S an object the caller could view was destroyed
- **THEN** `/changes?since=S` lists its id in `destroyed`

### Requirement: Sync state is sealed to the caller and collection

A sync state SHALL be encrypted and authenticated by the server and bound to the household, the caller (account or share link) and the collection. A state the server did not issue to that caller for that collection, including one edited by the client, SHALL be treated as unknown and rejected with 410 and problem type `urn:stube:problem:cannot-calculate-changes`.

#### Scenario: Forged state with an older seq

- **WHEN** a client edits the bytes of a state it received to keep the epoch and lower the seq, and calls `/changes?since=<edited>`
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes` and no ids

#### Scenario: State replayed by another principal

- **WHEN** account B calls `/changes?since=S` on the same collection with a state S issued to account A
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes`

#### Scenario: State replayed on another collection

- **WHEN** a client sends a state issued for collection X to the `/changes` of collection Y it may view
- **THEN** the response is 410 with problem type `urn:stube:problem:cannot-calculate-changes`

### Requirement: Breaking changes use a new major version path

A backwards-incompatible change to an operation SHALL be published under the next major version path (`/api/v2/…`, `/api/<module>/v2/…`) while the previous version stays served. Adding optional request fields, response fields, operations or enum values SHALL NOT be treated as breaking.

#### Scenario: Two major versions served side by side

- **WHEN** a module publishes `v2` of an operation and has not removed `v1`
- **THEN** requests to both `/api/<module>/v1/<path>` and `/api/<module>/v2/<path>` are served

### Requirement: Deprecated operations announce deprecation and sunset

An operation marked deprecated SHALL respond with `Deprecation: @<unix-seconds>` (RFC 9745) and, when a removal date is set, `Sunset: <HTTP-date>` (RFC 8594), plus `Link` headers with relations `deprecation` and `sunset` when documentation URLs exist. A deprecated operation SHALL stay served until at least 180 days after its deprecation date.

#### Scenario: Calling a deprecated operation

- **WHEN** a client calls an operation deprecated on 2027-01-01 with sunset 2027-07-01
- **THEN** the response carries `Deprecation: @1798761600` and `Sunset: Thu, 01 Jul 2027 00:00:00 GMT`

#### Scenario: Errors from a deprecated operation

- **WHEN** a deprecated operation returns 403 with problem type `urn:stube:problem:forbidden`
- **THEN** the response still carries the `Deprecation` header
