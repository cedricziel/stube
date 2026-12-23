//! Identical content is listed once (change `photos-identical-once`, design 1 to 3 and 5).
//!
//! [`resolve`] turns the caller's visible ids into the ids a view lists, each with the
//! caller's flags. It reads nothing outside those ids, so no answer depends on what anyone
//! else holds.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use stube_sdk::authz::Authz;
use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Principal, Problem};
use uuid::Uuid;

use crate::timeline::{Cache, ViewerRevisions};

/// The listed ids of one caller, with the flags of each in parallel vectors, as queries
/// bind them: `unnest($ids, $favourite, $archived, $hidden)`.
#[derive(Debug, Default)]
pub(crate) struct Listed {
    pub ids: Vec<Uuid>,
    pub favourite: Vec<bool>,
    pub archived: Vec<bool>,
    pub hidden: Vec<bool>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Flags {
    favourite: bool,
    archived: bool,
    hidden: bool,
}

/// What resolution reads of one visible asset.
#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    hash: Option<Vec<u8>>,
    kind: String,
    state: String,
    motion_of: Option<Uuid>,
    space_id: Option<Uuid>,
    folder_path: String,
    has_etag: bool,
}

/// Whether `clip` still holds the motion place of `still`: the rule of `pair_holds!`, over
/// two rows already read, so pairing costs no lookup per row.
fn pair_holds(clip: &Row, still: &Row) -> bool {
    still.state == "ready"
        && clip.state == "ready"
        && clip.kind == "video"
        && clip.has_etag
        && still.space_id.is_some()
        && clip.space_id == still.space_id
        && clip.folder_path == still.folder_path
}

/// What makes two assets the same item: the content, and for a Live Photo both halves.
#[derive(PartialEq, Eq, Hash)]
struct Key<'a> {
    content: &'a [u8],
    motion: Option<&'a [u8]>,
}

/// Of the `visible` ids, the live ones a view lists: no clip its visible still withholds,
/// and of identical copies only one, the oldest whose processing did not fail. A listed
/// asset has a flag when any of its copies has it.
pub(crate) async fn resolve(
    tx: &mut HouseholdTx,
    visible: &[Uuid],
    account: Option<Uuid>,
) -> Result<Listed, Problem> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT a.id, a.content_blake3 AS hash, a.kind, a.state, a.motion_of, a.space_id, \
           a.folder_path, a.file_etag IS NOT NULL AS has_etag \
         FROM unnest($1::uuid[]) AS visible(id) \
         JOIN m_photos.assets a ON a.id = visible.id \
         WHERE a.trashed_at IS NULL",
    )
    .bind(visible)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let flagged: Vec<(Uuid, bool, bool, bool)> = sqlx::query_as(
        "SELECT asset_id, favourite, archived, hidden FROM m_photos.asset_account_state \
          WHERE household_id = $1 AND account_id = $2 AND (favourite OR archived OR hidden)",
    )
    .bind(tx.household())
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let flags = flagged
        .into_iter()
        .map(|(id, favourite, archived, hidden)| {
            let flags = Flags {
                favourite,
                archived,
                hidden,
            };
            (id, flags)
        })
        .collect();
    Ok(list(&rows, &flags))
}

fn list(rows: &[Row], flags: &HashMap<Uuid, Flags>) -> Listed {
    let visible: HashMap<Uuid, &Row> = rows.iter().map(|row| (row.id, row)).collect();
    let mut withheld = HashSet::new();
    let mut clips: HashMap<Uuid, &Row> = HashMap::new();
    for clip in rows {
        if let Some(still) = clip.motion_of.and_then(|still| visible.get(&still))
            && pair_holds(clip, still)
        {
            withheld.insert(clip.id);
            clips.insert(still.id, clip);
        }
    }
    // Per key: the rank and id of the shown copy, and the flags of all copies.
    let mut groups: HashMap<Key<'_>, ((bool, Uuid), Flags)> = HashMap::new();
    let mut alone = Vec::new();
    for row in rows {
        if withheld.contains(&row.id) {
            continue;
        }
        let own = flags.get(&row.id).copied().unwrap_or_default();
        let motion = match clips.get(&row.id) {
            // A clip of unknown content cannot be compared.
            Some(clip) => clip.hash.as_deref().map(Some),
            None => Some(None),
        };
        let (Some(content), Some(motion)) = (row.hash.as_deref(), motion) else {
            alone.push((row.id, own));
            continue;
        };
        let rank = (row.state == "failed", row.id);
        let (shown, all) = groups
            .entry(Key { content, motion })
            .or_insert((rank, Flags::default()));
        *shown = (*shown).min(rank);
        all.favourite |= own.favourite;
        all.archived |= own.archived;
        all.hidden |= own.hidden;
    }
    let mut listed = Listed::default();
    let shown = groups.into_values().map(|((_, id), flags)| (id, flags));
    for (id, flags) in alone.into_iter().chain(shown) {
        listed.ids.push(id);
        listed.favourite.push(flags.favourite);
        listed.archived.push(flags.archived);
        listed.hidden.push(flags.hidden);
    }
    listed
}

/// One viewer's resolution takes a few megabytes at 100,000 assets, so few are kept.
const CAPACITY: usize = 32;
static CACHE: OnceLock<Cache<Arc<Listed>>> = OnceLock::new();

/// [`resolve`], shared between the reads of one unchanged library: a transaction that has
/// written bypasses the cache, as the bucket list does.
pub(crate) async fn listed(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    visible: &[Uuid],
) -> Result<Arc<Listed>, Problem> {
    let account = principal.account_id().map(|id| id.uuid());
    let revisions = ViewerRevisions::read(tx, authz, account).await?;
    let key = revisions.fingerprint(tx, account, "copies", None, visible);
    let cache = CACHE.get_or_init(|| Cache::new(CAPACITY));
    if revisions.shared
        && let Some(listed) = cache.get(&key)
    {
        return Ok(listed);
    }
    let listed = Arc::new(resolve(tx, visible, account).await?);
    if revisions.shared {
        cache.put(key, Arc::clone(&listed));
    }
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use stube_sdk::db::sqlx;
    use uuid::Uuid;

    use super::{Row, pair_holds};
    use crate::pairing_plan::tests::{Spec, clip, insert, photo};
    use crate::test_support::{begin, household, migrated};

    /// Listing pairs in code and the other surfaces pair in SQL, so both must answer alike.
    #[tokio::test]
    async fn code_and_sql_agree_on_whether_a_pair_holds() {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let mut tx = begin(db.db(), home).await;
        let space = Uuid::now_v7();
        let pair = || (photo("a.heic", space), clip("a.mov", space));
        let mut cases = vec![pair()];
        let mut change = |edit: fn(&mut Spec, &mut Spec)| {
            let (mut still, mut motion) = pair();
            edit(&mut still, &mut motion);
            cases.push((still, motion));
        };
        change(|still, _| still.state = "pending");
        change(|_, clip| clip.state = "pending");
        change(|_, clip| clip.kind = "photo");
        change(|_, clip| clip.etag = false);
        change(|still, _| still.space = None);
        change(|_, clip| clip.space = Some(Uuid::nil()));
        change(|_, clip| clip.folder = "Elsewhere");

        let mut held = Vec::new();
        for (still, motion) in &cases {
            let still = insert(&mut tx, still).await;
            let motion = insert(&mut tx, motion).await;
            let in_sql: bool = sqlx::query_scalar(concat!(
                "SELECT COALESCE(",
                crate::timeline::pair_holds!("c", "s"),
                ", false) FROM m_photos.assets s, m_photos.assets c WHERE s.id = $1 AND c.id = $2"
            ))
            .bind(still)
            .bind(motion)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            let rows: Vec<Row> = sqlx::query_as(
                "SELECT id, content_blake3 AS hash, kind, state, motion_of, space_id, \
                 folder_path, file_etag IS NOT NULL AS has_etag \
                 FROM m_photos.assets WHERE id IN ($1, $2) ORDER BY (id = $2)",
            )
            .bind(still)
            .bind(motion)
            .fetch_all(tx.conn())
            .await
            .unwrap();
            assert_eq!(
                pair_holds(&rows[1], &rows[0]),
                in_sql,
                "case {}",
                held.len()
            );
            held.push(in_sql);
        }
        assert_eq!(
            held,
            [true, false, false, false, false, false, false, false]
        );
    }
}
