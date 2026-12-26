# Spec Delta: files-web-search

## Purpose

A person finds a file or folder in the Files window by part of its name or text, sees where it is and opens it.

## ADDED Requirements

### Requirement: Search from the Files window

The Files window SHALL search the person's files and folders by name and text while they type, 200 ms after the last keystroke and from two characters, and SHALL drop an answer that arrives after a newer query. It SHALL search all files unless the person limits it to the current folder, show each hit's name and location, and show the text found for a hit whose name lacks the typed words, as text.

#### Scenario: Part of a name

- **WHEN** a member types `mietver` in the Files search field and a file `Mietvertrag.txt` is in Home / Wohnung
- **THEN** the list shows `Mietvertrag.txt` with `Home / Wohnung` under it, and Enter opens the file

#### Scenario: Teil eines Namens

- **WHEN** ein Mitglied `steuer 202` eingibt und eine Datei `steuer_2026-final.txt` in Home / Steuern liegt
- **THEN** zeigt die Liste die Datei mit `Home / Steuern` darunter, und die Eingabe löst nach 200 ms genau eine Suche aus

#### Scenario: Text inside a file

- **WHEN** a member types `Kaution` and the only match is in the text of `Entwurf.txt`
- **THEN** the row shows the text around the match as plain text under the name

#### Scenario: Too short or no match

- **WHEN** a member has typed one character, or two characters that match nothing
- **THEN** the window asks for at least two characters, or says nothing matches and suggests a whole word or at least three letters

### Requirement: A search keeps its place

The Files window SHALL keep the query and its scope in the window's route, so that going back from an opened file or folder returns to the same search and results, and SHALL NOT write the query to a log or to telemetry.

#### Scenario: Back from a file

- **WHEN** a member searches `tax`, opens a result and goes back
- **THEN** the search field still holds `tax` and the results are shown again

#### Scenario: Zurück aus einer Datei

- **WHEN** ein Mitglied `Rechnung` sucht, ein Ergebnis öffnet und zurückgeht
- **THEN** steht `Rechnung` noch im Suchfeld und die Ergebnisse sind wieder da

### Requirement: A hit's location names only what the person may see

The Files window SHALL show where a hit is from the folders the person may view: the space's name below a space's root, and `Shared with me / …` where the folders above are not visible. A location that cannot be found SHALL leave the row without one, and SHALL NOT hide the row.

#### Scenario: Shared file

- **WHEN** a member searches a file shared from another member's home, and may view only its folder `Docs`
- **THEN** the row reads `Shared with me / … / Docs`, and no name of a folder above `Docs` appears

#### Scenario: Datei inzwischen verschoben

- **WHEN** der Ort eines Treffers nicht mehr zu finden ist, weil die Datei verschoben oder gelöscht wurde
- **THEN** bleibt die Zeile ohne Ort sichtbar, und beim Öffnen erscheint die Meldung, dass sie nicht mehr da ist

### Requirement: The folder under a search stays out of it

While a search is open, the Files window SHALL NOT copy, cut, paste into, create a folder in, or upload into the folder underneath, and SHALL refuse a dropped file with a message. Closing the search SHALL return to the place it was opened from.

#### Scenario: Cut with a hit focused

- **WHEN** a member selects a file in a folder, opens the search, focuses a result and presses Ctrl+X, then drops a file on the results
- **THEN** nothing is cut or uploaded, the drop shows "Close the search to add files to a folder.", and closing the search returns to the folder or to Shared with me, wherever it was opened

#### Scenario: Auswahl im verdeckten Ordner

- **WHEN** ein Mitglied bei geöffneter Suche ein Ergebnis fokussiert und Strg+X oder Strg+V drückt
- **THEN** wird nichts ausgeschnitten, eingefügt oder hochgeladen, und im Suchfeld bleiben Kopieren und Einfügen von Text normal

