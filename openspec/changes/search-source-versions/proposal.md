# Proposal

## Why

When an upgrade changes what a search document holds (new words in a photo's body today, place names and PDF text next), the documents already in the index keep the old words until someone starts a reindex by hand. A household that upgraded should find its existing photos by `März` without knowing a reindex exists.

## What Changes

- A search source declares the version of its documents (`SearchSource::version`, default `1`). A household records, per type, the version its documents were built to (`core.search_source_versions`, migration 6).
- The recurring per-household job `core.search-versions` (every five minutes) starts **one reindex of that type** for a household that has documents of it and holds a lower version, and records the new version in the same transaction. A restart or a later poll never starts it again, and a manager can still start a run by hand. A run that gave up (or whose job ended without telling it) starts again an hour after it failed, with the wait doubling per failure in a row up to a day, because the record only says the rebuild was started; a run a manager started is theirs.
- Only the type whose version rose is rebuilt: a photo change does not reread text files. Several raised versions give one run per type.
- Search keeps answering from the old documents while the run rewrites them, as for any reindex.
- A household without documents of the type (new, or the module just turned on) gets no run: it records the version and its first documents are written by the current code. A household with documents and no record is taken to hold version `1`.
- A run for the type that is still queued or running delays the rebuild to the next poll.
- Photos declares version `2`, the one that brings in the German month names (`photos-search-month-names`).
- Files declares version `2` for files and folders, the one without Mac helper files (`files-search-skip-helper-files`): documents indexed for `._*` and `.DS_Store` go with that one reindex, so the rule needs no job or column of its own.
- The refold job's once-only reindex now looks only at whole-household runs, so a run for one type does not use it up.
- Test households: the parity fixture records the versions of types above `1` so rows a test writes by hand are not swept; the end-to-end test removes that record to play an upgrade.

## Capabilities

### Modified Capabilities

- `search`: ADDED a requirement.
- `photos-search-month-names` (in flight): its proposal said existing photos wait for an edit or a manual rebuild; this change makes that automatic and is amended there.

## Impact

- **Who benefits:** every household that upgrades, today German-speaking Photos users.
- **Smallest outcome:** a photo indexed before the upgrade is found by `März` without any action.
- **Cost:** one small table, one indexed lookup per household and poll, one reindex of the raised type per household and bump.
- **Owner:** core `search` and its SDK (`SearchSource`); two modules need it now (Photos months; Photos places next, Files PDF text after).

## Non-goals

- A per-document version, or rebuilding only the rows that are stale: a type is rebuilt as a whole.
- Retrying a failed automatic run: the existing "manager starts a run" path stays.
- Lowering a version.
