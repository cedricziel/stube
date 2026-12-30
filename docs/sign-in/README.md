# Sign-in pages

The pages the server renders share one frame. The decision is in the [design register](../design/README.md).

| Sign in | Password, dark | Recovery code |
| --- | --- | --- |
| ![The sign-in page on a phone](login-phone.png) | ![The password page on a phone in the dark theme](password-phone-dark.png) | ![The recovery code page on a phone](recovery-phone.png) |

## Invitations

A person who opens an invitation sees the household, their role and what happens next.

![An invitation on a phone](invite-phone.png)

## Approving an app

The page says which app asks, who it acts for and what it may do. **Allow** and **Deny** are next to each other.

![Approving an app on a phone](approve-phone.png)

## Approving a TV

The person compares the code with the one on the TV, twice. The page is dense so that the code and the buttons are visible together on a phone, also with three households.

![Approving a TV on a phone](tv-phone.png)

The pictures show a throwaway server with made-up data. To take them again, run the server as the `verify` skill does and capture `/login`, `/login/password`, `/login/recovery` an invitation link, an app's approval and a TV's approval (`POST /oauth/device_authorization` as `stube-tv`, then its `verification_uri_complete`) in a headless browser at 390 × 844.
