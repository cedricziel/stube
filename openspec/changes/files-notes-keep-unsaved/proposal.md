## Why

Notes saves by itself, but text typed without a connection lives only in the
open page. A reload, a closed tab or a phone that stops the app loses it.

## What Changes

- Notes keeps text that the server does not have yet on the device, and
  deletes it once the server confirms exactly this text.
- The text comes back when the same person opens Notes again, also for a new
  note that was never saved.
- Signing out asks first when there is such text.
- Someone whose access ended still gets their own words, to copy or to save
  as a new note.

Who benefits: anyone who writes on a train or on a phone. Proof: type without
a connection, close the tab, open Notes again and find the text, which then
saves.

Non-goals: reading saved notes offline, a full offline copy (it stays behind a
passphrase), templates.

## Capabilities

### Modified Capabilities

- `files-offline-notes`: unsaved text of Notes may stay on the device without
  a passphrase, within the limits below.
