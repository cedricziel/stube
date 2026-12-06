//! The tuple store: `core.authz_tuples` and its revisions, read and written in the
//! caller's household transaction (design D4, D6).

#[cfg(test)]
mod tests {
    use sqlx::PgConnection;
    use stube_sdk::HouseholdId;
    use uuid::Uuid;

    use crate::test_support::Fixture;

    async fn insert_tuple(
        conn: &mut PgConnection,
        household: HouseholdId,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO core.authz_tuples \
               (id, household_id, object_type, object_id, relation, subject_type, subject_id) \
             VALUES ($1, $2, 'files/folder', $3, 'editor', 'core/account', $4)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .execute(conn)
        .await
        .map(|_| ())
    }

    async fn insert_audit(
        conn: &mut PgConnection,
        household: HouseholdId,
        actor_type: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO core.authz_audit \
               (id, household_id, actor_type, action, object_type, object_id) \
             VALUES ($1, $2, $3, 'tuple.added', 'files/folder', $4)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(actor_type)
        .bind(Uuid::now_v7())
        .execute(conn)
        .await
        .map(|_| ())
    }

    async fn count(conn: &mut PgConnection, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM core.{table}"
        )))
        .fetch_one(conn)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn tuples_invisible_without_household() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let mut tx = fx.tx(a).await;
        insert_tuple(tx.conn(), a).await.unwrap();
        insert_audit(tx.conn(), a, "account").await.unwrap();
        sqlx::query(
            "INSERT INTO core.authz_type_revisions (household_id, object_type, revision) \
             VALUES ($1, 'files/folder', 1)",
        )
        .bind(a)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("INSERT INTO core.authz_removed_tuples SELECT *, now() FROM core.authz_tuples")
            .execute(tx.conn())
            .await
            .unwrap();
        for table in [
            "authz_tuples",
            "authz_revisions",
            "authz_type_revisions",
            "authz_removed_tuples",
            "authz_audit",
        ] {
            assert_eq!(count(tx.conn(), table).await, 1, "{table}");
        }
        tx.commit().await.unwrap();

        // A connection bound to no household and not in instance scope.
        let mut conn = fx.db().pool().acquire().await.unwrap();
        for table in [
            "authz_tuples",
            "authz_revisions",
            "authz_type_revisions",
            "authz_removed_tuples",
            "authz_audit",
        ] {
            assert_eq!(count(&mut conn, table).await, 0, "{table}");
        }
        assert!(insert_tuple(&mut conn, a).await.is_err());
    }

    #[tokio::test]
    async fn tuple_in_other_household_has_no_effect() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let mut tx = fx.tx(a).await;
        insert_tuple(tx.conn(), a).await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(b).await;
        assert_eq!(count(tx.conn(), "authz_tuples").await, 0);
        assert_eq!(count(tx.conn(), "authz_revisions").await, 0);
        // Writing into another household is refused by the policy's check.
        assert!(insert_tuple(tx.conn(), a).await.is_err());
    }

    #[tokio::test]
    async fn tuple_write_moves_the_household_revision() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let revision = async |tx: &mut stube_sdk::HouseholdTx| -> Option<i64> {
            sqlx::query_scalar("SELECT revision FROM core.authz_revisions")
                .fetch_optional(tx.conn())
                .await
                .unwrap()
        };

        let mut tx = fx.tx(a).await;
        assert_eq!(revision(&mut tx).await, None);
        insert_tuple(tx.conn(), a).await.unwrap();
        let first = revision(&mut tx).await.unwrap();
        insert_tuple(tx.conn(), a).await.unwrap();
        let second = revision(&mut tx).await.unwrap();
        assert!(second > first, "{second} <= {first}");
        sqlx::query("DELETE FROM core.authz_tuples")
            .execute(tx.conn())
            .await
            .unwrap();
        assert!(revision(&mut tx).await.unwrap() > second);
    }

    #[tokio::test]
    async fn household_tx_cannot_delete_audit_rows() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let mut tx = fx.tx(a).await;
        insert_audit(tx.conn(), a, "account").await.unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(a).await;
        let deleted = sqlx::query("DELETE FROM core.authz_audit")
            .execute(tx.conn())
            .await;
        assert!(deleted.is_err(), "household transaction deleted audit rows");
        drop(tx);
        let mut tx = fx.tx(a).await;
        let truncated = sqlx::query("TRUNCATE core.authz_audit")
            .execute(tx.conn())
            .await;
        assert!(
            truncated.is_err(),
            "household transaction truncated the audit log"
        );
        drop(tx);

        let mut tx = fx.tx(a).await;
        assert_eq!(count(tx.conn(), "authz_audit").await, 1);
        drop(tx);
        // The prune and the household purge delete in instance scope.
        let mut tx = fx.db().instance_tx().await.unwrap();
        let deleted = sqlx::query("DELETE FROM core.authz_audit")
            .execute(tx.conn())
            .await
            .unwrap();
        assert_eq!(deleted.rows_affected(), 1);
    }

    #[tokio::test]
    async fn household_tx_cannot_truncate_tuples_or_revisions() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        for table in [
            "authz_tuples",
            "authz_removed_tuples",
            "authz_revisions",
            "authz_type_revisions",
        ] {
            let mut tx = fx.tx(a).await;
            let truncated = sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE core.{table}")))
                .execute(tx.conn())
                .await;
            assert!(
                truncated.is_err(),
                "household transaction truncated {table}"
            );
        }
    }

    #[tokio::test]
    async fn moving_a_tuple_moves_both_household_revisions() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let b = fx.household("B").await;
        let mut tx = fx.tx(b).await;
        insert_tuple(tx.conn(), b).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = fx.tx(a).await;
        insert_tuple(tx.conn(), a).await.unwrap();
        tx.commit().await.unwrap();
        let revisions = async || -> Vec<(Uuid, i64)> {
            let mut tx = fx.db().instance_tx().await.unwrap();
            sqlx::query_as("SELECT household_id, revision FROM core.authz_revisions ORDER BY 1")
                .fetch_all(tx.conn())
                .await
                .unwrap()
        };
        let before = revisions().await;

        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.authz_tuples SET household_id = $1 WHERE household_id = $2")
            .bind(b)
            .bind(a)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let after = revisions().await;
        assert_eq!(after.len(), 2);
        for ((h, old), (_, new)) in before.iter().zip(&after) {
            assert!(new > old, "{h}: {new} <= {old}");
        }
    }

    #[tokio::test]
    async fn audit_rows_cannot_be_updated() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;
        let mut tx = fx.tx(a).await;
        insert_audit(tx.conn(), a, "account").await.unwrap();
        let updated = sqlx::query("UPDATE core.authz_audit SET relation = 'owner'")
            .execute(tx.conn())
            .await;
        assert!(updated.is_err(), "household transaction updated audit rows");
        drop(tx);

        let mut tx = fx.tx(a).await;
        insert_audit(tx.conn(), a, "account").await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = fx.db().instance_tx().await.unwrap();
        // No update policy: the rows are not even visible to an UPDATE.
        let updated = sqlx::query("UPDATE core.authz_audit SET relation = 'owner'")
            .execute(tx.conn())
            .await;
        assert!(
            updated.is_err() || updated.unwrap().rows_affected() == 0,
            "instance scope updated audit rows"
        );
        tx.commit().await.unwrap();
        let mut tx = fx.tx(a).await;
        let changed: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.authz_audit WHERE relation IS NOT NULL")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(changed, 0);
    }

    #[tokio::test]
    async fn instance_insert_requires_system_actor() {
        let fx = Fixture::new().await;
        let a = fx.household("A").await;

        let mut tx = fx.db().instance_tx().await.unwrap();
        assert!(insert_audit(tx.conn(), a, "account").await.is_err());
        tx.rollback().await.unwrap();

        let mut tx = fx.db().instance_tx().await.unwrap();
        insert_audit(tx.conn(), a, "system").await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn rls_startup_check_passes_on_authz_tables() {
        let fx = Fixture::new().await;

        stube_db::invariants::check_schema(fx.db()).await.unwrap();
    }
}
