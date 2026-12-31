# Design

## D1. What is kept

One record for each unsaved draft: the text, the name, the note, the folder and version it began from. Nothing else: no text the server confirmed, no list of notes. The one earlier text it may hold is that of a save without an answer. Everything a person could read is encrypted.

A save can end without a clear answer, so the record also holds:

- **The attempt**, at most one, stored before the request goes out and deleted as soon as it is confirmed or refused: the exact text sent, its two `Idempotency-Key`s, for a new note also when it was first sent, the name and folder it was sent to, and the note and version it replaces. After a reload this attempt is settled first, then the newer text is sent.
- **What is confirmed without a known version**: the note and a hash of the text, not the text.
- **A separate note** that the text goes on in after a conflict.

The record is written shortly after typing pauses, and again when the page is hidden. When the server refuses a save, only the attempt goes and the newest text stays, also when that is the text that was sent. It is deleted when the server confirms the text that was sent, also as part of a joined text or in a separate note. Account, household, draft and text must all match, so a late answer never deletes a newer record. When the person typed on meanwhile, the record of the newer text stays.

## D2. What the key protects

The browser creates an AES-GCM key that scripts can use but cannot read out. Key and records are in IndexedDB, one key for each server, account and household. This is an exception for unsaved text only. Whoever can use the signed-in browser can read the notes from the server anyway.

| It protects against | It does not protect against |
| --- | --- |
| Reading the text in a list of the browser's storage | Someone who can use the browser's developer tools or run code in the page |
| Another account in Stube seeing the text, or that there is any | Someone who copies the browser profile or the disk: the key is in it |
| Text or titles in logs and error reports | A browser extension that may read the page |

A locked copy with a passphrase stays the choice for a device others can open.

## D3. Whose text it is

The browser separates servers by their address. Within one, a record is found only by a hash of server, account and household. Notes asks for the signed-in person's records and for no others, and never counts or mentions the rest. A record is opened only after the session was checked.

Only Stube's own pages may read the storage or use the key. The web interfaces of modules are part of those pages and trusted, as `client-architecture` says. Everything else must stay outside:

- A stored file that the browser opens as a page runs no script and has no access to storage. The gateway sends every stored file with a sandbox policy.
- A household app of today is a table with data and has no code.
- An app with pages of its own, made by a person or an assistant, needs an address or a sandbox of its own before it may run. This holds for each later change that brings one.

## D4. Two tabs

Each open draft has its own record and holds a browser lock while its page lives. Another tab leaves a locked record alone. When a page is gone, the next Notes window takes its record over. So no tab replaces the text of another.

## D5. Coming back

Notes reads the note from the server first.

- The server has this text: the record is deleted.
- The version is the one the text began from: the text goes back into the page and saves as usual.
- No answer: the text goes back as well. A save names the version it began from, so it cannot replace a newer one.
- The note changed meanwhile: the rules of `notes-daily-use` apply. The text they began from comes from the version whose hash matches exactly. The text that was sent need not be in the history, since a save may have joined it with another. Without such a version both texts are kept.
- A new note: the creation is sent again with its key, name and folder, then the newer text is saved in the note it made. The attempt also holds when it was first sent. After 23 hours the server may have forgotten the key, so nothing is sent, also in a window that stayed open. Notes shows the text as for a note that is gone, and says that the note may already be there. **Save as a new note** makes it. While the device does not have such a text, closing Notes asks first, as for any unsaved text.
- **Save as a new note** keeps its attempt in the same way, so a lost answer and a reload make one note.
- Access ended, or the note is gone: Notes shows the person's own text with **Copy text** and **Save as a new note**, in a notebook they choose. Saving deletes it from the device. Copying does not, since a clipboard is soon overwritten: **Delete from this device** does, after a short question. The answer does not say which of the two happened.

Notes saves these texts as soon as it opens, also those of notes that nobody opens, and tries again when the connection is back. **Save first** in D6 relies on it. If a note has two texts, the second one is saved as if from another window.

A text that equals its version on the server is not kept, except while a save before it may still land: the undo is then news to the server.

## D6. Signing out

The person is asked: "Text in 2 notes is only on this device." It says how many notes, and no title. **Cancel** has the focus. **Save first** opens Notes, which sends the text. **Sign out and delete** deletes the person's records in all their households, after the server ended the session, so that a sign-out without a network costs nothing. If the records cannot be deleted, the page says so and stays. **Cancel** stays signed in. A session that merely ended deletes nothing.

The shell knows only how many notes of the signed-in person have such records and how to delete them. The small package `@stube/kept` holds that, and Files builds on it. Saving stays in Files. Text of another household can only be saved there, so the question counts it apart and offers **Save first** only for the household that is open. Records are found by a hash of the server's address and the account, then by one with the household as well. Both are SHA-256, which every browser has built in, so Hub can count and delete through an empty page at the server's address while no page is open. That page has a script of its own, `kept.js`, which a test runs against `@stube/kept`. In Hub the sign-in is removed from the device even without a network, and the text goes with it once that is done. Nobody deletes or counts those of another person.

**Sign out everywhere** in Settings says the same when this device is included. The open windows are asked once, before the request, since a note cannot save after it. If one refuses, nothing is sent and nothing is deleted. Once the server confirmed, the text is deleted even if the rest of the sign-out fails. Leaving the last household ends the session without this question. The text stays then, for the same person.

Switching households keeps the records.

## D7. When the browser refuses

Without storage, Notes works as before and says that unsaved text is not kept on this device. The same holds when a write fails later. The browser still asks before a reload.

Some browsers delete the storage of a site that was not used for a while, and any browser may when the disk is full. Notes asks the browser to keep it, and the guide says that it is no backup.

## Risks

- The words typed in the last moment before a crash can be missing.
- Text of a person who does not sign in again stays, encrypted, with no time limit. Signing in and out again removes it, and so does deleting the browser's data for the address. The guide says so.
- Hub on iOS and Android must be checked on a simulator or a device, since the tests run in Chromium.
