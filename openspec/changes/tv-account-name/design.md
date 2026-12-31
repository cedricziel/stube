# Design

## Names through UserInfo

`GET /api/v1/me` needs `core:read`, which also opens other account and household routes. A device request can be started by anybody, so its scopes stay small. OpenID Connect already has the answer: `openid profile` and `/oauth/userinfo`, which reads the live account and refuses a sign-in that has ended. The names therefore follow a rename, and nothing is stored on the TV.

`openid` or `profile` without a library is still `invalid_scope`: a sign-in that shows nothing has no use. `email` stays out.

## The household's name

No standard claim names a household. UserInfo adds `household_name` when the token is a device's (`amr` is `device`) and has `profile`. The approval page tells the person. Other apps do not get it, because their consent page never mentioned it.

## Older servers and earlier sign-ins

An older server refuses the longer scope with `invalid_scope`. The TV then asks again for the libraries alone. A TV without `profile`, or one whose UserInfo request fails, shows Account without the names, and photos and music work as before.

## Rollback

An older server keeps the scopes of a TV that has them, renews its tokens and answers UserInfo without the household. The TV shows the name alone.
