# Spec Delta

## Purpose

Tells the people who share an album that photos were added to it, once per burst, without revealing anything to somebody who cannot see the album.

## ADDED Requirements

### Requirement: One notice per album and quiet period

When photos first appear in an album that is shared with an account or the household, Photos SHALL send one notification per recipient after no photo has newly appeared for 15 minutes, and at the latest 2 hours after the first. It SHALL NOT send one per photo.

#### Scenario: A burst

- **WHEN** A adds twelve photos to an album shared with B, one minute apart
- **THEN** B has one notification, "12 new photos", 15 minutes after the last

#### Scenario: Adding that does not stop

- **WHEN** photos keep appearing every ten minutes for three hours
- **THEN** B is told 2 hours after the first, and again for those that appeared later

#### Scenario: The job runs twice

- **WHEN** the job for one period is retried after it sent
- **THEN** each recipient still has one notification for that period

#### Scenario: Sharing an album with photos in it

- **WHEN** an album is shared and nothing is added afterwards
- **THEN** no notification is sent

### Requirement: Who is told, and about what

The recipients SHALL be the household's accounts that can view the album when the notification is sent, the owner included. Each recipient's count SHALL be the photos of that period that another account added, that the album still shows and that appeared after the recipient last looked at the album. A count of zero SHALL send nothing. Looking SHALL NOT be revealed to anybody else.

#### Scenario: Own photos

- **WHEN** B adds photos to A's album
- **THEN** A is told and B is not

#### Scenario: Already looked

- **WHEN** B opened the album after the photos appeared and before the notification was due
- **THEN** B is not told

#### Scenario: Taken out again

- **WHEN** every photo of a period is removed before the notification is due
- **THEN** nobody is told

#### Scenario: No access

- **WHEN** C cannot view the album, was removed from its share or left its household share before the notification is due
- **THEN** C has no notification

#### Scenario: Link visitors

- **WHEN** an album is shared by link only
- **THEN** nobody is told

#### Scenario: Module or category off

- **WHEN** the household turned Photos off, or the recipient turned the category off
- **THEN** no notification is stored for them

### Requirement: Being given an album tells the person

On `dev.stube.core.share.created` for a `photos/album`, Photos SHALL notify, with kind `photos.album-shared` in category `sharing`, each account in the event's `newly_viewing` that can view the album, except the sharer. The title SHALL be "An album was shared with you", the subject the album, the actor the sharer and `dedup_key` the share id.

#### Scenario: Shared with one person

- **WHEN** A shares album X with B
- **THEN** B has one notice with subject X and actor A, whose stored text names neither

#### Scenario: Shared with everyone

- **WHEN** A shares X with the whole household, which B could already view and C could not
- **THEN** C has one notice, and A and B have none

#### Scenario: Role changed

- **WHEN** A changes B's share of X from viewer to contributor
- **THEN** nobody is told

#### Scenario: Joins later

- **WHEN** somebody joins the household after X was shared with it
- **THEN** they have no notice about that share

#### Scenario: Redelivered event

- **WHEN** the same `share.created` event is delivered twice
- **THEN** each recipient has one notice

### Requirement: Looking at the album reads its notices

When Photos records a member's visit to an album, it SHALL mark that member's notifications about the album read, in the same transaction.

#### Scenario: Opened the album

- **WHEN** B has an unread "12 new photos" notice about album A and B's visit to A is recorded
- **THEN** the notice is read and `unread_count` does not count it

#### Scenario: Somebody else looked

- **WHEN** the owner visits A
- **THEN** B's notice stays unread

### Requirement: The notice names nothing by itself

The notification SHALL be of kind `photos.album-photos` in category `photos-albums` ("New photos in shared albums", in-app on by default), with the album as subject, the title "1 new photo" or "N new photos" and an empty body. `actor` SHALL be the adder when exactly one account added the counted photos, and `null` otherwise. No stored text SHALL contain an album's or a person's name.

#### Scenario: What the recipient reads

- **WHEN** B lists notifications
- **THEN** the item says "12 new photos", its subject carries the album's current name and opens the album, and its actor carries A's name

#### Scenario: Access removed later

- **WHEN** B's access to the album is removed after the notification was stored
- **THEN** B's list holds neither the item nor the album's name, and `unread_count` does not count it

#### Scenario: Same outcome over MCP

- **WHEN** an agent acting for B calls `core_list_notifications` before and after the access is removed
- **THEN** it returns what `GET /api/v1/notifications` returns for B both times

#### Scenario: Another household

- **WHEN** B also belongs to another household and lists there
- **THEN** no item or count of this album appears

#### Scenario: Album deleted

- **WHEN** the owner deletes the album
- **THEN** its notifications are deleted

#### Scenario: Several adders

- **WHEN** A and C both added photos of one period and B lists
- **THEN** the item has `actor: null`
