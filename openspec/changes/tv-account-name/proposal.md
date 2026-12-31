# Your name and household on Apple TV

## Why

A TV in the living room keeps one person's sign-in, but nobody can see whose. Account names only the server and the libraries. In a home with several people, or for somebody in two households, it does not say whose photos everybody can open.

## What Changes

**Account** on the TV shows the name of the person who signed in and the household. The page where the person allows the TV says that it will see both. A TV that signed in before shows them after the next sign-in.

## Capabilities

### Modified Capabilities

- `oidc-provider` lets a device ask for `openid` and `profile` beside a library, and tells a device the household's name.
- `apple-tv` shows the names on Account.

## Impact

Identity's device sign-in, UserInfo and approval page, in English and German, and the Apple TV client. No migration. A device still cannot use the account or household routes, MCP or an email address. No MCP counterpart: UserInfo is the sign-in protocol's own route, and an assistant has `core.whoami`.
