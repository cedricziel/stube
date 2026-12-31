---
description: Create an invitation link, send it and check that the person joined.
slug: invite
---

# Invite someone to your household

[Deutsch](de/invite-someone.md)

This guide is for the owner or an admin of a household. The person you invite can follow [Join a household](join-a-household.md).

## Create a link on the web

1. Open Stube in a web browser and sign in.
2. Choose **Admin**, on Home or in the launcher.
3. Choose **Invitations**.
4. Choose a **Role**. **Member** is selected at the start.
5. Choose how long the link works under **Valid for**: **1 day**, **7 days** or **30 days**.

   ![The Invitations page in Admin, with the fields Role and Valid for above the Create link button](images/joining/invitations.png)

6. Choose **Create link**. If you chose the role **Owner** or **Admin**, Stube may first ask you to sign in again.
7. Choose **Copy link**.

   ![The new invitation link with the buttons Copy link and Done, and one pending invitation below](images/joining/invitation-link.png)

Stube shows the link only once. The link works once. Anyone who has the link can join, so send it privately, and only to the person you invite.

## Create a link in Stube Hub

In Stube Hub, open **Settings**, then **Household members**, and choose **Invite a member**, then **Create invitation**. A link from Hub invites a member and works for seven days. [Your apps in Hub](general-modules.md) explains the other steps.

## Send the link

Stube does not send the link for you. Send it yourself in a private message. You can copy this text and put your link in it:

```text
I invite you to our Stube. Stube is our own home server for files,
photos, calendar and contacts.

Open this link to join: PASTE THE LINK HERE

The link works only once. This page explains how to join:
https://getstube.dev/docs/join/
```

## Check that the person joined

1. Open **Admin** on the web.
2. Choose **Members**.
3. Look for the person's name.

   ![The Members page with the owner Alex and the new member Mara](images/joining/members.png)

## Take back a link

Do this if you sent a link to the wrong person.

1. Open **Admin**, then **Invitations**.
2. Under **Pending**, find the invitation. The list shows the role and when the link expires.
3. Choose **Revoke**. The link stops working at once.

If the invitation is not in the list, someone may have used the link. Open **Members** and check the names. Choose **Remove** next to a person who should not be there, and confirm with **Remove**.

## Next

[What the apps ask for, and why](app-permissions.md) explains the questions a phone may ask.

<!-- contributors -->

The pictures come from a real throwaway server. To make them again, run this from the repository root:

```sh
make web
cargo build -p stube
GUIDE_SHOTS="$PWD/docs/images" STUBE_LIVE_HOST=localhost \
  python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures-live
```

This needs Docker. The run invites a person and joins as that person on a real throwaway server. In `invitation-link.png`, an example address replaces the real one. CI skips this test. The run processes no photos, so on a host without `vips` or the photo sandbox you can set `STUBE_MODULES__PHOTOS__VIPS_PATH` and `STUBE_MODULES__PHOTOS__SANDBOX_RUNNER_PATH` to any existing program.

<!-- /contributors -->
