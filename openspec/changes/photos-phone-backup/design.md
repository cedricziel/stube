## Context

The Photos app reads its backup ledger in one transaction. File timestamps cannot tell another client which resources failed.

## Goals / Non-Goals

Report what each phone saw. Never infer full library coverage, expose item details or delegate device actions.

## Decisions

Store one typed observation per household, account and random enrollment UUID in m_photos.phone_backups under forced RLS. Require the ledger household to match the token and accept only a newer observation. Return the 50 newest enrollments in descending observation order. Reject a phone clock more than five minutes ahead so one bad timestamp cannot block fresh reports indefinitely. Use the existing account.deleted consumer to erase it, emit no events and leave files and metadata untouched. Roll back by dropping the table after reverting the routes. The generated Photos API, Dart session client methods and model export are additive. Module contracts stay unchanged.

GET and photos_list_phone_backups share the member check and query. POST is device telemetry like marking an album seen. A model cannot observe the ledger and must have no tool to assert a successful scan. The SDK ParityExemption describes only the inverse case of a tool without a route.

## Risks / Trade-offs

The source is self-reported. Show the observation time, distinguish it from the last completed run and warn after 24 hours. An offline phone cannot update the server. Publishing must never block or change upload results.
