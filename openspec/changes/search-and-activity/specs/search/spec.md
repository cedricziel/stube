# Spec Delta

## Purpose

Lets members and agents find any object in their household across modules with full-text and semantic queries, returning only what they are allowed to see, over REST and MCP.

## ADDED Requirements

### Requirement: Modules submit index documents through the module context

A module that declares the `search` capability and a search source for a type SHALL be able to submit index documents in its own transaction. A document carries a global ID owned by that module and of a declared type, a non-negative revision, title, body, optional BCP 47 language, facets, created and updated timestamps, and zero or more embedding vectors.

#### Scenario: Document accepted with the producing transaction

- **WHEN** a module submits a valid index document and its transaction commits
- **THEN** the document becomes searchable after the indexing job runs, without further module action

#### Scenario: Rolled-back transaction indexes nothing

- **WHEN** a module submits an index document and its transaction rolls back
- **THEN** no search result ever contains that document

#### Scenario: Foreign global ID rejected

- **WHEN** module `photos` submits a document whose global ID is `stube:files:file:<uuid>`
- **THEN** the submission fails with an invalid-document error and nothing is queued

#### Scenario: Undeclared capability

- **WHEN** a module whose manifest does not declare `search` submits a document
- **THEN** the submission fails with a capability error and nothing is queued

#### Scenario: Oversized body rejected

- **WHEN** a module submits a document whose body exceeds 256 KiB of UTF-8
- **THEN** the submission fails with an invalid-document error and nothing is queued

### Requirement: Embedding vectors match their declared space

An embedding vector SHALL be accepted only if its space is declared by a search source or an embedding provider (name, dimension, distance `cosine`), its length equals the declared dimension and every component is finite.

#### Scenario: Dimension mismatch rejected

- **WHEN** a module submits a 512-component vector for space `clip-vit-b32` declared with dimension 768
- **THEN** the submission fails with an invalid-document error and nothing is queued

#### Scenario: Undeclared space rejected

- **WHEN** a module submits a vector naming a space nobody declared
- **THEN** the submission fails with an invalid-document error

### Requirement: Indexing is asynchronous and latest revision wins

Submissions SHALL be queued and applied by a background job. Several submissions for one object before the job runs SHALL be coalesced to the highest revision. A submission whose revision is lower than the indexed revision SHALL NOT change the indexed content; one with an equal revision SHALL change it only when it comes from a reindex run.

#### Scenario: Burst of updates coalesced

- **WHEN** a module submits revisions 1, 2 and 3 of one object before the indexing job runs
- **THEN** the job indexes revision 3 once and searches match revision 3's text

#### Scenario: Stale revision ignored

- **WHEN** revision 5 of an object is indexed and a submission with revision 4 arrives later
- **THEN** searches still match revision 5's text

#### Scenario: Reindex refreshes equal revision

- **WHEN** the household language changes and a reindex resubmits revision 5 of an indexed object
- **THEN** the object is re-indexed with the new language

#### Scenario: One unindexable document does not block others

- **WHEN** a batch contains one document whose text cannot be indexed in full
- **THEN** the other documents of the batch are indexed and the failing one is indexed with its title and a truncated body

### Requirement: A rebuild does not hold up other work

A change a person makes SHALL be indexed while a rebuild of the search index runs, in the same household and in others. Rebuilds and index jobs SHALL NOT take the places of other background jobs. A change SHALL NOT be lost when an index job fails or the server stops.

#### Scenario: A new file during a rebuild

- **WHEN** a rebuild of a household runs and a member adds a file
- **THEN** search finds the file before the rebuild ends

#### Scenario: Another household

- **WHEN** household A's rebuild runs and a member of household B adds a file
- **THEN** B finds the file before A's rebuild ends

#### Scenario: The server stops while it indexes

- **WHEN** a change is written while an index job runs and the server stops before that job ends
- **THEN** the change is indexed after the next start

### Requirement: Deleted objects leave the index

The core SHALL remove an object's document and embeddings when its module calls remove or when an event `dev.stube.<module>.<type>.deleted` with that object as `subject` is delivered. A removal SHALL block later submissions for that object with a lower or equal revision for `[search] tombstone_days` (default 7).

#### Scenario: Delete event removes document

- **WHEN** event `dev.stube.files.file.deleted` with subject `stube:files:file:<uuid>` is delivered
- **THEN** subsequent searches never return that object

#### Scenario: Delete of a never-indexed object

- **WHEN** a delete event arrives for an object that was never indexed
- **THEN** processing succeeds and a later stale submission for that object is ignored

#### Scenario: Redelivered delete event is harmless

- **WHEN** the same delete event is delivered twice
- **THEN** the second delivery succeeds without error and changes nothing

#### Scenario: Late index job does not resurrect

- **WHEN** an object is removed at revision 7 and a queued submission with revision 6 is processed afterwards
- **THEN** the object stays absent from results

### Requirement: Full-text matching uses the household language with a simple fallback

Full-text queries SHALL match a document when the query matches either its language-stemmed text or its unstemmed (`simple`) tokens. The query is stemmed with the household's search language. A document's language is its declared BCP 47 language when supported, otherwise the household language.

#### Scenario: Stemmed match in household language

- **WHEN** the household language is English, a document titled "Running shoes" is indexed and a member with access searches `run`
- **THEN** the document is returned

#### Scenario: Exact token match across languages

- **WHEN** the household language is English, a document with language `de` contains "Steuererklärung" and a member with access searches `Steuererklärung`
- **THEN** the document is returned

#### Scenario: Matching document without access

- **WHEN** a member without access to the "Running shoes" document searches `run`
- **THEN** the document is not returned

#### Scenario: Unsupported language falls back

- **WHEN** a document declares language `tlh`
- **THEN** it is indexed with the household language and remains searchable by exact tokens

### Requirement: Household search language setting

`GET /api/v1/search/settings` SHALL return the household's search language to principals with `view` on the household. `PUT` SHALL set it to an advertised language or `simple` (the default), requires `manage` on the household and scope `core:admin`, and SHALL start a reindex.

#### Scenario: Member reads settings

- **WHEN** a member sends `GET /api/v1/search/settings`
- **THEN** the response is 200 with the current language

#### Scenario: Share-link principal cannot read settings

- **WHEN** a `Link` principal sends `GET /api/v1/search/settings`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Admin changes language

- **WHEN** an admin sends `PUT /api/v1/search/settings` with `{"language":"german"}`
- **THEN** the response is 200 with the new settings and a reindex run is started

#### Scenario: Member cannot change language

- **WHEN** a member with role `member` sends the same `PUT`
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and the language is unchanged

#### Scenario: Unknown language rejected

- **WHEN** an admin sends `{"language":"klingon"}`
- **THEN** the response is 400 with problem type `urn:stube:problem:search:unsupported-language`

#### Scenario: Retried with same Idempotency-Key

- **WHEN** an admin repeats the identical `PUT` with the same `Idempotency-Key`
- **THEN** the stored response is replayed and no second reindex run is started

### Requirement: Semantic search uses a registered query embedder

Semantic retrieval SHALL be available for an embedding space only when a query embedder for that space is registered. Candidates are ordered by cosine distance to the query vector within the caller's household, and those beyond the space's maximum distance are dropped.

#### Scenario: Semantic match without shared words

- **WHEN** a photo the member may view is indexed with a vector in space `clip-vit-b32`, an embedder for that space is registered, and the member searches `dog on a beach` in `semantic` mode
- **THEN** the photo is returned if its vector is within the space's maximum distance of the query vector

#### Scenario: Small household in a large instance

- **WHEN** a household with 50 vectors searches semantically on an instance holding millions of vectors in the same space
- **THEN** every one of its vectors within the maximum distance is a candidate

#### Scenario: Semantic mode unavailable

- **WHEN** no query embedder is registered and a client requests `mode=semantic`
- **THEN** the response is 400 with problem type `urn:stube:problem:search:semantic-unavailable`

### Requirement: Ranking is computed over visible documents only

Ranks SHALL be assigned after authorization filtering, so hidden documents never change the relative order of visible ones. Below `[search] prefilter_limit` visible objects, hidden documents SHALL NOT push visible ones out of the results. Above it, hidden matches may push visible ones beyond `[search] scan_window` unfiltered candidates. In `hybrid` mode the score is Σ 1/(60 + rank) over the visible lexical and semantic lists, ties broken by newer `updated_at` then higher object ID.

#### Scenario: Document in both lists ranks first

- **WHEN** visible document A is rank 2 lexically and rank 3 semantically, and visible document B is rank 1 lexically only
- **THEN** A (1/62 + 1/63) is ranked before B (1/61)

#### Scenario: Hidden matches do not reorder visible results

- **WHEN** Bob's two visible documents rank in some order, then Alice adds private documents matching the same query
- **THEN** Bob's two documents keep their order and both remain in his results

#### Scenario: Post-filter window limit
- **WHEN** Carol can view more than `prefilter_limit` objects and more than `scan_window` hidden documents outrank her only visible match for a query by words (by meaning, photo-intelligence lets the search look further)
- **THEN** that match may be missing from her results, and the response still reveals no hidden document, count or position

#### Scenario: Fallback without embedder

- **WHEN** no query embedder is registered and a client omits `mode`
- **THEN** results are ranked lexically and the response is 200

### Requirement: Results contain only objects the caller may view

Each returned item SHALL pass the search source's permission (default `view`) on the object itself at query time and still resolve. No response SHALL contain a hidden object, its snippet, a facet count including it, a cursor position derived from it, or any total count.

#### Scenario: Unshared document hidden

- **WHEN** Alice's private file matches the query and Bob, a member of the same household without access, searches
- **THEN** Bob's results do not contain the file and no field of the response reveals that a match was hidden

#### Scenario: Access revoked after indexing

- **WHEN** Alice shares a file with Bob, it is indexed, and she then unshares it without the module resubmitting
- **THEN** Bob's next search does not return the file

#### Scenario: Other household invisible

- **WHEN** a member of another household searches for the same words
- **THEN** the results never contain documents from Alice's household

### Requirement: Results are rendered from object summaries

Each item SHALL carry the object's current summary from its module's object resolver (`id`, `type`, `title`, `subtitle`, `in_own_space`, `shared_space`, `line`, `icon`, `mime`, `updated_at`, `deep_link`, `web_url`) plus a `snippet` (highlighted excerpt, at most 300 characters). An object its resolver does not return SHALL be omitted.

#### Scenario: Renamed object shows current title

- **WHEN** a file is renamed and its new revision is not yet indexed
- **THEN** a search matching the old text shows the file with its new title

#### Scenario: Resolver denies

- **WHEN** the resolver omits an object the index still holds
- **THEN** the item is not returned

### Requirement: Results are limited to the token's scopes

Search SHALL require scope `core:read` and SHALL return only documents of modules for which the token also holds `<module>:read`.

#### Scenario: Scope narrows results

- **WHEN** an agent token with `core:read files:read` searches a term matching a file and a photo
- **THEN** only the file is returned

#### Scenario: Missing core:read

- **WHEN** a token without `core:read` calls the search endpoint
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: No module read scope

- **WHEN** a token with `core:read` but no `<module>:read` scope searches
- **THEN** the response is 200 with no items

### Requirement: Modules disabled for the household are excluded

Search SHALL NOT return documents of a module that is disabled for the caller's household, and SHALL NOT index or reindex for it, while keeping its stored documents until the household purges the module's data.

#### Scenario: Disabled module hidden

- **WHEN** an admin disables Photos for the household and a member searches a term matching a photo
- **THEN** the photo is not returned

#### Scenario: Re-enabled module visible again

- **WHEN** the admin re-enables Photos
- **THEN** the photo is returned again without a reindex

#### Scenario: Module data purged

- **WHEN** the household purges the Photos module's data
- **THEN** all Photos documents and embeddings of that household are deleted in the same transaction, including what the index worker was committing

#### Scenario: Purged module turned on again

- **WHEN** Photos is turned on again after the purge and indexes new photos
- **THEN** no later cleanup removes them

### Requirement: Search filters by type, facet and time

Queries SHALL accept `type` (`<module>/<type>`, repeatable), `facet.<key>=<value>` (values of one key OR-ed, keys AND-ed) and `updated_after`/`updated_before`. A query with no `query` text SHALL list matching visible documents newest `updated_at` first.

#### Scenario: Facet filter

- **WHEN** a member searches `query=receipt&facet.year=2025`
- **THEN** every returned item has facet `year` containing `2025`

#### Scenario: Facet filter does not reveal hidden documents

- **WHEN** only Alice's private documents have facet `year=1999` and Bob filters `facet.year=1999`
- **THEN** Bob receives 200 with no items, the same as for a value nobody uses

#### Scenario: Browse without text

- **WHEN** a member requests `type=photos/photo` with no `query`
- **THEN** the photos the member may view are returned ordered by `updated_at` descending, and no others

#### Scenario: Malformed filter

- **WHEN** a client sends `type=Photos` or `updated_after=yesterday`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Facet counts cover only visible matches

When `facets=<key,...>` is requested the response SHALL include up to 20 values per key with counts over visible matches only, and `facets_exact` stating whether the counts cover all visible matches or only the scanned candidates.

#### Scenario: Counts exclude hidden documents

- **WHEN** 3 visible and 2 hidden documents match and have facet `year=2025`
- **THEN** the count for `2025` is 3

#### Scenario: Large accessible set

- **WHEN** the caller can view more objects than `[search] prefilter_limit`
- **THEN** `facets_exact` is `false` and counts include only checked, visible documents

### Requirement: Search results paginate with sealed cursors

Responses SHALL use `{ "items": [...], "next_cursor": ... }`; `limit` defaults to 20, at most 100. Cursors SHALL be sealed and bound to the caller, household, endpoint and query, and SHALL encode only positions of items the caller was shown. Ranked queries reach at most 200 items.

#### Scenario: No repeats under concurrent writes

- **WHEN** a client follows `next_cursor` while new matching documents are being indexed
- **THEN** no item from an earlier page appears again

#### Scenario: Cursor of another user

- **WHEN** Bob sends a cursor issued to Alice
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

#### Scenario: Cursor reused with different query

- **WHEN** a client sends a cursor together with a different `query`
- **THEN** the response is 400 with problem type `urn:stube:problem:search:invalid-cursor`

#### Scenario: Hidden matches leave no trace in cursors

- **WHEN** Bob searches a term that matches only Alice's private documents
- **THEN** the response has no items and `next_cursor` is `null`

#### Scenario: Hidden tail of a browse leaves no trace in cursors

- **WHEN** Bob browses without `query`, his page is full, and only documents hidden, stale, withheld or denied for him follow it, and the scan reaches the end of the list within its bound
- **THEN** `next_cursor` is `null`, the same as when no older document exists; when a document he may see follows, `next_cursor` is a string; an empty page always has `next_cursor` `null`

### Requirement: Search is exposed at GET /api/v1/search

`GET /api/v1/search` SHALL accept `query`, `type`, `facet.<key>`, `facets`, `mode`, `space`, `updated_after`, `updated_before`, `limit` and `cursor`, and return visible items in rank order. It requires an authenticated principal with a household.

#### Scenario: Successful search

- **WHEN** an authenticated member sends `GET /api/v1/search?query=invoice`
- **THEN** the response is 200 with matching visible items in rank order

#### Scenario: Unauthenticated

- **WHEN** a request has no valid access token
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

### Requirement: MCP tool core_search returns the same results as REST

The core SHALL register MCP tool `core_search` (scope `core:read`) with the REST parameters as arguments and the REST body as structured content, annotated read-only, non-destructive, idempotent and closed-world, with titles and snippets marked as untrusted content.

#### Scenario: Parity for the same user

- **WHEN** the same user searches `query=invoice` over REST and through `core_search` with equal scopes
- **THEN** both return identical items in identical order

#### Scenario: Denied over MCP

- **WHEN** Bob calls `core_search` for a term matching only Alice's private file
- **THEN** the tool result contains no items, exactly as the REST response for Bob

#### Scenario: Invalid arguments over MCP

- **WHEN** `core_search` is called with `limit: 500`
- **THEN** the tool returns an error result carrying problem type `urn:stube:problem:validation` and status 400

### Requirement: Search administration is REST-only

Search settings and reindex SHALL NOT be exposed as MCP tools. They are household administration that changes no user content: reindex rebuilds derived data and the language changes only stemming, so an agent gains nothing, while an MCP path would let `Agent` tokens trigger household-wide rebuilds.

#### Scenario: No admin tools listed

- **WHEN** an agent with scopes `core:read core:admin` calls `tools/list`
- **THEN** the list contains `core_search` and no tool for search settings or reindex

### Requirement: Discovery advertises search capabilities

`GET /.well-known/stube` SHALL include a top-level `search` object with `full_text: true`, `languages` and `semantic_spaces` (spaces with a registered query embedder, each with name and dimension; empty when none).

#### Scenario: No embedder

- **WHEN** no query embedder is registered
- **THEN** discovery shows `"semantic_spaces": []`

#### Scenario: Embedder registered

- **WHEN** an embedder for `clip-vit-b32` (768) is registered
- **THEN** discovery lists `{"name":"clip-vit-b32","dimension":768}` under `semantic_spaces`

### Requirement: Owners and admins can reindex the household

`POST /api/v1/search/reindex` (permission `manage` on the household, scope `core:admin`) SHALL start a run that re-reads every enabled search source (or one `type`) and returns 202 with the run's `id` and `state`. At completion, documents neither returned by the run nor written since it started SHALL be removed, except those of a module that is off or that the run did not page to the end.

#### Scenario: Reindex keeps live documents

- **WHEN** an admin starts a reindex and the run completes
- **THEN** every document the modules returned is searchable, including those whose revision did not change

#### Scenario: Write during the run survives

- **WHEN** a module indexes a new object while the run is paging and after the run's paging has passed it
- **THEN** the object is still searchable after the run completes

#### Scenario: Vanished document removed

- **WHEN** an indexed object is no longer returned by its module during the run
- **THEN** it is removed from the index at completion

#### Scenario: Member denied

- **WHEN** a member with role `member` posts a reindex
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and no run starts

#### Scenario: Retried with same Idempotency-Key

- **WHEN** an admin repeats the identical `POST` with the same `Idempotency-Key`
- **THEN** the response replays the same run `id` and no second run starts

#### Scenario: Purged and turned on again while a page is read

- **WHEN** Photos is turned off, purged and turned on again while a reindex reads a page of photos
- **THEN** no document of that page enters the index

#### Scenario: Module turned off and on again during a run

- **WHEN** a reindex does not page all of Photos, because Photos is off when the run starts or is turned off during it, and Photos is on again before the run completes
- **THEN** the photos that were in the index before the run are still there

#### Scenario: Concurrent reindex

- **WHEN** a run of the same scope that a person started is queued or running and another `POST` arrives with a new key
- **THEN** the response is 409 with problem type `urn:stube:problem:search:reindex-in-progress`

### Requirement: Reindex runs can be inspected by owners and admins

`GET /api/v1/search/reindex/{id}` SHALL report `queued`, `running`, `completed` or `failed` of a run that a person started to principals with `manage` on the household.

#### Scenario: Admin reads run

- **WHEN** an admin requests a run of their household
- **THEN** the response is 200 with its state

#### Scenario: Member denied

- **WHEN** a member with role `member` requests the run
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Run of another household

- **WHEN** an admin requests the ID of a run in a different household
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

### Requirement: Household deletion purges its index

When `dev.stube.core.household.deleted` is delivered, the core SHALL delete all search documents, tombstones, embeddings, pending submissions, settings and reindex runs of that household, independently of the household's jobs.

#### Scenario: Deleted household purged

- **WHEN** a household is deleted and its deletion event is processed
- **THEN** no row of that household remains in any search table, even if its pending jobs were cancelled

#### Scenario: Redelivered household deletion

- **WHEN** the same household deletion event is delivered twice
- **THEN** the second delivery succeeds and changes nothing
