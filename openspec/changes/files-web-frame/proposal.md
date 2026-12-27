# Files web: the new look

## Why

The Files toolbar is five bare icons, two of them folders on a phone, and every row looks alike: a small glyph, then a Kind column that repeats it. Who can see a folder or how much it holds needs the details panel.

**Who benefits:** everyone who uses Files in a browser or a Hub window. **Smallest usable outcome:** the two ways to add something are named, a row can be told apart at a glance, and the list says how much is selected. **Proof:** at 1440 px "New folder" and "Upload" are words; at 390 px one "+" button offers both.

## What Changes

- A toolbar with the path, "New folder", "Upload" and a list and grid switch.
- Rows of 48 px with a 32 px tile; the columns Name, Modified and Size. Kind stays in Details.
- A footer with how many items are shown and selected, and the upload progress.
- On a phone, the date and size under the name, one "+" button, and the rest under "More".
- Later groups: folder item counts, then a Shared column.
- Rows keep type icons: previews are not part of this change.

## Impact

Files module UI, and two icons in the shared registry. Group 1 adds no route, migration or setting; group 2 adds one field to the folder listing and no route, migration or setting. Group 3 lets `GET /shares` and `GET /share-links` name several objects, with no new route, migration or setting, for Files and, later, Photos album lists. Group 5 adds one field to the space listing.

## Non-goals

"Recent", household storage, "Matched by meaning" and music results: the server does not offer them.
