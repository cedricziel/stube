# Spec Delta

## Purpose

Makes photos, videos and albums findable by text, place, camera, people and (when photo-intelligence is installed) by meaning, through the core search service, and defines the hook photo-intelligence implements to supply embeddings.

## ADDED Requirements

### Requirement: Assets and albums are search documents

Photos SHALL declare search sources for `photos/asset` and `photos/album` (permission `view`) and submit a document in every changing transaction. Asset documents SHALL hold description, file name (no folder path), place names, camera and capture month, and no person names or ids; facets `kind`, `year`, `country`, `camera`; and the embedding when present and `semantic_search` is on. Motion partners and trashed assets SHALL not be returned.

#### Scenario: Find by place

- **WHEN** a member searches "Ljubljana" through `GET /api/v1/search`
- **THEN** their visible photos geocoded to Ljubljana are returned as `photos/asset` results

#### Scenario: Guest cannot find photos by person name

- **WHEN** a guest who can view photos of the person "Grandma" searches "Grandma"
- **THEN** no `photos/asset` result matches on the name and no result carries a person id, because asset documents hold no person data

#### Scenario: Invisible photo

- **WHEN** a member searches a word that appears only in another member's private photo description
- **THEN** no result is returned for it

#### Scenario: Deleted asset

- **WHEN** an asset's file is deleted
- **THEN** the asset disappears from search after the core search service processes `dev.stube.photos.asset.deleted`

### Requirement: Photos search facade

`GET /api/photos/v1/search` and `photos_search` SHALL query core search restricted to `photos/asset` with the caller's principal, modes `auto`, `lexical` and `semantic`, and filters `kind`, `from`, `to`, `person` and `country`, SHALL drop the caller's hidden assets, and SHALL return timeline items with the core cursor. Core search problems SHALL be returned unchanged.

#### Scenario: Lexical search

- **WHEN** a member searches `q=beach&mode=lexical`
- **THEN** the items are visible assets matching "beach", each with `thumbhash` and thumbnail version

#### Scenario: Semantic search without photo-intelligence

- **WHEN** no intelligence implementation is installed and a member sends `mode=semantic`
- **THEN** the response is 400 with problem type `urn:stube:problem:search:semantic-unavailable`

#### Scenario: Semantic search with photo-intelligence

- **WHEN** photo-intelligence provides space `photos-clip` and a member searches `q=dog on a beach&mode=semantic`
- **THEN** visible assets are ranked by embedding similarity even if no text field contains those words

#### Scenario: Hidden assets excluded

- **WHEN** the caller hid a matching asset
- **THEN** it is not in the caller's results

#### Scenario: Link principal

- **WHEN** a share-link principal calls the search
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Parity

- **WHEN** a member calls `photos_search` with `{"q": "beach"}` and `GET /api/photos/v1/search?q=beach`
- **THEN** both return the same asset ids in the same order

### Requirement: Intelligence hook

The photos crate SHALL define `PhotoIntelligence`, the only coupling to photo-intelligence: `preview_ready()` with the household's wants when a preview is stored, `asset_deleted()`, search-document extras, named face regions, the person filter and the status section. Photo-intelligence SHALL touch Photos data only through `PhotosStore`. Without an implementation everything but semantic search and people SHALL work.

#### Scenario: Preview triggers analysis

- **WHEN** an asset's preview is stored in a household with `face_recognition` off
- **THEN** the implementation's `preview_ready` is called with `faces` not wanted, in the same transaction

#### Scenario: Hook failure

- **WHEN** the implementation's `preview_ready` fails
- **THEN** the asset does not become ready and the job is tried again

#### Scenario: Preview of another household

- **WHEN** photo-intelligence asks `PhotosStore` in one household for the preview of an asset of another household, or of an asset in the trash
- **THEN** the answer is `not-found`

#### Scenario: Extras reach search

- **WHEN** photo-intelligence stores an embedding for an asset
- **THEN** the asset's search document is submitted again in the same transaction with the embedding from `document_extras`, without a person's name, and the asset keeps its revision, so no client loads it again

#### Scenario: Wrong dimension

- **WHEN** `document_extras` returns a 768-component vector for a space declared with dimension 512
- **THEN** the document is submitted without the embedding and the mismatch is logged

#### Scenario: No implementation

- **WHEN** the server is built without the `intelligence` feature
- **THEN** `GET /api/photos/v1/status` reports `intelligence` as null and every other Photos endpoint works

#### Scenario: Semantic search turned off

- **WHEN** a household admin sets `semantic_search` to false
- **THEN** `preview_ready` is called with `embedding` false, and the embeddings are removed from the asset documents without a reindex

### Requirement: Status endpoint

`GET /api/photos/v1/status` and `photos_status` SHALL be the one Photos status endpoint: household settings in effect, geocoding availability, stored derivative formats, pending and failed counts of the caller's library, and an `intelligence` section filled by the hook's `status` (null without an implementation).

#### Scenario: Intelligence section

- **WHEN** photo-intelligence is installed and its worker is down
- **THEN** the status contains the `intelligence` section as the hook returns it, and the rest of the status is unaffected

#### Scenario: Processing backlog

- **WHEN** a member's 12 newest uploads are still pending
- **THEN** the status reports `pending: 12` for that member

#### Scenario: Unauthenticated

- **WHEN** the request has no credentials
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Parity

- **WHEN** a member calls `photos_status` and the REST endpoint
- **THEN** both return the same values
