# Spec Delta

## ADDED Requirements

### Requirement: Home

Hub SHALL start on a Home tab, first in the bar, with a greeting, the date, the household and its switcher, and a tile for each enabled app and Search. It SHALL show unseen album photos and recently changed files only as far as the person may view them, hide a part that is empty or unreadable, drop everything on a household or account change, and still open links, shares and notices at their target.

#### Scenario: Opening Hub

- **WHEN** a member opens Hub
- **THEN** Home shows the greeting, the household and a tile for each enabled app and Search, and no tile for an app that is off

#### Scenario: A part cannot be read

- **WHEN** the albums or recent files read fails, or returns 403 `urn:stube:problem:forbidden`
- **THEN** that part is absent and the greeting and tiles stay

#### Scenario: Household switch

- **WHEN** the member switches household while Home is reading
- **THEN** nothing of the old household stays or appears

#### Scenario: Access withdrawn

- **WHEN** an album or file is no longer shared with the member and Home is read again
- **THEN** it is not shown
