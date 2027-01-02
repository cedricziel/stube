---
description: Bring back a household that was deleted by mistake.
slug: deleted-household
---

# Bring back a deleted household

An owner can delete a household, and everybody in it loses access at once.
Someone who runs the server can bring it back. There is no way to do this in
Stube itself.

In `deploy/compose`, list the deleted households:

```sh
docker compose exec stube stube admin deleted-households
```

Each line has the household's ID, the day it was deleted, its name and the
last day on which you can bring it back. Days are in UTC. After that day the
server deletes the data for good. Its records of finished work can show the
household's ID, but nothing else, for up to 30 days more.

Bring a household back with its ID:

```sh
docker compose exec stube stube admin restore-household ID
```

This works from five minutes after the deletion, because a request that is still
running must be finished first.

Without Compose, run `stube admin …` with the server's configuration,
including the same `--config` option if you use one.

After up to half a minute, the members can sign in again. Their roles, files,
photos and settings are as they were.

These do not come back, so that nobody gets in without a new sign-in:

- sign-ins in browsers and apps
- share links
- app passwords and access tokens
- open invitations

Members make new ones where they need them. A phone that syncs contacts or
calendars needs a new app password.
