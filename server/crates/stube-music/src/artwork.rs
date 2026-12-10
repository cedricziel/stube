//! Artwork candidate selection and derived image storage.

use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Candidate {
    Embedded {
        file_id: Uuid,
        disc: Option<i16>,
        track: Option<i16>,
        front_cover: bool,
    },
    Folder {
        file_id: Uuid,
        folder_path: String,
        name: String,
    },
}

fn select_album_candidate(candidates: &[Candidate]) -> Option<&Candidate> {
    candidates.first()
}

fn folder_image_priority(name: &str) -> Option<u8> {
    let _ = name;
    None
}

fn select_artist_image<'a>(
    candidates: &'a [Candidate],
    album_folders: &[&str],
) -> Option<&'a Candidate> {
    let _ = (candidates, album_folders);
    None
}

async fn upsert_embedded_artwork(
    tx: &mut HouseholdTx,
    file_id: Uuid,
    content_hash: &str,
    mime: &str,
    width: u32,
    height: u32,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO m_music.artwork (household_id,id,content_hash,origin,origin_file_id,original_blob,mime,width,height) \
         VALUES (core.current_household(),$1,$2,'embedded',$3,NULL,$4,$5,$6) \
         ON CONFLICT (household_id,content_hash) DO UPDATE SET content_hash=EXCLUDED.content_hash \
         RETURNING id",
    )
    .bind(id)
    .bind(content_hash)
    .bind(file_id)
    .bind(mime)
    .bind(i32::try_from(width).unwrap_or(i32::MAX))
    .bind(i32::try_from(height).unwrap_or(i32::MAX))
    .fetch_one(tx.conn())
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music_test_common as common;

    #[test]
    fn front_cover_of_lowest_track_wins() {
        let low_track = Uuid::from_u128(1);
        let high_track = Uuid::from_u128(2);
        let candidates = [
            Candidate::Embedded {
                file_id: high_track,
                disc: Some(1),
                track: Some(2),
                front_cover: true,
            },
            Candidate::Embedded {
                file_id: low_track,
                disc: Some(1),
                track: Some(1),
                front_cover: true,
            },
        ];

        assert_eq!(select_album_candidate(&candidates), Some(&candidates[1]));
    }

    #[test]
    fn folder_png_case_insensitive_fallback() {
        assert_eq!(folder_image_priority("Folder.PNG"), Some(1));
    }

    #[tokio::test]
    async fn same_embedded_picture_stored_once() {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Artwork deduplication").await;
        let mut tx = common::begin(db.db(), household).await;
        let hash = "0123456789abcdef".repeat(4);

        let first = upsert_embedded_artwork(&mut tx, Uuid::from_u128(1), &hash, "image/jpeg", 1, 1)
            .await
            .unwrap();
        let second =
            upsert_embedded_artwork(&mut tx, Uuid::from_u128(2), &hash, "image/jpeg", 1, 1)
                .await
                .unwrap();
        let count = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM m_music.artwork WHERE household_id=core.current_household()",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(first, second);
        assert_eq!(count, 1);
    }

    #[test]
    fn artist_image_from_parent_folder() {
        let artist_file = Candidate::Folder {
            file_id: Uuid::from_u128(7),
            folder_path: "Music/Band".to_owned(),
            name: "artist.jpg".to_owned(),
        };
        assert_eq!(
            select_artist_image(std::slice::from_ref(&artist_file), &["Music/Band/Album"]),
            Some(&artist_file)
        );
    }
}
