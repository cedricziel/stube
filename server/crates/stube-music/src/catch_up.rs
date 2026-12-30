//! `music.catch-up`: takes over what Files did while a household had Music off, with
//! [`stube_sdk::catch_up`].

use std::sync::Arc;

use stube_sdk::catch_up::{CatchUp, Follow, Kept};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx, TxScope};
use uuid::Uuid;

const KIND: &str = "music.catch-up";

pub(crate) fn contribute(contributions: &mut Contributions) {
    catch_up(None).contribute(contributions);
}

fn catch_up(context: Option<ModuleCtx>) -> CatchUp {
    CatchUp::new(crate::MODULE_ID, KIND, Arc::new(Files(context)))
}

/// The files behind tracks and folder images, with a context other than the module's own, which
/// is one for the whole process.
struct Files(Option<ModuleCtx>);

impl Follow for Files {
    fn context(&self) -> Option<&ModuleCtx> {
        self.0.as_ref().or_else(|| crate::index::module_context())
    }

    fn page<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        granted: bool,
        after: Option<Uuid>,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<Kept>, ErrorCode>> {
        Box::pin(async move {
            // People reach a track through its file only.
            if granted {
                return Ok(Vec::new());
            }
            page(tx, after, limit).await
        })
    }

    fn follow<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        tx: &'a mut HouseholdTx,
        file: &'a GlobalId,
        trashed: Option<bool>,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            crate::artwork::lock_source_set(tx).await?;
            match trashed {
                None => crate::ingest::delete_file(ctx, tx, scope, file.uuid(), i64::MAX).await,
                Some(trashed) => crate::ingest::toggle_file(ctx, tx, file.uuid(), trashed).await,
            }
        })
    }
}

/// The next files in the order of their IDs. A hidden row may be one that Music hid itself,
/// such as an image that is no cover, so Files' trash says nothing about it. A file restored
/// while Music was off comes back with the replay, which has its newer version.
async fn page(
    tx: &mut HouseholdTx,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Vec<Kept>, ErrorCode> {
    let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
    let rows: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT file_id, bool_or(live) FROM ( \
           (SELECT file_id, trashed_at IS NULL AS live FROM m_music.tracks \
             WHERE household_id = core.current_household() \
               AND ($1::uuid IS NULL OR file_id > $1) ORDER BY file_id LIMIT $2) \
           UNION ALL \
           (SELECT file_id, trashed_at IS NULL FROM m_music.folder_images \
             WHERE household_id = core.current_household() \
               AND ($1::uuid IS NULL OR file_id > $1) ORDER BY file_id LIMIT $2)) files \
         GROUP BY file_id ORDER BY file_id LIMIT $2",
    )
    .bind(after)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "music.catch-up could not read a page");
        code("database-unavailable")
    })?;
    rows.into_iter()
        .map(|(id, live)| {
            let object = GlobalId::from_parts("files", "file", id);
            Ok(Kept {
                id,
                object: object.map_err(|_| code("invalid-id"))?,
                trashed: live.then_some(false),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use stube_sdk::HouseholdId;
    use stube_sdk::content::Presence;

    use super::*;
    use crate::music_test_common as common;

    struct Home {
        db: stube_db::testing::TestDb,
        household: HouseholdId,
        files: common::Files,
        world: common::World,
    }

    impl Home {
        async fn new() -> Self {
            let db = common::migrated().await;
            let household = common::household(db.db(), "Home").await;
            let files = common::Files::default();
            let world = common::world(db.db(), &files);
            Self {
                db,
                household,
                files,
                world,
            }
        }

        /// A track in a playlist, with a rating, whose file and ID are the same.
        async fn track(&self, answer: Presence) -> Uuid {
            let id = Uuid::now_v7();
            for statement in [
                "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
                 folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key) \
                 VALUES (core.current_household(), $1, $1, 1, $1, $1, 48, 'audio/flac', 'Rain', \
                         'Rain.flac', 'indexed', 'Rain', 'Rain', 'rain')",
                "INSERT INTO m_music.playlists (household_id, id, owner_account_id, name) \
                 VALUES (core.current_household(), $1, $1, 'Evening')",
                "INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, \
                 position, track_id) VALUES (core.current_household(), $1, $1, 0, $1)",
                "INSERT INTO m_music.annotations (household_id, account_id, object_type, \
                 object_id, rating) VALUES (core.current_household(), $1, 'track', $1, 5)",
            ] {
                self.sql(statement, id).await;
            }
            self.files.says(id, answer);
            id
        }

        /// A picture beside songs; `trashed` as Music keeps one that is no cover.
        async fn picture(&self, trashed: bool, answer: Presence) -> Uuid {
            let id = Uuid::now_v7();
            self.sql(
                "INSERT INTO m_music.folder_images (household_id, file_id, file_version, \
                 space_id, folder_id, folder_path, role, priority, size) \
                 VALUES (core.current_household(), $1, 1, $1, $1, 'Rain', 'album', 0, 100)",
                id,
            )
            .await;
            if trashed {
                let hide = "UPDATE m_music.folder_images SET trashed_at = now() WHERE file_id = $1";
                self.sql(hide, id).await;
            }
            self.files.says(id, answer);
            id
        }

        async fn sql(&self, statement: &'static str, id: Uuid) {
            let mut tx = common::begin(self.db.db(), self.household).await;
            let done = sqlx::query(statement).bind(id).execute(tx.conn()).await;
            done.unwrap();
            tx.commit().await.unwrap();
        }

        /// Starts a run as the household's, and works on it.
        async fn catch_up(&self) {
            self.sql(
                "UPDATE m_music.file_catch_up SET due_at = now() WHERE $1 IS NOT NULL",
                Uuid::nil(),
            )
            .await;
            let scope = TxScope::for_job(self.household, KIND);
            let job = catch_up(Some(self.world.music.clone()));
            job.work(&scope).await.unwrap();
        }

        /// Whether a file's track or picture shows, or `None` when it is deleted.
        async fn shown(&self, file: Uuid) -> Option<bool> {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_scalar(
                "SELECT trashed_at IS NULL FROM m_music.tracks WHERE file_id = $1 \
                 UNION ALL SELECT trashed_at IS NULL FROM m_music.folder_images WHERE file_id = $1",
            )
            .bind(file)
            .fetch_optional(tx.conn())
            .await
            .unwrap()
        }

        /// How many of playlist place and rating a track has.
        async fn belongings(&self, track: Uuid) -> i64 {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_scalar(
                "SELECT (SELECT count(*) FROM m_music.playlist_entries WHERE track_id = $1) \
                      + (SELECT count(*) FROM m_music.annotations WHERE object_id = $1)",
            )
            .bind(track)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        async fn another_run_follows(&self) -> bool {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_scalar("SELECT due_at IS NOT NULL FROM m_music.file_catch_up")
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }
    }

    #[tokio::test]
    async fn only_a_file_that_is_gone_deletes_its_track() {
        let home = Home::new().await;
        let gone = home.track(Presence::Gone).await;
        let there = home.track(Presence::Present).await;
        let cover = home.picture(false, Presence::Gone).await;

        home.catch_up().await;

        assert_eq!(home.shown(gone).await, None);
        assert_eq!(home.belongings(gone).await, 0);
        assert_eq!(home.shown(there).await, Some(true));
        assert_eq!(home.belongings(there).await, 2);
        assert_eq!(home.shown(cover).await, None);
        assert!(!home.another_run_follows().await);
    }

    #[tokio::test]
    async fn a_track_files_cannot_answer_for_is_kept() {
        let home = Home::new().await;
        let track = home.track(Presence::Unknown).await;

        home.catch_up().await;

        assert_eq!(home.shown(track).await, Some(true));
        assert_eq!(home.belongings(track).await, 2);
        assert!(home.another_run_follows().await);
    }

    #[tokio::test]
    async fn a_track_that_fails_does_not_hold_up_the_others() {
        let home = Home::new().await;
        let fails = home.track(Presence::Gone).await;
        let next = home.track(Presence::Gone).await;
        home.world.jobs.fail_next_enqueue();

        home.catch_up().await;

        assert_eq!(home.shown(fails).await, Some(true));
        assert_eq!(home.belongings(fails).await, 2, "undone as a whole");
        assert_eq!(home.shown(next).await, None);
        assert!(home.another_run_follows().await);
    }

    #[tokio::test]
    async fn a_trashed_file_hides_its_track_and_deletes_nothing() {
        let home = Home::new().await;
        let track = home.track(Presence::Trashed).await;
        let cover = home.picture(false, Presence::Trashed).await;

        home.catch_up().await;

        assert_eq!(home.shown(track).await, Some(false));
        assert_eq!(home.belongings(track).await, 2);
        assert_eq!(home.shown(cover).await, Some(false));
        let events = home.world.events.published();
        let types: Vec<&str> = events.iter().map(|event| event.type_.as_str()).collect();
        assert_eq!(types, [crate::events::TRACK_TRASHED]);
        assert_eq!(home.world.search.removals().len(), 1);
        assert!(!home.another_run_follows().await);
    }

    #[tokio::test]
    async fn a_picture_that_is_no_cover_stays_hidden_while_its_file_exists() {
        let home = Home::new().await;
        let picture = home.picture(true, Presence::Present).await;

        home.catch_up().await;

        assert_eq!(home.shown(picture).await, Some(false));
    }

    #[tokio::test]
    async fn what_a_run_hid_shows_again_when_its_file_was_restored_meanwhile() {
        let home = Home::new().await;
        let track = home.track(Presence::Trashed).await;
        let cover = home.picture(false, Presence::Trashed).await;
        home.catch_up().await;

        for file in [track, cover] {
            let mut tx = common::begin(home.db.db(), home.household).await;
            let scope = TxScope::for_job(home.household, KIND);
            let object = GlobalId::from_parts("files", "file", file).unwrap();
            let ctx = &home.world.music;
            let follow = Files(None);
            let shown = follow.follow(ctx, &scope, &mut tx, &object, Some(false));
            shown.await.unwrap();
            tx.commit().await.unwrap();
        }

        assert_eq!(home.shown(track).await, Some(true));
        assert_eq!(home.shown(cover).await, Some(true));
        assert_eq!(home.world.jobs.of_kind("music.index").len(), 1);
    }
}
