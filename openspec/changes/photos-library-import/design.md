# Design

## Context

Photos builds its library from files in Files. It already pairs `IMG_1.JPG.xmp` with `IMG_1.JPG` in the same folder and reads capture time, place and caption from it. Files can refuse a create unless only the owner can see the folder (`private_home_only`). The web client can hash, upload with resume, look up content hashes and fill albums. What is missing is reading the export, and a rule that keeps the export's details behind the picture's own.

The change adds two columns to `m_photos.sidecar_files` (migration 18, D7), no table and no event. Files gains the column `written_by` (its migration 17), and its file events carry it. Files emits `file.created` and `folder.created` as for any new file. The migration only adds columns, but an older server refuses a database with a migration it does not know. The way back is the backup made before the update, restored with the previous image. What was imported after that backup must be imported again.

## Decisions

### D1: Everything runs in the browser, on existing endpoints

The export is on the person's computer. The browser opens it and sends ordinary files. A server job would need the whole archive uploaded first and a new endpoint, for no benefit to the person.

### D2: Reading the export

A source is a path, a size and a way to read the bytes. Two inputs give sources:

- A folder chosen with the folder picker, by its relative paths.
- One or more ZIP files, read in place through their directory. Nothing is extracted to disk. Parts are merged by path, so a JSON file in one part finds its picture in another. Pictures of one path and size in several parts are one picture, and JSON files of one path are one description: when any of them says `trashed`, no copy is imported. Pictures of one path but different sizes are different pictures, and each takes only the details from its own part.

The export is untrusted. An entry is refused, listed as needing attention and never read when it is encrypted, a link, has an absolute path or a `.`, `..`, empty or backslash segment or a control character, lies deeper than 32 folders, or claims to unpack to more than 200 times its packed size plus 1 MiB. Unpacking stops at the size the entry claims. A JSON file above 1 MiB is not read. A selection above 500,000 entries is refused. A ZIP that cannot be read is named, and the others go on. So are an unfinished download (`.crdownload`, `.part`, `.download`) and an archive of another type (`.tgz`, `.tar`, `.gz`, `.7z`, `.rar`): each may be a part that nobody read.

The names of the parts are also checked for gaps. With `-001` and `-003` in the selection, `-002` is named as missing. A number counts parts when it starts with 0, follows "part", says of how many, or another file has the same name with another number. A missing last part cannot be seen unless the name says how many there are, so no text claims that the export is complete. Texts speak of "this selection".

Paths are used only for matching and for the names of the created folder and file. No name, place or caption is logged.

### D3: Which JSON belongs to which picture

A JSON file with `photoTakenTime` describes a picture. A JSON file without it but with a `title`, in a folder that holds pictures, describes the folder. This does not depend on the export's language.

Within one folder, after NFC normalization, the first rule that gives exactly one picture wins:

1. The JSON name without `.json` is the picture's full name.
2. The same after removing `.supplemental-metadata` or a cut-off part of it, and moving a counter: `IMG_1.JPG(2).json` and `IMG_1.JPG.supplemental-metadata(2).json` belong to `IMG_1(2).JPG`.
3. Names in exports are cut at about 46 characters. Some count bytes, or characters before accents are joined, so a name counts as long when its decomposed form reaches the limit in bytes. Below 40 characters the JSON name must then begin the picture's name: when it goes on where the picture's name ends, that name was not cut. A JSON name of at least 40 characters that begins the picture's name, or the other way round, matches when the counters agree and the `title` inside, the picture's name before the export, agrees with the picture. That holds for a single candidate too: its own JSON file may be in a missing part, and a wrong match would give it another picture's date or drop it as trashed. A title agrees when type and name are equal, or when the picture's name was cut (46 characters or more) and begins the title. A `_` in the picture's name stands for any character that is not a letter or digit in ASCII. Only a JSON file without a title may match by name alone. When several pictures agree, nothing matches.

A match that rests on a cut-off name or title is not certain: the rest of the name is lost. It is used only when no other picture without details fits the JSON file and no other JSON file fits the picture, whatever their counters. Otherwise the picture gets no details and the note says why. Such a match is good enough for a new picture, which the person sees in the preview, but not for one in Stube (D12). An edited copy or a Live Photo's video takes the doubt along with the details.

A picture left without JSON takes that of its original when its name is the original's plus a known edited suffix, such as `-edited` or `-bearbeitet`. When several originals share the stem, the one of the same kind and type counts. A video takes that of the photo with the same stem, because the two are a Live Photo. When several still fit and their details differ, or one has none, nothing is taken. Identical bytes in another folder lend their details as well.

A picture still without details is imported and listed as needing attention. A JSON file that cannot be read is listed, with or without a picture. A JSON file without a picture is listed too: a part of the export may be missing, or a cut-off name fits no picture for certain.

### D4: What becomes an album

A folder with folder JSON is an album with that title. A folder without one that holds pictures is an album named like the folder, unless the name is a year folder ("Photos from 2019" in any of the known languages, or any name without folder JSON that starts or ends with a year), an archive or trash folder, or the folder only contains the others. A title that matches the year-folder pattern is no album either.

Exports number the folders of albums with one title: `Holiday`, `Holiday(1)`. The second becomes the album `Holiday (2)`, whether or not the first is in the selection, so parts imported one at a time do not mix the two. Other folders with one title are numbered in path order. Their number can depend on the parts chosen, and the preview says when an album will be added to one the person has.

### D5: What is left out

Items whose JSON says `trashed`, and those in a trash folder, are skipped. A Live Photo's video or an edited copy takes the mark of its picture. It is then listed by name under Needs attention, because the export does not say it of the file itself. Archived items are imported like any other. The preview says both. Other files, such as HTML pages, are left out with a reason in the receipt. A type Stube does not know needs attention as well. So is what a Mac adds to a ZIP, `__MACOSX/` and `._` files, which are named like pictures and hold none. Pictures and videos of a type Photos does not index are saved to the same folder in Files and need attention.

### D6: Preview

Reading gives the counts and the albums. Every picture is then hashed and looked up, so "already in Stube" is true rather than guessed. This reads the whole export once, shows progress and can be stopped. Identical bytes inside the export count once.

"Already in Stube" means a copy in the person's own home space. The lookup's `found` cannot say that, for two reasons. It leaves out the video of a Live Photo, because the photo stands for it, so an imported video looked missing for ever and was sent again. It also contains pictures that others only share with the person, which go away when the share ends.

The lookup therefore answers a second map, `own`: the hash and the asset of the caller's copy of managed origin in their home space. A file on an external mount there does not count: it can change or go away without Stube. A Live Photo's video answers its photo, which is also what joins the album. Photos already records whose home a space is (`photos` migration 12), so there is no new table. The field says nothing new about others: it only names assets the caller holds in their own space, a hidden copy stays unmentioned, and a match that is missing from `own` was already in `found`. A home space Photos has not learned yet gives no `own`, so the picture is imported once more rather than claimed to be there. Mapping videos and owners in two fields was rejected: the client would have to combine them for every hash.

A picture that is only shared with the person is imported as their own copy. The preview says how many. Photos shows identical copies once.

A person deletes their old copy because of what this dialog says, so it claims nothing it does not know. The preview and the end carry an alert when a part could not be read or its number is missing, when a file was refused or could not be imported, when a JSON file could not be read, when the export holds descriptions that fit no picture in the selection, or when a stored picture does not have its details from the export (D12). Then neither "Everything is done" nor "Everything in this selection is already in Stube" appears, and the receipt no longer claims to account for the whole selection when a part was unreadable. Refused, unreadable and failed files come first under Needs attention, because the dialog shows only the start of a long list.

Screen readers hear each phase once, not every count. The summary counts every file, so it is made when a phase ends and not on each progress event.

### D7: Details beside the picture

The client writes `<file name>.xmp` with `exif:DateTimeOriginal` (UTC), GPS and `dc:description`, and `stube:supplement` set to `True`. Photos then uses each of the three only when embedded XMP, EXIF and the video container state none. The supplement's time comes before a date guessed from the file name and before the file time. An override by the person stays first. Without the property an XMP file ranks as before, so files from photo editors keep winning.

A photo can have two XMP files, `IMG_1.JPG.xmp` and `IMG_1.xmp`, and Photos reads one. The full name came first, so the client's file would hide what an editor stores later as `IMG_1.xmp`. A file without the property that a signed-in account wrote now comes first under either name. The mark is inside the file, and the checks that a job still works with the current file run in SQL. The extraction therefore records the version in which it read the mark, and looks again for the first file. A new version counts as unmarked until it is read.

Someone with an upload link may add files to a folder but may not edit it. Such a person must not replace the imported details by adding `IMG_1.xmp`. Files therefore stores who wrote the content of a file as `written_by` (migration 17): the account or the upload link, set when content is stored. A rename or a move leaves it, and a copy, a restore from the trash and an earlier save that comes back carry it. It is empty for files from before this change and on mounts. File events carry it, and Photos keeps whether an account wrote the version it has. When that answer changes, the photo is read again.

`created_by` and `modified_by` do not answer the question: a copy has a new creator, and a rename changes the second. Neither does a version above 1, because after a restore new files start far above it.

Where no account is known, the order by name stays: the full name first. That covers upload links, and also XMP files from before this change and on mounts.

The XMP file is created before its picture, so an interruption cannot separate a new picture from its details. An XMP file that already exists is never replaced. A picture found in Stube may still lack them; D12 covers that.

The picture's file time is set to the capture time from the JSON. That covers videos, which own no XMP file in Photos (`photos` design D3). Their place and caption stay in the file beside them, and the preview says so. Changing that rule was rejected here: it would change pairing for every library.

Placing the check in the client, by leaving out what the picture already has, was rejected. It would need a second EXIF, HEIC and RAW parser in the browser.

### D8: Where files go, and privacy

`Imported library` in the home space, with one folder per export folder. Every folder and file is created with `private_home_only`, so Files itself refuses when anyone else can see the place, at the moment of the create. When the home space is shared, nothing is imported and the person is told. When `Imported library` exists but is shared, the next name is used.

A name taken by other bytes gets a short piece of the content hash: `IMG_1 (3fa9c2d1).jpg`. The same bytes at that name count as imported. When another tab takes the names first, the client lists the folder again and tries six times.

Of identical bytes under several names, one that Photos can show is stored: `IMG_1.jpg` rather than `IMG_1.jfif`.

Before each item and album the client compares the home space with the one of the preview, as `photos-web-upload` D3 does. A switch of account or household stops the import. So does the end of the session: every further file would fail the same way, and a sign-in in another tab gives the page no valid token. The person reloads, signs in and picks the export again.

### D9: Albums

Albums are filled once the photos have appeared in Photos. The client looks at the person's own albums. One with the same title that has no share and no link is used, otherwise a new one is created. An existing shared album is never used, because adding to it would show the photos to others. So a second run finds the album of the first, and never makes a share. The preview names albums that will be added to.

A Live Photo's video is in the album through its photo, so it never counts as missing. Photos may pair the two between the lookup and the add, and then refuses the video. The client looks up the album's pictures once more and adds the photo instead.

### D10: Interruption

Stopping, a lost connection or a full disk ends the run and keeps the rows. **Continue** goes on with what is left, with the same idempotency keys. After a reload the person picks the export again. The preview then shows the finished part as already in Stube, and only the rest is sent. No progress is stored in the browser, because the server knows what it has.

Hashing takes longest. When the connection fails in the look-up after it, **Try again** keeps the hashes and asks the server again. The end of the session or a switch of the account needs a reload as before.

A stored file that Photos does not show yet leaves the import unfinished, with or without an album, and can be tried again.

The import lives in module scope, so closing the Photos window does not end it. Leaving the page warns.

### D11: Receipt

Every entry of the selection has exactly one line: imported, already in Stube, identical to another item, saved to Files only, details used, left out, refused or failed, with a reason where there is one. The counts add up to the number of entries. The receipt can be saved as CSV. It is made in the browser and sent nowhere. Cells that a spreadsheet would run as a formula are escaped.

### D12: Details for pictures that are in Stube already

A picture can be in Stube without its details: it came from a phone backup, or an earlier run lacked the part with its JSON file. Saying "Everything is already in Stube" would then lose the date, place and caption with the old copy.

For each picture that `own` names and that has details in the export, the client finds the file: `GET /assets/{id}` gives it, `POST /nodes/stat` its folder and name, and the folder listing the files beside it, 200 at a time. When no XMP file is there, it creates `<file name>.xmp` with the D7 content, `on_conflict: fail` and `private_home_only`. Photos already reads a photo again when an XMP file appears beside it. The preview counts these pictures, and the places are looked up again just before the write.

- An XMP file under either name Photos reads (`IMG_1.JPG.xmp`, `IMG_1.xmp`) stays, and none is added beside it: Photos reads one only. When each of them holds exactly what the client would write, the details are there. Otherwise the picture is reported.
- Nothing is written for a picture that others can see, because they would see its place and caption. `private_home_only` covers the folder only. A share of the file, an album or a link shows the picture as well, so `GET /assets/{id}` answers `seen_by_others` to the owner. It does not say who. The client asks before the preview and again right before each write. An answer without the field counts as seen.
- Details that rest on a cut-off name (D3) are not written: the XMP file would stay with the wrong picture. The picture is reported.
- When the picture keeps its own date and the export's differs by a day or more, the note says so. The file beside it holds the export's date.
- When the server keeps failing for one picture, that one is reported and the others go on. After ten failures each further question is asked once only. A lost connection or session still stops everything.
- A file whose bytes changed since the look-up is reported as changed.
- With several own copies, the one the lookup answers is used: the oldest that did not fail.
- The video of a Live Photo counts as done when its photo is in the export with details. Otherwise it is reported.
- The details of another stored video go beside it. Photos does not read them, so a date that differs from the one Photos shows by a day or more is listed under Needs attention.

Reported means named under Needs attention with the reason, counted in the alert, and neither "everything" sentence appears. Reading the existing XMP to merge or compare values was rejected: it could change what a person or an editor wrote.

An endpoint that answers files and XMP files for many hashes was rejected for now. One small request per stored picture costs far less than hashing it.

## Spec amendments

An independent review of the first five parts found claims that were not true. These decisions changed with the fixes:

- D2, D3 and D4: parts with equal paths are merged, a cut-off name needs the title to agree, an edited copy takes the details of its own original, and album titles do not depend on the parts chosen.
- D5: a Mac's own files in a ZIP are left out.
- D6: "already in Stube" means the person's own copy. The lookup gained `own`, so the change is no longer free of API changes.
- D6 and D11: an incomplete import is said to be incomplete.
- D2, D3, D5 and D8, after a second review: unread and missing parts are named, names cut by bytes match, everything left out has a reason, and the name Photos can show is stored.
- D12, after the second review: stored pictures get their details. Before, they were called complete without them, and the proposal ruled the change out.
- D3, D6 and D12, after a third review: unreadable JSON files are counted, cut-off names do not decide for stored pictures, a picture others can see gets no details, and one failing picture does not stop the rest.
- D7, after the third review: an editor's file comes before a supplement only when an account wrote it. Files stores `written_by` for that and says it in its file events, and `GET /assets/{id}` gained `seen_by_others`. `authorization` D8 changed too: `list_subjects` no longer returns a link that is revoked or expired.
- D8 to D10: the end of the session stops the import, and files that Photos does not show yet keep it unfinished.

## Portability

Originals keep their bytes. Details are standard XMP files next to them. Both are ordinary files in the home space and leave with any export.

## Risks

- A photo the person deleted or hid in Stube is not found by the lookup, so a second run brings it back.
- Pictures in a household space that is nobody's home are stored once more in the person's home, because others can delete them there.
- Times in the export are UTC. A picture without its own time shows that time without a local offset.
- Adding to an album has no condition that the album is still private, as Files has for creates. Another tab that shares the album between the check and the add would show the added pictures to those people. A condition on the server was left out of this change.
- The same holds for the details of a stored picture. Someone who gets access between the last check and the write, or later, sees the place and caption. The gap is one request long.
- The client compares dates only for pictures in Stube. For a new picture it does not know the date inside the file.
- When another member shares an older identical copy, Photos may list that copy, without the details added beside the person's own.
- A missing last part is not noticed when the names do not say how many parts there are. The guide says to compare the list.
- When only one half of a Live Photo is in Stube already, the other is imported to another folder, and Photos shows the two separately.
- A browser holds one unpacked file at a time per transfer. Very large videos need free disk space in the browser's temporary storage.
