## Decisions

Both hosts mount the same Files bundle. Opt into a direct-member mode of SharePanel, using its viewer and editor choices and share permission check. Require an account in the household list and a version on that row. Older servers leave the role as text in this mode. Preserve the existing album fallback described in authorization/sharing.

Send only the role against the share ID and version. Reuse the panel's refresh, conflict notices and serialization of rapid choices. Even a missing version after a successful change must never turn a queued edit into a new grant.

## Scope

No SDK contract, schema, tables, events or on-disk format changes. Removing the Files opt-in restores the prior display.
