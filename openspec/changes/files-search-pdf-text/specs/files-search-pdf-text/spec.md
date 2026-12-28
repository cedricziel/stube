# Spec Delta: files-search-pdf-text

## Purpose

A member finds a PDF by the words printed in it, and only the people who may open the file ever see those words.

## ADDED Requirements

### Requirement: A PDF is found by the words in its text layer

Files SHALL add the text layer of a managed PDF (1 byte to 100 MiB, up to 256 KiB of text) to its search document, so people who may view the file find it by those words and see the matching sentence only in a result the search core authorized for them in that request. A scan, a protected, a damaged or an over-limit PDF SHALL get no words from this step and SHALL NOT be retried by it; the change `files-search-scans` adds the words of a scan.

#### Scenario: The owner and a sharee find it

- **WHEN** a PDF contains the word `Zaunpfosten` and its owner and a member it is shared with search for it
- **THEN** both find the file with the sentence around the word, and a third member finds nothing

#### Scenario: Revoked at once

- **WHEN** the owner ends the share
- **THEN** the former sharee's next search does not return the file or any of its text

#### Scenario: Ein eingescanntes Dokument

- **WHEN** ein PDF nur Bilder enthält oder ein Passwort verlangt
- **THEN** wird es weiterhin über seinen Namen gefunden, die Textebene liefert keine Wörter, und dieser Schritt versucht es nicht erneut

#### Scenario: Denied variant

- **WHEN** a member without `view` on the file, or a guest, searches for a word that occurs only inside it
- **THEN** the file is not returned and no snippet, facet or total names it

### Requirement: Untrusted files are read only inside the sandbox

Files SHALL pass a file to the PDF text extractor only through the sandbox launcher, with time, memory and output limits, and only when it starts with `%PDF-`; any other content (including an encrypted file named `.pdf`) SHALL be marked `not-pdf` without a log line or a failure. No log, event, trace or error SHALL carry a document's text, a file name or the extractor's messages.

#### Scenario: A hostile or huge PDF

- **WHEN** a PDF exceeds the time, memory or output limits
- **THEN** the extractor is stopped, the file keeps its name words, and the server keeps serving

#### Scenario: Eine verschlüsselte Datei mit .pdf-Endung

- **WHEN** eine verschlüsselte Datei `Rechnung.pdf` heißt
- **THEN** erreicht sie den Extraktor nicht und gilt nicht als fehlgeschlagen

### Requirement: Extracted text belongs to one household

Files SHALL store extracted text per household and content hash under the household's row-level security and SHALL NOT share a row, a cache or a timing across households, so another household holding the same file stays unobservable.

#### Scenario: The same file in two households

- **WHEN** two households hold the same PDF
- **THEN** each extracts it itself, each finds only its own copy, and a search in one reveals nothing of the other

### Requirement: Extraction is gentle, automatic and follows the file

Files SHALL extract in bounded runs below uploads, one extraction at a time on the server, for new files, edits, the existing backlog and a raised extractor version, with no setup, and SHALL pause when scratch or disk is short without refusing an upload. A rename or move SHALL keep the words, an edit SHALL replace them, a delete SHALL remove the document and its unreferenced text.

#### Scenario: 5,000 existing PDFs

- **WHEN** a household with 5,000 PDFs updates
- **THEN** they are extracted in bounded runs over a few hours while search and uploads keep their speed, and every one is found by its words when its turn has come

#### Scenario: Bearbeiten und Verschieben

- **WHEN** ein PDF bearbeitet und ein anderes verschoben wird
- **THEN** findet die Suche nach dem Bearbeiten die neuen Wörter (nach höchstens etwa einer Minute) und nicht mehr die alten, und das verschobene PDF behält seine Wörter sofort

#### Scenario: A full disk

- **WHEN** the scratch space is full
- **THEN** the job pauses and retries later, and an upload is neither refused nor slowed by it
