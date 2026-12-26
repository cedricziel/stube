## Why

A traveler using Hub can save one file but cannot take a folder of directions and maps offline together. Files hides both browser export controls in the app.

## What Changes

Offer Download ZIP in Details for available managed folders in Hub. The traveler can extract the archive and open the note and map outside Stube. Keep browser directory export and ZIP downloads unchanged.

## Impact

Files and the mobile host reuse the existing ZIP format, REST archive and object save bridge. No new REST or MCP operation, permission, background sync or compatibility layer. This does not export the Photos library or verify a whole trial migration.

## Coverage

The existing archiveFolder REST operation supplies the same ZIP to Hub and browsers without a directory picker through Files → Details → Download ZIP. Desktop browsers with a directory picker retain Export folder and its checksum check. This change leaves [#1834](https://github.com/cedricziel/stube/issues/1834) open for MCP export coverage, independent phone-original checks and physical device evidence. A native save prompt remains the person's choice.
