## ADDED Requirements

### Requirement: Act on photos picked inside an album

Inside an album, Photos web SHALL let a signed-in member pick any photo and SHALL offer **Add to album**, **Download** and **Remove from album**. An action that does not apply to every picked photo SHALL stay visible, disabled, with a short reason: a member adds only their own photos elsewhere and removes only what they may. Download SHALL follow the Library; the whole album's button, or on a narrow window its menu entry, SHALL read **Download album**. A link session SHALL get none of this.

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
- **AND** the action for the whole album is named Download album

#### Scenario: A link visitor

- **WHEN** someone opens an album through a link
- **THEN** there is nothing to pick and no Add to album

### Requirement: Keep what could not be added picked

When an album takes only some of the picked photos, Photos web SHALL say how many were added and how many could not be, and SHALL keep the latter picked, in the Library as inside an album. A photo the album already held is not a failure. The sentence SHALL be visible as well as spoken, once: after a full add in the host's notice, after a partial one under the selection bar until the choice changes.

#### Scenario: A partly failed add from the Library

- **WHEN** B adds three photos from the Library and the album refuses two
- **THEN** the page says 1 was added and 2 could not be, and the two stay picked

#### Scenario: Already there

- **WHEN** the only photos skipped were already in the album
- **THEN** select mode ends and the page shows what happened

### Requirement: Show the result of actions on picked photos

When a removal from an album, a favourite or an archive of the picked photos is answered, Photos web SHALL show its sentence in the host's notice. When the request fails, it SHALL keep the choice and show why under the selection bar, or in the notice when select mode was left meanwhile. A single photo's action shows on its tile; only its failure SHALL take a notice. Each sentence SHALL be spoken once.

#### Scenario: An answered action

- **WHEN** B favourites two picked photos, one of which is gone
- **THEN** the notice says one was favourited and one is no longer available

#### Scenario: A failed action

- **WHEN** removing B's picked photos fails
- **THEN** they stay picked and the reason stands under the bar

#### Scenario: A failed single action

- **WHEN** removing one photo from its menu fails
- **THEN** the notice says why

### Requirement: Keep an album's actions few

Above an open album, Photos web SHALL show **Add photos** and **Share** as buttons, and **Edit album**, **Download album** and **Leave album** in one menu named **More album actions**, each only for a member who may do it. **Back to Albums** SHALL be there only where no sidebar leads back. Below the compact breakpoint it is an arrow, and the actions stand on one line. A dialog opened from the menu SHALL return focus to the menu's button. The window SHALL be named after the album too.

#### Scenario: The owner on a phone

- **WHEN** A opens their album on a 320 px window
- **THEN** there is one row with Back to Albums, Add, Share and More album actions, and the menu offers Edit album and Download album

#### Scenario: The owner beside the sidebar

- **WHEN** A opens their album on a 1280 px window
- **THEN** there are Add photos, Share and More album actions, and "All albums" in the sidebar leads back

#### Scenario: A viewer on a phone

- **WHEN** B, who may only look, opens a shared album on a 390 px window
- **THEN** there are Back to Albums and More album actions, and the menu offers Download album and Leave album
