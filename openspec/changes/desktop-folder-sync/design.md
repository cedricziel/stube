# Design

## Context

Files supports conditional replacement and permission-filtered listings. The web desktop cannot keep an ordinary laptop folder current when the browser is closed. This requires a desktop client with durable local state.

## Goals / Non-Goals

Prove that a person can finish editing one existing document on a train and see the result at home. Start with a Linux pilot in the Flutter workspace, a proposed test target before Windows and macOS packaging. Limit pairing to a folder directly accessible in the member's managed home. Explain excluded entries before setup and report new or moved items as outside the pairing. Never infer intent to delete.

## Decisions

- Use the existing browser sign-in and Files client. Store credentials in the operating system credential store. Keep ordinary files readable without Stube. Outside the folder, keep a private journal per server, account, household and folder with file identifiers, relative names, last agreed content hashes and validators, and pending write identities. No new database schema, server tables, migrations, CloudEvent producers or consumers, SDK changes or WIT impact.
- Recheck the authorized listing before every reconciliation and after a restart. A bounded folder permits re-listing rather than requiring access to an entire space. Compare both copies with their last agreed contents. If only the laptop changed, send a stable snapshot with the last agreed content validator. Reuse the same idempotency key and payload on retry. Confirm the result before advancing the journal. Keep newer edits pending.
- If only Files changed, download to a temporary file and verify its contents. Preserve the displaced local file until confirming that it still matched the baseline. If safe replacement is unavailable or either copy diverges during transfer, retain both drafts and pause that item. Reject links, escaping paths and ambiguous filenames before writing.
- For conflicting drafts, keep the laptop file intact and offer a separately named download of the current server draft outside the pairing. Resume after the member saves a chosen or combined draft and confirms publication against that reviewed server version. A fresh remote edit reopens the conflict.
- Stop transfers when disconnected, signed out or denied. Clear the pairing journal on explicit disconnection. Never automatically attach another account to the same local files.

## Risks / Trade-offs

Offline copies remain on a lost or shared computer after revocation. Tell the member before pairing and on disconnect. An interrupted or full disk can leave the journal behind the files. Reconcile from verified contents and pause on uncertainty. Removing the client leaves ordinary documents on both sides.
