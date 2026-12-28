# Spec Delta: search-language-letters

## Purpose

A family finds a name however it spells an umlaut and in whichever form of the word it types, without finding a setting.

## ADDED Requirements

### Requirement: Spellings of a letter match each other

The core SHALL treat `ä`, `ae` and `a`, `ö`, `oe` and `o`, `ü`, `ue` and `u` as one letter, `ß` and `ss` as one, and ignore other Latin accents, in the index and in the query, after stemming. `ue` after `a`, `e` or `q` SHALL keep its letters. The start of a word typed from three letters SHALL find what the whole word finds in any spelling.

#### Scenario: Dotless and transliterated

- **WHEN** a member searches `Mueller`, `Muller`, `gruesse`, `grusse`, `Kaese` or `Haeuser` and the files are named `Müller Rechnung.pdf`, `Grüße.txt`, `Käse.md` and `Häuser.jpg`
- **THEN** each file is found, and a file named `Mueller` is found by `Müller`

#### Scenario: Umlaut typed as dotless vowels

- **WHEN** ein Mitglied `Strasse`, `Groesse` oder `Oel` eingibt und Dateien `Straße.txt`, `Größe.txt` und `Öl.txt` heißen
- **THEN** liefert die Suche die jeweilige Datei

#### Scenario: Not an umlaut

- **WHEN** a member searches `Steuern`, `Frauen` or `neue`
- **THEN** `Steuer`, `Frau` and `neu` are found, and `Stur` and `Fru` are not

#### Scenario: While typing

- **WHEN** a member types `Muel`, `Haeu` or `Stra` toward `Müller`, `Häuser` and `Straße`
- **THEN** the file is in the results after every letter from the third

### Requirement: Forms of a word match without a setting

A household without a search language of its own SHALL match every text in its German and English forms and as the exact words. A household that chose a language SHALL keep exactly that stemmer and the exact words. A query made only of stop words SHALL still find a document titled exactly that.

#### Scenario: Plural and singular

- **WHEN** a member searches `Rechnungen`, `houses` or `Fotos` and the files are named `Rechnung.pdf`, `House plan.txt` and `Foto.jpg`
- **THEN** each file is found, with no household language set

#### Scenario: Only stop words

- **WHEN** a member searches `der` and a file is named `der`
- **THEN** it is found

### Requirement: Existing documents are repaired without action

The core SHALL rewrite every document indexed before this change from its stored title and body, in the background and in batches, and SHALL match a row not yet rewritten the way it was indexed. It SHALL start the automatic reindex only for a household that had documents indexed before words of a name were found across separators.

#### Scenario: Old document during the rewrite

- **WHEN** a document indexed before the upgrade is not rewritten yet and a member searches its name as it was written
- **THEN** it is found; `Mueller` finds it once it is rewritten
