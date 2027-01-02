# Proposal

## Why

Hub opens into whichever app sorts first. A household member who picks up the phone to see what is going on has to visit each app, and nothing greets them or says whose home this is.

## What Changes

- **Hub opens on Home.** A first tab greets the person, names the household with its switcher, and keeps the bell and the account.
- **Apps at a glance.** One tile per app that is on, and Search.
- **What is on today.** Appointments that are not over and tasks that are due, each one tap away.
- **What is new.** The newest album with photos the person has not seen, and the files changed most recently.
- A link, a share or a notice that opens something specific still goes straight there.

Module or core: neither. This is the General app only. REST and MCP: no new or changed endpoint or tool; Home reads households, household modules, household members, albums, album assets and thumbnails, the day's calendar occurrences and the tasks that are due. Where recently changed files come from is checked before that group; a new endpoint would be its own change. Web: the shell already has its desktop; no web change. Standard: none covers an app's start screen; activity is ActivityStreams, as served today.

## Capabilities

### Modified Capabilities

- `general-app`: a Home tab as Hub's start.

## Impact

- **Who benefits:** a household member opening Hub.
- **Smallest outcome:** Hub opens on a greeting with the household's apps, one tap from each.
- **Proof:** widget tests on the real shell, and pictures of Home with test data.
- **Non-goals:** no mini-player, no new endpoint, no web Home, no customising of tiles.
