---
description: Make a recovery link for someone who is locked out.
slug: account-recovery
---

# Get back into a locked account

If the person has a recovery code, they choose **Use a recovery code** on the
sign-in page. Without one, someone who runs the server makes a recovery link.

## Make a recovery link in Stube

You need to be an instance administrator. An owner or admin of a household is
not enough.

1. Open **Admin**. If you manage the household, choose **Sign-in**. Otherwise
   stay on the page that opens.
2. Under **Let someone back in**, choose **Choose a person**. Stube asks you to
   confirm that it is you.
3. Next to the person, choose **Make link**. Check the name, then choose **Make
   link** again.
4. Choose **Copy link** and give the link to the person privately. Stube shows
   it only once.

![Stube asks whether to make a recovery link for Ada and lists what the link does](../images/admin/recovery-link.png)

The link works once, for one hour. A new link replaces an unused older one.

While a link still works, the list says so next to the person. Choose **Revoke
link** if you sent it to the wrong place or do not need it any more.

There is no link here for you or for another instance administrator. Someone
who takes over an administrator's browser could otherwise take over every
administrator. Make that link on the server.

## Make a recovery link on the server

Use this when no administrator can sign in, or when the person is an
administrator. In `deploy/compose`, run this with the person's username:

```sh
docker compose exec stube stube admin recovery-link USERNAME
```

Without Compose, run `stube admin recovery-link USERNAME` with the server's
configuration, including the same `--config` option if you use one.

The command prints the link and a short note. The link follows the same rules
as one made in Stube. If no active person has that username, you get no link
and the command exits with status 1.

## Keep the link private

**Anyone who has the link can take over the account.** Send it privately. Do
not paste it into a chat or a ticket.

## Use the link

1. Open the link and choose **Continue**. This ends the account's sign-ins
   in browsers and Stube apps.
2. Add a passkey, or a password with an authenticator app.

These keep working after you continue:

- passkeys
- the password, unless you set a new one
- recovery codes
- app passwords and access tokens, and every app that uses one
- linked sign-ins, such as an account from another service

If someone stole a device, deal with what it could use:

- On the account security page (`/account/security`), remove its passkeys,
  change the password and authenticator, and create new recovery codes.
- On the same page, check **Linked sign-ins** and unlink any that is not yours
  or that the thief can use.
- In **Settings**, under **App passwords and tokens**, revoke the ones it had.

## See which links were made

Household owners and admins see each link made for a member under **Admin →
Sign-in → Recovery links**: who made it, for whom, when, and whether it was
used. The list never shows the link itself. A link made on the server has no
name beside it.

Stube sends the person no message about a link. They can notice that it was
used, because their browsers and Stube apps are signed out. Apps that use an
app password or access token stay connected.

## Go back to an older version

A link made in Stube stops working when the administrator who made it loses
that right. Versions from before this feature do not check that. Before you
start one on the same database, stop Stube and delete the unused links:

```sql
DELETE FROM core.one_time_links
WHERE kind = 'recovery' AND used_at IS NULL AND issued_by IS NOT NULL;
```

<!-- contributors -->

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
VITE_GUIDE_SHOTS="$PWD/docs/images/admin" \
  pnpm exec vitest run --project system-browser guide-pictures
```

<!-- /contributors -->
