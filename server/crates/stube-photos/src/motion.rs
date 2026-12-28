//! Which Live Photos a caller can play (design D7, "Live Photos"): the `has_motion` flag of
//! timeline items and of an asset, under the rules `GET /assets/{id}/motion` applies.

use stube_sdk::problem::Problem;
use stube_sdk::scope::HouseholdTx;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pairing::{self, Candidate, Kind};

#[derive(sqlx::FromRow)]
struct MotionRow {
    still_id: Uuid,
    still_space: Option<Uuid>,
    still_folder: String,
    still_name: String,
    still_taken_at: OffsetDateTime,
    still_duration_ms: Option<i32>,
    still_identifier: Option<String>,
    still_link: Option<Uuid>,
    clip_id: Uuid,
    clip_space: Option<Uuid>,
    clip_folder: String,
    clip_name: String,
    clip_taken_at: OffsetDateTime,
    clip_duration_ms: Option<i32>,
    clip_identifier: Option<String>,
    clip_link: Option<Uuid>,
}

impl MotionRow {
    fn eligible(self) -> Option<(Uuid, Uuid)> {
        let duration = |ms: Option<i32>| ms.and_then(|ms| u32::try_from(ms).ok());
        let still = Candidate {
            id: self.still_id,
            kind: Kind::Photo,
            space_id: self.still_space,
            folder: self.still_folder,
            file_name: self.still_name,
            taken_at: self.still_taken_at,
            duration_ms: duration(self.still_duration_ms),
            content_identifier: self.still_identifier,
            link_id: self.still_link,
        };
        let clip = Candidate {
            id: self.clip_id,
            kind: Kind::Video,
            space_id: self.clip_space,
            folder: self.clip_folder,
            file_name: self.clip_name,
            taken_at: self.clip_taken_at,
            duration_ms: duration(self.clip_duration_ms),
            content_identifier: self.clip_identifier,
            link_id: self.clip_link,
        };
        pairing::eligible(&still, &clip).then_some((still.id, clip.id))
    }
}

/// The `(still, clip)` pairs among `stills` whose clip passes every rule of `/motion` that
/// does not depend on who is asking: a ready, untrashed clip with a known file version in
/// the still's space, an eligible pairing, and not hidden by `account`. The caller still
/// has to check that it may view each clip. One query serves every still of a page.
pub(crate) async fn playable_clips(
    tx: &mut HouseholdTx,
    account: Option<Uuid>,
    stills: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>, Problem> {
    if stills.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, MotionRow>(
        "SELECT st.id AS still_id, st.space_id AS still_space, st.folder_path AS still_folder, \
           st.file_name AS still_name, st.taken_at AS still_taken_at, \
           st.duration_ms AS still_duration_ms, st.content_identifier AS still_identifier, \
           st.link_id AS still_link, v.link_id AS clip_link, \
           v.id AS clip_id, v.space_id AS clip_space, v.folder_path AS clip_folder, \
           v.file_name AS clip_name, v.taken_at AS clip_taken_at, \
           v.duration_ms AS clip_duration_ms, v.content_identifier AS clip_identifier \
         FROM unnest($2::uuid[]) AS wanted(id) \
         JOIN m_photos.assets st ON st.household_id = $1 AND st.id = wanted.id \
           AND st.kind = 'photo' AND st.state = 'ready' AND st.trashed_at IS NULL \
         JOIN m_photos.assets v ON v.household_id = st.household_id AND v.motion_of = st.id \
           AND v.kind = 'video' AND v.state = 'ready' AND v.trashed_at IS NULL \
           AND v.file_etag IS NOT NULL AND v.space_id = st.space_id \
         LEFT JOIN m_photos.asset_account_state s \
           ON s.household_id = v.household_id AND s.asset_id = v.id AND s.account_id = $3 \
         WHERE NOT COALESCE(s.hidden, false)",
    )
    .bind(tx.household())
    .bind(stills)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows.into_iter().filter_map(MotionRow::eligible).collect())
}
