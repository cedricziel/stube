# Spec Delta

## ADDED Requirements

### Requirement: Leave album works however the album reaches the member

"Leave album" SHALL first leave the household share and then end every share by name that reaches the member, so that a failure in between is repaired by leaving again. The album and what only it gave the member SHALL then be gone from the member's lists, search and reads. The member's own timeline SHALL be unchanged.

#### Scenario: Shared with everyone

- **WHEN** B leaves an album shared with everyone in the household
- **THEN** it is not under "Shared with me" or in B's search, its photos B holds no other way answer 404, and the owner and C see it as before

#### Scenario: Shared by name and with everyone

- **WHEN** B holds both and leaves
- **THEN** B no longer sees the album

#### Scenario: Interrupted in between

- **WHEN** the household share was left and removing B's named share fails
- **THEN** B still sees the album through the named share, and leaving again ends it

#### Scenario: Added again by the owner

- **WHEN** the owner shares the album with B by name after B left
- **THEN** B sees it, and others see the photos B had added

### Requirement: The leaver's added photos are kept

Leaving SHALL keep the rows of the photos the member added and SHALL delete no photo. Others SHALL stop seeing those photos until the member can view the album again, as after leaving a share by name.

#### Scenario: A contributor leaves

- **WHEN** contributor B leaves an album shared with everyone
- **THEN** the other people no longer see B's photos, B's library is unchanged, and the photos return when the owner shares with B by name

### Requirement: The dialog says what leaving does

The web app SHALL ask before leaving, naming the album and how many of the member's photos others will no longer see. For a left-behind album it SHALL say that leaving cannot be undone.

#### Scenario: The household share

- **WHEN** B chooses "Leave album" on an album shared with everyone
- **THEN** the dialog says B will no longer see it, says how many photos B added that others will no longer see, and offers "Leave", not only "Close"

#### Scenario: A left-behind album

- **WHEN** the album's owner has left the household
- **THEN** the dialog says nobody can add B again

#### Scenario: It fails

- **WHEN** the request fails
- **THEN** the dialog stays open with the problem's title, and the member can try again
