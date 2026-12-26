# Get back into a locked account

If the person has a recovery code, they choose **Use a recovery code** on the
sign-in page. Without one, make a recovery link on the server host.

## Make a recovery link

In `deploy/compose`, run this with the person's username:

```sh
docker compose exec stube stube admin recovery-link USERNAME
```

Without Compose, run `stube admin recovery-link USERNAME` with the server's
configuration, including the same `--config` option if you use one.

The command prints the link and a short note. The link works once, for one
hour. A new link replaces an unused older one. If no active person has that
username, you get no link and the command exits with status 1.

**Anyone who has the link can take over the account.** Send it privately. Do
not paste it into a chat or a ticket.

## Use the link

1. Open the link and choose **Continue**. This signs the account out of every
   other browser and app.
2. Add a passkey, or a password with an authenticator app.

Continuing does not remove passkeys, the password, app passwords or access
tokens. If someone stole a device, deal with what it could use:

- On the account security page (`/account/security`), remove its passkeys,
  change the password and authenticator, and create new recovery codes.
- In **Settings**, under **App passwords and tokens**, revoke the ones it had.

Household owners and admins can see issued links, and when they were used, at
`GET /api/v1/household/audit/recoveries`.
