//! `PgChanges`: the [`Changes`] service on `core.change_counters` and `core.change_log`
//! (design §11, R31, RFC 8620 §5.2).
//!
//! `record` takes the next sequence number of the collection from its counter row and
//! keeps the row locked until commit, so sequence numbers become visible in commit
//! order and a reader never passes a lower one still uncommitted. `since` reads whole
//! sequence groups, folds them per object and leaves out what the caller may not see.

use std::collections::{HashMap, HashSet};
use std::collections::hash_map::Entry;
use std::fmt;
use std::hash::Hash;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::sealer::{DerivedKey, Sealer};
use stube_sdk::{
    BoxFuture, ChangeFilter, ChangeKind, ChangeSet, Changes, GlobalId, HouseholdId, Principal,
    SyncPosition, SyncState,
};

/// The purpose state keys are derived for, per household (design §11).
const PURPOSE: &str = "stube/sync-state/v1";

/// Where `since` reads the household's permission epoch, which every state carries:
/// a state from another epoch answers 410, so the client resyncs after any change of
/// visibility the log cannot express.
pub trait AclEpoch: Send + Sync {
    /// The epoch of the transaction's household.
    fn acl_epoch<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, Problem>>;
}

/// Epoch 0 for every household, until authorization supplies the real one.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZeroEpoch;

impl AclEpoch for ZeroEpoch {
    fn acl_epoch<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, Problem>> {
        Box::pin(async { Ok(0) })
    }
}

/// The change log of every household, in Postgres.
#[derive(Clone)]
pub struct PgChanges {
    sealer: Arc<dyn Sealer>,
    epoch: Arc<dyn AclEpoch>,
}

impl fmt::Debug for PgChanges {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PgChanges").finish_non_exhaustive()
    }
}

impl PgChanges {
    /// The service, sealing states with `sealer` and reading permission epochs from
    /// `epoch`.
    #[must_use]
    pub fn new(sealer: Arc<dyn Sealer>, epoch: Arc<dyn AclEpoch>) -> Self {
        Self { sealer, epoch }
    }

    /// The household's state key.
    fn key(&self, household: HouseholdId) -> DerivedKey {
        self.sealer.derive(PURPOSE, household.uuid().as_bytes())
    }

    /// Seals `position` for the caller, household and collection.
    fn issue(
        &self,
        household: HouseholdId,
        principal: &Principal,
        collection: &str,
        position: SyncPosition,
    ) -> Result<SyncState, Problem> {
        let Some(aad) = binding(household, principal, collection) else {
            tracing::error!("a sync state was issued to a caller without an account or link");
            return Err(Problem::core(CoreProblem::Internal));
        };
        let sealed = self
            .key(household)
            .seal(&aad, &position.encode())
            .map_err(|e| Problem::internal(&e))?;
        Ok(SyncState::new(URL_SAFE_NO_PAD.encode(sealed)))
    }

    /// The position of a state issued to this caller for this collection; any other
    /// state is unknown, which RFC 8620 answers like a stale one.
    fn open(
        &self,
        household: HouseholdId,
        principal: &Principal,
        collection: &str,
        state: &SyncState,
    ) -> Result<SyncPosition, Problem> {
        let aad = binding(household, principal, collection).ok_or_else(cannot_calculate)?;
        let sealed = URL_SAFE_NO_PAD
            .decode(state.as_str())
            .map_err(|_| cannot_calculate())?;
        let plaintext = self
            .key(household)
            .open(&aad, &sealed)
            .map_err(|_| cannot_calculate())?;
        SyncPosition::decode(&plaintext).ok_or_else(cannot_calculate)
    }
}

impl Changes for PgChanges {
    fn record<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        collection: &'a str,
        changes: &'a [(GlobalId, ChangeKind)],
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            // One entry per object: the primary key holds one per sequence number.
            let folded = fold(changes.iter().map(|(id, kind)| (id, *kind)));
            if folded.is_empty() {
                return Ok(());
            }
            let (ids, kinds): (Vec<String>, Vec<i16>) = folded
                .iter()
                .map(|(id, folded)| (id.to_string(), folded.code()))
                .unzip();
            let household = tx.household();
            sqlx::query(
                "WITH counter AS ( \
                   INSERT INTO core.change_counters (household_id, collection, seq) \
                   VALUES ($1, $2, 1) \
                   ON CONFLICT (household_id, collection) DO UPDATE \
                     SET seq = core.change_counters.seq + 1 \
                   RETURNING seq) \
                 INSERT INTO core.change_log (household_id, collection, seq, object_id, kind) \
                 SELECT $1, $2, counter.seq, entry.object_id, entry.kind \
                 FROM counter, unnest($3::text[], $4::smallint[]) AS entry(object_id, kind)",
            )
            .bind(household)
            .bind(collection)
            .bind(ids)
            .bind(kinds)
            .execute(tx.conn())
            .await
            .map(drop)
            .map_err(|e| Problem::internal(&e))
        })
    }

    fn state<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        collection: &'a str,
    ) -> BoxFuture<'a, Result<SyncState, Problem>> {
        Box::pin(async move {
            let epoch = self.epoch.acl_epoch(tx).await?;
            let household = tx.household();
            let seq: Option<i64> = sqlx::query_scalar(
                "SELECT seq FROM core.change_counters \
                 WHERE household_id = $1 AND collection = $2",
            )
            .bind(household)
            .bind(collection)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            self.issue(
                household,
                principal,
                collection,
                SyncPosition {
                    epoch,
                    seq: seq.map_or(0, i64::unsigned_abs),
                },
            )
        })
    }

    fn since<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        collection: &'a str,
        state: &'a SyncState,
        max_changes: u32,
        filter: &'a dyn ChangeFilter,
    ) -> BoxFuture<'a, Result<ChangeSet, Problem>> {
        Box::pin(async move {
            if max_changes == 0 {
                return Err(Problem::validation([FieldError::new(
                    "/max_changes",
                    "must be at least 1",
                )]));
            }
            let household = tx.household();
            let position = self.open(household, principal, collection, state)?;
            let epoch = self.epoch.acl_epoch(tx).await?;
            if position.epoch != epoch {
                return Err(cannot_calculate());
            }
            let since = i64::try_from(position.seq).map_err(|_| cannot_calculate())?;
            let head: Option<i64> = sqlx::query_scalar(
                "SELECT seq FROM core.change_counters \
                 WHERE household_id = $1 AND collection = $2",
            )
            .bind(household)
            .bind(collection)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if since > head.unwrap_or(0) {
                return Err(cannot_calculate());
            }

            // One row more than fits tells whether the last group was cut.
            let rows: Vec<Row> = sqlx::query_as(
                "SELECT seq, object_id, kind FROM core.change_log \
                 WHERE household_id = $1 AND collection = $2 AND seq > $3 \
                 ORDER BY seq, object_id LIMIT $4",
            )
            .bind(household)
            .bind(collection)
            .bind(since)
            .bind(i64::from(max_changes) + 1)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            if !retained(since, head.unwrap_or(0), &rows) {
                return Err(cannot_calculate());
            }
            let (rows, has_more) = whole_groups(rows, max_changes)?;
            let new_seq = rows.last().map_or(since, |(seq, _, _)| *seq);
            let entries = rows
                .into_iter()
                .map(|(_, id, kind)| Ok((parse_id(&id)?, parse_kind(kind)?)))
                .collect::<Result<Vec<_>, Problem>>()?;

            let mut set = ChangeSet {
                created: Vec::new(),
                updated: Vec::new(),
                destroyed: Vec::new(),
                new_state: self.issue(
                    household,
                    principal,
                    collection,
                    SyncPosition {
                        epoch,
                        seq: new_seq.unsigned_abs(),
                    },
                )?,
                has_more,
            };
            for (id, folded) in fold(entries) {
                match folded {
                    Folded::Created => set.created.push(id),
                    Folded::Updated => set.updated.push(id),
                    Folded::Destroyed => set.destroyed.push(id),
                }
            }
            // After truncation: `has_more` and `new_state` follow whole transactions,
            // and an id left out here never comes back in a later page.
            let live = [set.created.as_slice(), set.updated.as_slice()].concat();
            if !live.is_empty() {
                let visible: HashSet<GlobalId> = filter
                    .visible(tx, principal, &live)
                    .await?
                    .into_iter()
                    .collect();
                set.created.retain(|id| visible.contains(id));
                set.updated.retain(|id| visible.contains(id));
            }
            if !set.destroyed.is_empty() {
                let was_visible: HashSet<GlobalId> = filter
                    .was_visible(tx, principal, &set.destroyed)
                    .await?
                    .into_iter()
                    .collect();
                set.destroyed.retain(|id| was_visible.contains(id));
            }
            Ok(set)
        })
    }
}

/// What a state is bound to: the caller (account or link), household and
/// length-prefixed collection; `None` for a caller with neither account nor link.
fn binding(household: HouseholdId, principal: &Principal, collection: &str) -> Option<Vec<u8>> {
    let caller = crate::cursors::caller(principal)?;
    let mut aad = Vec::with_capacity(16 + 16 + 4 + collection.len());
    aad.extend_from_slice(caller.as_bytes());
    aad.extend_from_slice(household.uuid().as_bytes());
    aad.extend_from_slice(&u32::try_from(collection.len()).ok()?.to_be_bytes());
    aad.extend_from_slice(collection.as_bytes());
    Some(aad)
}

/// A change log entry: sequence number, object id and kind code.
type Row = (i64, String, i16);

/// Whether `rows`, read after the counter stood at `head`, hold every change after
/// `since`: sequence numbers are contiguous, one per recording transaction, so a gap
/// (or no rows while the counter is ahead) means pruning removed some. Checking the
/// rows themselves, not the oldest retained entry, also catches a prune that commits
/// between the two reads.
fn retained(since: i64, head: i64, rows: &[Row]) -> bool {
    if rows.is_empty() {
        return since >= head;
    }
    let mut expected = since + 1;
    for (seq, _, _) in rows {
        if *seq == expected {
            expected += 1;
        } else if *seq != expected - 1 {
            return false;
        }
    }
    true
}

/// The rows of the whole sequence groups that fit in `max`, and whether more follow.
/// `rows` holds up to `max + 1` rows in sequence order; when the last group was cut,
/// it is left out, and a first group that alone exceeds `max` answers 410.
fn whole_groups(mut rows: Vec<Row>, max: u32) -> Result<(Vec<Row>, bool), Problem> {
    if rows.len() <= usize::try_from(max).unwrap_or(usize::MAX) {
        return Ok((rows, false));
    }
    let cut = rows.last().map(|(seq, _, _)| *seq);
    rows.retain(|(seq, _, _)| Some(*seq) != cut);
    if rows.is_empty() {
        return Err(cannot_calculate());
    }
    Ok((rows, true))
}

/// What a run of changes amounts to for one object.
#[derive(Debug, Clone, Copy)]
enum Folded {
    Created,
    Updated,
    Destroyed,
}

impl Folded {
    /// The `kind` column's code.
    const fn code(self) -> i16 {
        match self {
            Self::Created => 1,
            Self::Updated => 2,
            Self::Destroyed => 3,
        }
    }
}

/// Folds a sequence of changes per object (RFC 8620 §5.2), in order of each object's
/// first change: whether it existed before the first change and exists after the
/// last decides between created, updated, destroyed or nothing.
fn fold<K: Eq + Hash + Clone>(
    changes: impl IntoIterator<Item = (K, ChangeKind)>,
) -> Vec<(K, Folded)> {
    let mut order = Vec::new();
    let mut seen: HashMap<K, (ChangeKind, ChangeKind)> = HashMap::new();
    for (id, kind) in changes {
        match seen.entry(id) {
            Entry::Occupied(mut entry) => entry.get_mut().1 = kind,
            Entry::Vacant(entry) => {
                order.push(entry.key().clone());
                entry.insert((kind, kind));
            }
        }
    }
    order
        .into_iter()
        .filter_map(|id| {
            let (first, last) = seen[&id];
            let existed = first != ChangeKind::Created;
            let exists = last != ChangeKind::Destroyed;
            let folded = match (existed, exists) {
                (false, true) => Folded::Created,
                (true, true) => Folded::Updated,
                (true, false) => Folded::Destroyed,
                (false, false) => return None,
            };
            Some((id, folded))
        })
        .collect()
}

fn parse_kind(code: i16) -> Result<ChangeKind, Problem> {
    match code {
        1 => Ok(ChangeKind::Created),
        2 => Ok(ChangeKind::Updated),
        3 => Ok(ChangeKind::Destroyed),
        _ => Err(corrupt("kind")),
    }
}

fn parse_id(id: &str) -> Result<GlobalId, Problem> {
    id.parse().map_err(|_| corrupt("object id"))
}

fn corrupt(what: &str) -> Problem {
    tracing::error!(what, "a change log entry does not parse");
    Problem::core(CoreProblem::Internal)
}

/// RFC 8620 `cannotCalculateChanges`: the client resyncs in full.
fn cannot_calculate() -> Problem {
    Problem::core(CoreProblem::CannotCalculateChanges)
}

mod sweep;

pub use sweep::prune_changes;

#[cfg(test)]
mod delta;
#[cfg(test)]
mod tests;
