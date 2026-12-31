---
description: Let people sign in with an account they already have.
slug: sign-in-providers
---

# Sign in to Stube with your own identity provider

The people in your household can sign in to Stube with an account they have at an OpenID Connect provider you choose. This guide uses Kanidm; any OpenID Connect provider works. You need to be an instance administrator, and each person links their own account once.

Stube never links accounts by email address. A sign-in from an account nobody has linked gets no access and creates no account. Passkeys and passwords keep working. Keep one, because an administrator can turn a provider off.

## Before you start

Your Stube server, not only your browser, has to reach the provider:

- Over `https` on port 443, with a certificate the server trusts, and without a redirect.
- At a public address. Stube refuses private and loopback addresses, the server's own addresses (for IPv6, the whole /64 around each) and any network in `egress_deny` under `[identity]`. No setting allows a private address.

A provider on your home network therefore needs a name that resolves to a public address from the Stube server.

### When Stube runs in a container

A container on a bridge network sees only its own interfaces, not the host's. Without a deny list Stube still refuses all private and local addresses: private, loopback, link-local and carrier-grade NAT addresses, and the networks the server itself sees. The two lists add the public addresses of the home that a container cannot see: its public IPv6 prefix, the router's public IPv4 address, another `/64` of the home and a reverse proxy on another machine.

Set both in `deploy/compose/.env`, even without sign-in providers, because Stube also reads the description of an app that wants to connect, and somebody who is not signed in can choose that address. Write a single address with `/32` for IPv4 or `/128` for IPv6. Apply them with `docker compose up -d`:

```dotenv
STUBE_HTTP_OUTBOUND__DENY='["2a02:810d:1200::/56", "203.0.114.7/32"]'
STUBE_IDENTITY__EGRESS_DENY='["2a02:810d:1200::/56", "203.0.114.7/32"]'
```

An older `compose.yaml` silently ignores these entries in `.env`. Use the new `compose.yaml`, or add these two lines to the `stube` service:

```yaml
      STUBE_HTTP_OUTBOUND__DENY:
      STUBE_IDENTITY__EGRESS_DENY:
```

Until then, the built-in ranges stay refused, but the listed ones are not. Outside Compose, set the same variables in the server's environment, or `[http_outbound] deny` and `[identity] egress_deny` in `stube.toml`. A separate `stube worker` process reads the same variables as the server.

Find your home's public IPv6 prefix on the host with `ip -6 addr show scope global`, or in the router's IPv6 settings or your internet provider's portal. A home connection usually receives a `/56`; the `/64` that the host uses is part of it. With host networking the container sees the host's `/64` and needs no entry for it, but the router's public IPv4 address still belongs in the list.

When your internet provider changes the prefix, replace the old entry with the new one and restart Stube. A new prefix is not refused until it is added.

## 1. Register Stube at the provider

Pick a short name, here `kanidm`: up to 32 lowercase letters, digits and hyphens, not starting with a hyphen. The redirect URL is `https://<your server>/login/federated/<short name>/callback`.

With the Kanidm CLI, for Stube at `home.example.org` and Kanidm at `idm.example.org`, replace `<group>` with the group of people who may sign in:

```bash
kanidm system oauth2 create stube "Stube" https://home.example.org
kanidm system oauth2 add-redirect-url stube https://home.example.org/login/federated/kanidm/callback
kanidm system oauth2 update-scope-map stube <group> openid profile email
kanidm system oauth2 show-basic-secret stube
```

The client ID is `stube`, the last command prints the client secret, and the issuer URL is `https://idm.example.org/oauth2/openid/stube`.

## 2. Add the provider to Stube

1. In the web app, open **Admin → Sign-in** and choose **Manage sign-in providers**. Stube asks for a fresh administrator sign-in.
2. Choose **Add provider** and fill in **Name** (shown on the sign-in page), **Short name**, **Issuer URL**, **Client ID** and **Client secret**. The form shows the redirect URL to copy, so you can check it against the one you registered.
3. Choose **Add provider**.

![The Add a sign-in provider form, filled in for Kanidm](images/admin/sign-in-provider.png)

The short name and issuer cannot change later. You can replace the secret under **Edit**. Automation can do the same with an `instance:admin` token at `/api/v1/admin/identity-providers`.

## 3. Link your account

Each person does this once:

1. Open `https://<your server>/account/security`.
2. Under **Linked sign-ins**, choose **Link Kanidm**. If you signed in to Stube more than 10 minutes ago, sign in again first, then choose it again.
3. Sign in at the provider, then confirm with **Link Kanidm**.

## 4. Sign in

On `https://<your server>/login`, choose **Sign in with Kanidm**.

Sensitive changes need a recent sign-in. If you are still signed in to Stube and choose **Sign in with Kanidm** to confirm it is you, Stube asks the provider to authenticate you again. If the provider does not report when it did (`auth_time`), use your passkey or password instead.

## Unlink or turn off

To unlink, choose **Unlink Kanidm** on the same **Account security** page. Stube refuses if that is your only way to sign in.

To stop everyone signing in through a provider, turn off its switch under **Sign-in providers**. The links are kept. A provider that somebody has linked cannot be removed.

### End sessions that are already open

Unlinking or turning off a provider only stops new sign-ins. Browsers and apps that are already signed in stay signed in, for up to 90 days while they are in use. Disabling the person's account at the provider does not end them either.

- **Your own sessions:** open **Settings → Sessions and devices** in the web app and choose **Sign out everywhere**, for example when you lost your phone. The device you are using stays signed in unless you untick **Keep this device signed in**. App passwords and access tokens keep working unless you tick the choice to revoke them. To end one other session, choose **Sign out** next to it. Check the app or browser and sign-in time, then confirm **Sign out**.
- **Your own sessions in Stube Hub** are under **Settings → Sessions and devices**. Find the other sign-in by app, household and time. Choose **Sign out**, then **Confirm sign out**. Hub reloads the list. If the connection drops, choose **Reload** to check whether the session is still there. Use the main Settings screen to sign out of this phone.
- **Somebody else's sessions:** as an owner or administrator of the household, open **Admin → Members** and choose **Sign out** next to the person. Stube may ask you to sign in again first. Their browsers, apps and connected devices lose access to this household at once, until they sign in again. App passwords and access tokens keep working unless you tick the choice to revoke them. They stay a member, and their other households are not affected. If they should no longer have access, choose **Remove** instead. Their Stube account and any other households they belong to stay.

## Troubleshooting

| What you see | What to do |
| --- | --- |
| "No Stube account is linked to …" on the sign-in page | Sign in to Stube another way, then [link the account](#3-link-your-account). |
| "That sign-in did not work" | Try again, in the same browser and within 10 minutes. If it keeps failing, check the client secret and that the person is allowed to use Stube at the provider. The server log gives the reason under `upstream sign-in failed`. |
| The issuer URL is refused when you add the provider | Check the [requirements](#before-you-start). The URL must match the `issuer` in the provider's `/.well-known/openid-configuration` exactly, including any trailing slash. |

<!-- contributors -->

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
VITE_GUIDE_SHOTS="$PWD/docs/images/admin" \
  pnpm exec vitest run --project system-browser guide-pictures
```

<!-- /contributors -->
