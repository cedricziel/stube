# Proposal: mcp-host

## Why

MCP is one of Stube's two front doors: every user-facing capability is exposed as REST and as MCP tools or resources. Without a core MCP host, each module would ship its own server, auth and audit, which is exactly what the thin core exists to prevent. This is a core addition serving the cross-cutting "every capability over MCP" rule; Files and Photos are its first contributors.

## What Changes

- New crate `stube-mcp` serving Streamable HTTP at `/mcp`, designed against MCP revision **2026-07-28** (stateless: per-request `_meta`, `server/discover`, `subscriptions/listen`, multi round-trip requests). It also serves **2025-11-25** clients (the `initialize` handshake, `Mcp-Session-Id`, the GET stream, `Last-Event-ID` resumability) so that clients that have not moved yet keep working.
- MCP authorization: `401` challenges that point to Protected Resource Metadata at `/.well-known/oauth-protected-resource/mcp`, tokens bound to the audience `<public_url>/mcp` and to one household, `Agent` principals, scope-filtered tools, `403 insufficient_scope` step-up, a per-household consent that lists what the agent may do, and an "unattended writes" approval.
- `ConsentExtension` trait in `stube-core`, which identity's consent page calls to render the MCP section.
- Contribution types in `stube-core` (`ToolSpec`, `ResourceSpec`, `PromptSpec`), added through the typed `Contributions` registry. Dispatch goes through `Module` methods, and every part can be written as WIT. The types enforce:
  - `<module>_<snake_case_action>` names;
  - mandatory annotations;
  - `extra_scopes`, with the same meaning as on REST routes;
  - JSON Schema 2020-12 input and output schemas, and structured output from every tool.
- Confirmation of destructive and data-exposing tools by elicitation. Confirmation state is single-use, messages contain no user text, and clients that cannot elicit get a defined fallback. Confirmation protects honest clients, not against malicious ones. `Idempotency-Key` semantics carried over MCP, with a required key on destructive tools.
- Untrusted-content marking on any output that carries user-written text.
- Per-household module enablement: the tools and resources of a module disabled for the household are hidden.
- Stream lifecycle: streams close at token expiry and are re-validated every 60 s and on revocation.
- Resources are addressed by global ID URIs. `resources/read` goes through `Authz`: types without their own contents return the `ObjectResolver` summary. Subscriptions are fed by the event bus.
- Core tools:
  - `core_whoami` (counterpart `GET /api/v1/me/session`);
  - `core_list_households` (counterpart `GET /api/v1/me/households`);
  - `core_resolve` (counterpart `POST /api/v1/objects/resolve`).

  `core_search`, `core_activity` and `core_storage_usage` are registered by their own changes through this contract.
- Progress notifications and cancellation.
- Per-client and per-account rate limits after a per-IP limit; nothing is parsed before authentication.
- An audit log of every tool call, aggregated for throttled and denied calls.
- A parity harness that runs each scenario over REST and MCP and compares the results. A coverage test fails for any tool that has neither a parity case nor a reasoned exemption.

**REST endpoints added:** `GET /.well-known/oauth-protected-resource/mcp`, `GET /api/v1/mcp/approvals`, `DELETE /api/v1/mcp/approvals/{id}`, `GET /api/v1/mcp/audit`. The discovery document `GET /.well-known/stube` gains an `mcp` member.
**MCP added:** endpoint `/mcp`; tools `core_whoami`, `core_list_households`, `core_resolve`; resources for any global ID; resource templates `stube:core:account:{id}` and `stube:core:household:{id}`.

**Standards:** MCP 2026-07-28 (with 2025-11-25 compatibility), JSON-RPC 2.0, RFC 9728 (Protected Resource Metadata), RFC 6750 (Bearer challenges), RFC 8707 (resource indicators), RFC 9068 (JWT access tokens), OAuth Client ID Metadata Documents (draft-ietf-oauth-client-id-metadata-document), RFC 7591, RFC 9457, RFC 8785 (JCS, for argument hashing), JSON Schema 2020-12, draft-ietf-httpapi-idempotency-key-header, CloudEvents 1.0.

## Dependencies

This is change 6 in the implementation order. It depends on 1 `core-foundation`, 2 `api-gateway`, 3 `identity`, 4 `authorization` and 5 `jobs-and-events`. It has no dependency on later changes. Changes 1–5 that ship MCP tools cite this change's groups 1, 5, 6, 9 and 10 (design D15).

## Capabilities

### New Capabilities

- `mcp-endpoint`: the `/mcp` transport: protocol versions, request validation, legacy sessions and resumability, origin and host checks, progress, cancellation, rate limits, protocol error codes.
- `mcp-auth`: resource-server behavior for `/mcp`: challenges, Protected Resource Metadata, audience and household binding, scope filtering, consent and approvals, audit log.
- `mcp-contributions`: how modules and the core contribute tools, resources and prompts, and how those behave: naming, schemas, annotations, structured output, error mapping, confirmation, idempotency, authorization, subscriptions, core tools, REST parity.

### Modified Capabilities

None. The discovery document and problem catalog gain entries without changing existing requirements.

## Impact

- New crate `server/crates/stube-mcp`. Dev-only crate `server/crates/stube-testkit`. New contract types in `stube-core` (`mcp` module: `ToolSpec`, `ToolAnnotations`, `Exposure`, `OutputTrust`, `ResourceSpec`, `PromptSpec`, `ParityExemption`, `ToolCallCtx`, `ConsentExtension`). New `Module` dispatch methods with default implementations, so existing modules still compile.
- Dependencies: `rmcp` 3.12 (`server`, `transport-streamable-http-server`, `elicitation`), `jsonschema`, `serde_json_canonicalizer`, `governor`, `moka`. Sealing uses core-foundation's `Sealer`.
- Database: schema `core`, tables `mcp_approvals`, `mcp_audit`, `mcp_confirmations` (forward-only migrations).
- The OpenAPI document changes (approvals and audit endpoints), so the Dart client must be regenerated.
- The `verify` skill gains MCP checks.

## Non-goals

- Service-account (`client_credentials`) and share-link tokens at `/mcp`. Only `Agent` tokens are accepted.
- MCP over stdio, and the deprecated HTTP+SSE transport (2024-11-05).
- Protocol revisions before 2025-11-25, and persistence of legacy sessions across restarts.
- Personal access tokens and app passwords at `/mcp`.
- Sampling, roots and logging. All three are deprecated in 2026-07-28, and the server never sends requests for them.
- The Tasks extension (`io.modelcontextprotocol/tasks`). A tool that starts long work returns the job's global ID as a handle.
- An MCP client inside Stube, and proxying other MCP servers.
- Managing approvals over MCP. An agent must not edit its own grants, so approvals stay REST-only. This is a deliberate exception to the REST/MCP parity rule.
- The consent page's markup. Identity owns the page; this change supplies its content.
