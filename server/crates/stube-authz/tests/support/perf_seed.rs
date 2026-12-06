//! The reference dataset of design D18, seeded with a fixed RNG seed so every run
//! measures the same graph.
//!
//! Per household: 50 accounts and 12 groups nested up to 3 levels (`g0 ⊃ g4 ⊃ g8`,
//! and likewise for `g1`..`g3`); a `perf/folder` tree whose spine reaches depth 20 and
//! whose other folders hang off the root with fan-out 5; a group share of the root with
//! `g0`, and shares on 2 % of the folders. At 100 000 folders per household that is
//! about 1.1 M tuples for 10 households.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

use sqlx::PgConnection;
use stube_sdk::HouseholdId;
use uuid::Uuid;

/// Depth of the spine's last folder below the root.
pub(crate) const SPINE_DEPTH: usize = 20;

/// The size of a dataset.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Size {
    pub(crate) households: usize,
    pub(crate) folders: usize,
}

impl Size {
    /// Design D18: 10 households of 100 000 folders.
    pub(crate) const REFERENCE: Self = Self {
        households: 10,
        folders: 100_000,
    };
}

/// One seeded household: who may view its deepest spine folder and who may not.
#[derive(Debug, Clone)]
pub(crate) struct Household {
    pub(crate) id: HouseholdId,
    /// The spine's folder at depth [`SPINE_DEPTH`].
    pub(crate) leaf: Uuid,
    /// Accounts in `g0`, `g4` or `g8`: the root share grants them `view`.
    pub(crate) granted: Vec<Uuid>,
    /// Accounts in the other group families, holding no share on the spine.
    pub(crate) denied: Vec<Uuid>,
}

/// A small deterministic generator (xorshift64*), seeded per dataset.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) const fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() >> 32).unwrap() % n
    }

    fn uuid(&mut self) -> Uuid {
        let high = u128::from(self.next());
        let low = u128::from(self.next());
        // Version 4 layout, so the IDs look like any other random UUID.
        uuid::Builder::from_random_bytes(((high << 64) | low).to_be_bytes()).into_uuid()
    }
}

/// Tuples as parallel columns for one `unnest` insert.
#[derive(Default)]
struct Tuples {
    household: Vec<Uuid>,
    object_type: Vec<&'static str>,
    object_id: Vec<Uuid>,
    relation: Vec<&'static str>,
    subject_type: Vec<&'static str>,
    subject_id: Vec<Uuid>,
    subject_relation: Vec<Option<&'static str>>,
}

impl Tuples {
    #[expect(clippy::too_many_arguments, reason = "one argument per tuple column")]
    fn push(
        &mut self,
        household: HouseholdId,
        object_type: &'static str,
        object_id: Uuid,
        relation: &'static str,
        subject_type: &'static str,
        subject_id: Uuid,
        subject_relation: Option<&'static str>,
    ) {
        self.household.push(household.uuid());
        self.object_type.push(object_type);
        self.object_id.push(object_id);
        self.relation.push(relation);
        self.subject_type.push(subject_type);
        self.subject_id.push(subject_id);
        self.subject_relation.push(subject_relation);
    }

    fn len(&self) -> usize {
        self.household.len()
    }

    /// Inserts everything in chunks, in instance scope (seeding bypasses `write`).
    async fn insert(self, conn: &mut PgConnection) {
        const CHUNK: usize = 50_000;
        for start in (0..self.len()).step_by(CHUNK) {
            let end = (start + CHUNK).min(self.len());
            let ids: Vec<Uuid> = (start..end).map(|_| Uuid::now_v7()).collect();
            sqlx::query(
                "INSERT INTO core.authz_tuples (id, household_id, object_type, object_id, \
                     relation, subject_type, subject_id, subject_relation) \
                 SELECT * FROM unnest($1::uuid[], $2::uuid[], $3::text[], $4::uuid[], \
                     $5::text[], $6::text[], $7::uuid[], $8::text[]) \
                 ON CONFLICT ON CONSTRAINT authz_tuples_key DO NOTHING",
            )
            .bind(ids)
            .bind(&self.household[start..end])
            .bind(&self.object_type[start..end])
            .bind(&self.object_id[start..end])
            .bind(&self.relation[start..end])
            .bind(&self.subject_type[start..end])
            .bind(&self.subject_id[start..end])
            .bind(&self.subject_relation[start..end])
            .execute(&mut *conn)
            .await
            .unwrap();
        }
    }
}

const FOLDER: &str = "perf/folder";
const GROUP: &str = "core/group";
const ACCOUNT: &str = "core/account";

/// Seeds `households` (already created) with the dataset of `size`.
pub(crate) async fn seed(db: &stube_db::Db, households: &[HouseholdId], size: Size) -> Vec<Household> {
    let mut rng = Rng::new(0x5EED_A07A);
    let mut tuples = Tuples::default();
    let mut seeded = Vec::new();
    for &h in households {
        // Account IDs are UUIDv7 (`AccountId`); the graph's shape is what is seeded.
        let accounts: Vec<Uuid> = (0..50).map(|_| Uuid::now_v7()).collect();
        let groups: Vec<Uuid> = (0..12).map(|_| rng.uuid()).collect();
        // g4..g7 nest in g0..g3, g8..g11 in g4..g7.
        for child in 4..12 {
            tuples.push(
                h,
                GROUP,
                groups[child - 4],
                "member",
                GROUP,
                groups[child],
                Some("member"),
            );
        }
        let (mut granted, mut denied) = (Vec::new(), Vec::new());
        for (i, account) in accounts.iter().enumerate() {
            let group = i % 12;
            tuples.push(h, GROUP, groups[group], "member", ACCOUNT, *account, None);
            if group % 4 == 0 {
                granted.push(*account);
            } else {
                denied.push(*account);
            }
        }
        let folders: Vec<Uuid> = (0..size.folders.max(SPINE_DEPTH + 1))
            .map(|_| rng.uuid())
            .collect();
        for depth in 1..=SPINE_DEPTH {
            tuples.push(
                h,
                FOLDER,
                folders[depth],
                "parent",
                FOLDER,
                folders[depth - 1],
                None,
            );
        }
        let tree = &folders[SPINE_DEPTH + 1..];
        for (j, folder) in tree.iter().enumerate() {
            let parent = if j < 5 { folders[0] } else { tree[(j - 5) / 5] };
            tuples.push(h, FOLDER, *folder, "parent", FOLDER, parent, None);
        }
        tuples.push(
            h,
            FOLDER,
            folders[0],
            "viewer",
            GROUP,
            groups[0],
            Some("member"),
        );
        // 2 % of the folders shared with a group of another family, or an account.
        for _ in 0..folders.len() / 50 {
            let folder = folders[SPINE_DEPTH + 1 + rng.below(folders.len() - SPINE_DEPTH - 1)];
            let relation = if rng.below(2) == 0 {
                "viewer"
            } else {
                "editor"
            };
            if rng.below(2) == 0 {
                let group = groups[1 + rng.below(3)];
                tuples.push(h, FOLDER, folder, relation, GROUP, group, Some("member"));
            } else {
                let account = accounts[rng.below(accounts.len())];
                tuples.push(h, FOLDER, folder, relation, ACCOUNT, account, None);
            }
        }
        seeded.push(Household {
            id: h,
            leaf: folders[SPINE_DEPTH],
            granted,
            denied,
        });
    }
    let mut tx = db.instance_tx().await.unwrap();
    tuples.insert(tx.conn()).await;
    tx.commit().await.unwrap();
    sqlx::query("ANALYZE core.authz_tuples")
        .execute(db.pool())
        .await
        .unwrap();
    seeded
}
