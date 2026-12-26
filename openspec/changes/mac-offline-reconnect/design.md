# Reconnecting a Mac copy

## Context

The #1967 binding identifies a folder, not the last identical bytes of each document. A difference alone cannot establish who edited it. The standalone client already uses a BLAKE3 baseline, a frozen upload and conditional replacement. Share those decisions from Pair and publish.dart in stube_core, keeping Linux storage and Hub’s sandbox separate.

## Goals / Non-Goals

Reconcile existing managed direct documents up to 16 MiB. Keep plain files usable offline. No deletion, directory expansion, new privileges, credentials for models or remote triggers.

## Decisions

1. **Establish trust before sending.** Record the last matching digest, content version, global ID, parent and exact name after verified installation or byte equality. Old differing files have no trusted baseline. Offer both copies for review. A new local confirmation explains who can see edits in Files. Limit consent to the displayed verified set. No automatic enrollment by name.
2. **Inspect locally.** Keep an atomic private journal outside Documents keyed by server, account, household and binding identity. Use the existing native directory check and descriptor-relative, no-follow reads of single-link regular files. Reject ambiguous names, unstable reads and oversize inputs. Keep recovery files outside the watched set. Never expose paths or hashes in reports.
3. **Reconcile once per binding.** Coalesce foreground, connectivity recovery and manual checks. Reauthorize Home and list all pages before transfer. Equal bytes advance the baseline. A local-only change freezes a snapshot. A remote-only change uses verified staging and an exclusive recovery copy before installation. If an editor races installation, preserve displaced bytes and surface recovery. Divergence keeps the editable original and a verified server sibling. Show both in Hub and require explicit choice against the reviewed version. Missing, moved or replaced items wait for review.
4. **Protect publication.** The current PUT checks content version alone. A move can retain that version. Extend the existing replace request with a mutually exclusive guarded form carrying blob, expected folder UUID and name together inside one object. Omit the legacy required top-level blob in this form so older servers reject it. Reject mixed forms. Never fall back to unguarded PUT. In the existing Files transaction lock and recheck the live Home chain, name, edit access and content version before attachment, using the established move lock order. Preserve existing authorization, scopes, ordinary PUT and binary transfer parity policy. Regenerate OpenAPI and Dart. Prove legacy request compatibility and fail-closed behavior before enabling writes.
5. **Recover a lost response.** Atomically persist snapshot bytes, digest, body, original If-Match and Idempotency-Key before resumable upload. Revalidate before retry. Compare fresh authorized bytes first, retry unchanged intent only against its original version, and reconcile a stale response against a fresh listing. A matching server digest confirms an earlier success. A newer local edit stays pending. Never depend on a cached response as proof of current access.
6. **Stop safely.** Invalidate retries, streams and scheduled checks before clearing consent. Keep local drafts and export unique pending snapshots to private recovery files before forgetting a binding. If export fails, remain stopped with recovery available. A committed server write cannot be recalled. Recheck after restart. Publish only existing coarse observations when authorized.

## Risks / Trade-offs

Older servers stay receive-only. Confirm the current Hub grant supports publication before offering it. A denied or unsupported write leaves edits local. No new database tables, migrations, CloudEvents or module contract version changes. Existing Files writes use m_files.nodes and normal events. Dart helpers are additive. Roll back by disabling publication while retaining drafts and journal recovery.

## Publication gates

Before any draft bytes leave Hub, including retries, prove current edit permission and guarded replacement support. Home visibility alone proves neither. Keep publication disabled until Files supplies a reliable check. The agreed PUT uses the file UUID in the path, one quoted content version in If-Match, the existing Idempotency-Key and exactly `{"guarded":{"blob":"<BLAKE3>","parent":"<direct folder UUID>","name":"<exact name>"}}`. A refusal retains the draft and never triggers ordinary PUT.

At consent bind the local file identity and exact directory entry as well as the verified digest. Rename, substitution, case or Unicode aliases and atomic editor replacements require fresh local confirmation. Compare both the reviewed local digest and remote version again when resolving a conflict. Invalidate the choice if either changed. Foreground scheduling belongs to the active account and household beyond the settings route.

Use the same PUT with only `{"check":{"parent":"<direct folder UUID>","name":"<exact name>"}}` and the quoted If-Match, without blob or Idempotency-Key. The server applies the same checks and rolls back without attaching. Only an unambiguous HTTP 204 for this attempt permits transfer. Never cache approval. Repeat before retry or resume. The final guarded PUT independently repeats all checks.
