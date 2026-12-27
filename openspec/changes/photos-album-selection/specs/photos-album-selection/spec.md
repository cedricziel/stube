## ADDED Requirements

### Requirement: Act on photos picked inside an album

Inside an album, Photos web SHALL let a signed-in member pick any photo they see and SHALL offer **Add to album**, **Download** and **Remove from album** for the choice. An action that does not apply to every picked photo SHALL stay visible but disabled, with a short reason: a member adds to another album only their own photos, and removes only what they may remove. Download SHALL follow the Library where it is offered. A link session SHALL get none of this.

#### Scenario: Add my own photos to another album

- **WHEN** B picks two photos they added to A's album, chooses Add to album and picks another album
- **THEN** both are added, the page says so and select mode ends

#### Scenario: Someone else's photo is picked

- **WHEN** B, who may add to A's album, picks a photo A added
- **THEN** Download is offered, and Add to album and Remove from album are disabled with a reason

#### Scenario: The owner picks a contributor's photo

- **WHEN** A picks a photo B added to A's album
- **THEN** Remove from album works and Add to album is disabled with a reason

#### Scenario: Some photos could not be added

- **WHEN** the album takes one of three picked photos and refuses two
- **THEN** the page says how many were added and how many could not be, and the two stay picked

#### Scenario: Download the choice

- **WHEN** B picks two photos, one of them A's, and chooses Download
- **THEN** a ZIP of both is requested by their ids

#### Scenario: A link visitor

- **WHEN** someone opens an album through a link
- **THEN** there is nothing to pick and no Add to album
