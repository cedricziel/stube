# Proposal

## Why

A Mac copies a file to the network drive and leaves a companion beside it: `._Mietvertrag.txt` (AppleDouble) and `.DS_Store`. On a test server every such file showed up in the launcher and in Files search next to the real one, so each hit appeared twice.

## What Changes

- Files does not index `._*` and `.DS_Store` files, and removes the search document when a file is renamed to such a name. Other dotfiles (`.gitignore`, `.env.example`) stay searchable.
- Documents already indexed for such files go with the next full reindex of Files documents. That reindex runs once by itself when Files raises its document version (change `search-source-versions`); a manager can also start it. The files themselves stay stored and visible over the network drive.

## Capabilities

### Modified Capabilities

- `files`: ADDED a search requirement (the base spec is not archived yet).

## Impact

- **Who benefits:** every household that copies from a Mac.
- **Smallest outcome:** searching `Mietvertrag` lists the file once.
- **Owner:** `files` module only; no core change, no migration, no job.
- **Not changed:** the Files list. The web list already hides all dotfiles unless the account turns on "show hidden" (a client setting); that rule is broader than this one and is left as it is.

## Non-goals

- Hiding other dotfiles from search, or Windows `Thumbs.db` and `desktop.ini`.
- The one-time clean-up of documents already indexed: the document-version mechanism of `search-source-versions` does it, with Files raising its version there.
