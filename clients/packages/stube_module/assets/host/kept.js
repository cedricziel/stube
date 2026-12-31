// Counts or deletes the text that only this device has, for a sign-out in the app
// (`files-offline-notes`). `lib/src/kept_text.dart` puts it into an empty page at the server's
// address, which is where Notes keeps such text. It is the reading side of `@stube/kept`, and
// `web/shell/test/browser/hub-kept-text.test.ts` runs the two against each other. It never opens
// a text and never logs.
async ({ account, household, forget }) => {
  const hashOf = async (...parts) => {
    const bytes = new TextEncoder().encode(JSON.stringify(parts));
    const hash = await crypto.subtle.digest("SHA-256", bytes);
    return Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("");
  };
  const none = { here: 0, elsewhere: 0 };
  // Without a secure address there is no key, so Notes kept nothing.
  if (!globalThis.crypto?.subtle) return none;
  const db = await new Promise((done, failed) => {
    const request = indexedDB.open("stube-notes", 1);
    let missing = false;
    request.onupgradeneeded = () => {
      // Notes makes the stores. An empty database left here would stop it.
      missing = true;
      request.transaction.abort();
    };
    request.onsuccess = () => done(request.result);
    request.onerror = () => (missing ? done(null) : failed(request.error));
  });
  if (!db) return none;
  try {
    const owner = await hashOf(location.origin, account);
    const mine = IDBKeyRange.bound([owner], [owner, []]);
    const change = db.transaction(["keys", "texts"], forget ? "readwrite" : "readonly");
    const over = new Promise((done, failed) => {
      change.oncomplete = done;
      change.onabort = change.onerror = () => failed(change.error);
    });
    const texts = change.objectStore("texts");
    if (forget) {
      // With the key gone, no page that is still open can add a text.
      change.objectStore("keys").delete(mine);
      texts.delete(mine);
      await over;
      return none;
    }
    const all = texts.getAll(mine);
    await over;
    const scope = household && (await hashOf(location.origin, account, household));
    const notes = (here) =>
      new Set(all.result.filter((row) => (row.scope === scope) === here).map((row) => row.note)).size;
    return { here: notes(true), elsewhere: notes(false) };
  } finally {
    db.close();
  }
}
