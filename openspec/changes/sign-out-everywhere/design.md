# Design

## Context

What keeps somebody signed in today:

| What | Bound to | Ends today by |
| --- | --- | --- |
| Browser sign-in (`core.sessions`) | the account | sign-out, `DELETE /me/sessions/{id}`, expiry |
| Grant of a browser, app or assistant (`core.refresh_families`) | one household at a time; it can switch | `DELETE /me/sessions/{id}`, removal from the household, expiry |
| Access token | the household it was issued for | its `sid` in `core.revoked_sids`, or a lost membership |
| App password, personal access token | one household | the person revokes it |

## D1. The person's own sign-out

`POST /api/v1/me/sign-out` with `{ "keep_current": true, "revoke_app_credentials": false }` answers 204. Both members are optional and these are the defaults.

In one transaction it deletes the account's browser sign-ins, revokes its grants, records every ended ID in `core.revoked_sids`, and, if asked, deletes its app passwords and personal access tokens in every household. The queries exist in `Accounts::delete`; they move into one function that both use.

"This device" is the grant that the request's `sid` names, with the grants handed over from it or to it, so a module page inside the Hub app keeps the app signed in. The browser sign-in behind the web app is not kept: the web app cannot tell which one is its own, and the person only notices at the next action that needs a recent sign-in.

An authorization code issued just before is not redeemed: the code exchange refuses a code whose browser sign-in no longer exists. Without this a code could become a grant right after the sign-out.

Only a first-party Stube app may call it; every other credential gets 403. A connected assistant, another OAuth client, a personal access token or an app password must not be able to sign the person out of everything or delete their credentials. `ApiServices::stepped_up` already makes this check; its first half becomes a function of its own. This is stricter than `DELETE /me/sessions/{id}`, which today accepts any token with `core:write`.

It needs no recent sign-in, like ending one session today, so somebody whose phone was stolen is not held up.

## D2. The administrator's sign-out covers one household

**Rule:** an administrator's action ends the member's access to the administrator's household and nothing else. Removal from the household has the same reach today. Browser sign-ins belong to the account and may serve other households, so the administrator cannot end them.

Revoking that household's grants alone would not be enough:

- A browser that is still signed in gets a new grant for the household without a password.
- A phone that is currently switched to another household can switch back.

So the membership remembers when it was signed out, in `core.memberships.signed_out_at`. A sign-in counts for that household only if its `auth_time` is later:

- **`/oauth/authorize`:** choosing the household with an older sign-in sends the person to sign in again, as an exceeded `max_age` does. `prompt=none` answers `login_required`.
- **Redeeming an authorization code for the household, and refreshing a grant bound to it:** `invalid_grant`. This covers a code issued just before the action.
- **Token exchange into the household:** `login_required`, with the presented token unspent (see D5).
- **Access tokens for the household:** refused by the verifier, which already reads the live membership for each request.

A grant, code, browser sign-in or access token without a recorded `auth_time` counts as too old. Only a membership that was never signed out accepts one. App passwords and personal access tokens are neither: they never carry a sign-in and are covered by the separate choice below.

`auth_time` in a token has whole seconds, so the comparison uses whole seconds and refuses a tie. The worst case is one more sign-in.

The action also revokes the grants bound to the household and records their IDs in `core.revoked_sids`, with the function that removal uses, so the session list is right and web sessions end at once.

With `{ "revoke_app_credentials": true }` it deletes the member's app passwords and personal access tokens for that household. They carry no `auth_time`, so without this they keep working, and the confirmation says so.

**Alternative considered:** end everything if the person belongs to no other household. Rejected: the reach would depend on something the administrator may not see, and the result for this household is the same.

## D3. Who may do it

The rule is that of removing a member: owners for everyone, administrators for `member` and `guest`. It needs `manage_members`, a first-party app and a sign-in within the last 10 minutes (`ApiServices::stepped_up`). Nobody can sign themselves out this way; the answer is 409, because D1 is the action for that. A service account is refused with 409 too: it never signs in, so its tokens carry no `auth_time` and it could not come back. The members list therefore says which accounts are service accounts (`kind`), so that a client does not offer the action there.

## D4. Screens

Both use the shared `Dialog`, `Checkbox` and `Button`.

- **Settings → Sessions and devices:** "Sign out everywhere" above the list. The dialog says that browsers, apps, phone backup and connected assistants have to sign in again.
- **Admin → Members:** "Sign out" on each row that can be managed, except service accounts. Title: "Sign out {name}?". Text: "Browsers, apps and connected devices such as phone backup lose access to {household} until {name} signs in again. Other households are not affected." The unticked choice reads "Also revoke app passwords and access tokens for {household}. Otherwise they keep working."

## D5. A refused switch keeps the working sign-in

A device signed in to household B that switches to the signed-out household A must keep its access to B. The Hub app that people have installed treats `invalid_grant` from the exchange as the end of its grant: `TokenManager.switchHousehold` deletes the refresh token and the app goes to its sign-in screen. The web app answers 401 for the same error.

So the exchange answers 400 `login_required`, the OpenID Connect error for this situation, and spends nothing:

- **Installed Hub apps** report a failed switch and stay signed in to B. They ignore an error they do not know.
- **A new Hub version** offers to sign in for A (task group 5).
- **The web app** answers the switch with `step-up-required`, which already opens the sign-in window and retries.

The Photos app has no household switch, so its backup is not reached by this. When its own grant is revoked it deletes only the refresh token; the account's folder with the backup queue stays, and the backup goes on after the next sign-in.

## Data, events and portability

- **Schema:** `core`. Migration `memberships_signed_out_at` adds a nullable `timestamptz` to `core.memberships`; no row is rewritten. An older server refuses to start on a database with a migration it does not know, so rolling back means restoring the backup taken before the upgrade; the sign-outs made since are lost with it. (The comment in the migration file says that no step is needed. That is wrong, but an applied migration is checksummed and cannot be edited.)
- **Events:** none emitted or consumed.
- **Portability:** no user data changes and nothing is written to disk.
- **SDK:** `Module` and `ModuleCtx` do not change.

## Risks

- A phone's backup stops until the person signs in there again. The dialogs say so, and it is the point of the action.
- An administrator can sign somebody out repeatedly. They can remove that person today, which is worse.
