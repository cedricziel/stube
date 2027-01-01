# Spec Delta: mobile-auth

## Purpose

Lets the Flutter apps find a Stube server and sign a person in through the server's own login pages in the platform browser, keep them signed in across background work, switch households and sign out, without the apps ever handling a password, TOTP code or passkey.

## ADDED Requirements

### Requirement: Adding a server by URL

`stube_core` SHALL add a server from a URL by fetching `/.well-known/stube` and the OpenID configuration it links to. Release builds SHALL accept only `https` origins with a certificate the platform trusts; debug builds MAY additionally accept `http` on loopback and emulator host addresses. When the discovery `public_url` differs from the entered origin, the app SHALL ask the person before switching to `public_url`,.

#### Scenario: Valid server

- **WHEN** a person enters `home.example.org` and the server answers discovery with name, version and `links.openid-configuration`
- **THEN** the app shows the server's name and offers sign-in against `https://home.example.org`

#### Scenario: Plain HTTP in a release build

- **WHEN** a person enters `http://192.168.1.10:8080` in a release build
- **THEN** the app refuses with "This server needs HTTPS" and stores nothing

#### Scenario: Not a Stube server

- **WHEN** the origin answers `/.well-known/stube` with 404
- **THEN** the app shows "No Stube server found at this address" and stores nothing

#### Scenario: Different public URL

- **WHEN** discovery at `https://192.168.1.10` reports `public_url` `https://home.example.org`
- **THEN** the app asks whether to use `https://home.example.org` and, if confirmed, stores that origin

### Requirement: A first launch says what the app is

With no saved server or account and nothing pending, each app SHALL open on a welcome with its name, one line about it and "Connect to your Stube"; Hub SHALL also offer guest sending where it supports it. The address form SHALL have a Back to the welcome. A person who is set up, signed out, sent back with a notice or whose saved account data cannot be read SHALL NOT see the welcome. The welcome's doorway SHALL look lit in both themes.

#### Scenario: First launch

- **WHEN** Photos starts with nothing saved
- **THEN** it shows "Stube Photos" and "Connect to your Stube", and no address field

#### Scenario: Signed out

- **WHEN** an app starts with a signed-out account
- **THEN** it does not show the welcome

### Requirement: Joining from an invitation link

The welcome SHALL offer "I have an invitation link". The app SHALL accept only a whole https invitation link, find the server by its origin alone, open the invitation in the system browser only at the origin it saved, and then show that server's sign-in, saying to come back after joining. The link is a secret: it SHALL NOT be stored, logged, shown in errors or sent to the registry, and the field SHALL be cleared once used and on leaving. The app SHALL NOT read the clipboard itself.

#### Scenario: Pasted link

- **WHEN** a person pastes `https://home.example.org/invite/<token>` and opens it
- **THEN** the browser opens that link, the registry sees only `https://home.example.org`, and the app shows its sign-in

#### Scenario: Browser does not open

- **WHEN** the system browser cannot be opened
- **THEN** the app says so and stays on the invitation page

### Requirement: A checked server is shown as found

The connect screen of each app SHALL ask for the address the person uses at home. After a successful check it SHALL show the server's origin in one row marked "Found" with an icon, offer "Sign in with browser" as the main action, say that this opens a browser window where passkeys and saved sign-ins work, and move focus to the found row. It SHALL NOT show a household name that the server does not give to signed-out visitors.

#### Scenario: Server found

- **WHEN** a person connects to `home.example.org` and the check succeeds
- **THEN** the screen shows `https://home.example.org` marked "Found", focuses that row and offers "Sign in with browser"

### Requirement: OpenID metadata comes from the confirmed origin

After the person confirms a switch to `public_url`, the app SHALL discard every document fetched from the entered origin and fetch discovery and the OpenID configuration again from `public_url`. It SHALL use OpenID metadata only when `issuer` equals `public_url` and `authorization_endpoint`, `token_endpoint` and `jwks_uri` are same-origin with it.

#### Scenario: Metadata from a hostile entered origin

- **WHEN** a person enters `https://evil.example`, whose discovery claims `public_url` `https://home.example.org` and links an OpenID configuration with `issuer` `https://home.example.org` and `token_endpoint` `https://evil.example/token`, and the person confirms the switch
- **THEN** the app discards that configuration, fetches `https://home.example.org/.well-known/stube` and its OpenID configuration, and never sends a code or `code_verifier` to `https://evil.example`

#### Scenario: Cross-origin endpoint in the metadata

- **WHEN** the OpenID configuration of `https://home.example.org` names `token_endpoint` `https://other.example/token`
- **THEN** the app refuses to sign in with "This server's sign-in configuration is invalid" and makes no request to `https://other.example`

### Requirement: Sign-in uses the platform browser with PKCE

Sign-in SHALL use authorization code flow with PKCE S256, `state`, `nonce` and `resource` in the platform authentication browser, never an embedded webview. The app SHALL validate the callback and ID token before exchanging or storing credentials. Photos SHALL use its app-owned iOS authenticator; the shared Flutter authenticator SHALL remain plugin-backed.

#### Scenario: Passkey sign-in

- **WHEN** the person taps "Sign in", picks a passkey on the server's login page in the platform browser, and the browser returns to `dev.stube.photos.auth:/oauth/callback` with a code
- **THEN** the app exchanges the code with its `code_verifier`, stores the refresh token in the platform keystore, and shows the signed-in household

#### Scenario: Upstream federation

- **WHEN** the person chooses an upstream provider on the server's login page and completes it in the same browser session
- **THEN** the app receives a code and signs in exactly as for a passkey

#### Scenario: Mismatched state

- **WHEN** the callback's `state` differs from the one the app sent
- **THEN** the app discards the code, makes no token request, keeps nothing and says in plain words that the sign-in did not match this one

#### Scenario: Mix-up attack

- **WHEN** the callback carries `iss` different from the discovered issuer
- **THEN** the app discards the code and makes no token request

#### Scenario: Person cancels

- **WHEN** the platform authentication flow returns no callback or reports cancellation
- **THEN** the app returns to the sign-in step, says "Sign-in didn't complete. Try again if you still want to sign in." without claiming why it ended, keeps nothing and puts focus back on Sign in

#### Scenario: Photos iOS cannot present or start the authentication session

- **WHEN** Photos iOS has no presentation anchor or `ASWebAuthenticationSession.start()` returns false
- **THEN** the sign-in step shows a fixed safe diagnostic code and an actionable retry message, makes no token request, changes no account, token or selection state, and allows a later retry

#### Scenario: Explicit Photos browser override and shared platform default

- **WHEN** Photos is composed with an explicit `BrowserAuthenticator`, or another caller uses the shared Flutter authenticator on Android
- **THEN** the supplied Photos authenticator remains authoritative and the shared authenticator stays plugin-backed

#### Scenario: Accepted iOS authentication session completes with canceledLogin

- **WHEN** an accepted Photos iOS authentication session completes with Apple's `canceledLogin` result
- **THEN** the sign-in step says the sign-in did not complete and may be retried, without claiming the browser was visible or that the person dismissed it; nothing is kept

#### Scenario: Terminal authentication callback is invalid

- **WHEN** the authentication session completes with a URL with the wrong scheme, host or path, or with missing, duplicate or wrong `state`
- **THEN** the coordinator resolves once with fixed code `AUTH_CALLBACK_INVALID`, and OAuth makes no token request or account write

#### Scenario: Invalid callbacks keep OAuth validation unchanged

- **WHEN** the callback has a different `state` or `iss`, a different origin or path, or a missing or duplicate `state`
- **THEN** the app discards it before exchange, makes no token request, and keeps no credentials

#### Scenario: Invalid ID token after code exchange

- **WHEN** the token endpoint returns an ID token that fails validation after the code is exchanged
- **THEN** the app rejects the sign-in and keeps no token, account, or selection state

#### Scenario: Access denied by the server

- **WHEN** the callback carries `error=access_denied`
- **THEN** the app says the server did not let the person in, stores nothing and offers to try again

### Requirement: Each app has its own sign-in redirect

Each app SHALL use only its own private-use redirect (`dev.stube.photos.auth:/oauth/callback` for the Photos app, `dev.stube.general.auth:/oauth/callback` for the General app), so sign-in needs no host but the person's own server. The General app's link scheme `dev.stube.general:` SHALL NOT carry a sign-in. The apps SHALL refuse a callback whose scheme, host, path or `state` is not the one they asked for, and SHALL NOT request `instance:admin`.

#### Scenario: Both apps installed

- **WHEN** the Photos and General apps are both installed and the person signs in to the Photos app
- **THEN** the code returns to the Photos app only

#### Scenario: Android browser without Auth Tab

- **WHEN** the default Android browser has no Auth Tab
- **THEN** the Photos app uses the same `redirect_uri` in Custom Tabs, and another app that registered the scheme and gets the code cannot exchange it without the `code_verifier`

#### Scenario: Another app asks as Stube

- **WHEN** another app starts its own sign-in as `stube-app` with a Stube app's redirect
- **THEN** no code is issued until the person signs in or continues on the server's "Continue as" page

#### Scenario: Admin scope refused

- **WHEN** a modified build requests `instance:admin` for `stube-app`
- **THEN** the redirect carries `error=invalid_scope` and no code is issued

### Requirement: Tokens are stored securely and readable in the background

Refresh tokens SHALL be stored only in the platform keystore with device-only accessibility that permits reads after the first unlock; access tokens SHALL be kept only in memory. Tokens SHALL be excluded from device backups.

#### Scenario: Background task after reboot and unlock

- **WHEN** the phone restarted, was unlocked once, and is locked again when a background backup task starts
- **THEN** the task reads the refresh token and obtains an access token

#### Scenario: Restore to a new phone

- **WHEN** a person restores a device backup onto a new phone and opens the app
- **THEN** no account is signed in and the app asks to sign in

### Requirement: Refresh is serialised across isolates

Token refresh SHALL hold an exclusive lock per account, re-read the stored refresh token after acquiring it, store the rotated token durably before using the new access token, and release the lock. A second isolate needing a token SHALL use the token the first one stored instead of refreshing with the old one.

#### Scenario: UI and background refresh at once

- **WHEN** the UI isolate and a background backup isolate both find their access token expired and refresh concurrently
- **THEN** the server sees the account's current refresh token spent once, the second isolate refreshes with the rotated token, and both continue with valid access tokens

#### Scenario: Lost refresh response

- **WHEN** a refresh request was sent and the connection dropped before the response arrived
- **THEN** the app keeps the stored refresh token and retries with it

#### Scenario: Refresh token rejected

- **WHEN** the token endpoint answers `invalid_grant`
- **THEN** the account is marked signed out with reason "session ended", backup pauses with reason `auth`, and the app shows "Sign in again"

### Requirement: Expired access tokens are refreshed once on 401

When an API call returns 401 with problem type `urn:stube:problem:unauthenticated`, `stube_core` SHALL refresh the access token once and repeat the call with the same `Idempotency-Key`; after a second 401 the app SHALL mark the account signed out. Photos and Hub SHALL do that only when the sign-in has ended or the phone keeps no token; otherwise it SHALL keep the account and, without opening a sign-in by itself, let the person sign in again.

#### Scenario: Token expired during a mutation

- **WHEN** an album creation returns 401 `urn:stube:problem:unauthenticated` because the access token just expired
- **THEN** the client refreshes, repeats the request with the same `Idempotency-Key`, and the server creates one album

#### Scenario: Membership removed

- **WHEN** the person was removed from the household, which revokes their refresh token families for it, so the app's refresh answers `invalid_grant`
- **THEN** the account is signed out and the app asks to sign in again

#### Scenario: Photos is refused although the sign-in has not ended

- **WHEN** the token endpoint gives Photos a fresh token and the server still answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the person stays signed in, the Library, albums, photos and videos say to sign in again, and a refused add-photos page opens the sign-in; Cancel stays signed in and no sign-in opens again by itself

#### Scenario: Hub is refused although the sign-in has not ended

- **WHEN** the token endpoint gives Hub a fresh token and the server still answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the person stays signed in, and over the page Hub says to sign in again, offering "Sign in again" and a way to close the message; no sign-in opens by itself

#### Scenario: Photos' sign-in was ended elsewhere

- **WHEN** the person used "Sign out everywhere" or removed the device, and the refresh answers `invalid_grant`
- **THEN** Photos signs the account out at once

### Requirement: Hub keeps its pages while a sign-in is refused

While a sign-in is refused but not ended, Hub SHALL keep its tabs, open page and last app list, with its banner the only "Sign in again". Without an app list the page SHALL offer it instead, never both. A page that never loaded SHALL offer "Try again". After "Close" the banner SHALL stay away until the person does something; once everything refused loads again it SHALL go. A 403, a left household, a switched-off app and an ended sign-in SHALL still remove content.

#### Scenario: The app list is refused on returning to Hub

- **WHEN** Hub comes back to the foreground and the server refuses the app list with 401 although the sign-in has not ended
- **THEN** the tabs and the open page stay, under the one banner

#### Scenario: Cold start

- **WHEN** Hub starts and has no app list, and the server refuses it
- **THEN** the page offers "Sign in again" and no banner shows

#### Scenario: Closed

- **WHEN** the person closed the banner and a read nobody asked for is refused
- **THEN** the banner stays away, and it returns with the next refusal after the person does something

#### Scenario: Accepted again

- **WHEN** the server accepts the sign-in again and what was refused loads
- **THEN** the banner goes, and stays while another app's page is still refused

#### Scenario: Access is taken away

- **WHEN** the app list answers 403
- **THEN** the pages are gone

### Requirement: Photos keeps what a refused load was to replace

While the sign-in has not ended, Photos' Library, albums, and an open photo or video SHALL keep what they show when a read is refused with 401 or fails, say why and offer "Try again". After a 401 the Photos app also offers "Sign in again"; in Hub only the banner does. A 403 or 404 for the content and an ended sign-in SHALL remove it. A first read with nothing to show SHALL say so in its place. One account SHALL NOT see what another one's screen kept.

#### Scenario: Photos in Hub is refused

- **WHEN** only Photos' reads are refused in Hub although the sign-in has not ended
- **THEN** the photos stay with "Try again" and a note that the server did not accept the sign-in, Hub's banner offers "Sign in again", and no sign-in page opens by itself

#### Scenario: A refresh is refused

- **WHEN** an album with photos is refreshed and the server answers 401 although the sign-in has not ended
- **THEN** its photos and pictures stay, with "Try again" and "Sign in again"

#### Scenario: A refresh fails

- **WHEN** the refresh of an open album finds the server unavailable
- **THEN** its photos stay, with why and "Try again"

#### Scenario: The Library is read again

- **WHEN** a pull, or coming back to the Library tab, is refused or fails
- **THEN** its photos and pictures stay, with why and "Try again"

#### Scenario: A photo or video is refused

- **WHEN** an open photo or video gets a 401 although the sign-in has not ended
- **THEN** it stays open with what it showed, "Try again" and "Sign in again", and no sign-in opens by itself

#### Scenario: Access was taken

- **WHEN** the read answers 403 or 404, the server ended the sign-in, or the phone lost its token
- **THEN** the photos are removed

#### Scenario: Another account

- **WHEN** another account is opened after a screen kept refused content
- **THEN** none of that content is shown

### Requirement: Household switching

An account that is a member of several households SHALL switch households by token exchange of its current refresh token with the target household's global id. Local caches, sync states and backup devices SHALL be keyed by server, account and household.

#### Scenario: Switch household

- **WHEN** a member of households A and B switches from A to B in the General app
- **THEN** the app exchanges the refresh token with `household=<B>`, shows B's modules, and none of A's cached items are visible

#### Scenario: Switch to a household the account left

- **WHEN** the person tries to switch to household C after their membership in C was removed
- **THEN** the exchange fails, the app stays in the current household and shows "You are no longer a member of C"

### Requirement: Sign-out revokes and clears

Signing out SHALL revoke the refresh token at the server (best effort, which also ends the linked webview session family), delete it from the keystore, clear the module webview cookie store, and cancel scheduled backup work for that account. It SHALL keep the backup ledger, and SHALL delete cached media and metadata only after the person confirms.


#### Scenario: Sign out offline

- **WHEN** the person signs out without network
- **THEN** the token is deleted locally, scheduled backup is cancelled, and a later API call with the old access token is not attempted

#### Scenario: Sign in again on the same phone

- **WHEN** the person signs out and signs in again to the same household
- **THEN** backup continues from the ledger without uploading already backed-up items

### Requirement: One file says which account opens

The Photos app SHALL keep the selected account and pending server in one `selection.json` beside account records and write it atomically, one write at a time. Older `{account, pendingServer}` files remain valid. Only an explicit choice changes the selected account or pending server. An account is named by its key (canonical origin and account id), never by origin alone.

#### Scenario: Two writes in a row

- **WHEN** the person selects one account and then another without waiting
- **THEN** the file ends with the second account and no temporary file is left

#### Scenario: Two accounts on one server

- **WHEN** two accounts are signed in on the same server and one is selected
- **THEN** the selection names that account's key and the other account is not opened by the shared origin

### Requirement: Photos retries an unreadable selection file

An I/O failure reading `selection.json` SHALL show Retry before account fallback. Mutations SHALL reread and refuse writes while the file remains unreadable. A missing file SHALL retain first-run no-selection behavior.

#### Scenario: A persisted sign-out chooser is temporarily unreadable

- **WHEN** Photos cannot read a saved `selection.json` containing a sign-out chooser
- **THEN** it keeps the file unchanged, opens no account, refuses selection writes, and offers Retry

#### Scenario: No selection file exists on first run

- **WHEN** `selection.json` has never been created
- **THEN** Photos follows its existing no-selection startup order

### Requirement: Photos persists non-secret sign-out routing state

The selection file SHALL hold optional sign-out recovery metadata, suppression and revocation account keys, successful reauthentication state, and the latest non-secret sign-out attempt ID for each account. Per-account attempt IDs SHALL remain when another account replaces the single recovery marker, so delayed work can be fenced against newer intent. It SHALL NOT hold credentials or opaque server identifiers outside the account key.

#### Scenario: Sign-out routing state survives restart

- **WHEN** Photos records a sign-out outcome or a successful reauthentication of a previously suppressed account
- **THEN** it atomically saves the corresponding non-secret routing state with the selected account and pending server

### Requirement: Suppress accounts whose revoked secret remains on disk

When a server revoked an account but its local sign-out token could not be removed, Photos SHALL persist its key in `suppressedAccounts`. The key stays suppressed across account selections and relaunch. Only a successful `AccountSessions.adopt` for that same key releases it. After successful adoption, a new sign-out intent SHALL invalidate the run-local adoption exception only after the marker is durable and the active session is rechecked, before cleanup can revoke the account.

#### Scenario: Revoked account stays suppressed after another account is selected

- **WHEN** a server revokes an account but local token deletion fails, and the person opens another account
- **THEN** the first account remains suppressed in the account switcher and after relaunch until a successful sign-in adopts that same account key

#### Scenario: A newer sign-out follows a successful reauthentication

- **WHEN** an account is successfully adopted in the current run and the person later confirms another sign-out for it
- **THEN** after the new sign-out marker is saved and the active session is rechecked, Photos invalidates the earlier adoption exception so a later revoked-secret result suppresses the account again

#### Scenario: A later sign-in preserves an existing reauthentication exemption

- **WHEN** a successful adoption releases an account's suppression and another successful sign-in occurs before the earlier sign-out outcome arrives
- **THEN** the later sign-in preserves the existing exemption, while a newly persisted same-account sign-out still invalidates it

#### Scenario: A failed reauthentication choice save is carried into the next selection save

- **WHEN** a successful sign-in's selection write fails and the person later explicitly opens another account
- **THEN** the next successful selection write releases only the authenticated account's prior suppression while its captured sign-out marker is still current, and a newer sign-out marker takes precedence

#### Scenario: A delayed sign-out outcome carries a failed reauthentication release across app roots

- **WHEN** a successful reauthentication's selection write fails while an earlier sign-out outcome is still pending, and another app root later records that outcome
- **THEN** the outcome write carries the release forward using the same sign-out attempt identity across status changes, and a later successful explicit selection persists the release unless a newer sign-out intent superseded it

#### Scenario: A newer fence does not replace the restored chooser identity

- **WHEN** Photos reads Alex's chooser A, adopts Alex, saves a newer Alex sign-out intent B, then the adoption selection read fails and B safely rolls back
- **THEN** rollback is the first successful writer and restores chooser A with fence B; the stale release for A cannot clear it, while a later successful adoption that observed B may clear A

#### Scenario: An older failed release does not replace a newer pending release

- **WHEN** a successful adoption after Alex's newer fence has a failed selection write, then a different root's older-fence read fails after another account's intent displaced the displayed marker
- **THEN** Photos retains both candidates, applies only the one matching the durable newer fence, and preserves that release until a successful write

#### Scenario: A reauthentication release survives a transient selection read failure

- **WHEN** Photos has read a recovery chooser, a successful sign-in adopts its account, and the next selection read fails temporarily
- **THEN** Photos refuses to write the unreadable selection and carries the release only for the last readable sign-out attempt, applying it after storage recovers unless a newer same-account intent superseded it

#### Scenario: Mixed suppression entries retain valid account keys

- **WHEN** Photos reads a suppression list containing valid nonblank string keys and invalid entries
- **THEN** it keeps the valid keys and logs the invalid list once

### Requirement: Preserve a previous unresolved sign-out

When a new sign-out intent replaces an unresolved sign-out marker, Photos SHALL atomically add the prior account key to `suppressedAccounts`, preserving all existing suppressions and the pending server choice. The queued intent SHALL return a bounded attempt handle containing only the new marker and previous marker.

#### Scenario: A second account signs out before the first choice was saved

- **WHEN** an earlier outcome and a later account selection could not be saved, then a different account begins sign-out
- **THEN** the first account remains suppressed after relaunch while the new sign-out marker names the second account

### Requirement: Roll back a sign-out that did not reach cleanup

After a stale-session check or an SDK blocked/live-secret no-op, Photos SHALL restore the previous recovery marker only if the attempt marker is still current. Rollback SHALL preserve the latest selected account, pending server and suppression keys. A newer marker SHALL remain untouched, and a failed rollback write SHALL leave the new durable attempt marker in place.

#### Scenario: A blocked second sign-out restores the first chooser

- **WHEN** Alex's recovery chooser is current, Bea is opened without saving that choice, and Bea's sign-out is safely blocked or its secret remains live
- **THEN** Photos restores Alex's chooser and, after relaunch with Bea as the sole openable account, still requires an explicit choice

#### Scenario: A blocked sign-out does not restore a chooser released by reauthentication

- **WHEN** Alex successfully reauthenticates while Alex's prior recovery chooser is current, Alex's selection write fails, then Bea begins sign-out and it is safely blocked
- **THEN** rollback applies Alex's release before choosing the prior marker, so Alex's obsolete chooser stays cleared after relaunch

#### Scenario: A stale rollback cannot replace a newer recovery

- **WHEN** another recovery update replaces a sign-out attempt marker before the first attempt rolls back
- **THEN** Photos leaves the newer marker and its suppression keys unchanged

#### Scenario: A failed rollback keeps the attempt marker

- **WHEN** restoring the prior recovery marker cannot be written
- **THEN** Photos keeps the new durable attempt marker so startup still requires a choice

#### Scenario: An unknown recovery status keeps the chooser

- **WHEN** a recovery marker has a valid account key and canonical origin but a missing or unknown status
- **THEN** Photos treats it as interrupted, keeps the explicit chooser and preserves the marker's account and origin

### Requirement: Photos confirms active-account sign-out

Photos SHALL confirm sign-out and explain its local cache and backup-ledger outcome. Before `AccountSessions.signOut`, it SHALL atomically persist an optional `signOutRecovery` marker with the account key, canonical origin, non-secret status and unique attempt identity, preserving the prior choice and pending server. A failed marker write SHALL leave the session untouched. Old `{account, pendingServer}` files remain valid.

#### Scenario: Photos sign-out is cancelled or cannot save its marker

- **WHEN** a person cancels, or confirms while selection storage cannot save the marker
- **THEN** no SDK sign-out runs and account data, selection and pending server stay unchanged

#### Scenario: Photos sign-out is blocked

- **WHEN** sign-out is blocked or its secret may still be live
- **THEN** Photos keeps the current session and offers a truthful retry

#### Scenario: Photos cleanup partly fails after the secret is ended

- **WHEN** the secret was revoked or deleted but later cleanup failed
- **THEN** Photos leaves the signed-in screen and explains what remains

### Requirement: Photos keeps the sign-out confirmation reachable

The sign-out confirmation's explanation SHALL scroll on short screens and at large text sizes while Cancel and Sign out remain reachable.

#### Scenario: Long sign-out explanation on a short screen

- **WHEN** the person reads the sign-out confirmation on a short screen with large text
- **THEN** they can reach the backup-history explanation and activate Cancel or Sign out

### Requirement: Photos routes after explicit sign-out

A stored `signOutRecovery` marker SHALL prevent automatic account selection after interruption or sign-out. Photos SHALL offer explicit open choices for all openable accounts, even one, and offer sign-in when none remain. An explicit open or kept sign-in consumes the marker. A stale-session check or SDK blocked no-op restores the prior marker only while its exact attempt identity remains current. Startup without a marker keeps its existing routing.

#### Scenario: Photos restarts with other accounts after sign-out

- **WHEN** Photos restarts with a sign-out marker and one or more openable accounts
- **THEN** it offers each account and sign-in again, preserves the pending server, and opens none until a choice is kept

#### Scenario: Photos restarts without another account

- **WHEN** Photos restarts with a sign-out marker and no openable accounts
- **THEN** it offers sign-in again instead of falling back to an older or default account

#### Scenario: Offline revocation is unconfirmed after relaunch

- **WHEN** Photos signs out offline and restarts with its sign-out marker
- **THEN** only when that outcome was saved, it explains that local sign-out completed but the server did not confirm revocation

#### Scenario: The offline outcome could not be saved

- **WHEN** the SDK deletes the local sign-out token after revocation is unconfirmed, but writing that outcome fails
- **THEN** the pending marker and explicit chooser remain, and Photos says sign-out may not have finished

#### Scenario: The account lock could not be checked

- **WHEN** sign-out is safely blocked because Photos could not read the account lock
- **THEN** Photos keeps the session and says it could not verify sign-out state, without saying another task is using the account

### Requirement: Photos selection updates serialize by file path

Selection mutations SHALL serialize by selection-file path across replacement app roots in this process and reread the durable value before comparison and write. Rollback SHALL compare the exact unique attempt identity, including a same-account replacement, and preserve the latest choice, pending server and suppression keys.

#### Scenario: a replacement root saves a newer choice during a paused rollback

- **WHEN** an old root pauses after writing its sign-out intent and a replacement root opens another account
- **THEN** the replacement choice is durable before the old root resumes, and the old rollback leaves that choice and its suppression keys unchanged

### Requirement: Start shows the first page that fits

After a restore the app SHALL show the first that applies: a retry page when account storage is busy or unreadable; the selected account when it is signed in; the sign-in step of a pending server saved on this phone; the page of the selected account when it is signed out or unavailable, with an "Open <other>" choice per other signed-in account; the first signed-in account in the order they were added; the other restore tiers.

#### Scenario: A selected account beats an older live one

- **WHEN** two accounts are signed in, the second is selected, and the app restarts
- **THEN** the second account opens, before and after the restart

#### Scenario: Selected account signed out

- **WHEN** the selected account needs a new sign-in and another account is signed in
- **THEN** the selected account's page shows with an "Open <other>" choice, and nothing is selected until the person taps it

#### Scenario: Nothing selected

- **WHEN** no account is selected and two accounts are signed in
- **THEN** the older account opens

#### Scenario: Storage busy

- **WHEN** account storage is busy and an account is selected
- **THEN** the retry page shows and the selection is not read

#### Scenario: The account is locked as the app starts

- **WHEN** another task holds the only account's lock as the app starts
- **THEN** the loading screen stays while the app asks again for up to 30 seconds, and opens the account once the lock is free; after that it says another task is using the account, with Try again
- **AND** with another account to open, the page and its "Open <other>" choices show at once

### Requirement: An unusable selection is ignored, not repaired

A pending server that no saved server names, and a selected account that restore did not return, SHALL be ignored for that run, said once in the log as a code without the address, and left in the file. When the file cannot be read the app SHALL route as if nothing was chosen and SHALL refuse every change to the file until it can be read.

#### Scenario: Unknown pending server

- **WHEN** the file names a pending server that is not saved on this phone
- **THEN** the app asks that address nothing, logs one code, and keeps the entry

#### Scenario: Unreadable file

- **WHEN** `selection.json` cannot be read
- **THEN** the app routes as if nothing was chosen, leaves the file as it is and refuses to change it

### Requirement: The last explicit action wins

Every explicit action (Try again, Open, a different address, Don't follow) SHALL end what an earlier action started: a restore or save that finishes late SHALL show nothing. Opening an account SHALL show it at once and save the choice after that. A newly signed-in account that is not on screen SHALL be saved as chosen before it shows, waiting at most 5 seconds. A failed save SHALL leave the account open with a quiet notice.

#### Scenario: The app is closed right after signing in

- **WHEN** a sign-in succeeded and the signed-in screen shows
- **THEN** the selection file already names that account

#### Scenario: The save hangs after signing in

- **WHEN** a sign-in succeeded and the save takes longer than 5 seconds
- **THEN** the account shows while the save goes on, and a notice appears only if it fails

#### Scenario: Late result after a newer choice

- **WHEN** the person taps "Open" while a retry of the start is still running
- **THEN** the account opens and the late restore shows nothing

#### Scenario: The choice cannot be saved

- **WHEN** the person opens an account and the selection cannot be written
- **THEN** the account stays open with a quiet notice, and the next launch applies the old selection

### Requirement: A moved server is followed only when the person says so

When a saved server reports a `public_url` other than its saved address, the app SHALL ask before contacting the new address and SHALL NOT move, sign out or remove any account on the old address. Choosing the new address SHALL save it and remember it as pending; keeping the old one SHALL change and contact nothing.

#### Scenario: Follow a move

- **WHEN** a saved server answers with a new `public_url` and the person confirms
- **THEN** the new server is saved and pending, and the old account stays listed and signed in

#### Scenario: Keep the old address

- **WHEN** the person keeps the old address
- **THEN** nothing is saved or contacted, no selection is written, and the page offers a way out

### Requirement: The pending step offers its exits

The sign-in step of a pending server SHALL offer "Open <name> (already signed in on <new>)" for each account on that server, "Sign in to <new>", "Don't follow <new>" and "Use a different address". "Don't follow" SHALL forget the pending server durably and leave the selected account as it was. Saving another server from the address screen SHALL forget the pending one; saving the pending server itself SHALL keep it.

#### Scenario: Don't follow

- **WHEN** the person taps "Don't follow <new>"
- **THEN** the pending server is forgotten, the selected account is unchanged, and it stays gone after a relaunch

#### Scenario: Don't follow cannot be saved

- **WHEN** forgetting the pending server fails
- **THEN** the step stays and says the choice could not be saved, and a relaunch shows the step with its exits

#### Scenario: Another server while pending

- **WHEN** the person saves a different server from the address screen
- **THEN** the pending server is forgotten and the new server's step shows

### Requirement: A server that cannot be saved is named by its origin

When a server cannot be saved, the message SHALL name it only by its canonical origin, never by what was typed, and no half-saved entry SHALL remain. A release build SHALL never follow a plain-`http` address beyond loopback.

#### Scenario: A typed path and token

- **WHEN** the phone cannot save an address the person typed with a path and a token in it
- **THEN** the message names the canonical origin only and nothing is left saved

### Requirement: A sign-in has one commit point

A browser sign-in SHALL keep an account only through `AccountSessions.adopt`. The app SHALL call it only when, in the same turn of the event loop, the sign-in is still current: the person has chosen nothing else since it started and its panel is on screen. Closing the app SHALL NOT cancel a call to `adopt` that has started.

#### Scenario: Two taps, one sign-in

- **WHEN** the person taps Sign in twice in the same frame
- **THEN** the browser opens once

#### Scenario: The commit check

- **WHEN** the browser returns a valid code after the person chose something else
- **THEN** `adopt` is not called

### Requirement: A sign-in the person left keeps nothing

Until the commit point (phase A) Open, a different address, Don't follow, Back and Try again SHALL stay available, and any of them SHALL abandon the sign-in. An abandoned sign-in, however its browser ends, SHALL NOT adopt, revoke, forget, sign out or write to account storage, keystore or selection, SHALL change nothing on screen, and SHALL log only `sign_in_abandoned`.

#### Scenario: Leaving while the browser is open

- **WHEN** the person opens another account, uses a different address, stops following or goes back while the browser is open, and the browser then returns a valid code
- **THEN** nothing is adopted, revoked or written, and the page the person chose stays

#### Scenario: The app closes in phase A

- **WHEN** the app closes while the browser is open
- **THEN** nothing is adopted or written and nothing throws

### Requirement: A sign-in being kept holds the page

From the commit point until `adopt` returns (phase B) every competing action SHALL be disabled with a busy state, including the visible and the system back. When `adopt` succeeds and the page is open the account SHALL open and then be saved as the selection; when it fails the page SHALL say so, the selection SHALL stay, and the person SHALL be able to try again.

#### Scenario: Controls while kept

- **WHEN** `adopt` is running
- **THEN** Open, Don't follow, Use a different address, Sign in and Back are disabled and the system back does nothing

#### Scenario: Kept

- **WHEN** `adopt` succeeds
- **THEN** the account opens and is selected

### Requirement: A sign-in finished after the app closed selects nothing

When `adopt` succeeds after the app closed, the account and its secret SHALL stay stored, and nothing SHALL be selected, shown or navigated. No sign-in SHALL remove, sign out, forget or revoke another session, and signing in again as a known account SHALL update it in place.

#### Scenario: Closed during phase B

- **WHEN** the app closes while `adopt` runs and `adopt` then succeeds
- **THEN** the account and secret are stored, the selection bytes are unchanged and nothing throws

#### Scenario: A signed-in account is untouched

- **WHEN** account A is signed in and the person signs in to account B
- **THEN** A's record and secret are exactly as they were

#### Scenario: Relaunch

- **WHEN** the app starts after such a sign-in with A (signed in), C (signed out) or nothing selected
- **THEN** A opens; C's page shows with "Open B" among its choices; the older signed-in account opens, and B only when it is the only one

### Requirement: The app owns the one sign-in above the panels

The sign-in SHALL be owned by the page that holds the panels, so rebuilding a panel or reaching another through the address screen cannot start a second one while one is current. A new sign-in MAY start once the earlier one is abandoned, and the earlier one's late result SHALL be dropped. Everything a sign-in needs SHALL be taken when it starts.

#### Scenario: Back to a rebuilt panel

- **WHEN** the person leaves the panel, returns to a rebuilt one and signs in again while the first browser is open
- **THEN** a second browser opens and only its result can be kept

#### Scenario: A rebuild that is not a choice

- **WHEN** the page rebuilds with a sign-in current and the person chose nothing
- **THEN** Sign in stays disabled and no second browser opens

#### Scenario: Another server's panel

- **WHEN** the person moves to the sign-in of server S2 while a sign-in to S1 exchanges its code
- **THEN** S1's result is not kept under S2, shows nothing on S2's page, and does not disable S2's Sign in

### Requirement: Busy states always clear

After every save the app starts and after every sign-in ends, whether it succeeded, was abandoned, was cancelled, failed or the app closed, the busy and disabled states SHALL clear through the page's own state.

#### Scenario: A save fails late

- **WHEN** Open, Don't follow or an address save finishes late with a failure
- **THEN** Sign in and the other controls are enabled again

### Requirement: Sign-in diagnostics carry codes only

Logs and notices written for a sign-in SHALL carry codes and plain words only, never an authorization code, `state`, verifier, token, session id, address, email or query.

#### Scenario: Every way a sign-in ends

- **WHEN** a sign-in is abandoned, cancelled, refused, fails or is closed
- **THEN** the log holds only codes and no notice contains a secret or an address

### Requirement: Back and the typed address

The address screen SHALL show a visible Back when there is a page to go back to, and none otherwise; going back SHALL ask no server anything. While a server is being added neither the visible nor the system back SHALL leave. What was typed SHALL survive a trip away and back and be cleared when the server is saved or an account opens. A message SHALL be read out once, in a live region.

#### Scenario: Back keeps the draft

- **WHEN** the person types an address, leaves for another page and comes back
- **THEN** the field holds what was typed

#### Scenario: Back while adding

- **WHEN** a server is being added and the person taps Back or uses the system back
- **THEN** nothing leaves and the saved server is handled when the request ends

#### Scenario: Nothing to go back to

- **WHEN** the address screen is the first page
- **THEN** it shows no Back

### Requirement: The signed-in Photos page gives honest account context

The signed-in Photos page SHALL identify the app, show the signed-in account's display name when available, and show the server's discovery name and canonical origin. It SHALL not display opaque account or household identifiers as names. Until backup setup exists, it SHALL say that photo backup is not available yet. Existing notices SHALL remain visible and be exposed in a live region.

#### Scenario: Signed-in account with a display name

- **WHEN** a signed-in account has a display name and its server has a discovery name
- **THEN** Photos shows the name, server name and canonical origin, and says photo backup is not available yet

#### Scenario: Missing display name and household label

- **WHEN** the account has no display name and only an opaque household ID
- **THEN** Photos uses a generic signed-in label and does not show the account ID or household ID

#### Scenario: A selection notice is present

- **WHEN** opening the account could not save the selection
- **THEN** Photos shows the notice in a live region alongside the account context
### Requirement: Switching signed-in Photos accounts is explicit and unambiguous

From signed-in Photos, a person SHALL switch among restored accounts. The picker SHALL use saved name and canonical origin, add saved email only when needed, and protect account and household IDs and raw URIs. Only available, distinguishable accounts may be selected. Cancel or selection-read failure preserves the current account and saved choice. Switching reuses existing open and selection paths and notice.
#### Scenario: Choosing accounts safely
- **WHEN** canceled, unreadable, unavailable, or indistinguishable (including a current-account collision)
- **THEN** the current choice is preserved and disabled rows explain why
- **WHEN** a distinct account is chosen, with email only as needed
- **THEN** it opens and is selected; write failure keeps it open with the existing notice
