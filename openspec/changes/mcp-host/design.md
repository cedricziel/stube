# Design: mcp-host

## Context

Today the server is an axum app (`stube::app`) with `/healthz` and `/.well-known/stube`, and a `Registry` of `Module`s whose only method is `manifest()`. This change is sixth in the implementation order. It uses what the five earlier changes provide:

- **core-foundation:** `ModuleCtx`, the typed `Contributions` registry (R25), the `core` pseudo-module (R26), `Principal`, `TokenVerifier`, `TxScope` with `HouseholdTx`/`InstanceTx`, the RLS helpers (R22), `Sealer` (R27), `core.households`, per-household module enablement (`core.household_modules`, R51), and the `ObjectResolver` contract with `POST /api/v1/objects/resolve` (R52).
- **api-gateway:** the route table, the per-IP rate limiter, the household-binding layer, and the `Idempotency` trait in `stube-sdk` (R29).
- **identity:** Agent JWTs (`sub`, `hh`, `kind`, `client_id`, `scope`, `aud`, `sid`), DCR and CIMD, `core.accounts`, `core.memberships`, `GET /api/v1/me/session` and `GET /api/v1/me/households` (R39), and a consent step that calls `ConsentExtension` (R38).
- **authorization:** `Authz` and the `core/household` permissions (`view_audit`, `manage`).
- **jobs-and-events:** `Events`.

search-and-activity and blob-storage come later and register their own core tools (`core_search`, `core_activity`, `core_storage_usage`) through this change's contract.

This change targets **MCP revision 2026-07-28** (current as of 2026-12-05). That revision is stateless: per-request `_meta`, `server/discover`, `subscriptions/listen`, and multi round-trip requests, with no sessions, GET stream or resumability. It also serves **2025-11-25** clients. The pinned SDK is **rmcp 3.12.1**, which implements both eras.

## Goals / Non-Goals

**Goals:**

- Both MCP eras on one endpoint, with identical tools, auth, audit and authorization.
- A contribution contract that future modules (calendar, contacts, notes, music) and WASM guests can implement without changing it.
- No path from MCP to data except the same service functions REST uses.

**Non-Goals:**

- Multi-instance deployment. Rate limits, legacy sessions and replay buffers live in process memory.
- Protection against a malicious MCP client that forges confirmations. Confirmation guards against model mistakes in honest clients (D5).

## Decisions

### D1. rmcp integration

`stube-mcp` depends on `rmcp = { version = "~3.12", default-features = false, features = ["server", "elicitation", "transport-streamable-http-server"] }`.

- `StubeMcp` implements `ServerHandler`:
  - The tool, resource and prompt methods: `list_tools`, `call_tool`, `list_resources`, `list_resource_templates`, `read_resource`, `list_prompts`, `get_prompt`.
  - Subscriptions: `accepted_subscription_filter` and `listen`, plus the deprecated `subscribe` and `unsubscribe` for legacy sessions.
  - `supported_protocol_versions() = [2026-07-28, 2025-11-25]`. rmcp's `initialize` negotiation answers an older requested version with 2025-11-25.
- The service is `StreamableHttpService::new(factory, Arc::new(LocalSessionManager::default()), config)`, mounted with `nest_service("/mcp", …)` behind the D2 layers. Config:
  - `with_legacy_session_mode(true)`, `with_json_response(true)` and `with_sse_keep_alive(Some(15s))`.
  - `with_max_request_body_bytes`, plus `with_allowed_hosts` and `with_allowed_origins` as a second line of defense behind D2's guard.
  - `with_stateless_protocol_metadata_required(false)`, so legacy clients are not rejected.
  - `cancellation_token` set to the server shutdown token.
  - No `session_store`: legacy sessions are memory-only (D9).
- The `Principal` and the request's `ClientCaps` reach handlers through `http::request::Parts.extensions`, which rmcp exposes in `RequestContext.extensions`.
- Cancellation: `RequestContext.ct` fires when the stream closes, or on legacy `notifications/cancelled`. The host runs `tokio::select!` over the handler future and `ct.cancelled()`. Dropping the future drops the open `HouseholdTx`, which rolls it back.
- Progress: `ToolCallCtx::progress` calls `peer.notify_progress` only when the request carried a `progressToken`. Values that do not increase are dropped.

_Alternative rejected:_ writing the transport by hand. Era detection, `Mcp-Name` decoding, header/body validation and SSE framing already exist in rmcp and are tested against the spec.

### D2. Request pipeline (outermost first)

1. **Origin/Host guard:** 403 `forbidden`.
2. **Per-IP limiter:** the gateway's `[server.rate_limit]` bucket (IPv6 keyed per /64). Returns 429.
3. **Bearer auth from headers only:**
   - `TokenVerifier::verify`, then require `aud ∋ <public_url>/mcp` and `kind = Agent`.
   - Then the gateway's household binding (household active, membership row exists).
   - Then the approval lookup in `core.mcp_approvals` through `HouseholdTx`, cached for 30 s keyed by (household, account, client). Storing an approval drops its entry in the same process once the grant's transaction ended (`ConsentExtension::after_grant`), so an app that lists its tools right after consent sees the new ones; a lookup that began before the drop is not kept. The 30 s are the limit for other processes. Tokens carry no approval claim, so this lookup is the only source. The cache serves only this request path; stream re-validation (D9) bypasses it.
   - Any failure returns a 401 challenge. No body byte has been read yet.
4. **Per-client and per-account limiters:** `governor` keyed on (household, client) and on account. Returns 429.
5. **Body limit and peek:** buffer at most `mcp.max_request_bytes` (413). Parse `method`, `params.name` or `params.uri`, and `params._meta` into `RpcPeek`, then rebuild the body.
6. **Legacy session binding:** an unknown session, or one bound to another principal, returns 404.
7. **Catalog gate:**
   - Module disabled for the household, or tool missing from the approval's snapshot: the item is treated as unknown (`-32602`).
   - Required scopes missing: 403 with `insufficient_scope`.
8. **rmcp service.**

Steps 4 and 7 report throttled and scope-denied calls to the audit aggregator (D4); they do not write a row per call. HTTP-level rejections use RFC 9457 bodies. Protocol rejections that MCP defines (`-32020`, `-32022`, `-32601` with 404) keep JSON-RPC bodies, because modern clients inspect them to detect the server's era.

### D3. Contribution contract in `stube-sdk`

**Registration.** Contributions are typed entries in core-foundation's `Contributions` registry: `ctx.contributions().add(ToolSpec::builder(…)…build())`. Every type is `#[non_exhaustive]` with a builder (R49). Dispatch goes through `Module` methods with default bodies. The core contributes through the `CoreModule` pseudo-module (module ID `core`).

```rust
// stube-sdk/src/mcp.rs — all #[non_exhaustive], constructed via builders
pub struct ToolAnnotations { pub read_only: bool, pub destructive: bool, pub idempotent: bool, pub open_world: bool }
pub enum Exposure { Internal, DeletesData, ExposesOutsideHousehold }
pub enum OutputTrust { Trusted, UserControlled }           // default UserControlled
pub struct ToolSpec {
    pub action: String,                     // name = "<module>_<action>"
    pub title: String, pub description: String,
    pub input_schema: serde_json::Value,    // JSON Schema 2020-12, root type object
    pub output_schema: serde_json::Value,
    pub annotations: ToolAnnotations,
    pub extra_scopes: Vec<Scope>,           // same meaning as RouteMeta.extra_scopes
    pub exposure: Exposure,                 // != Internal requires annotations.destructive
    pub output_trust: OutputTrust,
    pub rest_counterpart: Option<RouteRef>, // (method, path) for the parity check; None needs ParityExemption
}
pub struct ResourceSpec { pub type_name: String, pub mime_type: String, pub listable: bool }
pub struct PromptArgument { pub name: String, pub description: String, pub required: bool }
pub struct PromptSpec { pub action: String, pub title: String, pub description: String, pub arguments: Vec<PromptArgument> }
pub struct ParityExemption { pub tool: String, pub reason: String }

pub trait ToolCallCtx: Send + Sync {
    fn principal(&self) -> &Principal;
    fn scope(&self) -> &TxScope;                     // host-minted; services call ctx.begin(scope)
    fn progress(&self, done: f64, total: Option<f64>, message: Option<&str>);
    fn is_cancelled(&self) -> bool;
}

// added to `Module`; defaults return Problem not-found
fn call_tool<'a>(&'a self, ctx: &'a dyn ToolCallCtx, action: &'a str, args: serde_json::Value)
    -> BoxFuture<'a, Result<serde_json::Value, Problem>>;
fn read_resource<'a>(&'a self, ctx: &'a dyn ToolCallCtx, id: GlobalId)
    -> BoxFuture<'a, Result<ResourceContents, Problem>>;
fn get_prompt<'a>(&'a self, ctx: &'a dyn ToolCallCtx, action: &'a str, args: BTreeMap<String, String>)
    -> BoxFuture<'a, Result<Vec<PromptMessage>, Problem>>;
```

**Validation.** `stube-mcp` registers a `Contributions` validation hook for these types. The hook checks:

- The action regex, the full name (≤ 64 characters), the reserved `core_` prefix and duplicates.
- Annotation consistency (read-only and destructive together are rejected; any `exposure` other than `Internal` requires `destructive`).
- JSON Schema 2020-12 meta-validation, no external `$ref`, an object root, and the reserved `idempotency_key` property.

The hook collects all errors, and startup aborts if any were found. Because the module ID is the prefix and module IDs contain no `_`, tool names cannot collide across modules. Required scopes are derived: `<module>:read` for read-only tools, resources and prompts; `<module>:write` for all other tools; plus `extra_scopes`.

**`ConsentExtension`.** Lives in `stube-sdk`. identity calls it (R38); `stube-mcp` implements it for `/mcp`.

```rust
pub trait ConsentExtension: Send + Sync {
    fn applies_to(&self, resource: &str) -> bool;
    fn needs_consent<'a>(&'a self, account: AccountId, client: &'a ClientId, household: HouseholdId)
        -> BoxFuture<'a, Result<bool, Problem>>;   // R63
    fn sections(&self, req: &ConsentRequest<'_>) -> Vec<ConsentSection>;   // title, items {label, detail, destructive}, choices
    fn on_granted<'a>(&'a self, tx: &'a mut HouseholdTx, req: &'a ConsentRequest<'a>,
                      choices: &'a BTreeMap<String, bool>) -> BoxFuture<'a, Result<(), Problem>>;
    fn after_grant(&self, req: &ConsentRequest<'_>) {}   // once the grant's transaction ended
}
```

`needs_consent` returns true when there is no active approval, or when the approval's `tool_snapshot` differs from the tools that the approval's scopes now expose. Scopes beyond the approval's are covered by identity's normal grant check, which already prompts. **Requirement for identity:** when the resource is `/mcp` and `needs_consent` is true, never skip consent. Render `sections`, and call `on_granted` in the grant's transaction. That task group carries `Requires: mcp-host group 1`.

**WIT mirror** (package `stube:core@1.x`, same version as `MODULE_CONTRACT_VERSION`):

```wit
interface mcp-types {
  record tool-annotations { read-only: bool, destructive: bool, idempotent: bool, open-world: bool }
  enum exposure { internal, deletes-data, exposes-outside-household }
  enum output-trust { trusted, user-controlled }
  record tool-spec { action: string, title: string, description: string, input-schema: string,
                     output-schema: string, annotations: tool-annotations, extra-scopes: list<string>,
                     exposure: exposure, output-trust: output-trust, rest-counterpart: option<tuple<string, string>> }
  record resource-spec { type-name: string, mime-type: string, listable: bool }
  record prompt-argument { name: string, description: string, required: bool }
  record prompt-spec { action: string, title: string, description: string, arguments: list<prompt-argument> }
  record resource-contents { uri: string, mime-type: string, text: option<string>, blob: option<list<u8>> }
  record prompt-message { role: string, text: string }
}
interface call-context {
  resource call-ctx {
    progress: func(done: f64, total: option<f64>, message: option<string>);
    is-cancelled: func() -> bool;
  }
}
interface mcp-handler {   // exported by the guest; contributions are added via the generic contributions import
  use call-context.{call-ctx};
  use mcp-types.{resource-contents, prompt-message};
  use types.{problem};
  call-tool: func(ctx: borrow<call-ctx>, action: string, arguments: string) -> result<string, problem>;
  read-resource: func(ctx: borrow<call-ctx>, global-id: string) -> result<resource-contents, problem>;
  get-prompt: func(ctx: borrow<call-ctx>, action: string, arguments: list<tuple<string, string>>)
      -> result<list<prompt-message>, problem>;
}
```

_Alternative rejected:_ passing handler closures to `add_tool`. Closures cannot be expressed in WIT.

**Output schemas clients see.** A client may keep the tool list for longer than its 5 minutes and check answers against it, so one added answer field made a connected assistant refuse `core_whoami` (#2612). `published::output` therefore drops `additionalProperties: false` and `unevaluatedProperties: false` from every output schema before `tools/list` sends it, and turns `oneOf` into `anyOf`, because two opened branches can both accept one answer. The host still checks each answer against the schema as the tool declared it. Many tools declare theirs open, so the test harness closes the schema itself and compares every answer it reads (`tests/parity/answers.rs`).

The server does not declare `tools.listChanged`. Its tool list changes with a restart, which ends every session and stream that could carry the notification, or when a household switches a module on or off, which a client sees after the 5 minutes. A client that keeps the list for longer learns of a new tool when it reads the list again; open answers mean that nothing breaks until then. Removing a field, or giving one a new type or a new fixed value, still breaks such a client.

### D4. Storage (schema `core`, forward-only migrations, R23)

| Table                    | Purpose                                                                      |
| ------------------------ | ---------------------------------------------------------------------------- |
| `core.mcp_approvals`     | Per (household, account, client): scopes, `unattended_writes`, tool snapshot |
| `core.mcp_audit`         | Tool call audit, aggregated for throttled and scope-denied calls             |
| `core.mcp_confirmations` | Consumed confirmation nonces (single use)                                    |

All three ship in `0001_mcp_approvals` (group 4).

```sql
CREATE TABLE core.mcp_approvals (
  id                uuid        PRIMARY KEY,               -- UUIDv7; API id stube:core:mcp-approval:<id>
  household_id      uuid        NOT NULL REFERENCES core.households(id),
  account_id        uuid        NOT NULL REFERENCES core.accounts(id),
  client_id         text        NOT NULL,
  scopes            text[]      NOT NULL,
  tool_snapshot     text[]      NOT NULL,                  -- tool names shown at consent
  unattended_writes boolean     NOT NULL DEFAULT false,
  approved_at       timestamptz NOT NULL DEFAULT now(),
  revoked_at        timestamptz
);
CREATE UNIQUE INDEX mcp_approvals_active ON core.mcp_approvals (household_id, account_id, client_id)
  WHERE revoked_at IS NULL;

CREATE TABLE core.mcp_audit (
  id               uuid        PRIMARY KEY,                -- UUIDv7
  household_id     uuid        NOT NULL REFERENCES core.households(id),
  account_id       uuid        NOT NULL,                   -- no FK: audit outlives accounts
  client_id        text        NOT NULL,
  tool             text        NOT NULL,
  arguments_hmac   bytea       CHECK (arguments_hmac IS NULL OR octet_length(arguments_hmac) = 32),
  outcome          text        NOT NULL CHECK (outcome IN ('ok','tool_error','denied_scope','rate_limited',
                     'input_required','confirmation_required','declined','cancelled','internal_error')),
  problem_type     text,
  protocol_version text        NOT NULL,
  duration_ms      integer     NOT NULL CHECK (duration_ms >= 0),
  count            integer     NOT NULL DEFAULT 1 CHECK (count >= 1),
  created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX mcp_audit_by_household ON core.mcp_audit (household_id, id DESC);
CREATE INDEX mcp_audit_by_account   ON core.mcp_audit (household_id, account_id, id DESC);

CREATE TABLE core.mcp_confirmations (
  nonce        uuid        PRIMARY KEY,
  household_id uuid        NOT NULL REFERENCES core.households(id),
  expires_at   timestamptz NOT NULL
);

SELECT core.enable_tenant_isolation('core.mcp_approvals');
SELECT core.enable_tenant_isolation('core.mcp_audit');
SELECT core.enable_tenant_isolation('core.mcp_confirmations');
SELECT core.enable_instance_scope('core.mcp_audit', ARRAY['DELETE']);          -- retention, purge
SELECT core.enable_instance_scope('core.mcp_confirmations', ARRAY['DELETE']);  -- expiry sweep
SELECT core.enable_instance_scope('core.mcp_approvals', ARRAY['DELETE']);      -- household purge
```

- **Audit writes:** each `tools/call` whose tool the pipeline resolves gets its own row, written in a separate `HouseholdTx` after the call, so rolled-back and cancelled calls are still recorded. That includes calls whose arguments fail validation (outcome `tool_error`). An unknown, disabled or unapproved tool is not audited (D7). The write is spawned and awaited: the request waits for it, but it completes even if the request is dropped, and its failure is logged without reaching the caller. The account and client are resolved before the tool runs, and a call without them fails with `-32603` instead of running unaudited; the bearer layer likewise rejects a token without a non-empty client ID (401 `invalid_token`). `protocol_version` is the `MCP-Protocol-Version` header, else the version negotiated for the session or named in `_meta`, else the newest this host implements. Throttled and scope-denied calls feed an in-memory aggregator keyed by (household, account, client, tool, outcome). A key's window opens at its first call and closes a minute later; a flusher checks every 10 s and writes one row per closed key with `count`, a NULL `arguments_hmac` and `duration_ms` 0 (`protocol_version` is the first call's). The aggregator holds at most 10 000 keys and folds overflow into tool `*`, which adds at most one key per (household, account, client, outcome). The tool name is the request's own when the global catalog has it, else `*`, so a client cannot mint keys with invented names. The household's enablement is not consulted, so the key space stays bounded without reading the enablement cache or the database on the rejection path; a tool of a disabled module is counted under its own name. Counts still open at shutdown are lost. Only tool calls that reach the per-tool limiter are counted: the per-client request limiter in the auth layer runs before the body is read and cannot tell a tool call from any other request.
- **Argument hash:** `arguments_hmac` is HMAC-SHA-256 over the RFC 8785 (JCS) form of the arguments without `idempotency_key`. The key is `Sealer::derive("mcp/audit-hmac/v1", &[])` (R59), derived once at startup. `DerivedKey::mac` returns a four-byte big-endian key version followed by the 32-byte HMAC; the column holds the HMAC alone, so the version prefix is dropped. The hash is for equality only and is not re-verified across a master key rotation.
- **Cleanup:** an hourly `InstanceTx` task prunes audit rows older than `audit_retention_days` and confirmation nonces that expired over an hour ago (a used answer must stay known while a server with a slower clock still accepts it). A delete by age also reads the rows, so `0002_mcp_confirmation_sweep` adds instance `SELECT` on `core.mcp_confirmations`; the audit pruning needs the same on its table when it is built. A `dev.stube.core.household.deleted` subscriber purges all three tables in `InstanceTx` (R40).

### D5. Confirmation of destructive tools

Order of checks: does the module require a yes for this call (`Module::call_confirmation`, module contract 1.41, asked only for a tool built with `may_always_confirm`; if so, always confirm, and unattended writes never apply; see `calendar-reminders` decision 8) → is the tool destructive (its `destructiveHint` or its `exposure` `DeletesData`; when the two disagree, it asks) → is its `exposure` `ExposesOutsideHousehold` (if so, always confirm; unattended writes never apply) → is there an unattended-write approval with `<module>:write` (if so, run) → which era is the request in. Exposing data outside the household cannot be undone, and a planted instruction is the attack it enables (review finding 6), so no standing approval covers it. The approval is read from the table here, not from the 30 s cache of D2, so a person who approves again with the choice changed sees it on the next call. It counts as a whole: a tool it no longer lists is unknown, and its choice does not count for a caller who is a guest now. The role is the live one that token verification reads on every request. Destructive calls are rare enough for the extra read.

- **2026-07-28 with `elicitation`:** return `CallToolResponse::InputRequired`. It holds one form-mode `elicitation/create` with schema `{confirm: boolean}`. The message is built from a fixed template: `"<tool title>: <type> "<name>" (<global ID>)"`, then `"<what> (<n>): <first 10 global IDs>, and <n - 10> more"` on a line of its own: first every object named outside a list, each on its line, then each list with its exact number of distinct objects. `<what>` is the `title` of the argument in the tool's input schema (`photos` for `photos_remove_from_album`), else the type. A name can be written to talk the person into agreeing, so it comes after Stube's own words, in quotes, cut to 60 characters and without quotes, line breaks and hidden or reordering characters. When the module knows that somebody else added or last changed the object (`ObjectSummary::by_others`), `(added or changed by someone else)` stands before the name. Names come from the object resolvers, checked for `view` as the person and only for modules the app's scopes can read, and for the first 10 objects; a missing name or a failed lookup leaves the ID. Listed objects are never named.
- **`requestState`:** `Sealer::derive("mcp/confirmation-state/v1", household_id.as_bytes()).seal({nonce, account, client, household, tool, args_hmac, exp = now + 5 min, always})` (R59). `always` says whether the module required this question. When it requires one by the time of the retry and did not before, the question did not say what the call now reaches, so the host asks again. `open` with the same purpose and context rejects altered state and state from another household. On an accepted retry, the host inserts `nonce` into `core.mcp_confirmations` just before the tool runs, in its own transaction: modules open their transactions themselves, and the SDK does not hand the host one to write into. A nonce that is already there yields a fresh `InputRequired`. When the tool refuses the call (a 4xx problem: not found, conflict, validation), nothing happened and the host deletes the nonce, so the same answer works again. After any other failure the tool may have taken effect, so the nonce stays and the next try asks again: `photos_remove_from_album` has no idempotency key and still builds its answer after its commit. If the server stops between the two, the person is asked again; the tool never runs twice on one answer.
- **2025-11-25 with `elicitation`:** `peer.create_elicitation_with_timeout(...)` inline, with the same message, while the call waits. No answer within 5 minutes, a lost connection or a cancelled call means no. The answer may come minutes after the call was let in, so the bearer layer leaves a `Recheck` on the request and the host repeats the whole check: token, account and membership, the same role as before (the tool runs as the caller it came in with), a stored approval that still lists the tool and holds its scopes, and a module that does not require by now a question that it did not require before (409 `conflict` otherwise). An access token that expires during the wait therefore also stops the call. The answer is only accepted in the caller's own session (D9). At most 5 calls of one (household, account, client) wait at once, across its sessions; the next is refused with 429 `rate-limited`. Nobody can answer more in a useful way, and without the cap the request limits alone would let one client hold hundreds of open calls. The count lives in process memory and is not configurable. On 2026-07-28 nothing waits, so the cap does not apply.
- **No `elicitation`:** return `mcp:confirmation-required`. The person reads its text through the app, so it says what did not run and how to allow it: connect the app again and tick "Let it delete or overwrite without asking me", the label the consent page uses. A guest has no such choice and reads that an app that can ask is needed. For a tool that sends data outside the household, and for a call that the module always wants confirmed, it says that an app that can ask is needed, because the choice does not cover it.
- **Threat model:** form elicitation is answered by the client, so a malicious or auto-approving client can forge `accept`. Confirmation protects honest clients from model mistakes. Malicious clients are contained by consent, scopes, the tool snapshot, revocation and the audit log.

### D6. Idempotency over MCP

The host adds `idempotency_key` (`string`, `maxLength` 255) to the published input schema of every tool that is not read-only; it is `required` on destructive tools. The host strips it before dispatch. `_meta["dev.stube/idempotencyKey"]` wins when both are set. The host calls the gateway's `Idempotency` trait (R29) with scope (household, account, client, key) and fingerprint `tool + args_hmac`. It stores the final `CallToolResult`, and never an `InputRequired`, so a confirmed retry executes once. A result whose problem is marked not replayable (a write refused because the module was turned off, core-foundation D14) is not stored and the key is released, so a retry runs once the module is on again.

When the tool's `rest_counterpart` route is `ReplaySealed`, the host passes `IdemKey { sealed: true, .. }`, and the result is sealed with `Sealer::derive("stube/idempotency/v1", household ‖ principal ‖ client ‖ key value)`, the context REST uses (api-gateway, R29). A backup or an instance-scope reader of `core.idempotency_keys` then cannot recover a secret from an MCP replay row, as for REST. The parity coverage test reads each tool's route `IdempotencyMode` and fails when a `ReplaySealed` counterpart has an unsealed MCP store. Share-link minting is REST-only (authorization change), so today no core tool hits this path; the rule covers module tools that return one-time secrets.

### D7. Error mapping

| Condition                                                                                                                                                                                                    | 2026-07-28 response                                                       | Legacy                   | Audit                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- | ------------------------ | --------------------------------------------------- |
| Bad `Origin`/`Host`                                                                                                                                                                                          | 403 `forbidden`                                                           | same                     | —                                                   |
| Per-IP limit                                                                                                                                                                                                 | 429 `rate-limited`                                                        | same                     | —                                                   |
| Invalid/expired/wrong-audience/non-Agent token, no approval                                                                                                                                                  | 401 `unauthenticated` + `WWW-Authenticate`                                | same                     | —                                                   |
| Per-client/account limit                                                                                                                                                                                     | 429 `rate-limited` + `Retry-After`                                        | same                     | `rate_limited` (aggregated)                         |
| Body too large                                                                                                                                                                                               | 413 `payload-too-large`                                                   | same                     | —                                                   |
| Missing scope (incl. `extra_scopes`)                                                                                                                                                                         | 403 `forbidden` + `insufficient_scope`                                    | same                     | `denied_scope` (aggregated)                         |
| Header mismatch / missing                                                                                                                                                                                    | 400, `-32020`                                                             | n/a                      | —                                                   |
| Unsupported version                                                                                                                                                                                          | 400, `-32022` `{supported, requested}`                                    | `initialize`: negotiated | —                                                   |
| Unknown method                                                                                                                                                                                               | 404, `-32601`                                                             | same                     | —                                                   |
| Parse error / invalid request                                                                                                                                                                                | 400, `-32700` / `-32600`                                                  | same                     | —                                                   |
| Unknown, disabled or unapproved tool or prompt; bad prompt args                                                                                                                                              | 200, `-32602`                                                             | same                     | —                                                   |
| Resource unknown, malformed, out of scope or denied                                                                                                                                                          | 200, `-32602`, `data` = `not-found` problem                               | `-32002`                 | —                                                   |
| Unknown legacy session                                                                                                                                                                                       | n/a                                                                       | 404 `not-found`          | —                                                   |
| GET/DELETE without session                                                                                                                                                                                   | 405 `method-not-allowed`, `Allow: POST`                                   | —                        | —                                                   |
| Tool problem (`validation` 400, `not-found` 404, `forbidden` 403, `conflict` 409, `precondition-failed` 412, `idempotency-key-reused` 422, `mcp:confirmation-required` 403, `mcp:confirmation-declined` 409) | `isError: true`; `detail` or `title` in a text block, problem in `_meta["dev.stube/problem"]` | same                     | `tool_error` / `confirmation_required` / `declined` |
| A write refused as busy (`not-ready` 503, core-foundation D14)                                                                                                                                               | `isError: true`; the problem as above                                     | same                     | `tool_error`                                        |
| A write refused for want of room (`insufficient-storage` 507)                                                                                                                                                | `isError: true`; the problem as above                                     | same                     | `tool_error`                                        |
| A search by content without its worker (`search:semantic-unavailable` 503, photo-intelligence D20)                                                                                                           | `isError: true`; the problem as above                                     | same                     | `tool_error`                                        |
| Output fails `outputSchema`, panic, `internal`                                                                                                                                                               | `-32603`, generic message                                                 | same                     | `internal_error`                                    |

The `—` in the Audit column of the unknown-tool row describes calls that reach the pipeline. Throttled and scope-denied calls are rejected earlier, in the peek layer, before the household's enablement is read, so the rejection path stays free of the enablement cache and the database. A tool outside the approval's snapshot is answered first and never counted; a tool of a module the household has disabled is counted by the aggregator under its own name, because only the global catalog is checked; a name the catalog does not have is counted under `*`. This is intentional.

### D8. Auth surfaces

- **PRM** at `/.well-known/oauth-protected-resource/mcp` (R41). `scopes_supported` lists every grantable scope: `core:read`, `core:write`, `core:admin`, and each module's read and write scopes. The 401 challenge's `scope` is the minimal read set; write and admin scopes arrive through `insufficient_scope` step-up.
- **REST**, registered as `RouteSpec`s:
  - `GET /api/v1/mcp/approvals`: own approvals, or all with `view_audit`.
  - `DELETE /api/v1/mcp/approvals/{id}`: own, or any with `manage`. `idempotency: Replay`. Using the approval ID avoids `/` in CIMD client IDs.
  - `GET /api/v1/mcp/audit`: own entries, or all with `view_audit`; sealed cursor (R30).
  - `Agent` principals are rejected on all three.
- **CloudEvents emitted:** `dev.stube.core.mcp-approval.created` and `dev.stube.core.mcp-approval.deleted` (R18 verbs), with subject `stube:core:mcp-approval:<id>` and data `{account_id, client_id}`.
- **CloudEvents consumed:** `dev.stube.core.household.deleted` (purge); `dev.stube.core.membership.updated` to `guest` and `dev.stube.core.membership.removed` (clear the unattended choice of that account in that household); `dev.stube.core.membership.removed`, `dev.stube.core.token.revoked` (matched on `sid`) and `…mcp-approval.deleted` (stream re-validation, D9); any event whose `subject` is a subscribed URI (D9).

### D9. Streams, subscriptions and legacy sessions

- **Stream registry:** every open stream is registered with its bearer, `exp`, principal and `sid`:
  - a `subscriptions/listen` response stream;
  - a legacy GET stream;
  - an SSE tool-call stream.

  A timer closes each stream at `exp`. A 60 s ticker re-runs `TokenVerifier::verify`, the membership check and the approval lookup, and closes failing streams. The three revocation events in D8 (`membership.removed`, `token.revoked`, `mcp-approval.deleted`) trigger the same check at once for the matching principal (R36).

  Re-validation reads `core.mcp_approvals` directly in a `HouseholdTx`, never the D2 moka cache, so neither the event path nor the ticker can succeed on an entry cached before the revocation. The `mcp-approval.deleted` handler first evicts the cache entry for (household, account, client), then re-validates, so the next request also misses. One process holds both the cache and the stream registry, so local eviction is enough.

- **Subscriptions:** `accepted_subscription_filter` keeps only `resourceSubscriptions`; the lists never change within a process. Each URI passes the catalog gate (scope, enablement) and `Authz` `view`. `listen` subscribes to the household's event stream and forwards events whose `subject` matches, re-checking `view` for each event.
- **Legacy sessions:** memory only. `LocalSessionManager` holds the session and its replay buffer (5 min / 1000 events). Stube's layer keeps `session_id → (account, client, household)`, filled from the `initialize` response header and pruned of ended sessions whenever one opens; anyone else's session ID is replaced by an unknown one before rmcp sees it. The idle limit adds `last_seen`. A sweeper drops entries idle for more than 60 min. After a restart, clients get 404 and re-`initialize`, as 2025-11-25 prescribes.

### D10. Core tools, resources and parity

For the first module resource reads (11.1), bind a registered content type to its module’s read-only `<module>_read` tool. Require its visibility in the current approval and its scopes, including approval scope coverage. Otherwise an old consent could bypass a newly introduced tool through the resource URI. No new SDK contract, schema, events or storage. The host checks view before module dispatch. The module still applies the service checks for the live original. Cache privately with zero freshness and attach provenance to both the response and its resource contents. The protocol’s resource contents have no annotations field, unlike tool content blocks.

- **`core_whoami`** returns the same object as `GET /api/v1/me/session` from identity's service function.
- **`core_list_households`** returns the same as `GET /api/v1/me/households` (items include `current`).
- **`core_resolve`** calls the same resolution service as `POST /api/v1/objects/resolve`, restricted to modules whose read scope the token holds and which are enabled for the household. Its output is `UserControlled`.
- **Resources:** `resources/read` of a global ID calls the module's `read_resource` if the module contributed a `ResourceSpec` for that type, otherwise the `ObjectResolver` summary. Both paths check `Authz` `view` first. The core contributes `ResourceSpec`s for `account` and `household`.
- **Parity harness:** dev-only crate `server/crates/stube-testkit` (`publish = false`). It holds the `demo` module and `ParityCase { setup, rest, mcp, projection }`, and both `stube-mcp` and `stube` tests use it. The parity runner lives in `server/crates/stube/tests/parity/`. A coverage test walks every `ToolSpec` of every compiled-in module and fails unless it has a `ParityCase` or a `ParityExemption` with a reason. It also fails if `extra_scopes` differ from the REST route's `RouteMeta.extra_scopes`.

### D11. Untrusted content

Each tool and resource declares an `OutputTrust`; the default is `UserControlled`. For untrusted output, the host:

- adds `_meta["dev.stube/provenance"] = {"trust": "untrusted", "sources": [global IDs]}`, where `sources` is collected from the `id` fields of `structuredContent` and from resource URIs;
- sets `annotations.audience = ["assistant"]` on content blocks.

Prompt messages are always marked untrusted.

### D12. Per-household enablement

The catalog gate reads core-foundation's per-household enablement (`stube-sdk`'s `HouseholdModules` service, core-foundation D14), whose per-household cache lasts 5 s and is invalidated in-process when the writing transaction commits. The MCP host adds no second cache: an enable or disable reaches `tools/list` and `tools/call` on the next request in the writing process, and every other process within 5 s. A disabled module's tools, prompts, resource templates and resources are hidden and treated as unknown (R51).

### D13. Configuration (`[mcp]`, registered by `stube-mcp`)

```toml
[mcp]
enabled = true                 # default false until group 15 lands
allowed_origins = []
max_request_bytes = 4194304
audit_retention_days = 180
[mcp.rate_limit]
requests_per_minute = 600
tool_calls_per_minute = 120
tool_call_burst = 30
account_tool_calls_per_minute = 300
```

### D14. Problem types

| Type                                          | Status | Meaning                                                                                            |
| --------------------------------------------- | ------ | -------------------------------------------------------------------------------------------------- |
| `urn:stube:problem:mcp:confirmation-required` | 403    | Destructive tool needs confirmation; the client cannot elicit and has no unattended-write approval |
| `urn:stube:problem:mcp:confirmation-declined` | 409    | User declined or cancelled the confirmation                                                        |

Core types used: `unauthenticated`, `forbidden`, `not-found`, `method-not-allowed`, `validation`, `conflict`, `precondition-failed`, `payload-too-large`, `idempotency-key-reused`, `rate-limited`, `internal`, `not-ready`, `insufficient-storage`.

### D15. Group map for other changes

Other changes cite these group numbers:

| Group | Contents                                                       | Needed by                                                                     |
| ----- | -------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| 1     | Contract (tool, resource and prompt specs, `ConsentExtension`) | identity (consent)                                                            |
| 5     | Tool pipeline                                                  | MCP tools in changes 1–5                                                      |
| 6     | Core tools and parity harness                                  | parity cases                                                                  |
| 9     | Confirmation                                                   | destructive tools (authorization's sharing tools, jobs-and-events' job tools) |
| 10    | Idempotency                                                    | mutating tools                                                                |

### Data portability

No user content is stored. Approvals and audit are operational metadata in Postgres, exported as JSON through the REST endpoints and purged with the household. Nothing is written to disk outside Postgres.

## Risks / Trade-offs

- [Clients mid-migration between eras] → both eras run on one endpoint; the version list is one constant.
- [rmcp moves weekly] → pin `~3.12`, keep rmcp types inside `stube-mcp`, and run wire-level tests with raw HTTP rather than rmcp clients.
- [Forged confirmations by malicious clients] → stated threat model (D5); consent, the tool snapshot and audit contain them.
- [30 s approval cache, 60 s stream re-validation] → revocation events evict the cache entry and act at once; stream re-validation reads the table, so the cache never extends a revoked stream. The windows are stated in the spec.
- [Legacy sessions lost on restart] → 2025-11-25 clients handle 404 by re-initializing.
- [Body buffering] → happens only after authentication and rate limiting, and is capped by `max_request_bytes`.

## Migration Plan

1. One forward-only, schema-only migration embedded in `stube-mcp`: `0001_mcp_approvals` (group 4). It holds all three tables (`mcp_approvals`, `mcp_audit`, `mcp_confirmations`) and enables RLS only through core-foundation's helpers. Groups 8 and 9 add behavior over those tables, not migrations.

2. `mcp.enabled` defaults to `false` until group 15, so partial merges never expose an unaudited endpoint.
3. Rollback: set `mcp.enabled = false`, or restore the pre-upgrade backup and run the previous binary (R23).

## Spec amendments

- **A module can require a yes for one call (issue #2453).** D5 decided per tool only, so an assistant with the standing choice, or with a tool that only adds data, could have made the phones of other people ring unasked. The module now answers for a single call of a tool that says so on the consent. A yes to a question that was asked before the module required one does not count. The requirements "Confirmation of destructive tools", "A yes covers only what its question said" and "Consent says what asks first" name it; `calendar-reminders` decision 8 gives the reasons.
- **A full storage or a reached limit is a tool error (issue #2453).** D7 and "Protocol error codes" answered every server status except `not-ready` as `-32603`. The new requirement "Problems the caller can act on" says what stays a tool error. `insufficient-storage` (507) now ends the call as a tool error with its type and detail, because the caller can act on it and REST gives the same caller the same problem. The type decides, not the status, so any other server status stays a generic `-32603`. The refusal is not kept for its idempotency key: once there is room, the same key runs the call.
- **A search by content without its worker is a tool error (`photo-intelligence` 25.2).** `search:semantic-unavailable` with status 503 joins the list in "Problems the caller can act on": the caller can search by words instead, and REST says the same.

## Review findings not adopted

- **URL-mode elicitation on a Stube page.** Not adopted for v1: it needs a browser session at the client's user and a page flow, and D5 states the honest-client threat model instead. It can be added later without changing the specs.
- **Approval check on every subscription event.** Replaced by R36's 60 s re-validation plus immediate re-validation on revocation events. This bounds staleness without a database read per event.
- **Fixing persistence for legacy sessions.** Persistence was removed instead. rmcp's `SessionStore` has no caller context, and 2025-11-25 already defines the recovery path (404, then re-`initialize`).

## Open Questions

1. **MAC with a derived key:** resolved. `DerivedKey::mac` exists; the version prefix is dropped to fit the 32-byte column (D4, "Argument hash").
