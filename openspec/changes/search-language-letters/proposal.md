# Proposal

## Why

A German family searches `Rechnungen` and misses `Rechnung.pdf`, types `mueller` or `Muller` for `Müller Rechnung.pdf`, `gruesse` for `Grüße.txt`, `Haeuser` for `Häuser.jpg`. The household's search language is `simple` (exact words) until an administrator finds a hidden setting, and nothing folds umlauts. Measured on a test instance with 120 files and 80 photos, setting the language to `german` fixed the plurals and the dotless vowels, but a family should not have to know that, and many households mix German and English.

## What Changes

- A household that has no language of its own (`simple`, the default) matches every text with the German and the English stemmer and as the exact words together. A household that chose another language keeps it: that stemmer plus the exact words.
- One letter fold, on both sides and after stemming: `ä ö ü` and their transliteration `ae oe ue` and the plain vowels `a o u` are one letter; `ß` and `ss` are one; other Latin accents are dropped. `ue` is not an umlaut after `a`, `e` or `q` (`Steuer`, `Frauen`, `neue`, `Quelle` keep their letters). The fold changes stems, not words, so `Steuer`/`Steuern`, `Frau`/`Frauen`, `blue`/`blues` still meet.
- The start of a word, as typed from three letters, finds what the whole word finds, whichever spelling of the umlaut is typed.
- A query of stop words only (`der`, `the`) still finds a document titled exactly that.
- Documents already indexed are rewritten by the refold job from their stored title and body (`fold = 3`), in the background; until a row is rewritten it is matched the way it was indexed. No migration touches data. Only a household with a document indexed before words of a name were found across separators gets the one automatic reindex (as before).
- The admin page labels `simple` as "Automatic (German, English)".
- Migration `0005_search_letters`: functions and a partial index. Schema only; rollback is in the file.

## Capabilities

### Modified Capabilities

- `search`: ADDED requirements on `search-and-activity` (the base spec is not archived yet).

## Impact

- **Who benefits:** every German or mixed household, in the launcher, Files and Photos.
- **Smallest outcome:** `Rechnungen`, `gruesse`, `Mueller`, `Haeuser`, `Kaese` find `Rechnung.pdf`, `Grüße.txt`, `Müller.pdf`, `Häuser.jpg`, `Käse.md` with no setting.
- **Owner: core**, `stube-search`; no module changes.
- **Measured** (PostgreSQL 16 in Docker; 100 000 synthetic documents, 60 % German, 70 % photo-like, 10 % with a 250-word body): GIN index 32 MB before, 38 MB after; the vector column 51 MB before, 75 MB after; building all vectors 4.4 s before, 11 s after; query time within 1 ms of a single stemmer (0.1 to 4.7 ms); about 0.1 % more rows than German-only (`rechnung` 3 410 to 3 414).
- **Not measured:** real documents instead of synthetic ones.

## Non-goals

- Typos and the middle of compounds (`vertrag` in `Mietvertrag`): a separate change (trigram fallback).
- Highlighting a transliterated spelling in a snippet (`Mueller` in a body is found but not highlighted); a language per document beyond the tag a module already sends.
- An `exact words only` choice: an explicit `simple` cannot be told from the default, so it becomes automatic.
