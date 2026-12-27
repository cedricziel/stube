//! What happens to albums when their owner leaves the household, comes back or deletes the
//! account (change `photos-family-albums`, decision 2).
//!
//! An album is left behind while its owner does not hold `delete` on it, unless they are a
//! guest of the household now: that owner is still there. It then shows what
//! it showed when they left, and of that only the photos in their home: who let them pass on
//! another one cannot be told any more, and that person must be able to take it back.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use stube_sdk::authz::{Authz, ObjectRef, SubjectRef};
use stube_sdk::changes::ChangeKind;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{AccountId, BoxFuture, Contributions, GlobalId, ModuleCtx, Problem};
use uuid::Uuid;

const SUBSCRIBER: &str = "photos.members";
const ACCOUNT_DELETED: &str = "dev.stube.core.account.deleted";

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(EventSubscriber::new(
        SUBSCRIBER,
        [
            "dev.stube.core.membership.created",
            "dev.stube.core.membership.updated",
            "dev.stube.core.membership.removed",
            ACCOUNT_DELETED,
        ],
        Arc::new(Members(context)),
    ));
}

/// Whether `album`'s owner can no longer manage it, which leaves it behind. A guest still
/// owns theirs.
pub(crate) async fn owner_gone(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
) -> Result<bool, Problem> {
    let account = AccountId::from_uuid(owner).map_err(|error| Problem::internal(&error))?;
    let object = [ObjectRef::new("photos/album", album)];
    let holds = authz.check_batch_as(tx, account, "delete", &object).await?;
    Ok(holds != [true] && !is_guest_owner(tx, authz, account, &object[0]).await?)
}

/// Whether `album` of `owner` is left behind, noting what it shows when it first is and
/// forgetting that once its owner holds it again. The caller holds the album's row lock.
pub(crate) async fn settle(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
) -> Result<bool, Problem> {
    if !owner_gone(tx, authz, album, owner).await? {
        sqlx::query("DELETE FROM m_photos.left_albums WHERE album_id = $1")
            .bind(album)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
        return Ok(false);
    }
    let first = sqlx::query(
        "INSERT INTO m_photos.left_albums (household_id, album_id) \
         VALUES (core.current_household(), $1) ON CONFLICT DO NOTHING",
    )
    .bind(album)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if first.rows_affected() == 1 {
        sqlx::query(
            "INSERT INTO m_photos.left_album_photos (household_id, album_id, asset_id) \
             SELECT household_id, album_id, asset_id FROM m_photos.album_grants \
              WHERE album_id = $1",
        )
        .bind(album)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    }
    Ok(true)
}

/// Whether `account` is a guest now whose tuple on `album` is still there.
async fn is_guest_owner(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    account: AccountId,
    album: &ObjectRef,
) -> Result<bool, Problem> {
    let household = [ObjectRef::new("core/household", tx.household().uuid())];
    let views = authz
        .check_batch_as(tx, account, "view", &household)
        .await?;
    let edits = authz
        .check_batch_as(tx, account, "edit", &household)
        .await?;
    if views != [true] || edits != [false] {
        return Ok(false);
    }
    let subject = SubjectRef::new("core/account", account.uuid());
    Ok(authz.has_subject(tx, album, &subject).await?)
}

/// What the left-behind `album` of `owner` shows: what it showed, as far as it is in their
/// home. The clip of a Live Photo that is no item of its own stays only while its pair holds
/// with a still that stays.
pub(crate) async fn kept(
    tx: &mut HouseholdTx,
    album: Uuid,
    owner: Uuid,
) -> Result<BTreeSet<Uuid>, Problem> {
    let ids: Vec<Uuid> = sqlx::query_scalar(concat!(
        "WITH home AS ( \
           SELECT a.* FROM m_photos.left_album_photos k \
             JOIN m_photos.assets a ON a.household_id = k.household_id AND a.id = k.asset_id \
             JOIN m_photos.home_spaces h \
               ON h.household_id = a.household_id AND h.space_id = a.space_id \
            WHERE k.album_id = $1 AND h.account_id = $2), \
         items AS (SELECT asset_id FROM m_photos.album_items WHERE album_id = $1) \
         SELECT c.id FROM home c \
          WHERE c.id IN (SELECT asset_id FROM items) \
             OR EXISTS (SELECT 1 FROM home s \
                  WHERE s.id = c.motion_of AND s.id IN (SELECT asset_id FROM items) \
                    AND c.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("c", "s"),
        ")"
    ))
    .bind(album)
    .bind(owner)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(ids.into_iter().collect())
}

/// Records that `space` is the home of `account`, which a Files event said.
pub(crate) async fn remember_home(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    account: Uuid,
    space: Uuid,
) -> Result<(), Problem> {
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_photos.home_spaces WHERE space_id = $1)",
    )
    .bind(space)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if known {
        return Ok(());
    }
    let owns_albums: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_photos.albums WHERE owner_account = $1)",
    )
    .bind(account)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    // A replay must not bring back the id of someone whose account is gone.
    if !owns_albums {
        let id = AccountId::from_uuid(account).map_err(|error| Problem::internal(&error))?;
        let household = [ObjectRef::new("core/household", tx.household().uuid())];
        let member = ctx
            .authz()?
            .check_batch_as(tx, id, "view", &household)
            .await?;
        if member != [true] {
            return Ok(());
        }
    }
    sqlx::query(
        "INSERT INTO m_photos.home_spaces (household_id, space_id, account_id) \
         VALUES (core.current_household(), $1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(space)
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    // A left-behind album may have been waiting to know which photos are its owner's.
    if owns_albums {
        crate::curation::enqueue_check(ctx, tx)
            .await
            .map_err(|error| Problem::internal(&crate::curation::JobFailed(error)))?;
    }
    Ok(())
}

async fn albums_of(tx: &mut HouseholdTx, account: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM m_photos.albums WHERE owner_account = $1 ORDER BY id")
        .bind(account)
        .fetch_all(tx.conn())
        .await
}

/// The albums `account` put photos into that are someone else's.
async fn albums_added_to(tx: &mut HouseholdTx, account: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT i.album_id FROM m_photos.album_items i JOIN m_photos.albums a \
           ON a.household_id = i.household_id AND a.id = i.album_id \
          WHERE i.added_by = $1 AND a.owner_account <> $1 ORDER BY i.album_id",
    )
    .bind(account)
    .fetch_all(tx.conn())
    .await
}

/// Brings `account`'s albums, and those they added to, up to date at once, not after the
/// next check's delay.
async fn recheck(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    account: Uuid,
) -> Result<(), Problem> {
    let mut albums = albums_of(tx, account)
        .await
        .map_err(|error| Problem::internal(&error))?;
    albums.extend(
        albums_added_to(tx, account)
            .await
            .map_err(|error| Problem::internal(&error))?,
    );
    albums.sort_unstable();
    let mut left = crate::curation::BUDGET;
    for album in &albums {
        left -= crate::curation::check_album(ctx, tx, scope, *album, left).await?;
    }
    if !albums.is_empty() {
        // Also continues what did not fit into this delivery.
        crate::curation::enqueue_check(ctx, tx)
            .await
            .map_err(|error| Problem::internal(&crate::curation::JobFailed(error)))?;
    }
    Ok(())
}

/// Deletes the albums of a deleted `account` and what it added elsewhere, and forgets its
/// home.
async fn forget(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    account: Uuid,
) -> Result<(), Problem> {
    // Before any album write: a pairing job takes this lock and then album rows.
    crate::sidecar::lock_pairing(tx)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let albums = albums_of(tx, account)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let mut changed = Vec::new();
    for album in albums {
        let object = ObjectRef::new("photos/album", album);
        ctx.authz()?
            .remove_object_scoped(tx, scope, &object)
            .await?;
        changed.push((
            crate::album_delete::delete_row(ctx, tx, album).await?,
            ChangeKind::Destroyed,
        ));
    }
    // What they added to other people's albums goes too, and those albums are judged again.
    let added_to = albums_added_to(tx, account)
        .await
        .map_err(|error| Problem::internal(&error))?;
    sqlx::query("DELETE FROM m_photos.album_items WHERE added_by = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    // A chosen cover that went with them is not kept for another copy of it to revive.
    sqlx::query(
        "UPDATE m_photos.albums al SET cover_asset_id = NULL \
          WHERE al.id = ANY($1) AND al.cover_asset_id IS NOT NULL AND NOT EXISTS ( \
                SELECT 1 FROM m_photos.album_items i \
                 WHERE i.household_id = al.household_id AND i.album_id = al.id \
                   AND i.asset_id = al.cover_asset_id)",
    )
    .bind(&added_to)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut left = crate::curation::BUDGET;
    for album in added_to {
        left -= crate::curation::check_album(ctx, tx, scope, album, left).await?;
        changed.push((crate::albums::global_id(album)?, ChangeKind::Updated));
    }
    if left == 0 {
        crate::curation::enqueue_check(ctx, tx)
            .await
            .map_err(|error| Problem::internal(&crate::curation::JobFailed(error)))?;
    }
    sqlx::query("DELETE FROM m_photos.phone_backups WHERE account_id = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    sqlx::query("DELETE FROM m_photos.album_visits WHERE account_id = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    sqlx::query("DELETE FROM m_photos.home_spaces WHERE account_id = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    if !changed.is_empty() {
        // Last: the collection's counter stays locked until commit.
        ctx.changes()
            .map_err(|error| Problem::internal(&error))?
            .record(tx, crate::albums::COLLECTION, &changed)
            .await?;
    }
    Ok(())
}

#[derive(Debug)]
struct Members(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Members {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            // A deletion is followed even with Photos off: it comes once, and no later
            // check could tell a deleted account from one that left.
            let deleted = event.type_ == ACCOUNT_DELETED;
            if !deleted
                && !ctx
                    .household_modules()
                    .is_enabled(event.household, crate::MODULE_ID)
                    .await
                    .map_err(|_| code("module-state"))?
            {
                return Ok(());
            }
            let account = event
                .data
                .get("account")
                .and_then(serde_json::Value::as_str)
                .and_then(|id| id.parse::<GlobalId>().ok())
                .ok_or_else(|| code("account-missing"))?
                .uuid();
            let scope = delivery
                .household_scope()
                .cloned()
                .ok_or_else(|| code("wrong-scope"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            let done = if deleted {
                forget(ctx, tx, &scope, account).await
            } else {
                recheck(ctx, tx, &scope, account).await
            };
            done.map_err(|problem| {
                tracing::warn!(?problem, "Photos could not follow a membership change");
                code("photos-members")
            })
        })
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_sdk::PageRequest;
    use stube_sdk::authz::{SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::{EventId, Events};
    use stube_sdk::jobs::{JobCtx, JobHandler, JobId, Jobs};
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{Capability, HouseholdId, Manifest, Principal};

    use super::*;
    use crate::albums::tests::ChangesRecorder;
    use crate::extract::tests::JobControl;
    use crate::http::tests::{account, asset};
    use crate::ingest::tests::{EventRecorder, JobsRecorder, TestModules};
    use crate::test_support::{
        begin, begin_event, engine, household, member, migrated, wait_for_lock_waiter,
    };

    /// Alice's album, shared with Bob. Carol owns files of her own; Boss owns the household.
    struct World {
        db: stube_db::testing::TestDb,
        home: HouseholdId,
        alice: Principal,
        bob: Principal,
        carol: Principal,
        boss: Principal,
        /// Alice's home space.
        space: Uuid,
        album: Uuid,
        context: Arc<OnceLock<ModuleCtx>>,
        jobs: Arc<JobsRecorder>,
    }

    fn album_object(id: Uuid) -> ObjectRef {
        ObjectRef::new("photos/album", id)
    }

    impl World {
        async fn new() -> Self {
            Self::with_photos(true).await
        }

        /// The world of a household that has Photos switched on or off.
        async fn with_photos(on: bool) -> Self {
            let db = migrated().await;
            let home = household(db.db(), "A").await;
            let boss = member(db.db(), home, "owner").await;
            let alice = member(db.db(), home, "member").await;
            let bob = member(db.db(), home, "member").await;
            let carol = member(db.db(), home, "member").await;
            let jobs = Arc::new(JobsRecorder::default());
            let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
                Capability::Db,
                Capability::Events,
                Capability::Jobs,
                Capability::Authz,
                Capability::Search,
            ]);
            let authz: Arc<dyn Authz> =
                Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine()), "photos"));
            let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
            let events: Arc<dyn Events> = Arc::new(EventRecorder::default());
            let jobs_service: Arc<dyn Jobs> = jobs.clone();
            let ctx = ModuleCtxBuilder::new(&manifest, json!({}), metrics)
                .tx_source(Arc::new(
                    stube_db::ModuleTxSource::new(db.db().clone(), "photos").unwrap(),
                ))
                .service(Capability::Events, events)
                .service(Capability::Jobs, jobs_service)
                .service(Capability::Authz, authz)
                .search(Arc::new(crate::search::tests::Queue::default()))
                .changes(Arc::new(ChangesRecorder::default()))
                .sealer(Arc::new(stube_testkit::fakes::NoSealer))
                .household_modules(Arc::new(TestModules(on)))
                .cursors(Arc::new(stube_testkit::fakes::NoCursors))
                .build()
                .unwrap();
            let context = Arc::new(OnceLock::new());
            context.set(ctx).unwrap();

            let world = Self {
                db,
                home,
                alice,
                bob,
                carol,
                boss,
                space: Uuid::now_v7(),
                album: Uuid::now_v7(),
                context,
                jobs,
            };
            world.new_album(world.album, true).await;
            world
        }

        /// An album of Alice's, shared with Bob when `shared`.
        async fn new_album(&self, album: Uuid, shared: bool) {
            let mut tx = self.begin().await;
            sqlx::query(
                "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
                 VALUES (core.current_household(), $1, $2, 'Trip')",
            )
            .bind(album)
            .bind(uuid(&self.alice))
            .execute(tx.conn())
            .await
            .unwrap();
            let owner = TupleKey::new(album_object(album), "owner", account(&self.alice));
            let viewer = TupleKey::new(album_object(album), "viewer", account(&self.bob));
            let mut tuples = vec![TupleWrite::permanent(owner)];
            if shared {
                tuples.push(TupleWrite::permanent(viewer));
            }
            engine()
                .write(&mut tx, &self.alice, &tuples, &[])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn begin(&self) -> HouseholdTx {
            begin(self.db.db(), self.home).await
        }

        /// A photo of `owner`'s file in `space`, in the album, which Alice may pass on.
        async fn photo(&self, owner: &Principal, space: Uuid) -> Uuid {
            let mut tx = self.begin().await;
            let id = self.photo_in(&mut tx, owner, space).await;
            tx.commit().await.unwrap();
            id
        }

        async fn photo_in(&self, tx: &mut HouseholdTx, owner: &Principal, space: Uuid) -> Uuid {
            let file = Uuid::now_v7();
            let id = asset(tx, owner, file, "2026-07-12 10:00:00").await;
            sqlx::query("UPDATE m_photos.assets SET space_id = $2 WHERE id = $1")
                .bind(id)
                .bind(space)
                .execute(tx.conn())
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $2, $3)",
            )
            .bind(self.album)
            .bind(id)
            .bind(uuid(&self.alice))
            .execute(tx.conn())
            .await
            .unwrap();
            self.let_alice_edit(tx, owner, file).await;
            id
        }

        async fn let_alice_edit(&self, tx: &mut HouseholdTx, owner: &Principal, file: Uuid) {
            let file = ObjectRef::new("files/file", file);
            let editor = TupleKey::new(file, "editor", account(&self.alice));
            engine()
                .write(tx, owner, &[TupleWrite::permanent(editor)], &[])
                .await
                .unwrap();
        }

        /// Gives `who` back the edit right on their own file of `asset`, which leaving purged.
        async fn restore(&self, who: &Principal, asset: Uuid) {
            let mut tx = self.begin().await;
            let file = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            let editor = TupleKey::new(ObjectRef::new("files/file", file), "editor", account(who));
            engine()
                .write(&mut tx, who, &[TupleWrite::permanent(editor)], &[])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Gives Alice back the edit right on the file of `asset`, which leaving purged.
        async fn regrant(&self, owner: &Principal, asset: Uuid) {
            let mut tx = self.begin().await;
            let file = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            self.let_alice_edit(&mut tx, owner, file).await;
            tx.commit().await.unwrap();
        }

        /// Alice's own photo, in her home.
        async fn own_photo(&self) -> Uuid {
            self.photo(&self.alice, self.space).await
        }

        async fn home_is_known(&self) {
            let mut tx = self.begin().await;
            let ctx = self.context.get().unwrap();
            remember_home(ctx, &mut tx, uuid(&self.alice), self.space)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn check(&self) {
            let job = JobCtx::new(
                JobId::new(),
                "photos.curation-check",
                Some(self.home),
                1,
                Arc::new(JobControl),
            );
            let outcome = crate::curation::check_job(self.context.clone())
                .run(job, "{}".to_owned())
                .await;
            assert_eq!(outcome, stube_sdk::jobs::JobOutcome::Done);
        }

        async fn statement(&self, statement: &'static str, id: Uuid) {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            sqlx::query(statement)
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn role(&self, who: &Principal, role: &'static str) {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            sqlx::query("UPDATE core.memberships SET role = $1 WHERE account_id = $2")
                .bind(role)
                .bind(uuid(who))
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn remove(&self, who: &Principal) {
            self.statement(
                "DELETE FROM core.memberships WHERE account_id = $1",
                uuid(who),
            )
            .await;
        }

        async fn rejoin(&self, who: &Principal) {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
                 VALUES ($1, $2, 'member', now())",
            )
            .bind(self.home)
            .bind(uuid(who))
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn deliver(&self, type_: &str, who: &Principal) {
            let id = uuid(who);
            let subject = GlobalId::from_parts("core", "account", id).unwrap();
            let event = EventEnvelope::new(
                EventId::new(),
                self.home,
                "core",
                type_,
                subject.clone(),
                json!({ "account": subject }),
                OffsetDateTime::now_utc(),
            );
            let (tx, scope) = begin_event(self.db.db(), self.home, type_).await;
            let mut delivery = DeliveryTx::household(tx, scope);
            Members(self.context.clone())
                .handle(&mut delivery, &event)
                .await
                .unwrap();
            delivery.into_household().unwrap().commit().await.unwrap();
        }

        async fn leaves(&self) {
            self.remove(&self.alice).await;
            self.deliver("dev.stube.core.membership.removed", &self.alice)
                .await;
        }

        async fn can(&self, who: &Principal, permission: &str, object: ObjectRef) -> bool {
            let mut tx = self.begin().await;
            let account = AccountId::from_uuid(uuid(who)).unwrap();
            let answer = engine()
                .check_batch_as(&mut tx, account, permission, &[object])
                .await
                .unwrap();
            tx.commit().await.unwrap();
            answer == [true]
        }

        /// Whether Bob can view each of `ids`.
        async fn bob_sees<const N: usize>(&self, ids: [Uuid; N]) -> [bool; N] {
            let mut seen = [false; N];
            for (seen, id) in seen.iter_mut().zip(ids) {
                let object = ObjectRef::new("photos/asset", id);
                *seen = self.can(&self.bob, "view", object).await;
            }
            seen
        }

        async fn count(&self, statement: &'static str) -> i64 {
            let mut tx = self.begin().await;
            let count = sqlx::query_scalar(statement)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }
    }

    fn uuid(who: &Principal) -> Uuid {
        who.account_id().unwrap().uuid()
    }

    #[tokio::test]
    async fn left_behind_album_keeps_its_audience_and_has_no_owner() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let private = Uuid::now_v7();
        world.new_album(private, false).await;
        world.check().await;

        world.leaves().await;
        world.check().await;

        assert_eq!(world.bob_sees([mine]).await, [true]);
        let album = || album_object(world.album);
        assert!(world.can(&world.bob, "view", album()).await);
        for permission in ["edit", "delete", "share"] {
            for who in [&world.bob, &world.boss] {
                assert!(!world.can(who, permission, album()).await, "{permission}");
            }
        }
        // Nobody outside the audience gains sight, the household owner included.
        assert!(!world.can(&world.boss, "view", album()).await);
        let photo = ObjectRef::new("photos/asset", mine);
        assert!(!world.can(&world.boss, "view", photo).await);
        for who in [&world.bob, &world.boss] {
            assert!(!world.can(who, "view", album_object(private)).await);
        }
    }

    #[tokio::test]
    async fn an_owner_made_a_guest_loses_the_album_and_nobody_else_does() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        world.check().await;
        let album = || album_object(world.album);

        world.role(&world.alice, "guest").await;
        world
            .deliver("dev.stube.core.membership.updated", &world.alice)
            .await;
        world.check().await;

        for permission in ["view", "edit", "delete", "share"] {
            assert!(
                !world.can(&world.alice, permission, album()).await,
                "{permission}"
            );
        }
        assert!(world.can(&world.bob, "view", album()).await);
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, true]);
        // Still a member of the household, so the album is not left behind.
        let marked = world
            .count("SELECT count(*) FROM m_photos.left_albums")
            .await;
        assert_eq!(marked, 0);

        world.role(&world.alice, "member").await;
        world
            .deliver("dev.stube.core.membership.updated", &world.alice)
            .await;
        for permission in ["view", "edit", "delete", "share"] {
            assert!(
                world.can(&world.alice, permission, album()).await,
                "{permission}"
            );
        }
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, true]);
    }

    #[tokio::test]
    async fn third_party_photo_is_withdrawn() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        world.check().await;
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, true]);

        // At once, with no check in between.
        world.leaves().await;

        assert_eq!(world.bob_sees([mine, theirs]).await, [true, false]);
        world.check().await;
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, false]);
    }

    #[tokio::test]
    async fn a_check_that_runs_first_withdraws_the_same_photos() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        world.check().await;

        world.remove(&world.alice).await;
        world.check().await;

        assert_eq!(world.bob_sees([mine, theirs]).await, [true, false]);
    }

    #[tokio::test]
    async fn nothing_is_added_to_a_left_behind_album() {
        let world = World::new().await;
        world.home_is_known().await;
        world.leaves().await;

        let late = world.own_photo().await;
        world.check().await;

        assert_eq!(world.bob_sees([late]).await, [false]);
    }

    #[tokio::test]
    async fn own_photos_return_once_the_home_is_known() {
        let world = World::new().await;
        let mine = world.own_photo().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        world.check().await;
        world.leaves().await;
        assert_eq!(world.bob_sees([mine, theirs]).await, [false, false]);
        world.jobs.0.lock().unwrap().clear();

        world.home_is_known().await;

        assert_eq!(world.jobs.0.lock().unwrap().len(), 1);
        world.check().await;
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, false]);
    }

    #[tokio::test]
    async fn rejoined_owner_gets_the_album_back() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        world.check().await;
        world.leaves().await;

        world.rejoin(&world.alice).await;
        // Core brings the rights on a home back with its owner.
        world.regrant(&world.alice, mine).await;
        world
            .deliver("dev.stube.core.membership.created", &world.alice)
            .await;

        let album = album_object(world.album);
        assert!(world.can(&world.alice, "delete", album).await);
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, false]);
        world.regrant(&world.carol, theirs).await;
        world.check().await;
        assert_eq!(world.bob_sees([mine, theirs]).await, [true, true]);
        let marked = world
            .count("SELECT count(*) FROM m_photos.left_albums")
            .await;
        assert_eq!(marked, 0);
    }

    impl World {
        async fn let_carol_add(&self) {
            let mut tx = self.begin().await;
            let may_add = TupleKey::new(
                album_object(self.album),
                "contributor",
                account(&self.carol),
            );
            engine()
                .write(&mut tx, &self.alice, &[TupleWrite::permanent(may_add)], &[])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Lets Carol add to the album, and puts one of her photos in it.
        async fn carol_adds(&self) -> Uuid {
            self.let_carol_add().await;
            let mut tx = self.begin().await;
            let file = Uuid::now_v7();
            let id = asset(&mut tx, &self.carol, file, "2026-07-12 10:00:00").await;
            let editor = TupleKey::new(
                ObjectRef::new("files/file", file),
                "editor",
                account(&self.carol),
            );
            engine()
                .write(&mut tx, &self.carol, &[TupleWrite::permanent(editor)], &[])
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $2, $3)",
            )
            .bind(self.album)
            .bind(id)
            .bind(uuid(&self.carol))
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }
    }

    #[tokio::test]
    async fn leaver_photos_are_hidden_and_return() {
        let world = World::new().await;
        let carols = world.carol_adds().await;
        world.check().await;

        world.remove(&world.carol).await;
        world
            .deliver("dev.stube.core.membership.removed", &world.carol)
            .await;
        assert_eq!(world.bob_sees([carols]).await, [false]);

        // Leaving ends her share; what she added returns when she is shared with again.
        world.rejoin(&world.carol).await;
        world.restore(&world.carol, carols).await;
        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [false]);
        world.let_carol_add().await;
        world.check().await;
        assert_eq!(world.bob_sees([carols]).await, [true]);
    }

    #[tokio::test]
    async fn deleted_contributor_leaves_no_row() {
        let world = World::new().await;
        let mine = world.own_photo().await;
        let carols = world.carol_adds().await;
        world.check().await;
        world
            .statement(
                "INSERT INTO m_photos.phone_backups (household_id, account_id, device_id, \
             observed_ms, completed, done, failed, queued, skipped, unread_shared) \
             SELECT household_id, $1, $1, 1, false, 1, 2, 3, 4, 5 FROM m_photos.albums LIMIT 1",
                uuid(&world.carol),
            )
            .await;
        world
            .statement(
                "INSERT INTO m_photos.album_visits (household_id, account_id, album_id, looked_at) \
                 SELECT household_id, $1, id, now() FROM m_photos.albums",
                uuid(&world.carol),
            )
            .await;

        world
            .statement(
                "DELETE FROM core.accounts WHERE id = $1",
                uuid(&world.carol),
            )
            .await;
        world
            .deliver("dev.stube.core.account.deleted", &world.carol)
            .await;

        assert_eq!(
            world
                .count("SELECT count(*) FROM m_photos.phone_backups")
                .await,
            0
        );
        assert_eq!(
            world
                .count("SELECT count(*) FROM m_photos.album_visits")
                .await,
            0
        );
        assert_eq!(world.bob_sees([mine, carols]).await, [true, false]);
        assert_eq!(
            world
                .count("SELECT count(*) FROM m_photos.album_items")
                .await,
            1
        );
    }

    #[tokio::test]
    async fn a_deleted_account_clears_a_cover_it_had_added() {
        let world = World::new().await;
        world.own_photo().await;
        let carols = world.carol_adds().await;
        world.check().await;
        let mut tx = world.begin().await;
        sqlx::query("UPDATE m_photos.albums SET cover_asset_id = $1")
            .bind(carols)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let chosen = "SELECT count(*) FROM m_photos.albums WHERE cover_asset_id IS NOT NULL";
        assert_eq!(world.count(chosen).await, 1);

        world
            .statement(
                "DELETE FROM core.accounts WHERE id = $1",
                uuid(&world.carol),
            )
            .await;
        world
            .deliver("dev.stube.core.account.deleted", &world.carol)
            .await;

        assert_eq!(world.count(chosen).await, 0);
    }

    #[tokio::test]
    async fn left_behind_album_keeps_contributed_photos() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let carols = world.carol_adds().await;
        world.check().await;

        world.leaves().await;
        world.check().await;

        assert_eq!(world.bob_sees([mine, carols]).await, [true, true]);
    }

    #[tokio::test]
    async fn deleted_account_takes_its_albums() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        world.check().await;
        world.leaves().await;

        world
            .statement(
                "DELETE FROM core.accounts WHERE id = $1",
                uuid(&world.alice),
            )
            .await;
        world
            .deliver("dev.stube.core.account.deleted", &world.alice)
            .await;
        // A replay of the Files snapshot brings nothing back.
        world.home_is_known().await;

        assert_eq!(world.bob_sees([mine, theirs]).await, [false, false]);
        for statement in [
            "SELECT count(*) FROM m_photos.albums",
            "SELECT count(*) FROM m_photos.home_spaces",
            "SELECT count(*) FROM core.authz_tuples WHERE relation = 'in_album'",
        ] {
            assert_eq!(world.count(statement).await, 0, "{statement}");
        }
        assert_eq!(world.count("SELECT count(*) FROM m_photos.assets").await, 2);
    }

    /// A check that judged before the departure writes its grant for the owner's new photo
    /// while the departure is being handled.
    #[tokio::test]
    async fn a_photo_added_while_the_owner_leaves_is_withdrawn() {
        let world = World::new().await;
        world.home_is_known().await;
        let theirs = world.photo(&world.carol, Uuid::now_v7()).await;
        let mut checking = world.begin().await;
        sqlx::query("SELECT 1 FROM m_photos.albums WHERE id = $1 FOR UPDATE")
            .bind(world.album)
            .execute(checking.conn())
            .await
            .unwrap();
        world.remove(&world.alice).await;

        let handled = world.deliver("dev.stube.core.membership.removed", &world.alice);
        let committed = async {
            wait_for_lock_waiter(world.db.db(), "FOR UPDATE").await;
            crate::albums::tests::share_album(
                &mut checking,
                &world.alice,
                world.album,
                &world.bob,
                &[theirs],
            )
            .await;
            checking.commit().await.unwrap();
        };
        tokio::join!(handled, committed);

        assert_eq!(world.bob_sees([theirs]).await, [false]);
        world.check().await;
        assert_eq!(world.bob_sees([theirs]).await, [false]);
    }

    /// A pairing job takes its lock and then album rows, so a deletion must hold none of
    /// them while it waits for that lock.
    #[tokio::test]
    async fn a_deleted_account_waits_for_pairing_before_any_album_write() {
        let world = World::new().await;
        // Alice also added to an album of Bob's, which the deletion judges again.
        let bobs = Uuid::now_v7();
        let photo = world.own_photo().await;
        let mut tx = world.begin().await;
        sqlx::query(
            "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
             VALUES (core.current_household(), $1, $2, 'Bob''s')",
        )
        .bind(bobs)
        .bind(uuid(&world.bob))
        .execute(tx.conn())
        .await
        .unwrap();
        crate::albums::tests::item(&mut tx, bobs, photo, &world.alice).await;
        tx.commit().await.unwrap();
        world.leaves().await;
        world
            .statement(
                "DELETE FROM core.accounts WHERE id = $1",
                uuid(&world.alice),
            )
            .await;
        let mut pairing = world.begin().await;
        crate::sidecar::lock_pairing(&mut pairing).await.unwrap();

        let handled = world.deliver("dev.stube.core.account.deleted", &world.alice);
        let paired = async {
            wait_for_lock_waiter(world.db.db(), "pg_advisory_xact_lock").await;
            sqlx::query("SELECT 1 FROM m_photos.albums WHERE id = $1 FOR UPDATE NOWAIT")
                .bind(world.album)
                .execute(pairing.conn())
                .await
                .expect("the deletion holds no album row yet");
            pairing.commit().await.unwrap();
        };
        tokio::join!(handled, paired);
    }

    async fn list_as(world: &World, who: &Principal) -> Result<Vec<serde_json::Value>, Problem> {
        let mut tx = world.begin().await;
        let ctx = world.context.get().unwrap();
        let page = crate::left_behind::list(ctx, &mut tx, who, &PageRequest::default()).await?;
        tx.commit().await.unwrap();
        Ok(page
            .items
            .iter()
            .map(|item| serde_json::to_value(item).unwrap())
            .collect())
    }

    async fn delete_as(world: &World, who: &Principal, album: Uuid) -> Result<(), u16> {
        let mut tx = world.begin().await;
        let ctx = world.context.get().unwrap();
        crate::left_behind::delete(ctx, &mut tx, who, album)
            .await
            .map_err(|problem| problem.status().as_u16())?;
        tx.commit().await.unwrap();
        Ok(())
    }

    #[tokio::test]
    async fn household_owner_lists_and_deletes_without_photos() {
        let world = World::new().await;
        world.home_is_known().await;
        let mine = world.own_photo().await;
        world.new_album(Uuid::now_v7(), false).await;
        world.check().await;
        let before = list_as(&world, &world.boss).await.unwrap();
        assert_eq!(before, Vec::<serde_json::Value>::new());
        world.leaves().await;

        let listed = list_as(&world, &world.boss).await.unwrap();

        let album = world.album;
        assert_eq!(
            listed,
            [json!({
                "id": format!("stube:photos:album:{album}"),
                "title": "Trip",
                "left_by": format!("stube:core:account:{}", uuid(&world.alice)),
                "everyone_in_household": false,
                "people": 1,
            })]
        );
        delete_as(&world, &world.boss, album).await.unwrap();
        assert_eq!(world.bob_sees([mine]).await, [false]);
        assert!(!world.can(&world.bob, "view", album_object(album)).await);
        assert_eq!(world.count("SELECT count(*) FROM m_photos.assets").await, 1);
    }

    #[tokio::test]
    async fn everyone_in_the_household_is_said_not_counted() {
        let world = World::new().await;
        let mut tx = world.begin().await;
        let everyone = SubjectRef::new("core/household", world.home.uuid()).with_relation("edit");
        let viewer = TupleKey::new(album_object(world.album), "viewer", everyone);
        engine()
            .write(&mut tx, &world.alice, &[TupleWrite::permanent(viewer)], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.leaves().await;

        let listed = list_as(&world, &world.boss).await.unwrap();

        assert_eq!(listed[0]["everyone_in_household"], true);
        assert_eq!(listed[0]["people"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn member_cannot_list_left_behind_albums() {
        let world = World::new().await;
        let private = Uuid::now_v7();
        world.new_album(private, false).await;
        // An album with an owner is not left behind, whoever asks.
        assert_eq!(delete_as(&world, &world.boss, world.album).await, Err(404));
        world.leaves().await;

        for who in [&world.bob, &world.carol] {
            let refused = list_as(&world, who).await.unwrap_err();
            assert_eq!(refused.status().as_u16(), 403);
        }
        assert_eq!(delete_as(&world, &world.bob, world.album).await, Err(403));
        assert_eq!(delete_as(&world, &world.carol, world.album).await, Err(404));
        // An album nobody sees stays nobody's, the household owner included.
        assert_eq!(delete_as(&world, &world.boss, private).await, Err(404));
    }

    /// Its lane hands a core event to a switched-off module too, and moves past it, so this
    /// is the only chance to follow a deletion.
    #[tokio::test]
    async fn deleted_account_takes_its_albums_while_photos_is_off() {
        let world = World::with_photos(false).await;
        world.home_is_known().await;
        world.remove(&world.alice).await;
        world
            .statement(
                "DELETE FROM core.accounts WHERE id = $1",
                uuid(&world.alice),
            )
            .await;

        world
            .deliver("dev.stube.core.account.deleted", &world.alice)
            .await;

        for statement in [
            "SELECT count(*) FROM m_photos.albums",
            "SELECT count(*) FROM m_photos.home_spaces",
        ] {
            assert_eq!(world.count(statement).await, 0, "{statement}");
        }
    }

    /// A still and the clip of its Live Photo, shown by the album, which holds the still only.
    async fn live_photo(world: &World) -> [Uuid; 2] {
        let still = world.own_photo().await;
        let clip = world.own_photo().await;
        let mut tx = world.begin().await;
        sqlx::query(
            "UPDATE m_photos.assets SET kind = 'video', motion_of = $1, file_etag = 'e' \
             WHERE id = $2",
        )
        .bind(still)
        .bind(clip)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        [still, clip]
    }

    #[tokio::test]
    async fn left_behind_album_keeps_a_clip_while_its_pair_holds() {
        let world = World::new().await;
        world.home_is_known().await;
        let [still, clip] = live_photo(&world).await;
        world.check().await;
        world.leaves().await;
        world.check().await;
        assert_eq!(world.bob_sees([still, clip]).await, [true, true]);

        let mut tx = world.begin().await;
        sqlx::query("UPDATE m_photos.assets SET motion_of = NULL WHERE id = $1")
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        world.check().await;

        assert_eq!(world.bob_sees([still, clip]).await, [true, false]);
    }
}
