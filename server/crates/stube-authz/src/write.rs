//! Tuple writes (design D4): validated against the compiled schema, applied in the
//! caller's household transaction, audited only for real changes, and moving the
//! type revisions and the ACL epoch they affect.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use stube_sdk::authz::{AuthzError, ObjectRef, SubjectType, TupleKey, TupleWrite};
use stube_sdk::problem::FieldError;
use stube_sdk::{HouseholdId, HouseholdTx, Principal, PrincipalKind};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::schema::{CompiledSchema, HOUSEHOLD};

/// Who made a change, as recorded in the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuditActor {
    pub(crate) actor_type: &'static str,
    pub(crate) actor_id: Option<Uuid>,
    pub(crate) client_id: Option<String>,
}

impl AuditActor {
    pub(crate) fn of(principal: &Principal) -> Self {
        let (actor_type, actor_id) = match principal.kind() {
            PrincipalKind::Link => ("link", principal.link_id().map(stube_sdk::GlobalId::uuid)),
            _ => ("account", principal.account_id().map(|a| a.uuid())),
        };
        Self {
            actor_type,
            actor_id,
            client_id: principal.client_id().map(|c| c.as_str().to_owned()),
        }
    }
}

/// One audited change.
pub(crate) struct AuditEntry<'a> {
    pub(crate) action: &'static str,
    pub(crate) key: &'a TupleKey,
    pub(crate) expires_at: Option<OffsetDateTime>,
}

/// Appends an audit entry in the transaction.
pub(crate) async fn audit(
    conn: &mut PgConnection,
    household: HouseholdId,
    actor: &AuditActor,
    entry: &AuditEntry<'_>,
) -> Result<(), AuthzError> {
    let key = entry.key;
    sqlx::query(
        "INSERT INTO core.authz_audit (id, household_id, actor_type, actor_id, client_id, \
           action, object_type, object_id, relation, subject_type, subject_id, \
           subject_relation, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(actor.actor_type)
    .bind(actor.actor_id)
    .bind(actor.client_id.as_deref())
    .bind(entry.action)
    .bind(&key.object.type_name)
    .bind(key.object.id)
    .bind(&key.relation)
    .bind(&key.subject.type_name)
    .bind(key.subject.id)
    .bind(key.subject.relation.as_deref())
    .bind(entry.expires_at)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

#[expect(clippy::needless_pass_by_value, reason = "used as `map_err(internal)`")]
pub(crate) fn internal(error: sqlx::Error) -> AuthzError {
    tracing::error!(%error, "authz store failure");
    AuthzError::Internal(error.to_string())
}

/// Checks one tuple against the schema and the transaction's household.
fn validate(
    schema: &CompiledSchema,
    household: HouseholdId,
    key: &TupleKey,
    pointer: &str,
) -> Result<(), FieldError> {
    let invalid = |detail: String| FieldError::new(pointer, detail);
    let Some(ty) = schema.get(&key.object.type_name) else {
        return Err(invalid(format!(
            "object type `{}` is not declared",
            key.object.type_name
        )));
    };
    if !ty.is_writable(&key.relation) {
        let what = if ty.permission(&key.relation).is_some() {
            "is a permission, not a relation"
        } else if ty.is_virtual(&key.relation) {
            "is a household role, read from memberships"
        } else {
            "is not declared"
        };
        return Err(invalid(format!("`{}#{}` {what}", ty.name(), key.relation)));
    }
    let subject = match &key.subject.relation {
        Some(relation) => SubjectType::userset(key.subject.type_name.clone(), relation.clone()),
        None => SubjectType::type_(key.subject.type_name.clone()),
    };
    let accepted = ty
        .relation(&key.relation)
        .is_some_and(|r| r.allowed.contains(&subject));
    if !accepted {
        return Err(invalid(format!(
            "`{}#{}` does not accept subjects of type `{subject}`",
            ty.name(),
            key.relation
        )));
    }
    let foreign =
        |object: &ObjectRef| object.type_name == HOUSEHOLD && object.id != household.uuid();
    if foreign(&key.object) || foreign(&key.subject.object()) {
        return Err(invalid("the tuple names another household".to_owned()));
    }
    Ok(())
}

/// What a write changed, for the caches and epochs.
#[derive(Debug, Default)]
pub struct Changed {
    /// `(object type, relation)` of every tuple inserted, updated or deleted.
    pub relations: BTreeSet<(String, String)>,
}

/// Validates every tuple first, then applies the removals and additions and audits
/// each real change. Any error leaves the transaction to be rolled back.
///
/// # Errors
///
/// [`AuthzError::Invalid`] for any tuple the schema or household refuses (nothing is
/// written); [`AuthzError::Internal`] when the database fails.
pub async fn write(
    tx: &mut HouseholdTx,
    schema: &CompiledSchema,
    actor: &Principal,
    add: &[TupleWrite],
    remove: &[TupleKey],
) -> Result<Changed, AuthzError> {
    let household = tx.household();
    if actor.household_id().is_some_and(|h| h != household) {
        return Err(AuthzError::Invalid(vec![FieldError::new(
            "",
            "the principal belongs to another household",
        )]));
    }
    let errors: Vec<FieldError> =
        add.iter()
            .enumerate()
            .filter_map(|(i, w)| validate(schema, household, &w.key, &format!("/add/{i}")).err())
            .chain(
                remove.iter().enumerate().filter_map(|(i, k)| {
                    validate(schema, household, k, &format!("/remove/{i}")).err()
                }),
            )
            .collect();
    if !errors.is_empty() {
        return Err(AuthzError::Invalid(errors));
    }

    lock_household(tx.conn(), household).await?;
    let actor = AuditActor::of(actor);
    let mut changed = Changed::default();
    for key in remove {
        let removed: Option<Option<OffsetDateTime>> = sqlx::query_scalar(
            "DELETE FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = $2 AND object_id = $3 \
                AND relation = $4 AND subject_type = $5 AND subject_id = $6 \
                AND subject_relation IS NOT DISTINCT FROM $7 \
             RETURNING expires_at",
        )
        .bind(household)
        .bind(&key.object.type_name)
        .bind(key.object.id)
        .bind(&key.relation)
        .bind(&key.subject.type_name)
        .bind(key.subject.id)
        .bind(key.subject.relation.as_deref())
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        if let Some(expires_at) = removed {
            let entry = AuditEntry {
                action: "tuple.removed",
                key,
                expires_at,
            };
            audit(tx.conn(), household, &actor, &entry).await?;
            changed.note(key);
        }
    }
    for write in add {
        let key = &write.key;
        let upserted: Option<bool> = sqlx::query_scalar(
            "INSERT INTO core.authz_tuples AS t (id, household_id, object_type, object_id, \
               relation, subject_type, subject_id, subject_relation, expires_at, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT ON CONSTRAINT authz_tuples_key DO UPDATE \
               SET expires_at = EXCLUDED.expires_at \
               WHERE t.expires_at IS DISTINCT FROM EXCLUDED.expires_at \
             RETURNING (xmax = 0)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(&key.object.type_name)
        .bind(key.object.id)
        .bind(&key.relation)
        .bind(&key.subject.type_name)
        .bind(key.subject.id)
        .bind(key.subject.relation.as_deref())
        .bind(write.expires_at)
        .bind(actor.actor_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        if let Some(inserted) = upserted {
            let entry = AuditEntry {
                action: if inserted {
                    "tuple.added"
                } else {
                    "tuple.updated"
                },
                key,
                expires_at: write.expires_at,
            };
            audit(tx.conn(), household, &actor, &entry).await?;
            changed.note(key);
        }
    }
    bump(tx.conn(), schema, household, &changed).await?;
    Ok(changed)
}

impl Changed {
    fn note(&mut self, key: &TupleKey) {
        self.relations
            .insert((key.object.type_name.clone(), key.relation.clone()));
    }
}

/// Moves the type revisions of every type whose listings read a changed object
/// type (D7), and the ACL epoch once when a changed relation is in some type's
/// visibility closure (D16).
pub(crate) async fn bump(
    conn: &mut PgConnection,
    schema: &CompiledSchema,
    household: HouseholdId,
    changed: &Changed,
) -> Result<(), AuthzError> {
    let object_types: BTreeSet<&str> = changed.relations.iter().map(|(t, _)| t.as_str()).collect();
    let dependents: BTreeSet<&str> = object_types
        .iter()
        .flat_map(|t| schema.dependents_of(t))
        .map(String::as_str)
        .collect();
    if !dependents.is_empty() {
        sqlx::query(
            "INSERT INTO core.authz_type_revisions (household_id, object_type, revision) \
             SELECT $1, t, nextval('core.authz_revision_seq') FROM unnest($2::text[]) AS t \
             ON CONFLICT (household_id, object_type) DO UPDATE SET revision = EXCLUDED.revision",
        )
        .bind(household)
        .bind(dependents.into_iter().collect::<Vec<_>>())
        .execute(&mut *conn)
        .await
        .map_err(internal)?;
    }
    let visible = changed
        .relations
        .iter()
        .any(|(t, r)| schema.affects_visibility(t, r));
    if visible {
        bump_epoch(conn, household).await?;
    }
    Ok(())
}

/// Locks the household's revision row (creating it if needed) until commit, before
/// any tuple changes, so tuple writes per household serialise without deadlocks (D6).
pub(crate) async fn lock_household(
    conn: &mut PgConnection,
    household: HouseholdId,
) -> Result<(), AuthzError> {
    sqlx::query(
        "INSERT INTO core.authz_revisions AS r (household_id, revision) \
         VALUES ($1, nextval('core.authz_revision_seq')) \
         ON CONFLICT (household_id) DO UPDATE SET revision = r.revision",
    )
    .bind(household)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

/// Increases the household's ACL epoch by one.
pub(crate) async fn bump_epoch(
    conn: &mut PgConnection,
    household: HouseholdId,
) -> Result<(), AuthzError> {
    sqlx::query(
        "INSERT INTO core.authz_revisions (household_id, revision, acl_epoch) \
         VALUES ($1, nextval('core.authz_revision_seq'), 1) \
         ON CONFLICT (household_id) DO UPDATE SET acl_epoch = core.authz_revisions.acl_epoch + 1",
    )
    .bind(household)
    .execute(conn)
    .await
    .map_err(internal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdTx, Principal};
    use time::{Duration, OffsetDateTime};
    use uuid::Uuid;

    use crate::test_support::{Fixture, test_schema, user};

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn account() -> SubjectRef {
        SubjectRef::new("core/account", Uuid::now_v7())
    }

    async fn count(tx: &mut HouseholdTx, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM core.{table}"
        )))
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    async fn audit_actions(tx: &mut HouseholdTx) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM core.authz_audit ORDER BY id")
            .fetch_all(tx.conn())
            .await
            .unwrap()
    }

    async fn epoch(tx: &mut HouseholdTx) -> i64 {
        sqlx::query_scalar("SELECT coalesce(max(acl_epoch), 0) FROM core.authz_revisions")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    fn actor(fx_household: stube_sdk::HouseholdId) -> Principal {
        user(fx_household, "member")
    }

    #[tokio::test]
    async fn write_to_permission_rejected_and_nothing_stored() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let f = folder();
        let add = [
            TupleWrite::permanent(TupleKey::new(f.clone(), "viewer", account())),
            TupleWrite::permanent(TupleKey::new(f, "view", account())),
        ];

        let error = super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap_err();

        let stube_sdk::AuthzError::Invalid(errors) = error else {
            panic!("{error:?}");
        };
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].pointer, "/add/1");
        assert!(
            errors[0].detail.contains("is a permission"),
            "{}",
            errors[0].detail
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert_eq!(count(&mut tx, "authz_audit").await, 0);
    }

    #[tokio::test]
    async fn disallowed_subject_type_rejected() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let cases = [
            TupleKey::new(folder(), "parent", account()),
            TupleKey::new(folder(), "owner", account().with_relation("member")),
            TupleKey::new(
                folder(),
                "viewer",
                SubjectRef::new("core/group", Uuid::now_v7()).with_relation("manager"),
            ),
            TupleKey::new(
                ObjectRef::new("files/missing", Uuid::now_v7()),
                "owner",
                account(),
            ),
            TupleKey::new(
                ObjectRef::new("core/household", h.uuid()),
                "admin",
                account(),
            ),
        ];

        for key in cases {
            let add = [TupleWrite::permanent(key.clone())];
            let result = super::write(&mut tx, &schema, &actor(h), &add, &[]).await;
            assert!(
                matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
                "{key}: {result:?}"
            );
        }
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn duplicate_add_stores_one_tuple_and_one_audit_entry() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "editor", account());
        let add = [TupleWrite::permanent(key.clone())];

        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();

        assert_eq!(count(&mut tx, "authz_tuples").await, 1);
        assert_eq!(audit_actions(&mut tx).await, ["tuple.added"]);
        // Removing an absent tuple succeeds without an entry.
        let absent = TupleKey::new(folder(), "editor", account());
        super::write(&mut tx, &schema, &actor(h), &[], &[absent])
            .await
            .unwrap();
        assert_eq!(audit_actions(&mut tx).await, ["tuple.added"]);
        super::write(&mut tx, &schema, &actor(h), &[], &[key])
            .await
            .unwrap();
        assert_eq!(
            audit_actions(&mut tx).await,
            ["tuple.added", "tuple.removed"]
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
    }

    #[tokio::test]
    async fn expiry_change_audited_as_updated() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "viewer", account());
        let later = OffsetDateTime::now_utc().replace_nanosecond(0).unwrap() + Duration::days(7);

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(key.clone())],
            &[],
        )
        .await
        .unwrap();
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::expiring(key.clone(), later)],
            &[],
        )
        .await
        .unwrap();

        let expires: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT expires_at FROM core.authz_tuples")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(expires, Some(later));
        assert_eq!(
            audit_actions(&mut tx).await,
            ["tuple.added", "tuple.updated"]
        );
        // Re-adding without an expiry makes it permanent again.
        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(key)],
            &[],
        )
        .await
        .unwrap();
        assert_eq!(
            audit_actions(&mut tx).await,
            ["tuple.added", "tuple.updated", "tuple.updated"]
        );
    }

    #[tokio::test]
    async fn rollback_leaves_no_tuple_and_no_audit() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "owner",
            account(),
        ))];
        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();
        drop(tx);

        let mut tx = fx.tx(h).await;
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);
        assert_eq!(count(&mut tx, "authz_audit").await, 0);
    }

    #[tokio::test]
    async fn foreign_household_tuple_rejected() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let schema = test_schema();
        let mut tx = fx.tx(a).await;
        let audience = SubjectRef::new("core/household", b.uuid()).with_relation("edit");
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "viewer",
            audience,
        ))];

        let result = super::write(&mut tx, &schema, &actor(a), &add, &[]).await;
        assert!(
            matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
            "{result:?}"
        );

        // A principal of household B cannot write in A's transaction.
        let own = SubjectRef::new("core/household", a.uuid()).with_relation("edit");
        let add = [TupleWrite::permanent(TupleKey::new(
            folder(),
            "viewer",
            own,
        ))];
        let result = super::write(&mut tx, &schema, &actor(b), &add, &[]).await;
        assert!(
            matches!(result, Err(stube_sdk::AuthzError::Invalid(_))),
            "{result:?}"
        );
        assert_eq!(count(&mut tx, "authz_tuples").await, 0);

        super::write(&mut tx, &schema, &actor(a), &add, &[])
            .await
            .unwrap();
        assert_eq!(count(&mut tx, "authz_tuples").await, 1);
    }

    #[tokio::test]
    async fn concurrent_writers_in_one_household_serialise() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let (x, y) = (
            TupleKey::new(folder(), "viewer", account()),
            TupleKey::new(folder(), "viewer", account()),
        );
        let mut first = fx.tx(h).await;
        super::write(
            &mut first,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(x.clone())],
            &[],
        )
        .await
        .unwrap();

        // The second writer waits for the first's revision lock before it touches
        // any tuple, so crossing writes cannot deadlock.
        let mut second = fx.tx(h).await;
        let pending = tokio::spawn({
            let (schema, y, x) = (test_schema(), y.clone(), x.clone());
            async move {
                let add = [TupleWrite::permanent(y), TupleWrite::permanent(x)];
                super::write(&mut second, &schema, &actor(h), &add, &[])
                    .await
                    .unwrap();
                second.commit().await.unwrap();
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(!pending.is_finished(), "the second writer did not wait");
        super::write(
            &mut first,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(y)],
            &[],
        )
        .await
        .unwrap();
        first.commit().await.unwrap();
        pending.await.unwrap();

        let mut tx = fx.tx(h).await;
        assert_eq!(count(&mut tx, "authz_tuples").await, 2);
    }

    #[tokio::test]
    async fn share_bumps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let key = TupleKey::new(folder(), "viewer", account());

        super::write(
            &mut tx,
            &schema,
            &actor(h),
            &[TupleWrite::permanent(key.clone())],
            &[],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        let after_share = epoch(&mut tx).await;
        assert_eq!(after_share, 1);
        super::write(&mut tx, &schema, &actor(h), &[], &[key])
            .await
            .unwrap();
        assert_eq!(epoch(&mut tx).await, 2);
        // A no-op write changes nothing.
        let absent = TupleKey::new(folder(), "viewer", account());
        super::write(&mut tx, &schema, &actor(h), &[], &[absent])
            .await
            .unwrap();
        assert_eq!(epoch(&mut tx).await, 2);
    }

    #[tokio::test]
    async fn non_visibility_write_keeps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let schema = test_schema();
        let mut tx = fx.tx(h).await;
        let note = ObjectRef::new("files/note", Uuid::now_v7());
        let add = [TupleWrite::permanent(TupleKey::new(
            note,
            "commenter",
            account(),
        ))];

        super::write(&mut tx, &schema, &actor(h), &add, &[])
            .await
            .unwrap();

        assert_eq!(epoch(&mut tx).await, 0);
        let revisions: Vec<String> =
            sqlx::query_scalar("SELECT object_type FROM core.authz_type_revisions")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(revisions, ["files/note"]);
    }
}
