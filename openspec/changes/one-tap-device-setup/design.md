## Context

App passwords exist: one per device, bound to one household, stored as a hash, limited to module scopes, created after a recent sign-in. The username is `a-z 0-9 . _ -` and the password is `stube_app_` plus base64url. Both fit into XML and a URL without escaping, and neither can hold a colon. Household and device names can hold anything.

Identity serves the sign-in pages under a strict policy: scripts and forms from the same origin only, and every POST needs the server's own `Origin`.

## Decisions

### D1. The link holds a token, and redeeming it makes the password

`POST /api/v1/me/device-setups` takes `{ "name", "apps", "replaces"?, "session"? }` and answers 201 with `{ "url", "qr_svg", "expires_at" }`. It asks for the same recent sign-in from a first-party app as creating an app password does. The URL is `<public_url>/device-setup#<token>`, with 256 random bits. Only the SHA-256 hash is stored.

Redeeming runs in one transaction: it marks the row as used if it is not yet (`UPDATE … RETURNING`, so of two attempts only one wins), checks access again and inserts the app password. A failure rolls everything back and the link still works. No password exists before that moment, and none is stored readable after it.

An account has one open link per household. A new one replaces the last. The route therefore stores no answer for a repeated `Idempotency-Key`, like the account recovery link: a retry makes a new link and the lost one is dead. A sealed copy of the token would otherwise lie in the database.

A used row stays until it expires, so that a second request can be recognised. If one comes within a minute of the first, the server logs that this happened, without the token. This tells the trial on a real iPhone whether Safari asks twice.

### D2. The token stays in the URL fragment

A browser does not send the fragment to the server. A link preview or a scanner that opens the link gets a page that is the same for everyone, and no access log holds the token. A static script reads the fragment, removes it from the address bar and puts it into a form. The person's tap sends the form with `POST /device-setup`. Without JavaScript the page says that it needs it.

The page names the risk of a foreign link: "Check that this account is yours. With someone else's link, what you add to your calendar and contacts goes to them."

Once the script has the token, it asks `POST /device-setup/details` what the link is for and shows the server, the household, the account name and the device name before the tap. This neither uses the link up nor counts as a wrong attempt. Whoever holds the token could redeem it anyway, and a request without a living token gets the answer of a dead link. The page itself stays the same for everyone.

The script removes the token with `history.replaceState`, so neither the address bar nor the history entry keeps it. A reload, or the address copied into another browser, therefore has no link, and the page says so instead of calling the link dead. The page has the headers of the sign-in pages (`frame-ancestors 'none'`, no inline script, `no-store`, `Referrer-Policy: same-origin`). `no-referrer` would be no safer, because a referrer never holds the fragment, and it breaks the form: browsers then send `Origin: null`, which the origin check refuses.

### D3. The answer is a normal form response

`POST /device-setup` answers with `Content-Type: application/x-apple-aspen-config`, `Content-Disposition: attachment; filename="stube.mobileconfig"` and `Cache-Control: no-store`. Apple's archived profile service guide says that this type makes Safari treat the response as a profile. It does not say how Safari treats the answer to a form.

A `blob:` address made by a script is not used. We found no source that says it offers the install.

The connection can fail after the tap and before the file arrives. The page then lets the person ask again: a link that still works brings the button back, and a used one means that the server made the file, so the page says where to look and how to make a new link. The first tap stays a plain form submit.

The page stays open behind the download, so it shows the next steps before the tap: open Settings, choose the downloaded profile, choose Install. Apple deletes a profile that is not installed within 8 minutes.

### D4. The profile

One `Configuration` with one `com.apple.caldav.account` and one `com.apple.carddav.account`, each only when its app was chosen. Each has the host (an IPv6 address without the brackets of a URL), the port if it is not 443, SSL on, the username, the password, a description with the app's and the household's name, and the principal URL `<public_url>/dav/<module>/me/`. `PayloadScope` is `User`, because macOS takes these accounts in the user channel only. Every value is written through one function that escapes XML.

Which app is which comes from the protocols `caldav` and `carddav` in the module manifests, so the core names no module.

Apple's reference says of both password keys: "Only use this in encrypted profiles." An encrypted profile needs a certificate that is already on the device, so a home server cannot use one. Consequences that we accept and show:

- An iPhone or iPad deletes a file that is not installed after 8 minutes.
- A Mac keeps the file, with the readable password, in Downloads. The page and the guide say to delete it after the install.
- The password opens only the chosen apps, in one household, and can be disconnected alone.

### D5. The same setup replaces itself

Apple replaces a profile whose `PayloadIdentifier` is already installed, and updates payloads whose `PayloadIdentifier` and `PayloadUUID` are both the same. All of them are therefore derived with SHA-256 from the public URL, the account, the household and the payload's kind. The profile and its payloads get different values. Another household or server gets its own setup beside the first. A server that changes its public URL also counts as another server.

One unconfirmed report describes a password prompt after installing the same contacts profile again. If a real device shows this, the payload UUIDs become random per file and the identifiers stay.

### D6. The previous password ends when the new one is first used

The server cannot see which device opens a link. The name decides: when a person enters a name that is already in their list for this household, the page says that the setup replaces that device's connections, and sends their IDs as `replaces`. Another device needs another name.

`replaces` is a list, because a person who added Calendar and Contacts by hand has one password for each. Each ID must be the account's own in this household, else the answer is 404. A password that opens an app which is not set up now cannot be replaced: that app would stop working on the device. The answer is then 400 with a pointer to the ID, and the page leaves such a password out and says so.

The replaced passwords are not deleted when the file is downloaded, because the person can still cancel the install. The new password records which ones it replaces, and its first successful sign-in deletes them in the same transaction. Until then all are in the list.

A person can make several setups before a device uses one. Redeeming a link therefore looks behind passwords that were never used: they are deleted at once, and the new password replaces those that the device really uses. If a waiting password is first used while another link is open, that link then replaces it. In both cases a password that opens more than the new one stays.

Only the server's side is replaced. Accounts that someone added by hand stay on the device beside the new ones and show everything twice, or ask for a password. The page and the guides say to remove them first.

### D7. Access is checked three times

| When | Check |
| --- | --- |
| Creating the link | Recent sign-in, `edit` on the household (so no guests), each app switched on and offering CalDAV or CardDAV |
| Redeeming it | Account active, membership present and not a guest, the sign-in that made the link not ended, no sign-out of the member since, every app still on. All but the last are read in the transaction that uses the link up |
| Every sync request | The existing checks of app passwords and modules |

Any failure at the second check gives the same page as a used, expired or unknown link. It names no reason.

A link keeps the ID of the sign-in that made it. Hub asks for a fresh sign-in, uses it for one request and ends it at once, which would end the link too. Its request therefore names the sign-in of the app as `session`. The server takes only a living one of the same account, else it answers 404. Signing out in the web or in an app, or ending that session in the list, lists the ID as revoked, and the check then fails. Signing out everywhere, account recovery, a new password, signing a member out, and leaving or being removed from the household delete the open links, so returning revives none. Signing out of the sign-in page alone (`/logout`) ends no app session and so no link.

What a device shows later:

| Event | Server answers | Device |
| --- | --- | --- |
| Disconnected, left or removed from the household, account disabled | 401 | Asks for a password or reports an error. No new data |
| Became a guest | 403 | Stops syncing |
| App switched off | 404 | Stops syncing |

Data that is already on the device stays until the person removes the profile. Apple deletes the accounts and their data with it. The disconnect question already says that downloaded data can stay.

### D8. Address

A public URL that is not `https` or is a loopback address answers 409 `urn:stube:problem:conflict`. The connect page hides the button there and keeps its existing message about the address.

### D9. Limits and traces

Requests with a dead link count per client address, 20 in 15 minutes, as for invitations. The link is looked up first, so a living one works even when others filled the limit of a shared address. A token has 256 random bits, so the limit protects the server and not the token. Created links count per account, 10 in a minute. Nothing about a setup becomes an event or an activity entry, as for app passwords today. Tests search the log output for the token and the password.

### D10. The page in the web and in Hub

One button **Set up this device** opens one short form: the device's name and the apps, all chosen at first. `GET /household/modules` already names the enabled apps with their protocols. Above the form: it adds Calendar and Contacts to the device's own apps, and Photos and Files use their own Stube apps. The form itself says to use Safari and to remove accounts that were added by hand first, because the link is made only after that. It reads the list of passwords when it opens, and allows one link until the person comes back to the page.

The page also says before the download that the device shows the file as "Unsigned" (a Mac may word it differently), because the home server has no certificate that Apple knows, and that the person should check that the server address is theirs.

On the web the link opens in the same tab. Hub shows the form as its own page on an iPhone, iPad or Mac and opens the link in the system browser with `launchUrl` and `externalApplication`. Hub never keeps the link after that. Safari is the only browser in which Apple describes the install, so the forms ask for Safari. The system opens the default browser, and Hub says that this must be Safari, because the page cannot move the link to another one.

### D11. QR code

The web shows the link as a QR code after the same form, for **another phone or tablet**. The server draws it as an SVG and returns it as `qr_svg` beside `url`, with the `qrcode` crate without its image features. The code stays on the screen until it expires or the dialog closes, and the list of connected phones is then read again. The name starts empty, because a guessed one could replace the connection of another phone. Hub does not show a code.

### D12. Android

The page's second button sends `to=davx5` with the token. The answer is a page that holds one link:

`intent://<username>:<password>@<host>[:port]/#Intent;scheme=davx5;package=at.bitfire.davdroid;end`

On Android the web and Hub offer **Set up this device** too, and the setup page shows only the Android steps.

One link finds both apps. For each of CalDAV and CardDAV, DAVx5 asks the base address and then `/.well-known/caldav` or `/.well-known/carddav`, and Stube redirects both. When only one app was chosen, the other one answers 403 and is left out. A test follows this path with real requests. It does not run DAVx5.

The link names the app's package, so no other app can take the password. A plain `davx5://` link would go to any app that registered the scheme, so the page never holds one. Read in the sources on 2026-12-28, not tried on a phone:

- **Android:** `Intent.parseUri` puts `scheme` in front of the unchanged data and sets the package. The result is `davx5://<username>:<password>@<host>/`. The values are the intent's data and not extras.
- **DAVx5:** `LoginActivity` of `at.bitfire.davdroid` is exported and takes `VIEW` with `BROWSABLE`, `DEFAULT` and `davx5`. It maps `davx5` to `https`, splits the user information at each colon and removes it from the address.
- **Chrome:** it parses the link with `Intent.parseUri` and keeps data and package. Without the app it opens `market://details` with the package name. Without a store it starts no app.
- **Firefox:** it does the same, and its store link holds only the package name too. Without a store it tries to load the link itself, which it cannot, and sends nothing.

The link sets no `browser_fallback_url`. Other browsers were not checked. A page cannot tell whether an app opened, so it always says what to do when nothing opens: connect by hand. DAVx5's manual advises programs to pass the password as an extra. For links on web pages it describes the user information, which its login code reads.

`davx5://setup?config=<url>` holds an address that DAVx5 fetches. It needs version 4.5.22 and puts our token into a request line, and so into access logs.

## Data

`core.device_setups`: `account_id`, `household_id` (together the primary key), `session_id`, `token_hash` (unique), `name`, `apps`, `replaces`, `created_at`, `expires_at`, `used_at`. Both references cascade. Like `app_passwords` it is in instance scope, because the redeeming request has no household until the token is found. Every query names the account and household or the hash. The sweep that clears old counters every 15 minutes also deletes expired rows.

`core.app_passwords` gets `replaces uuid[]`, empty for every other password.

Migration `0019_device_setups.sql` is schema-only. Rollback: restore the backup taken before the upgrade and start the previous binary. An open link is lost and has to be made again.

No CloudEvents, no file on disk, no effect on export. Household data stays in Calendar and Contacts.

SDK surface: none changes. The generated clients gain one call.

## Risks / Trade-offs

Only a real device can prove:

1. Safari on iPhone and iPad offers the install for the answer to a form, and asks for it only once. If it asks twice, the second request finds a used link, and the log says so. The fix would be to let a link answer again until it expires, with each answer replacing the password of the last.
2. The accounts work without a further question, with the full principal URL.
3. A second install replaces the first and takes the new password (D5).
4. Two households of one account on one device, which share the host and username, both stay.
5. The exact words that iOS and macOS show for an unsigned file.
6. Chrome and Firefox on Android open DAVx5 from the link, and DAVx5 finds both apps.

Someone who sees the link or QR code within 10 minutes can use it first. The person then finds it used, and the list shows a password that they can disconnect.
