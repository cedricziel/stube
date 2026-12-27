## Decisions

Bind the validated grant, object, account, original role, new role and entity tag to confirmation. Authorize the confirmed Files object before looking up the share. Under the household lock compare the grant and version, reuse PATCH with only role set and complete transactional replay. Recheck current approval and authority before returning an earlier result.

Use existing core.authz_tuples, core.authz_audit and dev.stube.core.share.updated. No subscriptions, schema, disk format, SDK or WIT changes.
