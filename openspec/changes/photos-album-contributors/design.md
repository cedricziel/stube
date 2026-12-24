# Design

## Context

Already there, from `photos-family-albums`: the `viewer` share of an album, the household audience, the `in_album` grants that `photos.curation-check` writes by the owner's right, the viewer's reads, left-behind albums, and `album_items.added_by`, which every row already carries.

Missing: every write is gated on the owner, the check judges every photo by the owner, and the album item list names no adder.

## Decisions

### 1. "Add" is its own relation

`photos/album` gains:

```
relation contributor: [core/account, core/household#edit]   # members only
permission add:  owner | contributor
permission view: viewer | add | edit
share_role contributor -> add
```

The `editor` relation is not used: `edit` renames the album and removes anyone's photos. `contributor` gives `view` and `add` and nothing else. `view` is written as `add` rather than `contributor` (the same people) because the engine starts only when every permission a share role reaches implies the role's own, here `add`.

The engine already keeps one share role for each subject of an object, so posting a share for the same subject with the other role changes it and keeps its id. `viewer` stays the default. Links are refused as today, because neither relation accepts a link.

A person can be covered twice, by name and through "Everyone in the household". The permissions add up, so the more generous share wins (decision 4). The share screen says so on the person's row.

### 2. One rule for every photo

A photo added by X is shown to the others while all of these hold:

1. X holds `view` on the album, so X can see it and can take it back.
2. X holds `curate` on the photo (`edit` on its file).
3. X has not hidden it.
4. It is not in the trash.

For the owner this is today's rule. The curation check groups an album's rows by `added_by`, checks each adder, and grants what passes. `add` is checked when the photo is added, not afterwards: a person turned back into a viewer keeps their photos in the album.

A contributor cannot add a photo they may not pass on: the add skips it as `forbidden`. The owner still can, and it is counted as not shown, as today.

### 3. What each person sees

Everyone in the audience sees the granted photos, plus the photos they added themselves and still hold in their library. That is one rule for the owner, a contributor and a viewer. For someone who added nothing it is exactly today's viewer read, and their library is still not read.

Identical photos are shown once, by the same key as in `photos-identical-once`. Among identical rows the caller's own is preferred for the caller; otherwise the one added first. The shown row says who added it, and `added_desc` sorts by its time.

Album items carry `added_by`, an account id, as the album carries `owner`. Clients take names from the household's member list. A name the list does not have reads "Someone who left".

A person who added photos and can see them gets `not_shown_to_others` for their own rows, as the owner does today.

### 4. Adding and removing

The gate of an add is `add` on the album, checked under the album's row lock, and the album not being left behind. A person who can view but not add gets 403. A person who cannot view gets 404.

Each person who adds a photo gets a row of their own. When the album already shows the caller that content through someone else's row, the add still stores theirs and answers `already-present`: nothing new appears, and the photo stays under their name if the other row goes. Adding it again answers `already-present` and stores nothing. A row the caller cannot see never changes the answer: the add stores theirs, answers `added`, and the list shows the photo once. A removal that leaves another row with the same content judges the album again in the same transaction, so the photo stays visible without a gap. The asset may itself be in the album once for each adder, so every read of the items answers it once.

A removal needs `view`. The owner removes any photo, and with it every row with the same content, whoever added it. Anyone else removes only their own rows; another id answers the existing per-item `not-found`. So a person turned back into a viewer can still take their photos back. If someone else added an identical photo, it stays, under their name.

A removed photo can be added again by anyone who may add. The owner stops that only by leaving the person no share that lets them add: their own row set to "Can view", and no "Everyone in the household" share that may add.

The limits are 500 ids for each request and 50 000 photos for each album, all adders together: a photo that several people hold counts once (409 `album-limit`). The gateway's rate limits and `Idempotency-Key` apply as today.

### 5. When a contributor's situation changes

| What happens | Their photos in the album | Do they come back? |
|---|---|---|
| Set to "Can view" | Stay; they can still take them out | |
| Loses the right to pass a photo on | That photo is hidden | When the right returns |
| Hides or trashes a photo | That photo is hidden | On unhide or restore |
| Share removed, or leaves the share, and no household share covers them | Hidden | When shared with them again |
| Becomes a guest | Hidden | When they are a member again |
| Leaves the household | Hidden | When they rejoin and the album is shared with them |
| Account deleted | Rows deleted | No |

Rows are kept while photos are hidden, so nothing is lost. Leaving a share that the household share still covers changes nothing: the person still sees the album. The "leave" confirmation says how many of the person's photos others will no longer see.

A hidden state follows after the curation check, within seconds of an event and within an hour for an expiry, as for the owner's photos.

### 6. When the owner leaves

A left-behind album shows:

- the owner's photos as today: those it showed, as far as their files are in the leaver's home; and
- other people's photos by the rule of decision 2, checked live.

The restriction on the owner's photos exists because the leaver's rights can no longer be judged. A contributor is still here, so theirs can. They keep removing their own. Nobody adds: the album is left behind, whatever `add` says. A returning owner gets the album with its contributors. A deleted owner account deletes the album and every row, and no photo.

### 7. Phone-album backup

The Photos app's "Create my phone albums in Stube" writes only into albums it created, which are the person's own. Sharing such an album with "Can view and add" works: the backup adds the owner's photos and leaves other rows alone. Photos that others add are not copied to the owner's phone. A photo the owner removed is not added again, as today.

### 8. REST and MCP

The add, remove, get, list and item tools call the services of the routes, so they follow the same gate, rule and answers. Sharing and role changes are REST only, under the existing exemption.

### 9. Older apps and browsers

An older build treats any role but `owner` as a shared, read-only album, so a contributor there looks and cannot add. It ignores `added_by`. An older owner's app lists other people's photos; actions that need the photo in the owner's library fail as they do for any photo seen through a grant, and removal works. An older share screen shows a "Can view and add" share as a share, and its "Remove" works. An older web panel shows the word `contributor`. The app never turns an existing share into another role without the person choosing it.

### 10. Naming the audience

A contributor cannot list an album's shares, yet must be told who will see their photos. The album read gains `audience` for a caller who holds `add`:

```json
"audience": { "everyone": false, "accounts": ["stube:core:account:<uuid>"] }
```

`everyone` is the household, guests aside. `accounts` are the people who can view, without the caller; it is empty when nobody else can. A viewer's read has no `audience`. It adds no access: a contributor learns who else sees an album they publish into.

Clients read the presence of `audience` as "this server lets others add". So the owner's read has it too, also for an album that is not shared yet, and it appears with the `contributor` role and not before.

The owner also gets "Add photos" inside their own albums, shared or not. Their add screen names who can see the album and says that originals carry their location, without saying that the owner can share it later; when nobody else can view the album it says only that originals carry their location.

## Schema, events and portability

- `m_photos.album_items`: the primary key becomes `(household_id, album_id, asset_id, added_by)`, so two people who hold the same photo each keep their own row, and an index on `(household_id, added_by)` finds a person's albums. No row is written or deleted. Existing rows name the owner.
- Rollback: turn contributor shares off (delete the `contributor` shares), delete the rows whose `added_by` is not the album's owner, then restore the old key. The older server judges every row by the owner's right, so those rows must go before it runs.
- When a copy leaves, `photos-identical-once` hands its album places on. It hands each adder's row on by itself, to an identical copy that adder holds.
- `account.deleted` also deletes that account's rows in other people's albums. Membership and share events recheck the albums a person added to, not only the ones they own.
- Events: none new. `dev.stube.photos.album.updated`, the change record and the activity are written as today, with the adder as the actor.
- Portability: unchanged. Nothing is written to disk.
- SDK and module contract: unchanged.

## Risks

- Contributors publish to an audience the owner controls. The owner can widen it later, also to everyone. The add screens name the audience, and a contributor can take photos back at any time.
- Originals carry their location, and everyone in the audience can download them. The add screens say so.
- A person who may add can fill the album up to its limit. The owner removes photos, and leaves the person no share that lets them add.

## Decisions of 2026-12-24

1. **A contributor who no longer sees the album** (share removed, left, guest): their photos are hidden, and return with access. Rejected: keeping them shown when their adder can no longer see or remove them.
2. **Set back to "Can view":** the photos stay, and the person can still remove them.
3. **The owner leaves:** other people's photos stay in the left-behind album.
4. **Two shares cover one person:** the more generous wins, and the person's row in the share screen says so. Rejected: a share by name that overrides the household share, which needs a deny rule in the engine.
5. **The owner widens the audience after others added photos:** no new approval. The add screen says who can see the album now and that the owner can share it with more people later.
