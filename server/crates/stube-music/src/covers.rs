//! The best cover in each folder of an album (music design D6). The artwork job writes them;
//! `music.covers` finds albums that it has not seen since migration 8 and queues it once.

use stube_sdk::db::sqlx;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, RecurringJob};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, ModuleCtx, TxScope};
use uuid::Uuid;

const COVERS_JOB: &str = "music.covers";

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct CoversPayload {}

impl JobPayload for CoversPayload {
    const KIND: &'static str = COVERS_JOB;
}

pub(crate) fn contribute(contributions: &mut Contributions) {
    contributions.add(JobKind::typed(covers_job));
    contributions.add(RecurringJob::new(COVERS_JOB, COVERS_JOB, "*/15 * * * *").per_household());
}

async fn covers_job(job: JobCtx, _: CoversPayload) -> JobOutcome {
    let Some(ctx) = crate::index::module_context() else {
        return retry("not-ready");
    };
    match job.scope() {
        Some(scope) => check(ctx, &scope).await,
        None => JobOutcome::Permanent {
            code: ErrorCode::new("not-household").unwrap_or(ErrorCode::PANICKED),
        },
    }
}

/// Queues the artwork job when it has yet to see an album. An index answers that alone.
async fn check(ctx: &ModuleCtx, scope: &TxScope) -> JobOutcome {
    let Ok(mut tx) = ctx.begin(scope).await else {
        return retry("database-unavailable");
    };
    let unseen = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM m_music.albums \
         WHERE household_id=core.current_household() AND cover_source IS NULL)",
    )
    .fetch_one(tx.conn())
    .await;
    let Ok(unseen) = unseen else {
        return retry("database-unavailable");
    };
    if unseen && crate::artwork::enqueue(ctx, &mut tx).await.is_err() {
        return retry("artwork-enqueue-failed");
    }
    match tx.commit().await {
        Ok(()) => JobOutcome::Done,
        Err(_) => retry("database-unavailable"),
    }
}

fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

/// Notes that the artwork job left the pictures of `albums` as they were.
pub(crate) async fn keep(tx: &mut HouseholdTx, albums: &[Uuid]) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE m_music.albums SET cover_source='kept' \
         WHERE household_id=core.current_household() AND id=ANY($1) AND cover_source IS NULL",
    )
    .bind(albums)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Leaves `albums` with `covers` (album, image, artwork), and with what they have of `unread`.
pub(crate) async fn replace(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
    covers: &[(Uuid, Uuid, Uuid)],
    unread: &[Uuid],
) -> Result<(), sqlx::Error> {
    let of: Vec<_> = covers.iter().map(|(album, _, _)| *album).collect();
    let files: Vec<_> = covers.iter().map(|(_, file, _)| *file).collect();
    let artwork: Vec<_> = covers.iter().map(|(_, _, artwork)| *artwork).collect();
    sqlx::query(
        "DELETE FROM m_music.album_covers c \
         WHERE c.household_id=core.current_household() AND c.album_id=ANY($1) \
           AND c.file_id <> ALL($2) \
           AND NOT EXISTS (SELECT 1 FROM unnest($3::uuid[],$4::uuid[]) AS n(album_id,file_id) \
             WHERE n.album_id=c.album_id AND n.file_id=c.file_id)",
    )
    .bind(albums)
    .bind(unread)
    .bind(&of)
    .bind(&files)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO m_music.album_covers AS c (household_id,album_id,file_id,artwork_id) \
         SELECT core.current_household(),n.* FROM unnest($1::uuid[],$2::uuid[],$3::uuid[]) AS n \
         ON CONFLICT (household_id,album_id,file_id) DO UPDATE SET artwork_id=EXCLUDED.artwork_id \
           WHERE c.artwork_id <> EXCLUDED.artwork_id",
    )
    .bind(&of)
    .bind(&files)
    .bind(&artwork)
    .execute(tx.conn())
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use stube_sdk::TxScope;
    use stube_sdk::db::sqlx;
    use stube_sdk::jobs::JobOutcome;
    use uuid::Uuid;

    use super::{COVERS_JOB, check};
    use crate::artwork::tests::{
        Library,
        Origin::{self, Home, Link},
        png,
    };
    use crate::music_test_common as common;

    const ALBUM: (&str, &str) = ("Album", "2001");

    async fn album(folders: &[(&str, Origin)]) -> Library {
        let library = Library::new().await;
        for (folder, from) in folders {
            library.track(folder, ALBUM, *from, None).await;
        }
        library
    }

    impl Library {
        async fn sql(&self, sql: &'static str) {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query(sql).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        }

        /// The folder and the width of each cover.
        async fn covers(&self) -> Vec<(String, i32)> {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_as(
                "SELECT i.folder_path,w.width FROM m_music.album_covers c \
                   JOIN m_music.folder_images i USING (household_id,file_id) \
                   JOIN m_music.artwork w ON w.household_id=c.household_id AND w.id=c.artwork_id \
                 WHERE c.household_id=core.current_household() ORDER BY 1,2",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap()
        }

        /// The one album's `cover_source` and the width of the household's picture.
        async fn chosen(&self) -> (Option<String>, Option<i32>) {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_as(
                "SELECT a.cover_source,w.width FROM m_music.albums a LEFT JOIN m_music.artwork w \
                   ON w.household_id=a.household_id AND w.id=a.artwork_id \
                 WHERE a.household_id=core.current_household()",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        /// The widths of the stored pictures.
        async fn stored(&self) -> Vec<i32> {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_scalar(
                "SELECT width FROM m_music.artwork \
                 WHERE household_id=core.current_household() AND error_code IS NULL ORDER BY 1",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap()
        }

        /// Whether the check asks for the artwork job.
        async fn asks(&self) -> bool {
            let before = self.world.jobs.of_kind(crate::artwork::ARTWORK_JOB).len();
            let scope = TxScope::for_job(self.household, COVERS_JOB);
            assert_eq!(check(&self.world.music, &scope).await, JobOutcome::Done);
            self.world.jobs.of_kind(crate::artwork::ARTWORK_JOB).len() > before
        }
    }

    fn rows(expected: &[(&str, i32)]) -> Vec<(String, i32)> {
        expected
            .iter()
            .map(|(folder, width)| ((*folder).to_owned(), *width))
            .collect()
    }

    #[tokio::test]
    async fn each_folder_of_an_album_keeps_its_best_cover() {
        let library = album(&[("Ada", Home), ("Ben", Home), ("Cleo", Home)]).await;
        library.image("Ada", "folder.png", Home, 5).await;
        library.image("Ben", "cover.png", Home, 6).await;
        library.image("Ben", "front.png", Home, 7).await;
        library.draw().await;

        assert_eq!(library.covers().await, rows(&[("Ada", 5), ("Ben", 6)]));
        assert_eq!(library.chosen().await, (Some("folder".into()), Some(6)));
        assert_eq!(library.stored().await, [5, 6]);
    }

    #[tokio::test]
    async fn the_same_picture_in_two_folders_is_stored_once() {
        let library = album(&[("Ada", Home), ("Ben", Home)]).await;
        library.image("Ada", "cover.png", Home, 5).await;
        library.image("Ben", "cover.png", Home, 5).await;
        library.draw().await;

        assert_eq!(library.covers().await, rows(&[("Ada", 5), ("Ben", 5)]));
        assert_eq!(library.stored().await, [5]);
    }

    #[tokio::test]
    async fn an_album_with_a_picture_in_a_song_keeps_no_folder_cover() {
        let library = album(&[("Ada", Home)]).await;
        library.image("Ada", "cover.png", Home, 5).await;
        library.draw().await;
        assert_eq!(library.covers().await, rows(&[("Ada", 5)]));

        library.track("Ben", ALBUM, Home, Some(9)).await;
        library.draw().await;
        assert_eq!(library.covers().await, []);
        assert_eq!(library.chosen().await, (Some("embedded".into()), Some(9)));
        assert_eq!(library.stored().await, [9]);
    }

    #[tokio::test]
    async fn an_image_from_a_link_counts_in_no_folder_of_the_household() {
        let library = album(&[("Ada", Home), ("Ben", Home), ("Sent", Link(1))]).await;
        library.image("Ada", "cover.png", Home, 5).await;
        library.image("Ben", "cover.png", Link(1), 6).await;
        library.image("Ben", "front.png", Home, 7).await;
        library.image("Sent", "cover.png", Link(1), 8).await;
        library.draw().await;
        assert_eq!(library.covers().await, rows(&[("Ada", 5), ("Ben", 7)]));

        let library = album(&[("One", Link(1)), ("Two", Link(1))]).await;
        library.image("One", "cover.png", Link(1), 5).await;
        library.image("Two", "cover.png", Link(2), 6).await;
        library.draw().await;
        assert_eq!(library.covers().await, rows(&[("One", 5)]));
    }

    #[tokio::test]
    async fn a_replaced_image_leaves_nothing_of_the_old_one() {
        let library = album(&[("Ada", Home), ("Ben", Home)]).await;
        library.image("Ada", "cover.png", Home, 5).await;
        library.image("Ben", "cover.png", Home, 6).await;
        library.draw().await;

        library.replace_image("Ben", 7).await;
        library.draw().await;
        assert_eq!(library.covers().await, rows(&[("Ada", 5), ("Ben", 7)]));
        assert_eq!(library.stored().await, [5, 7]);

        library
            .sql("DELETE FROM m_music.folder_images WHERE folder_path='Ben'")
            .await;
        library.draw().await;
        assert_eq!(library.covers().await, rows(&[("Ada", 5)]));
        assert_eq!(library.stored().await, [5]);
    }

    #[tokio::test]
    async fn a_folder_that_cannot_be_read_now_keeps_its_cover() {
        let library = album(&[("Ada", Home), ("Ben", Home)]).await;
        library.image("Ada", "cover.png", Home, 5).await;
        library.image("Ben", "folder.png", Home, 6).await;
        library.draw().await;

        let ben = library.image_in("Ben").await;
        library.files.lose(library.household, ben);
        library.replace_image("Ada", 7).await;
        assert!(matches!(library.redraw().await, JobOutcome::Retry { .. }));
        assert_eq!(library.covers().await, rows(&[("Ada", 7), ("Ben", 6)]));
    }

    #[tokio::test]
    async fn the_check_asks_once_after_the_update_and_then_no_more() {
        let library = album(&[("Ada", Home), ("Ben", Home), ("Cleo", Home)]).await;
        library.image("Ada", "cover.png", Home, 5).await;
        library.image("Ben", "cover.png", Home, 6).await;
        library.file("Cleo", "cover.png", Home, b"no image").await;
        library.track("Disk", ("Mounted", "2001"), Home, None).await;
        library.image("Disk", "cover.png", Home, 8).await;
        library
            .sql("UPDATE m_music.tracks SET origin='external' WHERE folder_path='Disk'")
            .await;
        library.draw().await;
        // As the migration leaves them.
        library.sql("DELETE FROM m_music.album_covers").await;
        library
            .sql("UPDATE m_music.albums SET cover_source=NULL")
            .await;

        assert!(library.asks().await);
        library.draw().await;
        assert_eq!(library.covers().await, rows(&[("Ada", 5), ("Ben", 6)]));
        assert!(!library.asks().await);
    }

    #[tokio::test]
    async fn an_album_whose_song_cannot_be_read_does_not_keep_the_check_asking() {
        let library = album(&[("Ada", Home)]).await;
        library.draw().await;
        library
            .sql("UPDATE m_music.albums SET cover_source=NULL")
            .await;
        let gone = library.files.offline(library.household).uuid();
        let mut tx = common::begin(library.db.db(), library.household).await;
        sqlx::query("UPDATE m_music.tracks SET file_id=$1")
            .bind(gone)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert!(matches!(library.redraw().await, JobOutcome::Retry { .. }));
        assert_eq!(library.chosen().await.0.as_deref(), Some("kept"));
        assert!(!library.asks().await);
    }

    impl Library {
        /// The one image in `folder`.
        async fn image_in(&self, folder: &str) -> Uuid {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query_scalar("SELECT file_id FROM m_music.folder_images WHERE folder_path=$1")
                .bind(folder)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        /// Saves another picture under the name of the one in `folder`.
        async fn replace_image(&self, folder: &str, width: u32) {
            let file = self.image_in(folder).await;
            self.files
                .replace_versioned(self.household, file, &png(width, 1), "v2");
        }
    }
}
