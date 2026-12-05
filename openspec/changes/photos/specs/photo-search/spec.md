# Spec Delta

## Purpose

Makes photos, videos and albums findable by text, place, camera, people and (when photo-intelligence is installed) by meaning, through the core search service, and defines the hook photo-intelligence implements to supply embeddings.

## ADDED Requirements

### Requirement: Assets and albums are search documents

Photos SHALL declare search sources for `photos/asset` and `photos/album` (permission `view`) and submit a document in every changing transaction. Asset documents SHALL hold description, file name, folder, place names, camera, person names and capture month; facets `kind`, `year`, `country`, `camera`, `person`; and the embedding when present and `semantic_search` is on. Motion partners and trashed assets SHALL not be returned.

#### Scenario: Find by place

- **WHEN** a member searches "Ljubljana" through `GET /api/v1/search`
- **THEN** their visible photos geocoded to Ljubljana are returned as `photos/asset` results

#### Scenario: Find by person name

- **WHEN** a member searches "Grandma"
- **THEN** visible photos with a face assigned to the person "Grandma" are returned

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

The photos crate SHALL define the `PhotoIntelligence` extension point: an optional embedding space and face model, its own contributions, and a call with the household's wants in the transaction that stores a preview. Embeddings and faces SHALL enter only through `PhotosStore`, which validates the space and dimension, re-submits the search document and never overwrites manual or rejected faces. Without an implementation everything but semantic search and people SHALL work.

#### Scenario: Preview triggers analysis

- **WHEN** an asset's preview is stored in a household with `semantic_search` on and `face_recognition` off
- **THEN** the implementation is called with `embedding` wanted and `faces` not wanted, in the same transaction

#### Scenario: Wrong dimension

- **WHEN** an implementation stores a 768-component vector for a space declared with dimension 512
- **THEN** the store call fails with a validation problem and nothing is stored

#### Scenario: Embedding reaches search

- **WHEN** an embedding is stored for an asset
- **THEN** the asset's search document is re-submitted with the embedding at a higher revision

#### Scenario: No implementation

- **WHEN** the server is built without the `intelligence` feature
- **THEN** `GET /api/photos/v1/status` reports `semantic` and `faces` as null and every other Photos endpoint works

#### Scenario: Semantic search turned off

- **WHEN** a household admin sets `semantic_search` to false and reindexes
- **THEN** no embedding is requested for new assets and asset documents carry no embeddings

### Requirement: Status endpoint

`GET /api/photos/v1/status` and `photos_status` SHALL report the intelligence capabilities, the household settings in effect, whether geocoding is available, the stored derivative formats, and the numbers of pending and failed assets in the caller's library.

#### Scenario: Processing backlog

- **WHEN** a member's 12 newest uploads are still pending
- **THEN** the status reports `pending: 12` for that member

#### Scenario: Unauthenticated

- **WHEN** the request has no credentials
- **THEN** the response is 401 with problem type `urn:stube:problem:unauthenticated`

#### Scenario: Parity

- **WHEN** a member calls `photos_status` and the REST endpoint
- **THEN** both return the same values
