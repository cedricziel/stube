# Spec Delta

## Purpose

Makes `/mcp` an OAuth 2.1 resource server per the MCP authorization specification. It defines how clients discover how to authenticate and which tokens are accepted. It also defines how a token's household and scopes, and a per-household approval, limit what an agent can do, and how every tool call is audited.

## ADDED Requirements

### Requirement: Bearer token challenge

Any `/mcp` request without a valid bearer token SHALL get HTTP `401` with problem type `urn:stube:problem:unauthenticated`. The response SHALL carry `WWW-Authenticate: Bearer` with `resource_metadata="<public_url>/.well-known/oauth-protected-resource/mcp"`, and `scope` set to `core:read` plus the read scope of each module enabled for the instance. An expired or malformed token SHALL also carry `error="invalid_token"`.

#### Scenario: Missing token

- **WHEN** a client POSTs `tools/list` to `/mcp` without an `Authorization` header
- **THEN** the server responds `401` with problem type `urn:stube:problem:unauthenticated` and a `WWW-Authenticate` header whose `resource_metadata` is `<public_url>/.well-known/oauth-protected-resource/mcp`

#### Scenario: Expired token

- **WHEN** a client presents an access token whose `exp` is in the past
- **THEN** the server responds `401` with `WWW-Authenticate` containing `error="invalid_token"`

#### Scenario: Token in the query string is ignored

- **WHEN** a client sends a valid token only as `?access_token=` on the URL
- **THEN** the server responds `401` as for a missing token

### Requirement: Protected Resource Metadata

The server SHALL serve RFC 9728 metadata at `/.well-known/oauth-protected-resource/mcp` without authentication. It SHALL contain:

- `resource` `<public_url>/mcp`
- `authorization_servers` `[<public_url>]`
- `bearer_methods_supported` `["header"]`
- `resource_name` `Stube`
- `scopes_supported`: every scope a tool can require (`core:read`, `core:write`, `core:admin`, and each module's `:read` and `:write`)

It SHALL NOT list `offline_access` or `instance:admin`.

#### Scenario: Metadata names the resource and every grantable scope

- **WHEN** a client fetches `/.well-known/oauth-protected-resource/mcp` on an instance with the `files` module
- **THEN** the response is `200` JSON with `resource` `<public_url>/mcp`, `authorization_servers` containing `<public_url>`, and `scopes_supported` containing `core:read`, `core:write`, `core:admin`, `files:read` and `files:write` but neither `offline_access` nor `instance:admin`

### Requirement: Audience-bound tokens

The server SHALL accept only JWT access tokens that the instance's verifier accepts, issued by `<public_url>`, with `aud` containing `<public_url>/mcp`. Any other token, including a valid token for `<public_url>/api`, a personal access token or an app password, SHALL be rejected with HTTP `401` and `error="invalid_token"`. The server SHALL NOT forward any received token.

#### Scenario: API token is refused at /mcp

- **WHEN** a client presents a valid access token whose `aud` is `<public_url>/api`
- **THEN** the server responds `401` with problem type `urn:stube:problem:unauthenticated` and `error="invalid_token"`

#### Scenario: MCP token is refused at the REST API

- **WHEN** the same client presents its `<public_url>/mcp` token to `GET /api/v1/me/households`
- **THEN** the REST API responds `401` with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Personal access token is refused

- **WHEN** a client presents a personal access token as the bearer at `/mcp`
- **THEN** the server responds `401` with `error="invalid_token"`

### Requirement: Agent principal bound to one household

The server SHALL act only for principals of kind `Agent` with an account, a client ID and a household, and only in the token's `hh` household. A token of any other kind (`User`, `Service`, `Link`) SHALL be rejected with HTTP `401`. So SHALL a token without `hh`, or one whose account is no longer a member of that household.

#### Scenario: Data from another household is invisible

- **WHEN** an agent with a token for household A calls `resources/read` on an object of household B that the same account can read in B
- **THEN** the server responds with JSON-RPC error `-32602` whose `data.type` is `urn:stube:problem:not-found`, the same answer as for a nonexistent object

#### Scenario: Removed member is refused

- **WHEN** an account is removed from household A and its agent then calls `tools/list` with a still-unexpired token for A
- **THEN** the server responds `401` with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Token without household

- **WHEN** a client presents an `/mcp` token that lacks the `hh` claim
- **THEN** the server responds `401` with `error="invalid_token"`

#### Scenario: Service-account token is refused

- **WHEN** a service account presents a `client_credentials` token whose `aud` contains `<public_url>/mcp`
- **THEN** the server responds `401` with problem type `urn:stube:problem:unauthenticated` and `error="invalid_token"`

### Requirement: Client registration paths

The server SHALL accept tokens for MCP clients identified either by a Client ID Metadata Document URL or by a Dynamic Client Registration client ID, as issued by Stube's authorization server. It SHALL use the token's `client_id` verbatim as the client identity for approvals, rate limits and audit.

#### Scenario: CIMD client is identified by its URL

- **WHEN** a client whose `client_id` is `https://agent.example/client.json` calls `core_whoami`
- **THEN** the call succeeds and its audit entry records client `https://agent.example/client.json`

#### Scenario: DCR client is identified by its registered ID

- **WHEN** a dynamically registered client calls `core_whoami`
- **THEN** the call succeeds and its audit entry records the registered `client_id`

### Requirement: Scope-filtered catalog

`tools/list` SHALL return only tools whose required scopes the token holds. A read-only tool requires `<module>:read`; any other tool requires `<module>:write`; every tool also requires its declared extra scopes. A `<module>:write` scope SHALL satisfy `<module>:read`. The same filter SHALL apply to `resources/templates/list`, `resources/list` and `prompts/list`.

#### Scenario: Read-only token sees read tools only

- **WHEN** a token with scopes `core:read files:read` calls `tools/list` on an instance whose `files` module contributes `files_search` (read-only) and `files_delete` (destructive)
- **THEN** the list contains `core_whoami` and `files_search` and not `files_delete`

#### Scenario: Write lists and runs the read tools of its area

- **WHEN** a client is approved for `files:write` only and calls `files_list`
- **THEN** the consent lists `files_list`, `tools/list` returns it, and the call runs with `files:read` added for this call only

#### Scenario: Write does not reach another area or administration

- **WHEN** a token holds only `files:write`, or only `core:admin` or `instance:admin`
- **THEN** a tool that requires `core:read` or `photos:read` is not listed, and calling it is answered with `403`

#### Scenario: Earlier approval gains nothing

- **WHEN** an approval for `files:write` was recorded without `files_list`
- **THEN** `files_list` stays hidden and unknown to that client, and its next authorization asks for consent again

#### Scenario: Write implies read

- **WHEN** a token with scopes `core:read files:write` calls `tools/list`
- **THEN** the list contains both `files_search` and `files_delete`

#### Scenario: Extra scope hides admin tools

- **WHEN** a token with `core:read core:write` but not `core:admin` calls `tools/list` and a tool declares extra scope `core:admin`
- **THEN** that tool is not listed

### Requirement: Insufficient scope challenge

A `tools/call`, `resources/read` or `prompts/get` on an existing item whose required scopes the token lacks SHALL be rejected, and the tool SHALL NOT run. The rejection SHALL be HTTP `403` with problem type `urn:stube:problem:forbidden` and `WWW-Authenticate: Bearer error="insufficient_scope"`. Its `scope` SHALL list every scope the operation needs, including extra scopes, and it SHALL include `resource_metadata`.

#### Scenario: Write tool with read token

- **WHEN** a token with scopes `core:read files:read` calls `files_delete`
- **THEN** the server responds `403` with problem type `urn:stube:problem:forbidden` and `WWW-Authenticate` containing `error="insufficient_scope"` and `scope="files:write"`, and no file is deleted

#### Scenario: Admin tool without core:admin

- **WHEN** a token with `core:read core:write` calls a tool that declares extra scope `core:admin`
- **THEN** the server responds `403` whose challenge `scope` contains `core:admin`

### Requirement: Consent is required while no approval covers the client

For resource `<public_url>/mcp`, consent SHALL be requested whenever the (household, account, client) has no active approval. It SHALL also be requested when the approval's tool snapshot differs from the tools its scopes now expose. An earlier grant for another resource SHALL NOT skip it.

#### Scenario: Revoked approval forces consent again

- **WHEN** a user revokes a client's approval and the client starts a new authorization for `<public_url>/mcp`
- **THEN** the user is shown consent again, and approving creates a new active approval

#### Scenario: Existing API grant does not skip MCP consent

- **WHEN** a client that already holds an `<public_url>/api` grant requests `<public_url>/mcp` for the first time
- **THEN** the user is shown the MCP consent

### Requirement: Consent lists agent abilities per household

The MCP consent SHALL require choosing one household where the user is a member. It SHALL list every tool the requested scopes would expose by its title, grouped by the module that owns it. It SHALL record an approval for (household, account, client) with the granted scopes and the names of the tools shown.

#### Scenario: Consent lists tools for the requested scopes

- **WHEN** a client requests `core:read files:write` for `<public_url>/mcp` and the user reaches consent
- **THEN** the consent lists `core_whoami`, `files_search` and `files_delete`, says that `files_delete` can see, change and delete, and asks for one household

#### Scenario: Declined consent issues nothing

- **WHEN** the user declines the consent
- **THEN** no approval is recorded and the client receives `error=access_denied` at its redirect URI

### Requirement: Consent says what each tool may do

For each tool the MCP consent SHALL say, from the tool's annotations and exposure, whether it can see, can see and change, or can see, change and delete, and whether it can send data outside the household. It SHALL NOT say less than the tool may do.

#### Scenario: Read-only tool

- **WHEN** a client requests only `core:read` for `<public_url>/mcp` and the user reaches consent
- **THEN** every tool is listed as "can see", and nothing on the page says that the client can change data

### Requirement: Tools added after approval stay hidden

Tools that were not in an approval's tool snapshot SHALL NOT be listed or callable for that approval until the user consents again. A call to such a tool SHALL be answered as an unknown tool.

#### Scenario: New destructive tool needs fresh consent

- **WHEN** an upgrade adds `files_purge` and an agent approved before the upgrade calls `tools/list` and then `files_purge`
- **THEN** `files_purge` is not listed, and the call returns JSON-RPC error `-32602`

### Requirement: Consent says what asks first

The consent SHALL say, for the listed tools: that the client asks before it uses a tool that can delete or overwrite, that other changes happen without asking each time, and that tools which expose data outside the household always ask. It SHALL say of each tool built with `may_always_confirm` when Stube always asks, and SHALL then name this exception where it says that other changes happen without asking. It SHALL leave out each sentence that applies to no listed tool.

#### Scenario: Client that only adds data

- **WHEN** a member reaches consent for a scope whose tools can change but not delete or overwrite
- **THEN** the page says "It can make these changes without asking you each time." and offers no unattended-writes choice

#### Scenario: Client with a tool that asks for some calls

- **WHEN** a member reaches consent for a tool that adds data and always asks "when it sets a reminder that rings for other people"
- **THEN** the tool says "Stube always asks when it sets a reminder that rings for other people.", and the page says "It can make these changes without asking you each time, except where a tool above says that Stube always asks."

### Requirement: Unattended write approval

When a listed tool is destructive and keeps data inside the household, the consent SHALL offer a separate, default-off choice to let the client use such tools without asking, and SHALL store it on the approval. Only a member with role `owner`, `admin` or `member` SHALL be able to enable it; a `guest` SHALL NOT be offered it.

#### Scenario: Unattended writes recorded

- **WHEN** a member approves a client with `files:write` and ticks unattended writes
- **THEN** the approval for that household, account and client has `unattended_writes` true

#### Scenario: Guest cannot approve unattended writes

- **WHEN** a guest of the household reaches consent for `files:write`
- **THEN** the unattended-writes choice is absent and the approval has `unattended_writes` false

### Requirement: A changed choice applies to the next call

The server SHALL decide whether a destructive tool may run from the stored approval as a whole (its tools, scopes and choice), not from the request-path approval cache. A destructive tool that the stored approval does not list, or whose required scopes it does not hold, SHALL be treated as unknown. The same SHALL apply before the server returns the stored result of an earlier destructive call.

#### Scenario: Refused client is approved again

- **WHEN** a destructive call was refused because the client cannot ask, and the member approves the client again with the choice ticked
- **THEN** the same call runs at once

#### Scenario: Replaced approval lists fewer tools

- **WHEN** the member replaces an approval with one for fewer scopes, and the client calls a destructive tool that only the old one listed, with its old token
- **THEN** the call returns JSON-RPC error `-32602` and nothing runs, also while the old approval is still cached

#### Scenario: Approval no longer holds the tool's scope

- **WHEN** the stored approval still lists a destructive tool but lacks a scope the tool requires, and the client calls it or answers its open question
- **THEN** the call returns JSON-RPC error `-32602` and nothing runs

#### Scenario: Finished call is retried after the approval changed

- **WHEN** a destructive call succeeded, the member then revokes the approval or narrows it so that it no longer covers the tool, and the client retries with the same idempotency key
- **THEN** the stored result is not returned

### Requirement: The choice ends with the membership

The choice SHALL NOT count while the caller is a `guest`, also when they made it as a member. When the member becomes a `guest` or leaves the household, the server SHALL clear the choice from their approvals there, so that a later promotion or return does not restore it.

#### Scenario: Member with the choice becomes a guest

- **WHEN** a member who ticked the choice becomes a `guest`, and the client calls a destructive tool
- **THEN** the server asks, or refuses when the client cannot ask

#### Scenario: Former guest is promoted again

- **WHEN** a member who ticked the choice becomes a `guest` and later a member again, and the client calls a destructive tool
- **THEN** the server asks, or refuses when the client cannot ask, until the member approves the client again with the choice ticked

### Requirement: Approval required on every request

The server SHALL look up the approval at request time, never from token claims. A request whose (household, account, client) has no active approval SHALL be rejected with HTTP `401` and `error="invalid_token"`. This SHALL take effect within 30 seconds of revocation, even if the token has not expired.

#### Scenario: Revoked approval stops the agent

- **WHEN** a user revokes a client's approval and the client calls `tools/list` 31 seconds later with an unexpired token
- **THEN** the server responds `401` with problem type `urn:stube:problem:unauthenticated`

### Requirement: Long-lived streams are re-validated

Every open `/mcp` stream (a `subscriptions/listen` stream, a legacy GET stream, a long tool-call stream) SHALL close at its token's `exp`. Every 60 s, the server SHALL re-validate the token, membership and approval, and SHALL close the stream if any fails. It SHALL re-validate at once on `dev.stube.core.membership.removed`, `dev.stube.core.token.revoked` (by `sid`) or an approval-deleted event for that principal.

#### Scenario: Stream closes at expiry

- **WHEN** an agent's `subscriptions/listen` stream is open and its token's `exp` passes
- **THEN** the server closes the stream and sends no further notifications on it

#### Scenario: Revocation closes the stream

- **WHEN** the user revokes the client's approval while its listen stream is open
- **THEN** the stream closes within 1 second of the approval-revoked event, and no update after the revocation is delivered

### Requirement: Revocation re-checks bypass the approval cache

Stream re-validation, on an event or on the 60 s tick, SHALL read the approval from `core.mcp_approvals`, not from the request-path approval cache. The approval-deleted handler SHALL evict the cached approval for that (household, account, client) before it re-validates, so a request after the event also misses the cache.

#### Scenario: Warm approval cache does not keep a revoked stream open

- **WHEN** an agent opens a listen stream, which caches its approval, and the user revokes that approval 5 seconds later with token and membership still valid
- **THEN** the stream closes within 1 second of the approval-revoked event, and the agent's next `tools/list` responds `401` with problem type `urn:stube:problem:unauthenticated` without waiting for the 30 s cache entry to expire

#### Scenario: Ticker ignores a pre-revocation cache entry

- **WHEN** an approval row is deleted without its event being delivered and the 60 s ticker runs while a cached entry for that approval is still fresh
- **THEN** the ticker reads `core.mcp_approvals`, finds no approval, and closes the stream

### Requirement: Approval management over REST

`GET /api/v1/mcp/approvals` SHALL list approvals in the token's household. Each item has an `id` (`stube:core:mcp-approval:<uuidv7>`), account, client ID, scopes, `unattended_writes` and approval time. `DELETE /api/v1/mcp/approvals/{id}` SHALL revoke one. Callers see their own approvals; `view_audit` on the household shows all members', and `manage` lets the caller revoke others'. `Agent` principals SHALL be rejected with `403` `urn:stube:problem:forbidden`.

#### Scenario: Member revokes own approval

- **WHEN** a member sends `DELETE /api/v1/mcp/approvals/{id}` for an approval they own
- **THEN** the server responds `204` and the approval is revoked

#### Scenario: Member cannot revoke another member's approval

- **WHEN** a member without `manage` sends `DELETE` for an approval of another member
- **THEN** the server responds `404` with problem type `urn:stube:problem:not-found`

#### Scenario: Admin revokes a member's approval

- **WHEN** a household admin sends `DELETE` for a member's approval of a CIMD client whose ID contains `/`
- **THEN** the server responds `204` and only that member's approval for that client is revoked

#### Scenario: Repeated revoke with the same Idempotency-Key

- **WHEN** a member repeats the same `DELETE` with the same `Idempotency-Key` after the first succeeded
- **THEN** the server returns the stored `204` response and emits no second `dev.stube.core.mcp-approval.deleted` event

#### Scenario: Agents cannot manage approvals

- **WHEN** a request to `GET /api/v1/mcp/approvals` carries an `Agent` principal
- **THEN** the server responds `403` with problem type `urn:stube:problem:forbidden`

### Requirement: Tool call audit log

The server SHALL record every `tools/call` that passes authentication. Each entry SHALL hold household, account, client ID, tool name, a keyed hash of the canonical arguments, outcome, problem type if any, protocol version, duration and a count. It SHALL NOT store argument values or results. Calls rejected for scope or rate limit SHALL be aggregated into one entry per (account, client, tool, outcome) per minute.

#### Scenario: Successful call is audited

- **WHEN** an agent calls `core_whoami` successfully
- **THEN** one audit entry exists with the agent's account and client, tool `core_whoami`, outcome `ok`, count 1, and an arguments hash

#### Scenario: Denied call is audited

- **WHEN** an agent calls `demo_rename` on an item it cannot see
- **THEN** one audit entry exists with outcome `tool_error` and problem type `urn:stube:problem:not-found`

#### Scenario: Throttled calls are aggregated

- **WHEN** an agent's 500 throttled `tools/call` for `demo_get` fall within one minute
- **THEN** at most one audit entry for that minute has outcome `rate_limited` and count 500

#### Scenario: Same arguments give the same hash

- **WHEN** the same agent calls `core_resolve` twice with arguments that differ only in key order
- **THEN** both audit entries carry the same arguments hash

### Requirement: Audit log access

`GET /api/v1/mcp/audit` SHALL return the token household's audit entries newest first, with cursor pagination. Callers with `view_audit` on the household SHALL see all entries; other members SHALL see only their own. `Agent` principals SHALL be rejected with `403` and problem type `urn:stube:problem:forbidden`.

#### Scenario: Admin reads the household audit

- **WHEN** a household admin requests `GET /api/v1/mcp/audit`
- **THEN** the response is `{ "items": [...], "next_cursor": ... }` with entries of every member, newest first

#### Scenario: Member sees only own entries

- **WHEN** a member requests `GET /api/v1/mcp/audit`
- **THEN** every returned entry has that member's account ID

#### Scenario: Audit of another household is unreachable

- **WHEN** an admin of household A requests the audit with a token bound to household A
- **THEN** no entry from household B appears
