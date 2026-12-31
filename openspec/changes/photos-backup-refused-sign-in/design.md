# Design

## Where the refusal is noticed

`BackupSignIn` wraps the HTTP transport of one run, including the household read before it. It lets the first `401 unauthenticated` through, so the shared client refreshes as before. A `401` for any other token is answered with a problem of another type, which the client neither refreshes nor signs out for, and later requests are not sent. An accepted request of the refused kind forgets the refusal, so a long run can refresh again when a token expires.

This needs no change to `stube_api` or `stube_core`: the rest of the app keeps signing out on a second `401`, and a refused refresh is not seen by the wrapper. Two transfers refused at the same moment may each refresh, as they do today.

## Keeping the reason

The run ends with the stop reason `sign-in-refused` in the ledger's existing run row. The Backup page reads the latest ended run, so it also shows what a background run met. A later run that ends replaces it. No schema change, migration or event. Data portability is unaffected.

## iOS background

A chunk that comes back `401` is resent once per wake with a token refreshed for it, one refresh per wake. If that refresh cannot happen (server unreachable, timeout, lock busy), nothing is resent: only the refused token is left, and sending it would bring another `401` and another wake. The chunk stays finished, so it wakes nothing until the next run asks again. The app notes per chunk, in `sign-in-resends.json` in the account's folder, the attempt that went out, when its token expires and how many sends were refused. That needs no change to the system's journal or the Swift code.

A later `401` for that attempt is a refusal only if it arrived while the token was still good. A token that expired while iOS held the chunk is refreshed again. On a refusal every chunk is dropped, so none wakes the app again, and the next run cuts anew. Refused sends are left out of the count behind `upload-stalled`.
