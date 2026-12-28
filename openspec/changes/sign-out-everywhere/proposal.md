# Sign out everywhere

## Why

Somebody who loses a phone has to find it in a list of sessions and end each entry by hand. A family's administrator cannot help at all: they can only remove the person from the household. Turning off a sign-in provider leaves everyone who used it signed in.

**Who benefits:** everyone in the household. **Smallest usable outcome:** one action signs a person out on every device but the one in their hand, and an administrator can do the same for a member of their household. **Proof:** with a phone and a browser signed in, the person chooses "Sign out everywhere" in the browser. The phone's next request is refused and it asks to sign in; the browser stays signed in.

## What Changes

- **Settings → Sessions and devices** gets "Sign out everywhere". "Keep this device signed in" is ticked. "Also revoke app passwords and access tokens" is not.
- **Admin → Members** gets "Sign out" for each member the administrator may manage. The confirmation names the person and says what ends and what does not. It needs a recent sign-in.
- Access tokens already issued stop at the next request.
- An administrator's action covers their own household only. The person stays signed in to their other households.

This belongs in the core: sessions, grants and tokens are identity's, and every module relies on them.

## Non-goals

- Ending sessions automatically when a provider is turned off or an identity is unlinked.
- Signing out a whole household, or an instance administrator signing out any account. Neither is needed for a lost phone.
- Erasing data already on a device. A phone keeps what it has downloaded.
- A screen for signing yourself out everywhere in the mobile apps. The web app covers the lost phone. Signing a member out in Hub is part of `hub-household-members`.
- A notice to the person that an administrator signed them out.

## Capabilities

### New Capabilities

- `account-sign-out`: signing an account out on all devices, by the person or by a household administrator.

### Modified Capabilities

None. The requirements on `/api/v1/me/sessions` in the `identity` change stay as they are.

## Impact

- **REST:** `POST /api/v1/me/sign-out` and `POST /api/v1/household/members/{id}/sign-out`.
- **MCP:** none. The `identity` change keeps credential and token operations off MCP, and the other member actions (role, removal) have no tools either. The administrator's action also needs a first-party app and a recent sign-in, which an agent's token cannot show.
- **Standards:** RFC 9457 problems, RFC 9470 step-up, OpenID Connect `auth_time`.
- **Schema:** one nullable column on `core.memberships`.
- **Token endpoint:** an exchange into a household that signed the member out answers `login_required`.
- **Clients:** web app, the Hub app's household switch, and the regenerated Dart client. `docs/sign-in-providers.md` is updated.
