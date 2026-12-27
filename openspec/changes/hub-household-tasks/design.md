## Decisions

Use Hub’s NativeModule mount, manifest gate and household-bound client. Read both paged lists and the current roster before displaying a snapshot. The existing generated models are additive Dart exports. Use explicit keys on writes so manual retries survive a lost response. Serialize actions and refresh on return. A denied read or write clears the whole snapshot and draft. Any other refresh failure keeps the last snapshot of the same list, marked stale. The first due date comes from the platform date picker, shown in the device locale and sent as `YYYY-MM-DD`.

## Risks

Existing sign-ins may lack Tasks scopes and need fresh consent. A roster outage blocks both lists to avoid presenting partial state. No schema, CloudEvents, SDK contract version, storage or export changes.

## Rollout

Ship shopping first, then add chores to the same destination. A 409 may be an in-flight replay. Keep the key until a refresh proves the row changed or the request succeeds. Expire retries at the gateway’s 24-hour limit.
