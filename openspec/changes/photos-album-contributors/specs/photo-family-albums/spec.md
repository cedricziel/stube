# Spec Delta

## Purpose

Lets the owner of a shared album allow people in the household to add their own photos.

## ADDED Requirements

### Requirement: The owner chooses who may add

The owner SHALL share an album with an account or with everyone in the household except guests as `viewer`, the default, or as `contributor`, and SHALL change the role of a share without removing it. A person covered by two shares SHALL have the permissions of both. A `contributor` SHALL NOT rename or delete the album, change its order or cover, or share it.

#### Scenario: Let a member add

- **WHEN** owner A shares an album with member B as `contributor`
- **THEN** the response is 201 and B's list of shared albums holds it with `role` `contributor`

#### Scenario: Change the role

- **WHEN** A posts a share for B, who is a `viewer`, with role `contributor`, and later `viewer` again
- **THEN** one share exists throughout, with the same id and the last role

#### Scenario: Removed while the share screen was open

- **WHEN** A's Photos app lists B, another device of A removes B, and A chooses another role for B
- **THEN** the app says that B's access was removed and reads the shares again, and B has no access

#### Scenario: Changed while the share screen was open

- **WHEN** A chooses a role in the Photos app for a share that was changed since the app read it
- **THEN** the app asks A to check and choose again, and shows the role the share has

#### Scenario: Everyone may add

- **WHEN** A shares with everyone in the household as `contributor`, and B also has a `viewer` share by name
- **THEN** B may add

#### Scenario: The share screen says when the household gives more

- **WHEN** B has a `viewer` share by name and everyone in the household has a `contributor` share
- **THEN** B's row in the owner's share screen says that B can also add, through "Everyone in the household"

#### Scenario: A contributor cannot manage the album

- **WHEN** contributor B renames or deletes the album, changes its order or cover, or posts or lists its shares
- **THEN** the request is refused and nothing changes

#### Scenario: Not the owner

- **WHEN** a member other than the owner posts a `contributor` share for the album
- **THEN** the response is 403 `urn:stube:problem:forbidden` for someone who can view it and 404 `urn:stube:problem:not-found` otherwise

#### Scenario: A guest cannot add

- **WHEN** an account with a `contributor` share is made a guest
- **THEN** the album answers 404 `urn:stube:problem:not-found` to it

#### Scenario: Retried share

- **WHEN** the owner repeats the role change with the same `Idempotency-Key`
- **THEN** the response replays and one share exists

### Requirement: A contributor adds and takes back their own photos

A person with `add` SHALL add photos from their own library that they may pass on. Anyone who can view the album SHALL remove the photos they added, and nobody but the owner SHALL remove another person's photo. Nothing SHALL be copied.

#### Scenario: Add

- **WHEN** contributor B adds a photo B took
- **THEN** A and the other members of the audience see it with B's account id as `added_by`, and it counts towards B's storage only

#### Scenario: A photo they may only look at

- **WHEN** B adds a photo that was shared with B for viewing only
- **THEN** the id is skipped as `forbidden` and the album is unchanged

#### Scenario: A viewer cannot add

- **WHEN** viewer C adds a photo
- **THEN** the response is 403 `urn:stube:problem:forbidden`

#### Scenario: Someone without access

- **WHEN** member D, without a share, adds or removes a photo
- **THEN** the response is 404 `urn:stube:problem:not-found`

#### Scenario: Another person's photo

- **WHEN** contributor B removes a photo that A or C added
- **THEN** the id is skipped as `not-found` and the photo stays

#### Scenario: The owner removes any photo

- **WHEN** A removes a photo that B added
- **THEN** it leaves the album for everyone and stays in B's library

#### Scenario: Retried add

- **WHEN** B repeats an add or a removal with the same `Idempotency-Key`
- **THEN** the response replays and the album changed once

#### Scenario: A video

- **WHEN** B adds a video
- **THEN** it says who added it and is removed as a photo is

#### Scenario: REST and MCP agree

- **WHEN** B adds, lists and removes over MCP, and the same is done over REST
- **THEN** the answers, the added ids, the skip reasons and `added_by` are the same, and viewer C is refused both ways

### Requirement: Adding names who will see the photos

The album read SHALL tell a person who may add, the owner included, and no viewer, who else can view the album. The owner is told so for an unshared album too. Before a contributor adds photos, the screen SHALL name who can see the album now, say that the owner can share it with more people later, and say that originals carry their location. The owner widening the audience SHALL NOT ask contributors again.

#### Scenario: The add screen

- **WHEN** contributor B starts to add photos to A's album, shared with B and C
- **THEN** the screen names the owner and the others who can see it now, or "Everyone in the household", and says that A can share it with more people later

#### Scenario: The audience in the album read

- **WHEN** contributor B and viewer C read the album over REST and over MCP
- **THEN** B's answers name the same audience on both, and C's answers have none

#### Scenario: The owner adds to their own album

- **WHEN** A starts to add photos to an album of A's own that is not shared
- **THEN** the screen says that originals carry their location and names nobody

#### Scenario: The owner adds to a shared album

- **WHEN** A starts to add photos to A's own album that B can see
- **THEN** the screen names B and says that originals carry their location, without saying that A can share it later

#### Scenario: Shared with more people later

- **WHEN** A shares the album with D after B added photos
- **THEN** D sees B's photos without any step by B, and B can still remove them

#### Scenario: Someone who may not add

- **WHEN** viewer C opens the album
- **THEN** C is offered no add screen

### Requirement: An added photo follows the person who added it

A photo SHALL be shown to others only while the person who added it can view the album, may pass the photo on and has not hidden it. Setting that person to `viewer` SHALL NOT remove their photos.

#### Scenario: Turned back into a viewer

- **WHEN** A sets contributor B to `viewer`, and no other share lets B add
- **THEN** B's photos stay, B cannot add, and B can still remove them

#### Scenario: The household may still add

- **WHEN** A sets B's share to `viewer` while everyone in the household has a `contributor` share
- **THEN** B can still add

#### Scenario: Loses the share

- **WHEN** B's share is removed and no household share covers B
- **THEN** others no longer see B's photos and B gets 404 for the album; when A shares with B again they return

#### Scenario: Leaves the household or becomes a guest

- **WHEN** B leaves the household or is made a guest
- **THEN** others no longer see B's photos

#### Scenario: The right on a file is revoked

- **WHEN** B added a file that C let B edit, and C removes that right
- **THEN** others no longer see it

#### Scenario: Account deleted

- **WHEN** B's account is deleted
- **THEN** B's rows are gone from every album and no photo of anyone else is deleted

### Requirement: Identical photos appear once

A shared album SHALL show identical photos once, whoever added them. An add SHALL NOT reveal a photo the caller cannot see.

#### Scenario: Two people add the same picture

- **WHEN** B adds a picture and C then adds their own identical copy
- **THEN** C's answer is `already-present`, the album shows the picture once, and when B removes theirs it stays with C's name

#### Scenario: Added again

- **WHEN** C adds that copy a second time
- **THEN** the answer is `already-present` and C still has one row

#### Scenario: A copy leaves

- **WHEN** B and C added a picture, and the file of that asset is deleted while the owner, B and C each still hold an identical copy
- **THEN** B's and C's additions both remain

#### Scenario: An unseen copy

- **WHEN** A holds the picture in the album as a photo others do not see, and B adds an identical copy
- **THEN** the answer is `added`, as if A held none

## MODIFIED Requirements

### Requirement: An owner shares an album for looking

The owner of an album SHALL share it with accounts of household members or with everyone in the household except guests, as `viewer` or `contributor`, over `POST /api/v1/shares`, list its shares and remove them. Only the owner SHALL share. The household audience SHALL include people who join later, and the share screen SHALL say so. Other roles, groups, share links and guests SHALL NOT be offered or granted.

#### Scenario: Share with a member

- **WHEN** owner A shares an album with member B as `viewer`
- **THEN** the response is 201 and B finds the album under `filter=shared` with A's account id as `owner` (the name is in the household's member list) and `role` `viewer`

#### Scenario: A later member sees it

- **WHEN** the album is shared with everyone in the household and member C joins afterwards
- **THEN** C sees the album

#### Scenario: A guest sees nothing

- **WHEN** an album is shared with everyone in the household, or with an account that is or becomes a guest
- **THEN** the guest's album list does not hold it and reading it answers 404 `urn:stube:problem:not-found`

#### Scenario: A viewer cannot reshare

- **WHEN** viewer B posts a share or lists the shares of the album
- **THEN** the response is 403 `urn:stube:problem:forbidden`

#### Scenario: Someone without access

- **WHEN** member C, without a share, reads the album or posts a share for it
- **THEN** the response is 404 `urn:stube:problem:not-found`

#### Scenario: Links are refused

- **WHEN** the owner posts a share link for the album
- **THEN** the response is 400 `urn:stube:problem:validation` and no link exists

#### Scenario: Retried share

- **WHEN** the owner repeats the share with the same `Idempotency-Key`
- **THEN** the response replays and one share exists

### Requirement: A viewer looks and does not change

A viewer SHALL read the album, list its photos and read their thumbnails, previews, motion and originals, over REST and, for the album reads, MCP with the same results. A viewer SHALL NOT add photos, change the album or another person's photos or their state, SHALL NOT receive file names or paths of photos outside their library, a download's headers included, and SHALL be able to leave a share that names their account. A shared photo SHALL NOT appear in the viewer's timeline, search or lookup through the album.

#### Scenario: A photo shared directly keeps its name private too

- **WHEN** a person with no library right on a photo reads or downloads it, whether they reach it through an album or a direct share
- **THEN** the name they get says when it was taken, not what the owner called the file

#### Scenario: View and download

- **WHEN** viewer B opens the album
- **THEN** B sees its photos and videos and can download an original

#### Scenario: The download name

- **WHEN** B downloads the original of `private-name.HEIC`, taken 2026-07-12 10:00:00, seen only through the album
- **THEN** `Content-Disposition` names `2026-07-12_100000.heic` and no response header holds `private-name`

#### Scenario: Changes are refused

- **WHEN** viewer B renames the album, adds a photo, removes one that B did not add or sets a favourite on a photo seen only through it
- **THEN** nothing changes

#### Scenario: Not in the timeline

- **WHEN** B's timeline, search and lookup are read
- **THEN** none of them holds a photo that B sees only through the album

#### Scenario: REST and MCP agree

- **WHEN** B reads the album and its photos over REST and over MCP
- **THEN** both return the same album, photos and counts, and a member without a share gets `not-found` from both

#### Scenario: A photo the viewer hid

- **WHEN** a viewer who added nothing has hidden a photo of the album
- **THEN** the album does not list it for them, and its card neither counts it nor uses it as the cover

### Requirement: A shared album is left behind without an owner

When the owner of a shared album leaves, the album SHALL keep its audience and have no owner. Of the owner's photos it SHALL keep only those whose files are in the leaver's home; other people's photos SHALL follow the rule for added photos. Nobody SHALL add a person or a photo to it. An unshared album SHALL NOT become visible to anyone.

#### Scenario: The audience keeps looking

- **WHEN** A, who shared an album of A's own photos with B, leaves
- **THEN** B sees the same photos, and a household owner outside the audience gets 404 `urn:stube:problem:not-found` for the album and its photos

#### Scenario: A third person's photo is withdrawn

- **WHEN** A's shared album holds a photo of C's file that A added and could edit, and A leaves
- **THEN** the photo is in nobody's view of the album, and C's own library is unchanged

#### Scenario: A contributor's photos stay

- **WHEN** A leaves a shared album that B added photos to
- **THEN** the audience still sees B's photos, B can remove them and nobody can add

#### Scenario: C revokes after A has left

- **WHEN** C removes a share that had let A edit that file, after A has left
- **THEN** B cannot read the photo through the album

#### Scenario: Nothing is added

- **WHEN** a household owner, a viewer or a contributor shares the left-behind album or adds a photo to it
- **THEN** the request answers 403 `urn:stube:problem:forbidden`, or 404 `urn:stube:problem:not-found` for someone who cannot see the album, and nothing changes

#### Scenario: Unshared album and private photos

- **WHEN** A leaves
- **THEN** nobody, a household owner included, sees A's unshared albums or private photos

### Requirement: The owner chooses any photo of the album as its cover

The owner SHALL be able to choose as cover any photo the album shows them, those others added included. A contributor SHALL NOT choose it. While the chosen photo is not shown in the album, the album SHALL show the newest photo and no answer SHALL name the chosen one. A photo that leaves for good SHALL clear the choice.

#### Scenario: A photo someone else added

- **WHEN** A chooses a photo B added as the cover
- **THEN** A, B and every viewer who sees that photo see it as the cover

#### Scenario: A contributor tries

- **WHEN** contributor B sends a cover
- **THEN** B gets 404 and the choice is unchanged

#### Scenario: Out of sight for a while

- **WHEN** the chosen photo is in the trash, or B's share is removed or B becomes a guest
- **THEN** the newest photo shows, also beside an identical copy of the chosen one, `cover_chosen` is false and the chosen ID is in no answer, to A either; when the photo is shown again it is the cover again

#### Scenario: A new choice meanwhile

- **WHEN** A chooses another photo, or clears the cover, while the chosen one is out of sight
- **THEN** the old choice is gone and does not return with its photo

#### Scenario: Gone for good

- **WHEN** the chosen photo is removed from the album, deleted permanently, or its adder's account is deleted
- **THEN** the choice is cleared and the newest photo is used

### Requirement: An album says whether its cover was chosen

The album detail SHALL carry `cover_chosen`: true when the album shows the photo the owner chose, or the caller's identical copy in its place while the chosen photo is shown to them, and false otherwise. A chosen photo the caller is not shown SHALL count as no choice.

#### Scenario: Back to the newest photo

- **WHEN** A clears a chosen cover
- **THEN** `cover_chosen` is false, although `cover` may be the same photo as before

