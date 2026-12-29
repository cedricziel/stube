# Proposal

## Why

With no window open, the web desktop says only that no apps are open. A household member cannot see from there what changed or get back to it. Hub already answers this with Home.

## What Changes

- **With no window in front, the web shows Home**: a greeting with the date and the household, a tile per app, the newest album with unseen photos and "Pick up where you left off" (at most four files). Data and rules are those of `hub-home`.
- **On a phone, Home takes the launcher's place as the first item of the bar**, named "Home" (German "Start"). It sets aside the window in front, which stays listed under Apps. Search still opens the launcher.
- **Back past the first app goes to Home**, not to the launcher or the list of open apps.
- On a wide window nothing in the dock changes; its house button still opens the launcher.

Module or core: the web shell only. REST and MCP: no new or changed route or tool; Home reads what the shell and Hub read today (search, albums, album assets, thumbnails, household members), as the launcher already reads Photos routes.

## Capabilities

### Modified Capabilities

- `web-desktop`: a Home where the empty desktop was.

## Impact

- **Who benefits:** a household member on the web, mostly on a phone.
- **Smallest outcome:** Home with the greeting and the app tiles; then recent files; then new photos. Three pull requests.
- **Proof:** browser tests on the real shell at 390 and 1440 px, and pictures with made-up data.
- **Non-goals:** no new server route, no tile settings, no mini-player, no module contribution for Home cards (no second consumer yet).
