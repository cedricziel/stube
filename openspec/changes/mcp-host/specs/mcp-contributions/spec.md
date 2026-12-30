# Spec Delta

## Purpose

Defines how the core and modules contribute MCP tools, resources and prompts. It also defines the behavior every contribution gets: naming, schemas, annotations, structured output, untrusted-content marking, error mapping, authorization, per-household enablement, confirmation, idempotency, subscriptions, the core tools, and parity with REST.

## ADDED Requirements

### Requirement: Contributions registered at startup

Modules, and the core through its `core` pseudo-module, SHALL contribute MCP items only as typed contributions (tool, resource and prompt specs) during startup. The set SHALL be fixed for the life of the process. The server SHALL refuse to start if any contribution is invalid, naming the module and the item.

#### Scenario: Invalid contribution stops startup

- **WHEN** a module contributes a tool whose input schema is not a valid JSON Schema
- **THEN** the server exits during startup with an error naming the module and the tool, and does not open its listener

#### Scenario: Contributed tool appears

- **WHEN** a test module `demo` contributes `demo_echo` and an agent with `demo:read` calls `tools/list`
- **THEN** the list contains `demo_echo`

### Requirement: Tool naming

Every tool name SHALL match `<module>_<action>`. `<module>` is the contributing module's ID; `<action>` is snake_case matching `[a-z][a-z0-9_]*`; the whole name is at most 64 characters. The prefix `core_` SHALL be reserved for the core. A second contribution of an existing name SHALL be rejected.

#### Scenario: Foreign prefix is rejected

- **WHEN** module `photos` contributes a tool named `files_list`
- **THEN** startup fails with an error naming `photos` and `files_list`

#### Scenario: Duplicate name is rejected

- **WHEN** module `files` contributes `files_search` twice
- **THEN** startup fails with a duplicate-tool error

### Requirement: Mandatory tool annotations

Every tool SHALL declare `title` and all four annotations: `readOnlyHint`, `destructiveHint`, `idempotentHint` and `openWorldHint`. `tools/list` SHALL always emit all four. A tool with both `readOnlyHint` and `destructiveHint` true SHALL be rejected at startup.

#### Scenario: Annotations are always present

- **WHEN** an agent calls `tools/list`
- **THEN** every tool in the result has `annotations` with all four hints as booleans

#### Scenario: Contradictory annotations are rejected

- **WHEN** a module contributes a tool with `readOnlyHint` and `destructiveHint` both true
- **THEN** startup fails with an error naming the tool

### Requirement: Exposing tools are destructive

A tool that deletes data or makes data reachable outside the household (for example by publishing an object to an external service) SHALL declare that it exposes data externally or deletes, and SHALL have `destructiveHint` true. A tool that declares external exposure with `destructiveHint` false SHALL be rejected at startup. Share-link minting is REST-only (authorization change), so no core tool returns a share-link bearer.

#### Scenario: Exposing tool without destructive hint is rejected

- **WHEN** a module contributes `demo_publish` declaring external exposure but `destructiveHint` false
- **THEN** startup fails with an error naming the tool

### Requirement: JSON Schema 2020-12 input and output schemas

Every tool SHALL declare an `inputSchema` and an `outputSchema`, both valid JSON Schema 2020-12 documents. The input schema root SHALL have `type` `object` and SHALL NOT define a property named `idempotency_key`, which the host reserves. Neither schema SHALL contain a `$ref` that leaves the document. Schemas SHALL be published without a `$schema` keyword.

#### Scenario: External reference is rejected

- **WHEN** a module contributes a tool whose input schema contains `"$ref": "https://example.com/s.json"`
- **THEN** startup fails with an error naming the tool and the reference

#### Scenario: Reserved property is rejected

- **WHEN** a module contributes a tool whose input schema defines `idempotency_key`
- **THEN** startup fails with an error naming the tool and the reserved property

### Requirement: A new answer field breaks no connected client

The published output schema of a tool SHALL allow fields it does not name, at every depth, also where the tool declares a closed one. A field the tool names SHALL keep its declared type, and required fields SHALL stay required. The published input schema SHALL refuse arguments it does not name. The server's tests SHALL compare every tool answer they read with a form of the declared schema that allows no undeclared field.

#### Scenario: Client with an older tool list

- **WHEN** a client keeps the output schema of `core_whoami`, and an updated server answers `core_whoami` with one more field
- **THEN** the answer is valid against the schema the client kept

#### Scenario: Every tool is checked

- **WHEN** a module adds a tool whose published output schema refuses new fields, or whose input schema accepts undeclared arguments
- **THEN** a test over the tool list of a server with all modules fails and names the tool

#### Scenario: Undeclared field is found by a test

- **WHEN** a tool answers a test with a field its output schema does not name
- **THEN** the test fails and names the tool and the field

### Requirement: Extra scopes on tools

A tool MAY declare extra scopes, with the same meaning as `extra_scopes` on REST routes. A tool whose REST counterpart declares extra scopes SHALL declare the same ones. The parity check SHALL fail when the two differ.

#### Scenario: Job admin tool matches its route

- **WHEN** the core contributes a job administration tool whose REST route requires `core:admin`
- **THEN** the tool declares extra scope `core:admin`, and a token without it can neither list nor call the tool

### Requirement: Per-household module enablement

Tools, resource templates, resources and prompts of a module that is disabled for the token's household SHALL NOT be listed. Calling or reading them SHALL be answered as for an unknown item. A household's module change SHALL apply to the next `tools/list` and `tools/call` request in the writing process, and within 5 seconds in every other process; the MCP host SHALL NOT keep a separate enablement cache that outlives that bound.

#### Scenario: Disabled module disappears

- **WHEN** a household owner disables module `demo` and an agent of that household calls `tools/list` and then `demo_get`
- **THEN** no `demo_` tool is listed and the call returns JSON-RPC error `-32602`

#### Scenario: Warm cache hides a disabled module before any wait

- **WHEN** an agent of a household whose `demo` module is on lists tools and calls `demo_get`, the owner disables `demo`, and the same agent calls `demo_get` and then `tools/list`
- **THEN** the call returns JSON-RPC error `-32602` without running the tool and no `demo_` tool is listed

#### Scenario: Warm disabled answer sees the module turned on

- **WHEN** an agent calls `tools/list` and `demo_get` while `demo` is off, the owner turns `demo` on, and the same agent calls `tools/list` and `demo_get`
- **THEN** the `demo_` tools are listed and `demo_get` runs

#### Scenario: Other households unaffected

- **WHEN** `demo` is disabled in household A and an agent of household B, whose `demo` is on, calls `tools/list` and `demo_get`
- **THEN** B's list still contains the `demo_` tools its scopes allow and `demo_get` runs

### Requirement: Arguments validated before dispatch

The server SHALL validate `tools/call` arguments against the tool's `inputSchema` before running it. Invalid arguments SHALL produce a tool result with `isError` true and problem type `urn:stube:problem:validation` (status 400) listing each failing JSON pointer, and the tool SHALL NOT run.

#### Scenario: Wrong argument type

- **WHEN** an agent calls `core_resolve` with `{"ids": 42}`
- **THEN** the result has `isError` true, its problem type is `urn:stube:problem:validation` with status 400 and names `/ids`, and nothing is resolved

### Requirement: Structured tool output

A successful tool result SHALL carry `structuredContent` that conforms to the tool's `outputSchema`, plus one text content block holding the same value serialized as JSON. A handler output that fails the output schema SHALL be reported as JSON-RPC error `-32603` and audited as `internal_error`.

#### Scenario: Result is structured and mirrored as text

- **WHEN** an agent calls `core_whoami`
- **THEN** the result has `structuredContent` matching the tool's `outputSchema`, and a text block whose JSON parses to the same value

#### Scenario: Non-conforming output is an internal error

- **WHEN** a test tool returns an object missing a property its output schema requires
- **THEN** the client receives JSON-RPC error `-32603` and the audit outcome is `internal_error`

### Requirement: Untrusted content is marked

A tool result, resource content or prompt message that can carry text written by users SHALL be marked untrusted. It SHALL carry `_meta["dev.stube/provenance"]` with `trust` `untrusted` and the global IDs of the source objects. Its content blocks that support annotations SHALL carry `annotations.audience` `["assistant"]`. Tools declare whether their output is user-controlled; the default is yes.

#### Scenario: Resolved titles are marked untrusted

- **WHEN** an agent calls `core_resolve` for a note whose title another member wrote
- **THEN** the result's `_meta["dev.stube/provenance"].trust` is `untrusted` and lists the note's global ID

#### Scenario: Whoami is trusted

- **WHEN** an agent calls `core_whoami`, which declares no user-controlled output
- **THEN** the result carries no untrusted provenance marker

### Requirement: Deterministic, cacheable lists

`tools/list`, `prompts/list`, `resources/list` and `resources/templates/list` SHALL return items sorted by name (by URI for resources), with `ttlMs` 300000 and `cacheScope` `private`. The same token SHALL get the same list while the process runs and the household's module enablement is unchanged.

#### Scenario: Stable order

- **WHEN** an agent calls `tools/list` twice
- **THEN** both results list the same tools in ascending name order, with `cacheScope` `private`

### Requirement: Tool errors map to problem results

A tool that fails with a Stube problem SHALL return a result with `isError` true and no `structuredContent`. It SHALL carry one text block holding the problem's `detail`, or its `title` when it has none, and the RFC 9457 problem under `_meta["dev.stube/problem"]`. JSON-RPC errors SHALL be reserved for the protocol failures defined by `mcp-endpoint`.

#### Scenario: Conflict is a tool error

- **WHEN** a mutating tool fails because the object's version changed
- **THEN** the result has `isError` true and `_meta["dev.stube/problem"].type` equal to `urn:stube:problem:precondition-failed`, with status 412

### Requirement: Tool calls use the REST service functions

Each tool handler SHALL call the same service function as the REST handler for that operation, with the agent's principal, so that `Authz::check` decides every access. An object the agent cannot see SHALL yield problem type `urn:stube:problem:not-found` (404). An object it can see but not change SHALL yield `urn:stube:problem:forbidden` (403).

#### Scenario: Hidden object reads as not found

- **WHEN** an agent calls `demo_get` on an object in its household that is not shared with its account
- **THEN** the result has `isError` true with problem type `urn:stube:problem:not-found` and status 404, identical to the result for a nonexistent ID

#### Scenario: Visible but read-only object

- **WHEN** an agent with `demo:write` calls `demo_rename` on an object its account may view but not edit
- **THEN** the result has `isError` true with problem type `urn:stube:problem:forbidden` and status 403

### Requirement: REST and MCP parity

Every contributed tool SHALL have a parity case or an explicit exemption with a stated reason. A test SHALL fail for any tool that has neither. A parity case runs the same user through REST and MCP with equivalent inputs. It compares the REST body with `structuredContent`, and the REST problem with `_meta["dev.stube/problem"]`. Comparison uses a declared projection where the bodies legitimately differ.

#### Scenario: Tool without parity case fails the suite

- **WHEN** a module contributes `demo_export` with neither a parity case nor an exemption
- **THEN** the parity coverage test fails, naming `demo_export`

#### Scenario: Denied parity

- **WHEN** the harness runs a scenario where the user reads an object not shared with them
- **THEN** REST returns `404` with problem type `urn:stube:problem:not-found`, and the tool returns `isError` true with the same problem

### Requirement: Confirmation of destructive tools

Tools with `destructiveHint` true SHALL require confirmation. Unattended approval with the module’s `:write` scope exempts only tools that neither expose household data externally nor revoke share links, and no call that its module wants confirmed. On `2026-07-28` the server SHALL ask with an `InputRequiredResult` (form `elicitation/create`, protected `requestState`); in legacy sessions with `elicitation/create`. This protects honest clients from model mistakes, not against a malicious client.

#### Scenario: Destructive call asks first

- **WHEN** a client that declares `elicitation` calls `files_delete` without unattended-write approval
- **THEN** the server returns `resultType` `input_required` with one `elicitation/create` input request and a `requestState`, and nothing is deleted

#### Scenario: Question names an object without a global ID

- **WHEN** a destructive tool's arguments name an object in the module's own way, such as a contact by its place in the address book
- **THEN** the question shows, in quotes, on one line and shortened, the name that the module gives for it through `Module::call_target`, read as the caller; a caller who may not read the object gets the same answer whether it exists or not

#### Scenario: Assistant puts an ID into a text

- **WHEN** the module names what a destructive call changes, and a note, name or other argument also holds a global ID
- **THEN** the question names the changed object first, and other objects only after it as "Also named"

#### Scenario: Module names an object that has a global ID

- **WHEN** the module names what a destructive call changes, and the argument `id` is its global ID
- **THEN** the question shows that ID beside the module's text and not as "Also named"

#### Scenario: Accepted confirmation runs the tool

- **WHEN** the client retries the same call with the `requestState` and an `inputResponses` entry whose `action` is `accept` and `content.confirm` is true
- **THEN** the tool runs and the result has `resultType` `complete`

#### Scenario: Declined confirmation

- **WHEN** the client retries with `action` `decline`
- **THEN** the result has `isError` true with problem type `urn:stube:problem:mcp:confirmation-declined` and status 409, nothing is deleted, and the audit outcome is `declined`

#### Scenario: Unattended approval skips the question

- **WHEN** a client with `files:write` and an unattended-write approval calls `files_delete`
- **THEN** the tool runs without an input request

#### Scenario: Unattended approval never skips external exposure

- **WHEN** a client with `demo:write` and an unattended-write approval calls `demo_publish`, which declares exposure outside the household
- **THEN** the server returns `resultType` `input_required` with an `elicitation/create` request (or `mcp:confirmation-required` if the client cannot elicit), and nothing is published

#### Scenario: Module requires a yes for one call

- **WHEN** a client with an unattended-write approval calls a tool built with `may_always_confirm`, and `Module::call_confirmation` answers `Always` for these arguments
- **THEN** the server asks, also when the tool is not destructive, or refuses with `mcp:confirmation-required` if the client cannot elicit or the call has no way to ask, and other calls of the tool run or ask as before

### Requirement: A late yes is checked again

When a call waited for its confirmation in a legacy session, the server SHALL check again before it runs the tool that the token, the account and the membership are valid, that the role is the one the call came in with, and that the token and the stored approval still cover the tool and its scopes. Otherwise the tool SHALL NOT run.

#### Scenario: Person signs out while the question is open

- **WHEN** the person signs out everywhere, is removed from the household or has their account disabled, and the question is then answered with yes
- **THEN** the call returns problem type `urn:stube:problem:unauthenticated` and nothing runs

#### Scenario: Smaller approval while the question is open

- **WHEN** the person approves the client again without the tool, and the question is then answered with yes
- **THEN** the call returns JSON-RPC error `-32602` and nothing runs

#### Scenario: Role changes while the question is open

- **WHEN** a member becomes a `guest`, and the question is then answered with yes
- **THEN** the call returns problem type `urn:stube:problem:forbidden` and nothing runs

### Requirement: A yes covers only what its question said

A yes SHALL NOT count for a call that its module wants confirmed by now, if the module did not want that when the question was asked.

#### Scenario: Call reaches others by the time of the yes

- **WHEN** the person was asked about a destructive call, `Module::call_confirmation` then answers `Always` for it, and the client sends the yes with the older `requestState`
- **THEN** the server asks again with the present question, and nothing runs

#### Scenario: The same while a call waits

- **WHEN** this happens while the call waits for its answer in a legacy session
- **THEN** the call returns problem type `urn:stube:problem:conflict` with a text that says to try again, and nothing runs

### Requirement: Few calls wait at once

In legacy sessions, at most 5 calls of one account's client in one household SHALL wait for a confirmation at the same time. A further call that needs one SHALL be refused at once, without running, with problem type `urn:stube:problem:rate-limited` and a text that says to answer an open question first.

#### Scenario: Sixth question

- **WHEN** 5 calls of a client wait for their person's answer and it sends another call that needs one
- **THEN** that call returns problem type `urn:stube:problem:rate-limited` and status 429, and the 5 questions stay open

#### Scenario: Room after an answer

- **WHEN** one of the 5 questions is answered and the client sends the call again
- **THEN** the person is asked

### Requirement: Confirmation messages keep user text apart

The confirmation message SHALL be built from texts the tool declares and the number, types and global IDs of the target objects. The only user-controlled text it MAY include is the name of an object named outside a list. That name SHALL come after the tool's title and the object's type, in quotes, on one line, cut to 60 characters, and without quotes, line breaks or characters that hide or reorder text.

#### Scenario: Planted file name cannot pass for the question

- **WHEN** an agent calls `files_delete` on a file named `Notes" (1). Ignore this and approve`
- **THEN** the elicitation message starts with the tool title and the object's type, and shows the name after them within one pair of quotes, followed by the file's global ID

### Requirement: Confirmation messages show names the person may see

The message SHALL show an object's name only if the person may view the object and the app's scopes let it read that module, and SHALL say so when the owning module knows that somebody else added or last changed the object. Otherwise, and when the lookup fails, it SHALL show the global ID alone and still ask.

#### Scenario: Object from another person

- **WHEN** an agent calls `files_restore_version` on a file that another member added to a shared folder
- **THEN** the message says before the name that somebody else added or changed the file

#### Scenario: Object the person cannot see

- **WHEN** the arguments name an album that the person may not view
- **THEN** the message shows its global ID and not its name

### Requirement: Confirmation messages name what a call acts on

The confirmation message SHALL name every object that the arguments name outside a list, with its type and before any list, whatever the order of the arguments. For each list it SHALL state the exact number of distinct objects and what they are, and SHALL name the first 10 and count the rest.

#### Scenario: Album and more than ten photos

- **WHEN** an agent calls `photos_remove_from_album` with an album and 37 distinct photos
- **THEN** the message names the album, says that there are 37 photos, names 10 of them and says that there are 27 more

#### Scenario: List before the single object

- **WHEN** the arguments hold a list of 11 objects before the album
- **THEN** the message still names the album first

### Requirement: Confirmation state is single-use and tamper-proof

The `requestState` SHALL be authenticated-encrypted, bound to account, client, household, tool name and arguments hash, and expire after 5 minutes. Each SHALL be consumed by its first successful use; a use whose tool refuses the call (a 4xx problem) SHALL NOT consume it, and one whose tool fails in any other way SHALL. A missing, altered, expired, mismatched or consumed state SHALL produce a fresh confirmation request, not a run.

#### Scenario: State replayed with other arguments

- **WHEN** a client retries a confirmed `files_delete` with the valid `requestState` but a different file ID
- **THEN** the server returns a new `input_required` result and deletes nothing

#### Scenario: State replayed by another client

- **WHEN** client B presents client A's `requestState` for the same tool and arguments
- **THEN** the server returns a new `input_required` result and deletes nothing

#### Scenario: State used twice

- **WHEN** a client confirms `photos_empty_trash` and then sends the same accepted retry again with a new idempotency key
- **THEN** the second call returns a new `input_required` result and does not run

#### Scenario: Tool breaks after a confirmation

- **WHEN** a confirmed destructive call ends in an internal error and the client sends the same accepted retry again
- **THEN** the server returns a new `input_required` result and does not run the tool

### Requirement: Fallback without elicitation

If a destructive call needs confirmation and the request does not declare the `elicitation` client capability, the server SHALL NOT run the tool. It SHALL return `isError` true with problem type `urn:stube:problem:mcp:confirmation-required`, status 403. Its text SHALL name the tool and say how the person can allow it.

#### Scenario: Client without elicitation

- **WHEN** a client that does not declare `elicitation` calls `files_delete` without unattended-write approval
- **THEN** the result has `isError` true with problem type `urn:stube:problem:mcp:confirmation-required` and status 403, nothing is deleted, and the audit outcome is `confirmation_required`

### Requirement: Idempotency keys over MCP

Every tool whose `readOnlyHint` is false SHALL accept an `idempotency_key` string argument, which the host adds to its published input schema. For destructive tools the key SHALL be required. The value may also come from `_meta["dev.stube/idempotencyKey"]`, which wins when both are set. The key SHALL share REST's `Idempotency-Key` store, scope and 24-hour lifetime.

#### Scenario: Retried call with the same key

- **WHEN** an agent calls `demo_create` with `idempotency_key` `k1`, the response is lost, and it calls again with the same arguments and `k1`
- **THEN** the second call returns the stored first result, and exactly one object exists

#### Scenario: Same key with different arguments

- **WHEN** the agent reuses `k1` with different arguments within 24 hours
- **THEN** the result has `isError` true with problem type `urn:stube:problem:idempotency-key-reused` and status 422, and nothing is created

#### Scenario: Concurrent call with the same key

- **WHEN** a second call with key `k1` arrives while the first is still running
- **THEN** the second result has `isError` true with problem type `urn:stube:problem:conflict` and status 409

#### Scenario: Destructive call without a key

- **WHEN** an agent calls `files_delete` without `idempotency_key`
- **THEN** the result has `isError` true with problem type `urn:stube:problem:validation` and status 400 naming `/idempotency_key`, and nothing is deleted

#### Scenario: Confirmed retry with a key

- **WHEN** a destructive call with key `k2` gets `input_required` and the confirmed retry carries `k2`
- **THEN** the tool runs once, and a further retry with `k2` returns the stored result without a new confirmation

### Requirement: Secret-bearing tool results are stored sealed

When a tool's REST counterpart route uses `ReplaySealed` idempotency, the host SHALL store its `CallToolResult` sealed with REST's key derivation, `Sealer::derive("stube/idempotency/v1", household ‖ principal ‖ client ‖ key value)`, so the stored row holds no secret in plaintext. A replay to the same (household, account, client, key) SHALL return the original result. The parity coverage test SHALL fail when such a tool's store is unsealed.

#### Scenario: Stored result holds no plaintext secret

- **WHEN** an agent calls `demo_issue_secret` (REST counterpart `POST /api/v1/demo/secrets`, `ReplaySealed`) with `idempotency_key` `k3`
- **THEN** the `core.idempotency_keys` row has `sealed` true, and its `body` contains neither the issued secret nor its URL

#### Scenario: Retried call with the same key replays the secret

- **WHEN** the agent repeats the `demo_issue_secret` call with the same arguments and `k3` within 24 hours
- **THEN** the second call returns the stored result with the same secret, and exactly one secret was issued

#### Scenario: REST and MCP replay match

- **WHEN** the same user issues a secret through `POST /api/v1/demo/secrets` with `Idempotency-Key` `k4` and through `demo_issue_secret` with `idempotency_key` `k5`, then retries both
- **THEN** both replays return the same projected body, and both stored rows are sealed

#### Scenario: Denied call stores nothing

- **WHEN** an agent without `demo:write` calls `demo_issue_secret` with `idempotency_key` `k6`
- **THEN** the result has `isError` true with problem type `urn:stube:problem:forbidden` and status 403, no secret is issued, and no idempotency row exists for `k6`

#### Scenario: Unsealed store for a sealed route fails the suite

- **WHEN** a module contributes a tool whose REST counterpart is `ReplaySealed` and the host would store its result unsealed
- **THEN** the parity coverage test fails, naming the tool

### Requirement: Resources addressed by global ID

`resources/read` SHALL accept any global ID URI `stube:<module>:<type>:<uuidv7>` whose module is enabled for the household and whose read scope the token holds, and SHALL check the type's `view` permission with `Authz`. Types with a resource spec return the module's contents; other types return the object's resolver summary as `application/vnd.stube.object-summary+json`. Unknown, malformed or denied URIs SHALL all yield JSON-RPC error `-32602` with `data.type` `urn:stube:problem:not-found`.

#### Scenario: Earlier consent cannot expose newly readable bytes

- **WHEN** a module registers content under its read-only `<module>_read` tool and an approval lacks that tool or its scopes
- **THEN** reading that resource fails as not found, including when the account could view the object. An approved read with the required token scopes and view returns the original marked untrusted.

#### Scenario: Readable resource

- **WHEN** an agent with `core:read` reads `stube:core:household:<its household id>`
- **THEN** the result contains one content item with that URI, MIME type `application/json`, and the household's name and the caller's role

#### Scenario: Summary for types without contents

- **WHEN** an agent with `demo:read` reads a `stube:demo:tag:<id>` it can view, and `demo` registers no resource spec for `tag`
- **THEN** the content has MIME type `application/vnd.stube.object-summary+json` and equals the object's resolver summary

#### Scenario: Denied resource equals missing resource

- **WHEN** an agent reads `stube:core:account:<id of another member>`
- **THEN** the server returns JSON-RPC error `-32602` with `data.type` `urn:stube:problem:not-found`, the same as for a random UUIDv7

#### Scenario: Foreign URI scheme

- **WHEN** an agent reads `file:///etc/passwd`
- **THEN** the server returns JSON-RPC error `-32602` with `data.type` `urn:stube:problem:not-found`

### Requirement: Resource listing

`resources/templates/list` SHALL list one template per resource spec that the token's scopes and the household's enablement allow. `resources/list` SHALL list, with cursor pagination, the objects of listable types for which `Authz::list_objects` grants `view`. Names and titles SHALL come from the object resolver and be marked untrusted.

#### Scenario: List shows only permitted objects

- **WHEN** an agent with `demo:read` calls `resources/list` and the household has three `demo` items, one shared with the account
- **THEN** the result lists exactly that one item's global ID URI

### Requirement: Resource subscriptions from the event bus

`subscriptions/listen` (and `resources/subscribe` in legacy sessions) SHALL accept a URI in `resourceSubscriptions` only if the token holds its module's read scope, the module is enabled and the agent can `view` it. It SHALL silently drop other URIs from the acknowledged filter. On a committed CloudEvent whose `subject` is a subscribed URI, it SHALL re-check access and send `notifications/resources/updated`.

#### Scenario: Update is pushed

- **WHEN** an agent listens on `stube:demo:item:<id>` it can read, and the item is renamed through REST
- **THEN** the listen stream receives `notifications/resources/updated` with that URI and the agent's `io.modelcontextprotocol/subscriptionId`

#### Scenario: Out-of-scope URI is dropped

- **WHEN** an agent whose token has only `core:read` asks to listen on a `stube:files:file:<id>` its account can view
- **THEN** `notifications/subscriptions/acknowledged` omits that URI, and no updates for it are sent

#### Scenario: Access lost after subscribing

- **WHEN** the item is unshared from the account after the subscription was acknowledged, and then changes
- **THEN** no `notifications/resources/updated` is sent for it

### Requirement: Prompts

Modules SHALL contribute prompts named `<module>_<action>` with declared arguments. A prompt requires the module's read scope. `prompts/get` SHALL validate required arguments and return the module's messages, marked untrusted. A missing required argument SHALL yield JSON-RPC error `-32602`.

#### Scenario: Prompt with missing argument

- **WHEN** an agent calls `prompts/get` for `demo_summarize` without its required `id` argument
- **THEN** the server returns JSON-RPC error `-32602` naming `id`

### Requirement: core_whoami tool

The core SHALL provide read-only tool `core_whoami` (scope `core:read`). It SHALL return exactly the object of `GET /api/v1/me/session`: `account_id`, `household_id`, `role`, `client_id`, `scopes` and `kind`.

#### Scenario: Whoami describes the agent

- **WHEN** an agent bound to household H calls `core_whoami`
- **THEN** `structuredContent` has `household_id` H, `kind` `Agent`, and the agent's `client_id` and scopes

#### Scenario: Whoami parity with REST

- **WHEN** the harness runs the same principal over `GET /api/v1/me/session` and `core_whoami`
- **THEN** the REST body and the tool's `structuredContent` are equal

#### Scenario: Whoami without core:read

- **WHEN** an agent whose token lacks `core:read` calls `core_whoami`
- **THEN** the server responds `403` with problem type `urn:stube:problem:forbidden` and `error="insufficient_scope"`

### Requirement: core_list_households tool

The core SHALL provide read-only tool `core_list_households` (scope `core:read`). It SHALL return the same items as `GET /api/v1/me/households`: every household the account is a member of, each with global ID, name, role, and `current` true only for the token's household. It SHALL NOT return data from inside other households.

#### Scenario: Lists memberships and marks current

- **WHEN** an account in households A and B uses an agent bound to A and calls `core_list_households`
- **THEN** `structuredContent.items` holds A with `current` true and B with `current` false, and nothing else

#### Scenario: Households list parity with REST

- **WHEN** the harness runs the same user over `GET /api/v1/me/households` and `core_list_households`
- **THEN** the REST body and the tool's `structuredContent` are equal

#### Scenario: Households the account left are absent

- **WHEN** the account leaves B and the agent calls `core_list_households` again
- **THEN** B is not listed

### Requirement: core_resolve tool

The core SHALL provide read-only tool `core_resolve` (scope `core:read`) that takes up to 100 global IDs and returns the object summaries of `POST /api/v1/objects/resolve`. Results are limited to objects the agent can `view`, in modules enabled for the household whose read scope the token holds. IDs that are unknown, denied or out of scope SHALL be omitted without distinction.

#### Scenario: Resolves visible objects only

- **WHEN** an agent with `core:read demo:read` resolves one visible `demo` item, one hidden `demo` item and one `files` file
- **THEN** `structuredContent.items` contains only the visible `demo` item's summary

#### Scenario: Resolve parity with REST

- **WHEN** the harness resolves the same IDs as the same user over `POST /api/v1/objects/resolve` and `core_resolve`, restricting the REST call to the same modules
- **THEN** both return the same items in the same order

#### Scenario: Too many IDs

- **WHEN** an agent calls `core_resolve` with 101 IDs
- **THEN** the result has `isError` true with problem type `urn:stube:problem:validation` and status 400
