## ADDED Requirements

### Requirement: Search Music by title

The Apple TV SHALL let a viewer search the authorized Music track list by title using the existing `listTracks` `q` query, keeping typed text local until submission and returning to the unfiltered title order when cleared.

#### Scenario: Submit a title search

- **WHEN** a viewer types a title or part of one and submits it with the remote
- **THEN** the TV sends the trimmed submitted text as `q` with title sort, resets the results and cursor, and shows only the matching authorized tracks returned by the server

#### Scenario: Keep typing local

- **WHEN** the viewer edits the search field without submitting
- **THEN** the current results and paging state stay unchanged and no request is sent for the draft text

#### Scenario: Clear the search

- **WHEN** the viewer selects Clear or submits only whitespace
- **THEN** the draft is cleared, `q` is omitted, and the first unfiltered page in title order replaces the search results

#### Scenario: Page and retry a search

- **WHEN** a submitted search has another page or a request fails
- **THEN** Load more and Try again send the same trimmed query and preserve the cursor or page that failed

#### Scenario: New search discards stale results

- **WHEN** the viewer submits a new search or clears while an earlier search request is in flight
- **THEN** the earlier results and cursor are discarded, its late success or failure cannot change the newer results, and only the newer search answers appear

#### Scenario: No matching tracks

- **WHEN** an active title search finishes with no matches
- **THEN** the TV shows an empty state that names the search while Clear remains available, distinct from an empty library

#### Scenario: Remote focus reaches search controls

- **WHEN** a viewer uses the remote on the Music shelf
- **THEN** the search field, Search and Clear controls are reachable and operable with focus, and selecting a result still opens Now Playing

#### Scenario: Access refused during search

- **WHEN** a search or page request returns 401 `urn:stube:problem:unauthenticated` or 403 `urn:stube:problem:forbidden`
- **THEN** the app discards the session and displays no household tracks or search results

#### Scenario: No persistent history

- **WHEN** the viewer signs out or relaunches the app
- **THEN** the Music shelf starts with no saved search text or history

#### Scenario: Focus the next page

- **WHEN** Load more returns new tracks
- **THEN** focus moves to the first new result after excluding duplicates, without changing the submitted title
