# Proposal

## Why

A Mac copies a file to the network drive and leaves a companion beside it: `._Mietvertrag.txt` (AppleDouble) and `.DS_Store`. On a test server every such file showed up in the launcher and in Files search next to the real one, so each hit appeared twice.

## What Changes

- Files does not index `._*` and `.DS_Store` files, and removes the search document when a file is renamed to such a name. Other dotfiles (`.gitignore`, `.env.example`) stay searchable.
- Documents already indexed for such files are removed by a Files job that runs every ten minutes per household and handles up to 500 files a run, until none is left. The files themselves stay stored and stay visible over the network drive.
- Migration `0012_search_dropped`: a flag `search_dropped` on `nodes` and a small partial index over helper names, so the job finds only files it has not handled. Schema only; rollback is in the file.

## Capabilities

### Modified Capabilities

- `files`: ADDED a search requirement (the base spec is not archived yet).

## Impact

- **Who benefits:** every household that copies from a Mac.
- **Smallest outcome:** searching `Mietvertrag` lists the file once.
- **Owner:** `files` module only; no core change.
- **Not changed:** the Files list. The web list already hides all dotfiles unless the account turns on "show hidden" (a client setting); that rule is broader than this one and is left as it is.

## Non-goals

- Hiding other dotfiles from search, or Windows `Thumbs.db` and `desktop.ini`.
- A core mechanism to reindex after a source's documents change (proposed separately).
