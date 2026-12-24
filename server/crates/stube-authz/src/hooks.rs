//! Triggers on identity's `core.memberships` (design D4, migration
//! `0003_memberships_hooks`): every membership change moves the household's revision,
//! membership revision and ACL epoch, and deleting a membership purges the tuples
//! naming the account in that household.

#[cfg(test)]
#[expect(
    clippy::many_single_char_names,
    reason = "tests follow the spec's names: H, O, X, F, G"
)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdId, HouseholdTx, Principal};
    use uuid::Uuid;

    use crate::engine::Engine;
    use crate::test_support::{Fixture, test_schema, user};

    fn folder() -> ObjectRef {
        ObjectRef::new("files/folder", Uuid::now_v7())
    }

    fn account_of(p: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", p.account_id().unwrap().uuid())
    }

    async fn add(tx: &mut HouseholdTx, h: HouseholdId, keys: Vec<TupleKey>) {
        let writes: Vec<TupleWrite> = keys.into_iter().map(TupleWrite::permanent).collect();
        crate::write::write(tx, &test_schema(), &user(h, "admin"), &writes, &[])
            .await
            .unwrap();
    }

    /// Deletes the principal's membership in an instance transaction, as identity does.
    async fn remove_member(fx: &Fixture, h: HouseholdId, p: &Principal) {
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(h)
            .bind(p.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn tuples_naming(tx: &mut HouseholdTx, p: &Principal) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM core.authz_tuples WHERE subject_id = $1")
            .bind(p.account_id().unwrap().uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn removed_member_loses_direct_tuples() {
        let fx = Fixture::new().await;
        let (h, o) = (fx.household("H").await, fx.household("O").await);
        let x = fx.member(h, "member").await;
        let stays = fx.member(h, "member").await;
        let (f, g) = (folder(), ObjectRef::new("core/group", Uuid::now_v7()));
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "viewer", account_of(&x)),
                TupleKey::new(g.clone(), "member", account_of(&x)),
                TupleKey::new(f.clone(), "viewer", account_of(&stays)),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        // The same account in another household keeps its tuples there.
        let mut tx = fx.tx(o).await;
        add(
            &mut tx,
            o,
            vec![TupleKey::new(folder(), "viewer", account_of(&x))],
        )
        .await;
        tx.commit().await.unwrap();

        remove_member(&fx, h, &x).await;

        let mut tx = fx.tx(h).await;
        assert_eq!(tuples_naming(&mut tx, &x).await, 0);
        assert_eq!(tuples_naming(&mut tx, &stays).await, 1);
        let audited: Vec<(String, String, Option<Uuid>)> = sqlx::query_as(
            "SELECT action, actor_type, actor_id FROM core.authz_audit \
              WHERE subject_id = $1 AND action = 'tuple.removed'",
        )
        .bind(x.account_id().unwrap().uuid())
        .fetch_all(tx.conn())
        .await
        .unwrap();
        assert_eq!(audited.len(), 2, "each purged tuple is audited");
        assert!(
            audited
                .iter()
                .all(|(_, actor, id)| actor == "system" && id.is_none())
        );
        let mut tx = fx.tx(o).await;
        assert_eq!(tuples_naming(&mut tx, &x).await, 1);
    }

    async fn add_membership(fx: &Fixture, h: HouseholdId, p: &Principal) {
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(h)
        .bind(p.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn rejoined_member_regains_what_they_owned() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = fx.member(h, "member").await;
        let (owned, deleted, given_away) = (folder(), folder(), folder());
        let mut tx = fx.tx(h).await;
        let keys = [&owned, &deleted, &given_away]
            .map(|f| TupleKey::new(f.clone(), "owner", account_of(&x)));
        add(&mut tx, h, keys.to_vec()).await;
        tx.commit().await.unwrap();
        remove_member(&fx, h, &x).await;

        // While they are away one object is deleted and one ownership withdrawn.
        let mut tx = fx.tx(h).await;
        crate::write::remove_object(&mut tx, &test_schema(), &user(h, "admin"), &deleted)
            .await
            .unwrap();
        crate::write::write(&mut tx, &test_schema(), &user(h, "admin"), &[], &keys[2..])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        add_membership(&fx, h, &x).await;

        let engine = Engine::new(Arc::new(test_schema()));
        let mut tx = fx.tx(h).await;
        assert!(engine.check(&mut tx, &x, "edit", &owned).await.unwrap());
        assert!(!engine.check(&mut tx, &x, "view", &deleted).await.unwrap());
        assert!(
            !engine
                .check(&mut tx, &x, "view", &given_away)
                .await
                .unwrap()
        );
        assert_eq!(tuples_naming(&mut tx, &x).await, 1);
    }

    /// The membership triggers move whole rows between the two tables (`SELECT *`): a
    /// column added to one and not the other would fail every removal of a member.
    #[tokio::test]
    async fn held_tuples_have_the_columns_of_tuples() {
        let fx = Fixture::new().await;
        let mut tx = fx.db().instance_tx().await.unwrap();
        let mut columns = Vec::new();
        for table in ["authz_tuples", "authz_held_tuples"] {
            let of_table: Vec<(String, String, bool)> = sqlx::query_as(
                "SELECT attname::text, format_type(atttypid, atttypmod), attnotnull \
                   FROM pg_attribute \
                  WHERE attrelid = ('core.' || $1)::regclass AND attnum > 0 AND NOT attisdropped \
                  ORDER BY attnum",
            )
            .bind(table)
            .fetch_all(tx.conn())
            .await
            .unwrap();
            columns.push(of_table);
        }
        assert_ne!(columns[0], []);
        assert_eq!(columns[0], columns[1]);
    }

    #[tokio::test]
    async fn deleted_account_keeps_nothing_aside() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let (left, stays) = (fx.member(h, "member").await, fx.member(h, "member").await);
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(folder(), "owner", account_of(&left)),
                TupleKey::new(folder(), "owner", account_of(&stays)),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        remove_member(&fx, h, &left).await;

        // One account is deleted after it left, the other as a member.
        let mut tx = fx.db().instance_tx().await.unwrap();
        for account in [&left, &stays] {
            sqlx::query("DELETE FROM core.accounts WHERE id = $1")
                .bind(account.account_id().unwrap().uuid())
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        let held: i64 = sqlx::query_scalar("SELECT count(*) FROM core.authz_held_tuples")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(held, 0);
    }

    #[tokio::test]
    async fn rejoined_member_does_not_regain_shares() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = fx.member(h, "member").await;
        let (f, deleted) = (folder(), folder());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(f.clone(), "editor", account_of(&x)),
                TupleKey::new(deleted.clone(), "viewer", account_of(&x)),
            ],
        )
        .await;
        crate::write::remove_object(&mut tx, &test_schema(), &user(h, "admin"), &deleted)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let engine = Engine::new(Arc::new(test_schema()));
        let mut tx = fx.tx(h).await;
        assert!(engine.check(&mut tx, &x, "edit", &f).await.unwrap());
        let was_visible = engine
            .check_removed(&mut tx, &x, "view", std::slice::from_ref(&deleted))
            .await
            .unwrap();
        assert_eq!(was_visible, [true]);
        tx.commit().await.unwrap();

        remove_member(&fx, h, &x).await;
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(h)
        .bind(x.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = fx.tx(h).await;
        assert!(!engine.check(&mut tx, &x, "edit", &f).await.unwrap());
        assert!(!engine.check(&mut tx, &x, "view", &f).await.unwrap());
        // Retained tuples of removed objects go too: no destroyed IDs of old shares.
        let was_visible = engine
            .check_removed(&mut tx, &x, "view", std::slice::from_ref(&deleted))
            .await
            .unwrap();
        assert_eq!(was_visible, [false]);
        assert_eq!(tuples_naming(&mut tx, &x).await, 0);
    }

    /// The household's ACL epoch, revision and membership revision.
    async fn epoch(fx: &Fixture, h: HouseholdId) -> (u64, (i64, i64)) {
        let mut tx = fx.tx(h).await;
        let revisions: (i64, i64) = sqlx::query_as(
            "SELECT coalesce(max(revision), 0), coalesce(max(membership_revision), 0) \
               FROM core.authz_revisions",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let epoch = crate::write::acl_epoch(&mut tx, &test_schema())
            .await
            .unwrap();
        (epoch, revisions)
    }

    #[tokio::test]
    async fn deleted_account_is_purged_from_every_household() {
        let fx = Fixture::new().await;
        let (h, o) = (fx.household("H").await, fx.household("O").await);
        let x = fx.member(h, "member").await;
        let account = x.account_id().unwrap().uuid();
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'guest', now())",
        )
        .bind(o)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        for household in [h, o] {
            let mut tx = fx.tx(household).await;
            add(
                &mut tx,
                household,
                vec![TupleKey::new(folder(), "viewer", account_of(&x))],
            )
            .await;
            tx.commit().await.unwrap();
        }
        let before = (epoch(&fx, h).await.0, epoch(&fx, o).await.0);

        // Identity deletes the account; the memberships go by cascade.
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.accounts WHERE id = $1")
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        for household in [h, o] {
            let mut tx = fx.tx(household).await;
            assert_eq!(tuples_naming(&mut tx, &x).await, 0);
        }
        assert!(epoch(&fx, h).await.0 > before.0 && epoch(&fx, o).await.0 > before.1);
    }

    #[tokio::test]
    async fn membership_change_bumps_acl_epoch() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let before = epoch(&fx, h).await;

        let x = fx.member(h, "member").await;
        let joined = epoch(&fx, h).await;
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
            .bind(x.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let demoted = epoch(&fx, h).await;
        remove_member(&fx, h, &x).await;
        let removed = epoch(&fx, h).await;

        for (earlier, later) in [(before, joined), (joined, demoted), (demoted, removed)] {
            assert!(
                later.0 > earlier.0,
                "acl epoch rises: {earlier:?} -> {later:?}"
            );
            assert!(later.1.0 > earlier.1.0, "revision rises");
            assert!(later.1.1 > earlier.1.1, "membership revision rises");
        }
    }
}
