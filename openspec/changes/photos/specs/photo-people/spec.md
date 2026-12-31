# Spec Delta

## Purpose

Connects Photos to the persons and faces that photo-intelligence owns: the household face settings, the `person=` filter on Photos listings, and face names in XMP sidecars and exports, all through the in-crate `PhotoIntelligence` hook. Person and face data, endpoints, tools and events are specified by photo-intelligence.

## ADDED Requirements

### Requirement: Household face and semantic settings

Photos SHALL declare the household settings `face_recognition` (default false) and, once photos can be found by a description, `semantic_search` (default true), changeable only by principals with `core/household#manage` through core settings, and SHALL pass them to the intelligence hook as the wants of each `preview_ready` call.

#### Scenario: Default off

- **WHEN** a new household indexes 500 photos with photo-intelligence installed
- **THEN** every `preview_ready` call carries `faces` false

#### Scenario: Member cannot turn faces on

- **WHEN** a member without `manage` patches `face_recognition` to true
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

#### Scenario: Retried settings change

- **WHEN** an admin sends the same settings patch twice with `Idempotency-Key: "f1"`
- **THEN** the second response replays the first

### Requirement: Photos declares no person or face data

Photos SHALL NOT declare the `photos/person` authorization type, a person resolver, person events, person or face endpoints, person or face MCP tools, or tables for persons, faces or embeddings; these are photo-intelligence's, and Photos SHALL reach them only through the `PhotoIntelligence` hook.

#### Scenario: Contribution check

- **WHEN** the server starts with Photos built without the `intelligence` feature
- **THEN** no `photos/person` type, no `/api/photos/v1/persons` route and no person tool is registered

### Requirement: Person filter

The timeline's buckets and bucket contents, `GET /api/photos/v1/assets`, `GET /api/photos/v1/search` and the MCP tools matching the last two SHALL accept `person=<person global id>` and SHALL return only assets that the hook reports for that person and the caller. A person not visible to the caller, or any person when no intelligence implementation is installed, SHALL answer 404 with problem type `urn:stube:problem:not-found`.

#### Scenario: Photos of Grandma

- **WHEN** a member filters by the person "Grandma" who appears in 300 household photos, 40 of which the member can view
- **THEN** the response contains those 40 assets only

#### Scenario: Guest

- **WHEN** a guest filters by a person
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`, because guests do not see persons

#### Scenario: Without photo-intelligence

- **WHEN** the server has no intelligence implementation and a member sends `person=`
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`

#### Scenario: REST and MCP agree

- **WHEN** a member calls `photos_list_assets` with `{"person": "<id>"}` and the REST endpoint with the same filter
- **THEN** both return the same asset ids

### Requirement: Timeline of a person

With `person=`, the timeline SHALL also list photos the caller sees only through an album shared with them, and those in the caller's archive. It SHALL refuse `view` together with `person`.

#### Scenario: A person in a shared album

- **WHEN** Bob opens the timeline of Anna, who is in three of Alice's photos, and one of them is in an album Alice shared with him
- **THEN** he gets that one photo

#### Scenario: An archived photo

- **WHEN** Bob archived a photo of Anna and opens her timeline
- **THEN** he gets that photo too

#### Scenario: A person and a view

- **WHEN** Bob asks for `person=<Anna>&view=archive`
- **THEN** the response is 400 with problem type `urn:stube:problem:validation`

### Requirement: Named faces reach sidecars and exports

When the hook reports named faces for an asset, Photos SHALL write them as MWG 2.0 face regions (`mwg-rs:Regions`, type `Face`, `mwg-rs:Name`) into the asset's Stube XMP sidecar and into the exported album sidecars, and SHALL rewrite the sidecar when the hook reports a change of names. Named MWG regions read from imported XMP SHALL be handed to the hook, and Photos SHALL store no faces itself.

#### Scenario: Rename reaches the sidecar

- **WHEN** photo-intelligence reports that a person on 12 assets was renamed to "Grandma"
- **THEN** within a minute the 12 Stube sidecars contain an MWG face region named "Grandma"

#### Scenario: Lightroom face names

- **WHEN** an image's sidecar file has an MWG region named "Ana"
- **THEN** the hook receives the region for that asset during extraction

#### Scenario: Without photo-intelligence

- **WHEN** no implementation is installed
- **THEN** sidecars and exports contain no face regions
