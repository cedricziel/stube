# Spec Delta

## Purpose

Lets a household member share an album with people in the household, who look at it.

## ADDED Requirements

### Requirement: An owner shares an album for looking

The owner of an album SHALL share it with accounts of household members or with everyone in the household except guests, as `viewer`, over `POST /api/v1/shares`, list its shares and remove them. Only the owner SHALL share. The household audience SHALL include people who join later, and the share screen SHALL say so. Other roles, groups, share links and guests SHALL NOT be offered or granted.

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

#### Scenario: The owner is made a guest

- **WHEN** owner A is made a guest of the household
- **THEN** A can neither read, list, change, delete nor share the album, nor list or remove its shares, the people it was shared with keep seeing it, it is not listed as left behind, and making A a member again restores all of it

### Requirement: A viewer looks and does not change

A viewer SHALL read the album, list its photos and read their thumbnails, previews, motion and originals, over REST and, for the album reads, MCP with the same results. A viewer SHALL NOT change the album, its photos or their state, SHALL NOT receive file names or paths, a download's headers included, and SHALL be able to leave a share that names their account. A shared photo SHALL NOT appear in the viewer's timeline, search or lookup through the album.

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

- **WHEN** viewer B renames the album, adds or removes a photo or sets a favourite on a photo seen only through it
- **THEN** the request is refused and nothing changes

#### Scenario: Not in the timeline

- **WHEN** B's timeline, search and lookup are read
- **THEN** none of them holds a photo that B sees only through the album

#### Scenario: REST and MCP agree

- **WHEN** B reads the album and its photos over REST and over MCP
- **THEN** both return the same album, photos and counts, and a member without a share gets `not-found` from both

### Requirement: Only what the owner may pass on is shown

The album SHALL show others a photo only while its owner holds `edit` on the photo's file. A right to share that comes from managing the household SHALL NOT count, and a photo the owner has hidden SHALL NOT be shown. The owner SHALL keep seeing every photo of the album, and the share screen SHALL say how many of them others do not see. When the owner loses or gains that right, what others see SHALL follow.

#### Scenario: The owner's list says which albums are shared

- **WHEN** A shares an album and returns to the list of their own albums
- **THEN** that album's entry reads "Shared" beside its number of items

#### Scenario: Shared photos are there at once

- **WHEN** the owner shares an album that holds photos, or adds a photo to a shared one
- **THEN** the people it is shared with see the photos within a few seconds, also while a check after file changes is waiting

#### Scenario: A view-only photo is not passed on

- **WHEN** A's album holds three photos of which one A can only view, and A shares it with B
- **THEN** B sees two, A sees three, and A's share screen says that one photo is not shown to others

#### Scenario: A household manager cannot pass on what they may only look at

- **WHEN** member C shares a photo with manager M for viewing only, M adds it to M's album and shares the album with B
- **THEN** B does not see the photo, and M's share screen counts it as not shown to others

#### Scenario: The right is revoked

- **WHEN** C revokes A's share of the folder that holds a photo in A's shared album
- **THEN** after the curation check B gets 404 for that photo and A's count of photos not shown to others goes up

#### Scenario: The right expires

- **WHEN** A's right on the file expires without an event
- **THEN** B loses the photo within one hour

### Requirement: A viewer learns nothing about other copies

A shared album SHALL show each identical photo once. What a viewer receives SHALL be the same whether or not anyone else holds a copy of a shown photo.

#### Scenario: The viewer has their own copy

- **WHEN** B holds an identical copy of a photo in the album that B sees
- **THEN** the album shows that photo once, B's own copy stays in B's timeline, and the album's items, counts and ETag are the same as for a viewer without a copy

#### Scenario: The owner holds two copies

- **WHEN** A's album holds a photo A has twice
- **THEN** B sees it once and learns the file name of neither

### Requirement: Access ends at the next request

After a share is removed, a viewer leaves it, a photo is removed, trashed or deleted, or the album is deleted, every request of the viewer for what only that access gave them SHALL answer 404 `urn:stube:problem:not-found`. A photo the viewer also holds through another shared album or their own library stays readable. Derivatives served to a caller who holds the photo only through an album SHALL NOT be cacheable without revalidation.

#### Scenario: Unshare

- **WHEN** A removes B's share and B's client asks for a thumbnail it showed before
- **THEN** the answer is 404

#### Scenario: Another album still gives the photo

- **WHEN** B sees one photo in two albums shared with B, and the share of one is removed
- **THEN** that album answers 404, and B still reads the photo through the other

#### Scenario: Trash and restore

- **WHEN** A trashes a photo of the album and later restores it
- **THEN** B loses it and then sees it again

#### Scenario: Cache headers

- **WHEN** B reads a thumbnail of a photo seen only through the album, with its current `v`
- **THEN** the response carries `Cache-Control: private, no-cache`

#### Scenario: A viewer leaves the household

- **WHEN** viewer B, named by account in a share, is removed from the household
- **THEN** that share is gone and does not return if B rejoins

#### Scenario: Rejoining under an everyone share

- **WHEN** an album is shared with everyone in the household, and B leaves and rejoins
- **THEN** B sees the album again

### Requirement: A shared album is left behind without an owner

When the owner of a shared album leaves, the album SHALL keep its audience and have no owner. It SHALL keep only the photos whose files are in the leaver's home. Nobody SHALL add a person or a photo to it. An unshared album SHALL NOT become visible to anyone.

#### Scenario: The audience keeps looking

- **WHEN** A, who shared an album of A's own photos with B, leaves
- **THEN** B sees the same photos, and a household owner outside the audience gets 404 `urn:stube:problem:not-found` for the album and its photos

#### Scenario: A third person's photo is withdrawn

- **WHEN** A's shared album holds a photo of C's file that A could edit, and A leaves
- **THEN** the photo is in nobody's view of the album, and C's own library is unchanged

#### Scenario: C revokes after A has left

- **WHEN** C removes a share that had let A edit that file, after A has left
- **THEN** B cannot read the photo through the album

#### Scenario: Nothing is added

- **WHEN** a household owner or a viewer shares the left-behind album or adds a photo to it
- **THEN** the request answers 403 `urn:stube:problem:forbidden`, or 404 `urn:stube:problem:not-found` for someone who cannot see the album, and nothing changes

#### Scenario: Unshared album and private photos

- **WHEN** A leaves
- **THEN** nobody, a household owner included, sees A's unshared albums or private photos

### Requirement: A household owner can end a left-behind album

A household owner SHALL list left-behind albums with the title, who left and how many people see each, without any photo or cover, and SHALL delete one. No one else SHALL list or delete them.

#### Scenario: The list

- **WHEN** a household owner reads the list
- **THEN** each entry has the title, the person who left and the number of people who see it, or says "Everyone in the household", and no photo, cover or photo count

#### Scenario: In the Photos app

- **WHEN** a household owner opens the Albums tab and at least one album was left behind
- **THEN** My albums ends with one entry that says how many, and it opens the list, where each delete is confirmed first
- **AND** each album names the person who left, or says "Someone who left" for an account the household's list of former members does not have or when that list cannot be read; that list is asked for only when an album was left behind
- **AND** nothing about it is shown to anyone else, to a household owner without such an album, or when the list cannot be read, and nothing is requested before the tab was opened

#### Scenario: On the web

- **WHEN** a household owner opens Albums in Photos on the web and at least one album was left behind
- **THEN** My albums ends with the same entry and list, and each delete first says that the album goes for everyone who can see it and that the photos stay with their owners
- **AND** nothing about it is asked for or shown for anyone else

#### Scenario: Delete

- **WHEN** a household owner deletes an entry
- **THEN** its audience loses the album and no photo or file is deleted

#### Scenario: Retried delete

- **WHEN** the delete is repeated with the same `Idempotency-Key`
- **THEN** the response replays

#### Scenario: Not a household owner

- **WHEN** another member reads the list or deletes a left-behind album
- **THEN** the response is 403 `urn:stube:problem:forbidden` for the list and, for the delete, 403 for a viewer and 404 `urn:stube:problem:not-found` otherwise

### Requirement: A returning owner gets the album back

When the person who left joins the household again, their left-behind and unshared albums SHALL be theirs as before, and the pass-on rule SHALL apply to their photos again. When their account is deleted, the albums SHALL be deleted.

#### Scenario: Back again

- **WHEN** A rejoins after leaving
- **THEN** A owns the album again, B still sees it, and a withdrawn photo that A may pass on again returns

#### Scenario: Account deleted

- **WHEN** A's account is deleted
- **THEN** A's albums are gone and no photo of anyone else is deleted

### Requirement: Shared albums are easy to find, current and hard to unshare by accident

The web SHALL open the Albums screen on "Shared with me" for a member who has no album of their own and at least one shared with them, as the app does. An open album on the web SHALL show photos others add without a manual reload, while the page is visible. The web and the app SHALL ask before ending a share, naming who loses the album and never saying so of somebody who keeps it through another share.

#### Scenario: A member with only shared albums

- **WHEN** a member without an album of their own, with whom an album is shared, opens Albums on the web
- **THEN** "Shared with me" is shown, and "My albums" stays one press away

#### Scenario: Somebody adds a photo while the album is open

- **WHEN** another person adds a photo to an album the member has open
- **THEN** it appears within half a minute, or at once when the window gets focus, without the member doing anything

#### Scenario: Stop sharing

- **WHEN** the owner chooses to remove somebody's access
- **THEN** nothing is removed until the owner confirms, and cancelling leaves the share as it was

#### Scenario: Someone the household share still covers

- **WHEN** the owner removes the own share of a member the household share also reaches
- **THEN** the question says they can still see the album through "Everyone in the household", and that they can no longer add to it where that was only their own share's doing

#### Scenario: A read in the background fails

- **WHEN** the open album cannot be read again (offline, rate limited, server error)
- **THEN** the photos shown stay and no error is raised

