//! A copy that leaves hands its flags and album places on (change `photos-identical-once`,
//! design 5). Changes reach the copies that exist when they are made, so without this a
//! later backup would lose them with the old files.
//!
//! [`hand_over`] runs in the transaction that trashes, deletes or rewrites a copy. It only
//! adds, to live assets of the same space with the same content, and writes no
//! authorization tuple.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::{AccountId, ChangeKind, HouseholdTx, ModuleCtx, Problem};
use uuid::Uuid;

use crate::album_items::ALBUM_UPDATED;
use crate::albums::{COLLECTION, asset_id, global_id};
use crate::copies::rank;

/// The most assets one album event names; small under test so that splitting is exercised.
const EVENT_ASSETS: usize = if cfg!(test) { 2 } else { 1000 };

/// Gives the flags and album places of each of `leaving` to its twins, for those who still
/// hold the leaving copy: a copy unshared from them earlier hands them nothing.
pub(crate) async fn hand_over(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    leaving: &[Uuid],
) -> Result<(), Problem> {
    // The lateral join with `OFFSET 0` keeps the lookup by content hash whatever the
    // planner believes about the table.
    let twins: Vec<Twin> = sqlx::query_as(concat!(
        "SELECT l.id AS leaving, l.file_id AS file, l.content_blake3 AS content, \
                twin.id AS target, ",
        rank!("twin"),
        " AS rank \
           FROM m_photos.assets l CROSS JOIN LATERAL ( \
             SELECT t.id, t.state, t.origin FROM m_photos.assets t \
              WHERE t.household_id = l.household_id AND t.content_blake3 = l.content_blake3 \
                AND t.space_id = l.space_id AND t.trashed_at IS NULL AND t.id <> ALL($2) \
             OFFSET 0) twin \
          WHERE l.household_id = $1 AND l.id = ANY($2)"
    ))
    .bind(tx.household())
    .bind(leaving)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if twins.is_empty() {
        return Ok(());
    }
    flags(ctx, tx, &twins).await?;
    places(ctx, tx, leaving, &twins).await
}

/// A copy that stays, `target`, of one that leaves.
#[derive(sqlx::FromRow)]
struct Twin {
    leaving: Uuid,
    /// The leaving copy's file.
    file: Uuid,
    content: Vec<u8>,
    target: Uuid,
    rank: i32,
}

/// Assets or files to ask about, per account.
type Asked = BTreeMap<Uuid, BTreeSet<Uuid>>;

/// What is asked about an account's hold on the ids of an [`Asked`].
#[derive(Clone, Copy)]
enum Held {
    /// The asset of a copy that stays is in its library.
    Asset,
    /// It could view the file of a copy that leaves. That is what held it in the library,
    /// and unlike the asset's tuple it can still be read once the file is gone.
    File,
}

/// The `(account, id)` pairs of `asked` that hold.
async fn holding(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asked: Asked,
    what: Held,
) -> Result<HashSet<(Uuid, Uuid)>, Problem> {
    let authz = ctx.authz()?;
    let type_name = match what {
        Held::Asset => "photos/asset",
        Held::File => "files/file",
    };
    let mut held = HashSet::new();
    for (account, ids) in asked {
        let who = AccountId::from_uuid(account).map_err(|error| Problem::internal(&error))?;
        let ids: Vec<Uuid> = ids.into_iter().collect();
        for chunk in ids.chunks(MAX_BATCH) {
            let objects: Vec<ObjectRef> = chunk
                .iter()
                .map(|id| ObjectRef::new(type_name, *id))
                .collect();
            let answers = match what {
                Held::Asset => authz.check_batch_as(tx, who, "library", &objects).await?,
                Held::File => {
                    authz
                        .check_removed_batch_as(tx, who, "view", &objects)
                        .await?
                }
            };
            held.extend(
                chunk
                    .iter()
                    .zip(answers)
                    .filter(|(_, holds)| *holds)
                    .map(|(id, _)| (account, *id)),
            );
        }
    }
    Ok(held)
}

/// ORs each account's flags on a leaving copy into its flags on the twins, where the
/// account holds both.
async fn flags(ctx: &ModuleCtx, tx: &mut HouseholdTx, twins: &[Twin]) -> Result<(), Problem> {
    let of: HashMap<Uuid, Vec<Uuid>> = twins.iter().fold(HashMap::new(), |mut of, twin| {
        of.entry(twin.leaving).or_default().push(twin.target);
        of
    });
    let file_of: HashMap<Uuid, Uuid> = twins.iter().map(|t| (t.leaving, t.file)).collect();
    let flagged: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT account_id, asset_id FROM m_photos.asset_account_state \
          WHERE household_id = $1 AND asset_id = ANY($2) AND (favourite OR archived OR hidden)",
    )
    .bind(tx.household())
    .bind(of.keys().copied().collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let (mut old, mut new) = (Asked::new(), Asked::new());
    for (account, asset) in &flagged {
        old.entry(*account).or_default().insert(file_of[asset]);
        new.entry(*account).or_default().extend(&of[asset]);
    }
    let old = holding(ctx, tx, old, Held::File).await?;
    let new = holding(ctx, tx, new, Held::Asset).await?;
    let (mut accounts, mut from, mut to) = (Vec::new(), Vec::new(), Vec::new());
    for (account, asset) in flagged {
        if !old.contains(&(account, file_of[&asset])) {
            continue;
        }
        for target in &of[&asset] {
            if new.contains(&(account, *target)) {
                accounts.push(account);
                from.push(asset);
                to.push(*target);
            }
        }
    }
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state AS s \
           (household_id, asset_id, account_id, favourite, archived, hidden) \
         SELECT $1, m.target, l.account_id, bool_or(l.favourite), bool_or(l.archived), \
                bool_or(l.hidden) \
           FROM unnest($2::uuid[], $3::uuid[], $4::uuid[]) AS m(account, leaving, target) \
           JOIN m_photos.asset_account_state l \
             ON l.household_id = $1 AND l.asset_id = m.leaving AND l.account_id = m.account \
          GROUP BY m.target, l.account_id \
          ORDER BY m.target, l.account_id \
         ON CONFLICT (household_id, asset_id, account_id) DO UPDATE \
         SET favourite = s.favourite OR EXCLUDED.favourite, \
             archived = s.archived OR EXCLUDED.archived, \
             hidden = s.hidden OR EXCLUDED.hidden, \
             version = s.version + 1, updated_at = now() \
         WHERE (EXCLUDED.favourite AND NOT s.favourite) OR (EXCLUDED.archived AND NOT s.archived) \
            OR (EXCLUDED.hidden AND NOT s.hidden)",
    )
    .bind(tx.household())
    .bind(accounts)
    .bind(from)
    .bind(to)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// One adder's place for one content in one album: what leaves it, and which copy may take
/// it over.
#[derive(Default)]
struct Place {
    owner: Uuid,
    leaving: Vec<Uuid>,
    /// Copies that stay and are in the album already, ranked as listings rank them.
    present: BTreeSet<(i32, Uuid)>,
    targets: BTreeSet<(i32, Uuid)>,
}

/// Moves each leaving copy's album place to one remaining copy, per adder, if that adder holds
/// both: one they have in the album already, else the one a listing would show, which gets the
/// time of the earliest item it replaces. A cover moves with its photo, the owner's place first.
/// Only one copy per album, content and adder, so nobody can fill an album by adding copies; it
/// may pass the album's limit, since it replaces an item.
async fn places(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    leaving: &[Uuid],
    twins: &[Twin],
) -> Result<(), Problem> {
    let mut places = album_places(tx, leaving, twins).await?;
    if places.is_empty() {
        return Ok(());
    }
    let file_of: HashMap<Uuid, Uuid> = twins.iter().map(|t| (t.leaving, t.file)).collect();
    let (mut old, mut staying) = (Asked::new(), Asked::new());
    for ((_, _, adder), place) in &places {
        old.entry(*adder)
            .or_default()
            .extend(place.leaving.iter().map(|asset| file_of[asset]));
        staying.entry(*adder).or_default().extend(
            place
                .present
                .iter()
                .chain(&place.targets)
                .map(|(_, asset)| *asset),
        );
    }
    let old = holding(ctx, tx, old, Held::File).await?;
    let staying = holding(ctx, tx, staying, Held::Asset).await?;
    // The successor of each `(album, leaving)`, and the items that need a new row.
    let mut covers = BTreeMap::<(Uuid, Uuid), Uuid>::new();
    let mut inserts = Moves::default();
    for ((album, _, adder), place) in &mut places {
        place
            .leaving
            .retain(|asset| old.contains(&(*adder, file_of[asset])));
        let held = |ranked: &BTreeSet<(i32, Uuid)>| {
            ranked
                .iter()
                .map(|(_, asset)| *asset)
                .find(|asset| staying.contains(&(*adder, *asset)))
        };
        let (successor, new) = match (held(&place.present), held(&place.targets)) {
            (Some(present), _) => (present, false),
            (None, Some(target)) => (target, true),
            (None, None) => continue,
        };
        for asset in &place.leaving {
            if *adder == place.owner {
                covers.insert((*album, *asset), successor);
            } else {
                covers.entry((*album, *asset)).or_insert(successor);
            }
            if new {
                inserts.push(*album, *asset, successor, *adder);
            }
        }
    }
    let mut moves = Moves::default();
    for ((album, asset), successor) in covers {
        moves.push(album, asset, successor, Uuid::nil());
    }
    let added: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH added AS ( \
           INSERT INTO album_items (household_id, album_id, asset_id, added_by, added_at) \
           SELECT DISTINCT ON (i.album_id, m.target, i.added_by) \
                  i.household_id, i.album_id, m.target, i.added_by, i.added_at \
             FROM unnest($1::uuid[], $2::uuid[], $3::uuid[], $4::uuid[]) \
                    AS m(album, leaving, target, adder) \
             JOIN album_items i ON i.household_id = $5 AND i.album_id = m.album \
              AND i.asset_id = m.leaving AND i.added_by = m.adder \
            ORDER BY i.album_id, m.target, i.added_by, i.added_at \
           ON CONFLICT (household_id, album_id, asset_id, added_by) DO NOTHING \
           RETURNING album_id, asset_id) \
         SELECT DISTINCT album_id, asset_id FROM added ORDER BY album_id, asset_id",
    )
    .bind(&inserts.albums)
    .bind(&inserts.leaving)
    .bind(&inserts.successors)
    .bind(&inserts.adders)
    .bind(tx.household())
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    sqlx::query(
        "UPDATE albums al SET cover_asset_id = m.successor \
           FROM unnest($1::uuid[], $2::uuid[], $3::uuid[]) AS m(album, leaving, successor) \
          WHERE al.household_id = $4 AND al.id = m.album AND al.cover_asset_id = m.leaving",
    )
    .bind(&moves.albums)
    .bind(&moves.leaving)
    .bind(&moves.successors)
    .bind(tx.household())
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    announce(ctx, tx, &added).await
}

/// Parallel vectors, as `unnest` binds them.
#[derive(Default)]
struct Moves {
    albums: Vec<Uuid>,
    leaving: Vec<Uuid>,
    successors: Vec<Uuid>,
    adders: Vec<Uuid>,
}

impl Moves {
    fn push(&mut self, album: Uuid, leaving: Uuid, successor: Uuid, adder: Uuid) {
        self.albums.push(album);
        self.leaving.push(leaving);
        self.successors.push(successor);
        self.adders.push(adder);
    }
}

/// `(album, owner, adder, asset, rank, content)` of an album item.
type Item = (Uuid, Uuid, Uuid, Uuid, i32, Option<Vec<u8>>);

/// Places by album, content and adder.
type Places = BTreeMap<(Uuid, Vec<u8>, Uuid), Place>;

/// The places the `leaving` copies with a twin hold, per album, content and adder. The albums stay
/// locked until commit, as an add locks them.
async fn album_places(
    tx: &mut HouseholdTx,
    leaving: &[Uuid],
    twins: &[Twin],
) -> Result<Places, Problem> {
    let mut of: HashMap<Uuid, Vec<&Twin>> = HashMap::new();
    for twin in twins {
        of.entry(twin.leaving).or_default().push(twin);
    }
    let albums: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM albums WHERE household_id = $1 AND id IN ( \
           SELECT album_id FROM album_items WHERE household_id = $1 AND asset_id = ANY($2)) \
         ORDER BY id FOR UPDATE",
    )
    .bind(tx.household())
    .bind(of.keys().copied().collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut places = Places::new();
    if albums.is_empty() {
        return Ok(places);
    }
    let contents: BTreeSet<&[u8]> = twins.iter().map(|twin| twin.content.as_slice()).collect();
    // Items that stay count whatever their space: they show the same photo in the album.
    let items: Vec<Item> = sqlx::query_as(concat!(
        "SELECT al.id, al.owner_account, i.added_by, i.asset_id, ",
        rank!("a"),
        ", a.content_blake3 \
           FROM albums al \
           JOIN album_items i ON i.household_id = al.household_id AND i.album_id = al.id \
           JOIN m_photos.assets a ON a.household_id = i.household_id AND a.id = i.asset_id \
          WHERE al.household_id = $1 AND al.id = ANY($2) \
            AND (a.id = ANY($3) OR (a.trashed_at IS NULL AND a.content_blake3 = ANY($4)))"
    ))
    .bind(tx.household())
    .bind(&albums)
    .bind(of.keys().copied().collect::<Vec<_>>())
    .bind(
        contents
            .iter()
            .map(|hash| hash.to_vec())
            .collect::<Vec<_>>(),
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let leaving: HashSet<Uuid> = leaving.iter().copied().collect();
    let mut staying = Vec::new();
    for (album, owner, adder, asset, rank, content) in items {
        if let Some(twins) = of.get(&asset) {
            let place = places
                .entry((album, twins[0].content.clone(), adder))
                .or_default();
            place.owner = owner;
            place.leaving.push(asset);
            place
                .targets
                .extend(twins.iter().map(|twin| (twin.rank, twin.target)));
        } else if !leaving.contains(&asset) {
            staying.push((album, adder, asset, rank, content));
        }
    }
    for (album, adder, asset, rank, content) in staying {
        if let Some(place) = content.and_then(|content| places.get_mut(&(album, content, adder))) {
            place.present.insert((rank, asset));
        }
    }
    Ok(places)
}

/// Moves the revision of each album that gained `added` and tells the owner's clients to read
/// it again. Nobody did anything to the album, so there is no activity and it keeps its place
/// in the list. An event names at most [`EVENT_ASSETS`] assets.
async fn announce(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    added: &[(Uuid, Uuid)],
) -> Result<(), Problem> {
    let mut albums: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for (album, asset) in added {
        albums.entry(*album).or_default().push(asset_id(*asset)?);
    }
    if albums.is_empty() {
        return Ok(());
    }
    let revisions: Vec<(Uuid, i64)> = sqlx::query_as(
        "UPDATE albums SET revision = core.next_version(revision) WHERE household_id = $1 AND id = ANY($2) \
         RETURNING id, revision",
    )
    .bind(tx.household())
    .bind(albums.keys().copied().collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let events = ctx.events().map_err(|error| Problem::internal(&error))?;
    let mut changed = Vec::with_capacity(revisions.len());
    for (album, revision) in revisions {
        let global = global_id(album)?;
        let assets = albums.get(&album).map_or(&[][..], Vec::as_slice);
        for assets in assets.chunks(EVENT_ASSETS) {
            let data = serde_json::json!({
                "revision": revision,
                "change": "assets-added",
                "assets": assets,
            });
            events
                .publish(
                    tx,
                    NewEvent::new(ALBUM_UPDATED, global.clone(), data.to_string())
                        .subject_version(revision),
                )
                .await
                .map_err(|error| Problem::internal(&error))?;
        }
        changed.push((global, ChangeKind::Updated));
    }
    ctx.changes()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, COLLECTION, &changed)
        .await
}
