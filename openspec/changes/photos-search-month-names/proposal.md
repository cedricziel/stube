# Proposal

## Why

A German family searches `Juli` or `März` for the photos of that month and finds nothing: a photo document holds only the English month name. Measured on a test instance with 80 photos taken in July, `July` found all of them and `Juli` none.

## What Changes

- A photo document names its capture month in German and in English (`July Juli 2026`, `March März 2026`; once where they are the same: `April`). Spellings such as `Maerz` find `März` once the letter fold of the search language change (`search-language-letters`) is in; this change does not need it.
- Photos indexed before this change get the German name when they are next indexed (any edit of the photo) or when a manager rebuilds the search index; the English name keeps working throughout.

## Capabilities

### Modified Capabilities

- `photos-online-search`: ADDED a requirement; the in-flight change's "Documents hold only shipped, readable metadata" says "English month and year words" and is amended in this PR.

## Impact

- **Who benefits:** German-speaking households searching Photos, in the launcher and the app.
- **Smallest outcome:** `Juli 2026`, `März` and `March` each find a photo taken in that month.
- **Owner:** `photos` module only; no core change.
- **Cost:** about 5 bytes of body per photo.

## Non-goals

- Seasons (`Sommer`, `Herbst`): they depend on the hemisphere and are not decided by the month alone. A household in the south would find the wrong photos.
- Day of month, weekday, abbreviations (`Jan`, `Mär`), other languages.
- Re-indexing existing photos automatically: the core has no per-source document version yet. A change of that kind is proposed separately because place names and PDF text need the same thing.
