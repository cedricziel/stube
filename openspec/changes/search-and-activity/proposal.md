# Proposal

## Why

Files and Photos both need "find my thing" across modules and a household timeline of what changed. If each module built its own index and feed, authorization filtering, ranking and pagination would be re-implemented (and leak data) per module, and MCP agents would have no single entry point to a household's content. The thin core owns search and activity, so this change adds both on top of identity, authorization, the API gateway and jobs/events.

## What Changes

- New core crate `stube-search` implementing two `stube-core` service traits, reached through `ModuleCtx` by modules that declare the `search` / `activity` capabilities:
  - `Search`: modules push index documents (global ID, revision, title, body, language, facets, timestamps, optional embedding vectors per named space) in their own transaction; a job indexes them asynchronously into Postgres full-text (`tsvector`) and `pgvector`.
  - `Activity`: modules record ActivityStreams 2.0 activities (Create, Update, Delete, Add, Remove, Move with actor, object, target, origin, published) in the producing transaction.
- Modules declare search sources as a `SearchSource` contribution, including a `DocumentSource` that pages their documents for reindex; embedding providers contribute a `QueryEmbedder`.
- Authorization is evaluated at query time on the objects themselves; ranks are computed after filtering; results and feed entries are rendered from the modules' `ObjectResolver` summaries, so nothing user-named is frozen in the index output or the activity log.
- Hybrid ranking with reciprocal rank fusion over visible lexical and semantic candidates; sealed cursors that never encode hidden positions.
- Deletion propagation, reindex with generations, read-time burst aggregation, retention, and purges on household deletion and module data purge; modules disabled for a household are excluded.
- Discovery gains a top-level `search` object advertising full-text and the embedding spaces usable for semantic queries.

REST endpoints added:

- `GET /api/v1/search`
- `GET /api/v1/search/settings`, `PUT /api/v1/search/settings`
- `POST /api/v1/search/reindex`, `GET /api/v1/search/reindex/{id}`
- `GET /api/v1/activity` (with `?object=`)

MCP tools added (both registered here by the `core` pseudo-module, read-only): `core_search` and `core_activity`. Search settings and reindex stay REST-only: they are household administration that changes no user content, and an MCP path would let agent tokens trigger household-wide rebuilds.

Problem types added: `urn:stube:problem:search:invalid-cursor`, `…:semantic-unavailable`, `…:unsupported-language`, `…:reindex-in-progress`. Configuration section `[search]`.

Events: emits `dev.stube.core.activity.created` and `dev.stube.core.reindex.completed`; consumes `dev.stube.<module>.<type>.deleted`, `dev.stube.core.household.deleted` and `dev.stube.core.module.purged`.

## Standards

- W3C Activity Streams 2.0 and Activity Vocabulary for the activity record and feed items.
- Reciprocal rank fusion (Cormack, Clarke, Büttcher, SIGIR 2009) for hybrid ranking; no standard exists for hybrid search APIs, so the query interface follows Stube's REST conventions.
- RFC 9457 problem details, CloudEvents 1.0, IETF Idempotency-Key draft, BCP 47 language tags (document language).

## Non-Goals

- Producing embeddings (models, the ML worker itself); this change defines only the vector contract and the query-embedder hook.
- Notifications, push, e-mail digests; the activity record is designed so a later notifications change can derive them from `dev.stube.core.activity.created`.
- External search engines (Elasticsearch, Meilisearch, Tantivy) and OpenSearch/OCS compatibility endpoints.
- ActivityPub federation; the vocabulary is AS2 but nothing is delivered to other servers.
- Web UI and Flutter screens.

## Capabilities

### New Capabilities

- `search`: indexing contract for modules, full-text and semantic retrieval, hybrid ranking, authorization-aware filtering, facets, pagination, reindex and deletion propagation, exposed over REST and MCP.
- `activity-feed`: recording ActivityStreams activities from modules, the authorization-filtered household and per-object feed, burst aggregation and retention, exposed over REST and MCP.

### Modified Capabilities

None (no main specs exist yet; `server-discovery` is extended additively and the extension is specified in `search`).

## Dependencies

Change 8 of 8, last in the implementation order: core-foundation (1), api-gateway (2), identity (3), authorization (4), jobs-and-events (5), mcp-host (6), blob-storage (7). It uses 1–6; it does not use blob-storage. It takes over the `core_search` registration that mcp-host previously planned (R44).

## Impact

- Core, not a module: needed by Files and Photos (search across files and photos, "added 40 photos" timelines) and by MCP agents (`core_search`, `core_activity`).
- New crate `server/crates/stube-search`; new types and traits in `server/crates/stube-core`; wiring, routes and discovery in `server/crates/stube`.
- New tables in schema `core`; requires the `vector` (pgvector ≥ 0.8) and `btree_gin` extensions.
- OpenAPI document grows; the Dart client in `clients/` is regenerated.
