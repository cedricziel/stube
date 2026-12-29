# Spec Delta: files-long-folders (tree)

## ADDED Requirements

### Requirement: Find a child by its name

`GET /api/files/v1/folders/{id}/children` and `files_list` SHALL take an optional `name` and then return only the child whose name equals it as names are compared for uniqueness, if the caller can view it.

#### Scenario: Another case

- **WHEN** a folder contains `Paperwork` and `Paperwork 2.pdf` and a member lists it with `name=PAPERWORK`
- **THEN** the page holds only `Paperwork`

### Requirement: Place changed children

`GET /api/files/v1/folders/{id}/children/placed` SHALL take 1 to 100 child IDs, `sort` and `order`, and return the children of the folder among them that the caller can view, in list order, each with the ID of the next child the caller can view or null. It SHALL leave out every other ID without saying why.

#### Scenario: A new file in the middle

- **WHEN** a folder lists `a`, `b`, `c` and a member asks to place `b`
- **THEN** the answer holds `b` with the ID of `c` as `next`

#### Scenario: Denied

- **WHEN** a member asks to place a file of another member's home and an ID that does not exist
- **THEN** the answer is 200 and holds neither

#### Scenario: Folder without view

- **WHEN** a member asks to place children of a folder they cannot view
- **THEN** the response is 404 with problem type `urn:stube:problem:not-found`
