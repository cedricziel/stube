//! Identical content is listed once (change `photos-identical-once`, design 1 to 3 and 5).
//!
//! [`resolve`] turns the caller's visible ids into the ids a view lists, each with the
//! caller's flags. It reads nothing outside those ids, so no answer depends on what anyone
//! else holds.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Principal, Problem};
use uuid::Uuid;

use crate::timeline::{Cache, ViewerRevisions};

/// SQL: how much a view avoids showing the asset `$asset` when it lists one of several copies,
/// the least first and then the oldest. A copy whose processing failed has no preview; one in a
/// mounted folder is away when its disk is, and a link cannot open it.
macro_rules! rank {
    ($asset:literal) => {
        concat!(
            "(CASE WHEN ",
            $asset,
            ".state = 'failed' THEN 2 ELSE 0 END + CASE WHEN ",
            $asset,
            ".origin = 'external' THEN 1 ELSE 0 END)"
        )
    };
}
pub(crate) use rank;

/// The listed ids of one caller, with the flags of each in parallel vectors, as queries
/// bind them: `unnest($ids, $favourite, $archived, $hidden)`.
#[derive(Debug, Default)]
pub(crate) struct Listed {
    pub ids: Vec<Uuid>,
    pub favourite: Vec<bool>,
    pub archived: Vec<bool>,
    pub hidden: Vec<bool>,
    /// Where each listed id stands in the vectors above.
    index: HashMap<Uuid, usize>,
    /// The listed id of each copy that is not listed itself.
    others: HashMap<Uuid, Uuid>,
}

impl Listed {
    fn push(&mut self, id: Uuid, flags: Flags) {
        self.index.insert(id, self.ids.len());
        self.ids.push(id);
        self.favourite.push(flags.favourite);
        self.archived.push(flags.archived);
        self.hidden.push(flags.hidden);
    }

    /// The listed id that stands for `id`; `id` itself when it is listed or unknown.
    pub(crate) fn shown_of(&self, id: Uuid) -> Uuid {
        self.others.get(&id).copied().unwrap_or(id)
    }

    /// The listed id that stands for `id`; nothing when the caller does not see it, or has
    /// hidden it.
    pub(crate) fn seen_as(&self, id: Uuid) -> Option<Uuid> {
        let shown = self.shown_of(id);
        let at = *self.index.get(&shown)?;
        (!self.hidden[at]).then_some(shown)
    }

    /// Every id the caller sees and has not hidden, and beside each the listed one that stands
    /// for it.
    pub(crate) fn seen(&self) -> (Vec<Uuid>, Vec<Uuid>) {
        self.ids
            .iter()
            .chain(self.others.keys())
            .filter_map(|id| Some((*id, self.seen_as(*id)?)))
            .unzip()
    }

    /// Every id that is the same photo as one of `ids` and that the caller sees and has not hidden.
    pub(crate) fn copies_of(&self, ids: &[Uuid]) -> Vec<Uuid> {
        let wanted: HashSet<Uuid> = ids.iter().filter_map(|id| self.seen_as(*id)).collect();
        let (every, shown) = self.seen();
        let is_wanted = |(id, shown)| wanted.contains(&shown).then_some(id);
        every.into_iter().zip(shown).filter_map(is_wanted).collect()
    }

    /// The listed ids among `ids`, with their flags.
    pub(crate) fn only(&self, ids: &[Uuid]) -> Listed {
        let mut listed = Listed::default();
        for id in ids {
            if let Some(&at) = self.index.get(id) {
                let flags = Flags {
                    favourite: self.favourite[at],
                    archived: self.archived[at],
                    hidden: self.hidden[at],
                };
                listed.push(*id, flags);
            }
        }
        listed
    }

    /// Of `members`, each with its [`rank!`], the ones an album lists: one
    /// per photo, chosen as [`resolve`] chooses, with the flags of all the caller's copies.
    /// Members the caller does not list, a photo they have hidden and a withheld clip are
    /// left out.
    pub(crate) fn among(&self, members: impl IntoIterator<Item = (Uuid, i32)>) -> Listed {
        let mut chosen: HashMap<usize, (i32, Uuid)> = HashMap::new();
        for (id, rank) in members {
            let Some(&at) = self.index.get(&self.shown_of(id)) else {
                continue;
            };
            if self.hidden[at] {
                continue;
            }
            let rank = (rank, id);
            let best = chosen.entry(at).or_insert(rank);
            *best = (*best).min(rank);
        }
        let mut listed = Listed::default();
        for (at, (_, id)) in chosen {
            let flags = Flags {
                favourite: self.favourite[at],
                archived: self.archived[at],
                hidden: false,
            };
            listed.push(id, flags);
        }
        listed
    }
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
    rank: i32,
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
/// and of identical copies only one, the oldest with the lowest [`rank!`]. A listed
/// asset has a flag when any of its copies has it.
pub(crate) async fn resolve(
    tx: &mut HouseholdTx,
    visible: &[Uuid],
    account: Option<Uuid>,
) -> Result<Listed, Problem> {
    resolve_beyond(tx, visible, None, account).await
}

/// [`resolve`], which lists a copy in `library` before any other, when there is one: the
/// caller can change only those.
async fn resolve_beyond(
    tx: &mut HouseholdTx,
    visible: &[Uuid],
    library: Option<&[Uuid]>,
    account: Option<Uuid>,
) -> Result<Listed, Problem> {
    let mut rows = read(tx, visible).await?;
    if let Some(library) = library {
        let library: HashSet<&Uuid> = library.iter().collect();
        for row in &mut rows {
            if !library.contains(&row.id) {
                row.rank += NOT_OWN;
            }
        }
    }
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

/// What grouping reads of the live assets among `ids`.
async fn read(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<Vec<Row>, Problem> {
    sqlx::query_as(concat!(
        "SELECT a.id, a.content_blake3 AS hash, a.kind, a.state, a.motion_of, a.space_id, \
               a.folder_path, a.file_etag IS NOT NULL AS has_etag, ",
        rank!("a"),
        " AS rank \
             FROM unnest($1::uuid[]) AS wanted(id) \
             JOIN m_photos.assets a ON a.id = wanted.id \
             WHERE a.trashed_at IS NULL"
    ))
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The Live Photo pairs among some rows.
struct Pairs<'a> {
    /// The clips their still withholds.
    withheld: HashSet<Uuid>,
    /// Each still's clip.
    clips: HashMap<Uuid, &'a Row>,
}

impl<'a> Pairs<'a> {
    fn among(rows: impl IntoIterator<Item = &'a Row>) -> Self {
        let rows: Vec<&Row> = rows.into_iter().collect();
        let visible: HashMap<Uuid, &Row> = rows.iter().map(|row| (row.id, *row)).collect();
        let mut withheld = HashSet::new();
        let mut clips = HashMap::new();
        for clip in rows {
            if let Some(still) = clip.motion_of.and_then(|still| visible.get(&still))
                && pair_holds(clip, still)
            {
                withheld.insert(clip.id);
                clips.insert(still.id, clip);
            }
        }
        Self { withheld, clips }
    }

    /// The key of `row`, or nothing when its content, or its clip's, is unknown.
    fn key(&self, row: &'a Row) -> Option<Key<'a>> {
        let motion = match self.clips.get(&row.id) {
            Some(clip) => Some(clip.hash.as_deref()?),
            None => None,
        };
        let content = row.hash.as_deref()?;
        Some(Key { content, motion })
    }
}

/// Each of `named` with every copy of it that the caller holds in their library, so that a
/// change to a photo reaches all of it. The copies of a still are stills, never their clips.
///
/// A named id the caller does not hold gets itself and their copies of its content, but is
/// never a copy of another id: naming it grants nothing over it.
pub(crate) async fn copies_of(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    named: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Uuid>>, Problem> {
    if named.is_empty() {
        return Ok(HashMap::new());
    }
    // Everything with the content of a named asset, and the clips those could pair with.
    let same: Vec<(Uuid, bool)> = sqlx::query_as(
        "WITH same AS ( \
           SELECT id FROM m_photos.assets \
            WHERE household_id = $1 AND trashed_at IS NULL AND content_blake3 IN ( \
              SELECT content_blake3 FROM m_photos.assets \
               WHERE household_id = $1 AND id = ANY($2))) \
         SELECT id, false FROM same WHERE id <> ALL($2) \
         UNION ALL SELECT clip.id, clip.motion_of = ANY($2) FROM m_photos.assets clip \
            WHERE clip.household_id = $1 AND clip.trashed_at IS NULL \
              AND (clip.motion_of = ANY($2) OR clip.motion_of IN (SELECT id FROM same))",
    )
    .bind(tx.household())
    .bind(named)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let others: Vec<Uuid> = same.iter().map(|(id, _)| *id).collect();
    let every: BTreeSet<Uuid> = named.iter().chain(&others).copied().collect();
    let every: Vec<Uuid> = every.into_iter().collect();
    let held = checked(tx, authz, principal, "library", &every).await?;
    // A named Live Photo the caller only sees, through an album or a share, is still a
    // pair to them, so its clip counts where they may view it.
    let own_clips: Vec<Uuid> = same
        .iter()
        .filter(|(id, of_named)| *of_named && !held.contains(id))
        .map(|(id, _)| *id)
        .collect();
    let seen = checked(tx, authz, principal, "view", &own_clips).await?;
    let ids: BTreeSet<Uuid> = named.iter().chain(&held).chain(&seen).copied().collect();
    let rows = read(tx, &ids.into_iter().collect::<Vec<_>>()).await?;
    // An unheld, unseen id must not decide what a held still is paired with.
    let pairs = Pairs::among(
        rows.iter()
            .filter(|row| held.contains(&row.id) || seen.contains(&row.id)),
    );
    let as_named = Pairs::among(&rows);
    let mut by_key: HashMap<Key<'_>, Vec<Uuid>> = HashMap::new();
    for row in &rows {
        if held.contains(&row.id)
            && !pairs.withheld.contains(&row.id)
            && let Some(key) = pairs.key(row)
        {
            by_key.entry(key).or_default().push(row.id);
        }
    }
    let by_id: HashMap<Uuid, &Row> = rows.iter().map(|row| (row.id, row)).collect();
    Ok(named
        .iter()
        .map(|id| {
            let pairs = if held.contains(id) { &pairs } else { &as_named };
            let same = by_id
                .get(id)
                .and_then(|row| pairs.key(row))
                .and_then(|key| by_key.get(&key));
            let copies = std::iter::once(*id)
                .chain(
                    same.into_iter()
                        .flatten()
                        .copied()
                        .filter(|copy| copy != id),
                )
                .collect();
            (*id, copies)
        })
        .collect())
}

/// The ids among `ids` that the caller has `permission` on.
async fn checked(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permission: &str,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, Problem> {
    let mut allowed = HashSet::new();
    for chunk in ids.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|id| ObjectRef::new("photos/asset", *id))
            .collect();
        let answers = authz
            .check_batch(tx, principal, permission, &objects)
            .await?;
        allowed.extend(
            chunk
                .iter()
                .zip(answers)
                .filter(|(_, allowed)| *allowed)
                .map(|(id, _)| *id),
        );
    }
    Ok(allowed)
}

fn list(rows: &[Row], flags: &HashMap<Uuid, Flags>) -> Listed {
    let pairs = Pairs::among(rows);
    // Per key: the rank and id of the shown copy, and the flags of all copies.
    let mut groups: HashMap<Key<'_>, ((i32, Uuid), Flags)> = HashMap::new();
    let mut alone = Vec::new();
    for row in rows {
        if pairs.withheld.contains(&row.id) {
            continue;
        }
        let own = flags.get(&row.id).copied().unwrap_or_default();
        let Some(key) = pairs.key(row) else {
            alone.push((row.id, own));
            continue;
        };
        let rank = (row.rank, row.id);
        let (shown, all) = groups.entry(key).or_insert((rank, Flags::default()));
        *shown = (*shown).min(rank);
        all.favourite |= own.favourite;
        all.archived |= own.archived;
        all.hidden |= own.hidden;
    }
    let mut listed = Listed::default();
    for row in rows {
        if !pairs.withheld.contains(&row.id)
            && let Some(((_, shown), _)) = pairs.key(row).and_then(|key| groups.get(&key))
            && *shown != row.id
        {
            listed.others.insert(row.id, *shown);
        }
    }
    let shown = groups.into_values().map(|((_, id), flags)| (id, flags));
    for (id, flags) in alone.into_iter().chain(shown) {
        listed.push(id, flags);
    }
    listed
}

/// Added to the [`rank!`] of a copy outside the caller's library: more than any rank.
const NOT_OWN: i32 = 10;

/// One viewer's resolution takes a few megabytes at 100,000 assets, so few are kept.
const CAPACITY: usize = 32;
static CACHE: OnceLock<Cache<Arc<Listed>>> = OnceLock::new();

/// [`resolve`] of the caller's library, shared between the reads of one unchanged library: a
/// transaction that has written bypasses the cache, as the bucket list does.
pub(crate) async fn listed(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    library: &[Uuid],
) -> Result<Arc<Listed>, Problem> {
    shared(tx, authz, principal, library, None).await
}

/// [`resolve`] of all photos the caller may view, shared as [`listed`] is.
pub(crate) async fn listed_beyond(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    visible: &[Uuid],
    library: &[Uuid],
) -> Result<Arc<Listed>, Problem> {
    shared(tx, authz, principal, visible, Some(library)).await
}

async fn shared(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    visible: &[Uuid],
    library: Option<&[Uuid]>,
) -> Result<Arc<Listed>, Problem> {
    let account = principal.account_id().map(|id| id.uuid());
    let revisions = ViewerRevisions::read(tx, authz, account).await?;
    let mut key = revisions.fingerprint(tx, account, "copies", None, visible);
    if let Some(library) = library {
        key += &revisions.fingerprint(tx, account, "library", None, library);
    }
    let cache = CACHE.get_or_init(|| Cache::new(CAPACITY));
    if revisions.shared
        && let Some(listed) = cache.get(&key)
    {
        return Ok(listed);
    }
    let listed = Arc::new(resolve_beyond(tx, visible, library, account).await?);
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
                 folder_path, file_etag IS NOT NULL AS has_etag, 0 AS rank \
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
