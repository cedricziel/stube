# Design

## Context

The server reads PDFs with and without a text layer and keeps the text for each household and content, in `content_text` and `scan_text`. Files shows whether a scan was read. What is missing is the way from paper to such a PDF, and a place for what a person knows about it.

## Goals / Non-Goals

Goals: from paper to found in one step, on the web and in Hub. Everything works by hand and without suggestions. A letter stays an ordinary file. Non-goals are in the proposal.

## Decisions

### D1. Paperwork is a view in Files and not a module

A letter is a file in a folder that the person chose. Files already gives it sharing, versions, trash, sync, WebDAV, download and search. A separate module would have to repeat them or ask Files for each, and modules never call each other. A letter would then have two homes. This is also how `notes-daily-use` shows notes.

So there is nothing to import into and nothing to get out of. Without Stube the letters are PDFs in folders.

**Add paperwork** proposes the folder `Paperwork` in the member's own Home, which only they can see, and creates it when it is first used. The person can pick any other folder that they can change. The dialog says who can see the chosen folder, in the words that the share panel uses. The last choice is kept on the device. A folder that is shared later shares its letters. The share dialog that exists says so for `Paperwork` as for every folder, and nothing more is built.

### D2. Pictures become one PDF, on the device

A letter has pages. Loose pictures lose their order and are not read. The page puts the chosen pictures into one PDF, in an order that the person can change, and uploads that.

- A JPEG goes in as it is, without a second loss of quality. Other pictures that the browser can show are converted. A picture that it cannot show is refused by name, and the others are kept.
- What a camera writes beside the picture is left out, because a letter that is shared must not tell where somebody lives or was. Only the segments that are needed to draw the picture stay, and the two that say how to read its colours: the colour profile and the marker for the colour transform. All other application segments and all comments go: EXIF, XMP, IPTC, maker data and small embedded pictures. So does everything after the end of the first picture, where phones append more pictures. A picture whose segments cannot be followed to its end is drawn and written anew. The turn of the picture is kept as the turn of the page. The colour profile moves from the picture into the PDF as the colours of the page, because PDF viewers read it only there.
- The PDF's own data names no person, device or program.
- At most 30 pages, which is what the reader reads, and 100 MiB.
- The name is proposed as `Letter 2026-12-28.pdf` and can be changed.
- The PDF has no text layer, so the job that reads scans takes it, and Details says whether it was read. The server needs no change.

The person downloads the PDF as the original. The photos stay where they were, on the phone. The dialog says both: "The photos become one PDF without place and camera data. The photos themselves are not changed or deleted."

Alternatives: the server could read pictures that are marked as paperwork. That is a second way into the reader, a second rule for what is read, and pages of one letter would stay apart. Reading all pictures would read every photo of the household. Both are rejected for now.

A PDF that is picked is uploaded unchanged. A phone's own document scanner makes better pages than a photo, so the guide shows it first.

Writing a PDF with one picture on each page takes about a hundred lines and no new dependency.

### D3. Three values, by hand, for any file

```sql
CREATE TABLE m_files.paperwork (
  household_id uuid, node_id uuid,
  supplier text,            -- up to 200 characters
  document_date date,
  amount_minor bigint,      -- 8420 for 84.20
  currency text,            -- 'EUR'
  PRIMARY KEY (household_id, node_id),
  FOREIGN KEY … REFERENCES nodes ON DELETE CASCADE)
```

A row says that the file is paperwork. Each value may be empty, so a school letter needs no amount. An amount needs a currency, and a currency an amount. The amount is a whole number of the smallest unit and never a floating point number, up to 9007199254740991 on either side of zero, which every client reads exactly. The digits after the point follow the currency. Zero and negative amounts are allowed, for a credit note.

- To read the values a caller needs `view` on the file, to write or remove them `edit`. The bearer of a share link never gets them: these routes answer `403` `urn:stube:problem:forbidden`, and a listing leaves the values out. A guest of the household who was given the file reads them as any other viewer.
- `GET` and `PUT` answer `paperwork` (the four fields, or `null` when the file is no paperwork), the `etag` of the file and whether the caller may change the values, `can_edit`.
- `PUT` replaces all three, needs `If-Match` with the file's `ETag` (without it the answer is `412`), and raises the version of the file but not of its content. So two people cannot overwrite each other unnoticed, sync does not download the file again, and clients learn of it as of a rename. A repeated request with the same `Idempotency-Key` changes nothing more, and its answer needs the access of a new one.
- An assistant asks before it saves or removes the values, because a person typed them, `PUT` replaces all of them and no version keeps the old ones. Somebody who lets an assistant fill in many letters can allow it once for all.
- An error names the field that is wrong and never repeats what was sent.
- A renamed, moved, shared, restored or edited file keeps its values. A copy starts without them, because it may become another letter. A permanent deletion removes them.
- Files on a mounted disk are refused with `403` `urn:stube:problem:files:read-only`, as other changes there.

**The form** is the same in **Add paperwork** and in Details. A letter added there is paperwork from the start, also without values, so that the list in group 3 has it. The letter is kept when its values cannot be saved, and the page says so.

- An amount is read as people write it: `84,20`, `84.20`, `1.234,50`, `84,-`. One point or comma before exactly three digits groups thousands, except in a currency with three digits, and the form shows how it read such an amount. An amount with more digits than its currency is refused. The page builds the whole number from the digits and never calculates with a fraction.
- The page has the same table of currencies as the server, checked by a test, because browsers differ from ISO 4217 for some. The currency used last on this device is proposed, and the euro before that.
- When somebody else changed the values meanwhile, the form keeps what was typed, says what is saved now, and replaces it only after another **Save**. A rename in between, or an answer that was lost, needs no decision.
- No version of a file keeps the values, so **Remove from paperwork** asks nothing and offers **Undo** until the details close or another file is chosen. A letter that was saved without its values, or without the mark, says so and offers **Try again**; the apps show no button with a message, so it names Details as well. Both write only into a file that has no values then, so they overwrite nobody.

The files themselves are never changed. Values inside a PDF would change the original and its checksum. See "Portability" for how the values leave Stube.

### D4. Search finds the values

The search document of the file gets the supplier, the date as `2026-11-03` and `03.11.2026`, and the amount as `84.20` and `84,20`, in front of its text. A credit note is found by its amount without the minus sign, because a search reads that sign as "without". When text and values together are longer than a document may be, the end of the text makes room, at a whole word. It gets the facet `paperwork=yes`, `paperwork_year` when there is a date, and `paperwork_details=none` when it has no sender, no date and no amount. All else, including who may find it, stays the rule for the file.

**Document versions.** Groups 1 to 5 raise none: no file has values before that update, and saving values or reading an office document gives only that file a higher revision, as reading a PDF does today. Group 6 raises `files/file` to 3, because letters from before it lack `paperwork_details`. `files/folder` stays at 2: nothing changes in it. Whoever has to raise a version later takes the next free number, and none is used twice.

**The one rebuild after the update.** The core starts it by itself (`search-source-versions`). It writes only the search index: no file, date or version changes, and no event or activity is made, so no phone or computer syncs anything. The old documents answer until the new ones are there, so the filter fills up during the run. Rebuilds have a queue of their own, so other background jobs run as usual (`search-and-activity` D3), and what a person changes meanwhile is indexed before what the rebuild still has waiting.

Measured with 10,000 files on a busy machine (debug build, load 9 to 24), in two rebuilds with a new file every 3 seconds: a rebuild took 100 and 127 seconds. A new file was found 11 seconds after its upload in the median and after 19.5 seconds at the latest (75 files); without a rebuild it took about 1 second. It waits for the page that the rebuild is reading and for the documents that are being written at that moment, not for the rest of the rebuild.

### D5. The place **Paperwork**

`/files/paperwork` in the side list of Files, after **Shared with me**, and under **More** on a phone. Notes is an app of its own and has no place there. The page asks the search that exists, with the facet, and reads the values of each page with `POST /nodes/stat`, whose request and answer the API document now describes. That way there is no second place that decides what a person may see.

- **What the file says counts.** Search learns of a change from a background job. A file that left paperwork, or got another date, is left out as soon as its own values say so. A letter that this page wrote values for stands on top until search has it. The page shows no counts, because they could be behind.
- **Filter.** The year and the words are in the address. The years are those that the search reports for this person. A letter without a date is only under "All years".
- **Letters without details.** The filter **Without details** shows the letters with no sender, no date and no amount, which is where a person can add them. A letter with one of the three is not there: the empty columns of the list show what is missing. The filter is quiet. It has no number and no mark in the navigation, and it is offered only when search reports such a letter for this person.
- **Add details** on such a letter opens the form of Details in a dialog, with its suggestions. **Save and next** goes to the next letter without details below it, past letters that this person may not change or that somebody else described meanwhile, and reads the next page of the list for it when needed. The list is not read again meanwhile, so the place stays. After the last one the dialog says "All done". Closing with something typed asks first; an untouched suggestion is nothing typed. **Show the letter** shows a PDF above the fields, because a suggestion can only be confirmed against the letter.
- **Order.** The last change comes first. A chosen year is read up to 500 letters before it shows, and stands in the order of the dates on the letters, the newest first. The columns sort only when every letter of the filter is there, because sorting a part would mislead. Amounts of different currencies stay apart.
- **Words.** The search then puts the best match first and answers at most 200. The page says that the list and the download hold only those.

**Download list** writes a CSV of everything the filter shows: name, folder, sender, date, amount, currency and link. It reads every page first; if one fails, no file is written. The amount is a plain number without grouping, so a credit note stays a number. A spreadsheet reads numbers in its own language, so the table follows the language of the page: a decimal comma and `;` between the cells where that language writes `12,50`, otherwise a point and `,`. With a point, a German LibreOffice took `12.50` for text and `0.001` for 1. Dates stay ISO, which both read. A page and a spreadsheet in different languages still need the language chosen in the import window; the guide says so. Text that a person typed or named, and that a spreadsheet would run as a formula, is written as text. The page makes the file, so it holds what this person may see. In a browser it downloads the blob. On Hub for iPhone and Android, where the host offers `ctx.objects.saveText` (web contract 1.6.0), the same table goes to the host: the page calls it while the tap is recent, with the name, `text/csv` and a callback that reads every page and makes the table. The host checks the tap, awaits the callback and checks 1 MiB of UTF-8 before sending; the app checks the same again, the exact type and unpaired surrogates, keeps the name inside its scratch directory with a `.csv` ending and no text-direction controls, writes the bytes unchanged including the BOM, shows the system save dialog and deletes the scratch file after every outcome. Cancel is quiet. `save` stays ID-only and shares its one-at-a-time lock with `saveText`. An encoded message for this method may be about 2 MiB; every other message keeps its 256 KiB limit. Mac and older Hub have no `saveText` and keep the hint that says to open Files in a browser.

### D6. Suggestions are rules, on the server, and never saved alone

`GET …/paperwork` of one file also answers `suggested`, made at that moment from the text that is already stored: the words of a PDF or an office document, else those read from a scan. Lists, `stat` and search make none. In doubt a rule gives nothing, because a wrong value costs more than a missing one:

- **amount:** the number with its currency after words for a total, such as "zu zahlen", "Gesamtbetrag", "Rechnungsbetrag", "amount due" or "total". What is left to pay wins over the total. Lines about net, tax, a subtotal or a discount do not count. A credit note gives an amount below zero. A lone `$` is read as USD. Two totals that differ give none.
- **date:** the date after "Rechnungsdatum", "invoice date", "Datum" or "date", else the only full date that stands nearly alone near the top. A date in the future gives none, and neither does one with two readings, such as 03/04/2026.
- **supplier:** a supplier that this person can already see on other paperwork and that stands in the first eight lines, else the first of these lines that names an organisation, such as "GmbH", "Ltd" or "Praxis".

**Only the two ends of a text are read**, 8 KiB each, about two full pages: the sender and the date stand on the first page, the total there or on the last. So the sender and the date are looked for in the first part only. A line that the cut goes through is left out. Every rule passes over this part a fixed number of times, because the text comes from strangers.

**What can be read in two ways gives nothing.** An amount that is not sure makes its whole line doubtful. A part that is paid already, or a second and larger total, leaves the amount empty unless a line says what is left to pay. Two different dates leave the date empty.

**Only a letter without any value gets suggestions.** Once a person saved one value, the others stay as they are: a field that somebody emptied on purpose must not fill itself again. Only people who may change the values get them, because nobody else can save them. The form opens when the person asks for it, and shows them in the fields with the word "Suggested". **Save** is the only way to store them. When reading is off, or the text is not there yet, the form is empty and works the same. **Add paperwork** has none, because a letter is read after it was uploaded.

**Senders of others.** The server takes the 500 files with a supplier that changed last, asks for `view` on all of them in one batch, and reads the suppliers of the allowed ones only. So the answer never holds what somebody else noted, and neither does a file in the trash give a sender. Beyond 500 files a sender may be missing.

Suggestions are not stored, logged or counted by value.

`files-search-scans` said that no route returns the stored text. That stays, except for at most three short values for the form, to people who may change the file.

A model would find more. It would also need memory, be wrong in ways that are hard to see, and is not needed, because the person confirms anyway.

### D7. One reader for office documents

`files-open-known-types` group 5 plans `stube-document-text`, a small confined program that reads word-processor files, with spreadsheets and presentations in its group 7. **That change builds the reader first**, because showing a letter needs headings, lists and tables, and search needs only the words. This change adds no second reader.

Group 5 here runs the same program with the same limits in the job that reads PDFs today, joins the words of its answer, and stores up to 256 KiB in `content_text`, with the statuses that exist. The reader has its own version number there, so a better reader reads its documents again and leaves PDFs alone. The version lies in a range of its own in the column that exists (256 and up), so no migration is needed.

A type or a name only makes a file a candidate. The first bytes decide which reader gets it, because equal content has one row: a copy of a PDF named `.docx` must not cost the PDF its words. A row that says `not-pdf` is looked at again when an office document holds the same content.

A text that was cut ends before the word it was cut in, so half a number is never found.

Group 5 of `files-open-known-types` depends on no other group. If the words are wanted earlier, it is moved forward, and its name, answer and limits stay as planned there.

### D8. The camera in Hub

Hub shows the same page. On an iPhone the system offers the camera for a picture field only if the app says why it needs it. Hub's project does not say so today, so group 1 adds the sentence "Stube uses the camera when you photograph a letter to keep it in Files." It asks at the first use. When the person declines, picking pictures and files still works. This needs a new build of the app. Until people have it, the web page inside their Hub offers pictures and files.

On the web, a phone's browser offers its camera by itself.

## Data, events and portability

New: the table `m_files.paperwork`, with row-level security. The migration only adds it. Going back means restoring the backup made before the upgrade with the previous image; the values written since are then lost and the files are not.

No new CloudEvent. Saving values sends the event for a changed file, which says that `paperwork` changed and not to what. Logs, events, errors and activity hold no supplier, date or amount. Besides the table and the search document, one other place holds them: the stored answer to a REST request with an `Idempotency-Key`, for 24 hours. The answer to an assistant is stored sealed. It is given out again only to somebody who may still edit the file.

On disk a letter is a PDF in its folder. The values leave Stube through **Download list** and `GET …/paperwork`. When the household export of Files is built (`files` design, `files/index.json`), it adds the three values to a file's entry.

Whoever runs the server can read the letters, their text and these values, in the database and in backups. The guide says so and names **Private bills** as the other choice.

## Contracts

Additive web contract only: `@stube/sdk` and `WEB_CONTRACT_VERSION` move from 1.5.0 to 1.6.0 for optional `ObjectAccess.saveText`; `webContractVersion` in `stube_module` follows. No `MODULE_CONTRACT_VERSION`, WIT, route or server behaviour change. Files keeps its bundle range `^1.3`, so older Hubs still load it.

## Work next door

- `files-open-known-types` shows PDFs inside Hub and the first page in lists. The paperwork list gets both without a change.
- `notes-daily-use` adds the first place of this kind to the side list. Whoever lands second uses the same component.
- `search-everywhere` finds paperwork as files. It needs nothing from this change.

## Risks

| Risk | Answer |
| --- | --- |
| A phone photo is darker, curved or skewed, and fewer words are read than from a scan. | Group 1 measured synthetic pages: all 31 longer words are read from a straight, a shaded and a skewed photo. Real photos of crumpled or curved paper are not measured. Details says whether words were found, and supplier, date and amount find the letter anyway |
| A wrong suggestion is confirmed without reading | The word "Suggested" stays at each field until it is touched or saved, and the values can be corrected at any time |
| Several people file into their own Home, and nobody finds the other's bill | The dialog says who can see the folder, and offers a shared one |
| A letter is added twice | Both are kept. Finding duplicates is a non-goal |
