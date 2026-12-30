//! Albums (photo-albums, design D11), owner-only phase: an album is its owner's private
//! collection. Membership lives in `album_items` alone; the album's only authorization
//! tuple is its `owner`, so an album gives nobody access to a photo (design D11).

use std::collections::{HashMap, HashSet};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use stube_sdk::activity::{ActivityType, NewActivity};
use stube_sdk::authz::Authz;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::events::{EventType, NewEvent};
use stube_sdk::principal::Role;
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ChangeKind, Contributions, CoreProblem, ETag, FieldError, GlobalId, HouseholdTx, ModuleCtx,
    Principal, Problem, time::OffsetDateTime,
};
use stube_sdk::{IdempotencyCompletion, Page, PageRequest, StoredResponse, query_fingerprint};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::album_items::readable_album;
use crate::album_viewer;
use crate::copies::Listed;
use crate::library::{LIBRARY_TOO_LARGE, ensure_library_size, library_ids};

/// The event type published when an album is created.
pub(crate) const ALBUM_CREATED: &str = "dev.stube.photos.album.created";

/// A new album as its owner describes it.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewAlbum {
    /// 1 to 200 characters, trimmed.
    pub(crate) title: String,
    /// At most 2000 characters; empty when left out.
    #[serde(default)]
    pub(crate) description: Option<String>,
}

impl NewAlbum {
    /// Reads a request body, as the route and the tool both do.
    pub(crate) fn parse(body: &[u8]) -> Result<Self, Problem> {
        serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
    }
}

/// Who can view an album.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub(crate) struct PhotosAlbumAudience {
    /// Whether everyone in the household, guests aside, can.
    pub(crate) everyone: bool,
    /// The accounts that can, without the caller, `stube:core:account:<uuid>`.
    pub(crate) accounts: Vec<String>,
}

/// An album as the caller sees it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub(crate) struct Album {
    /// The global album id, `stube:photos:album:<uuid>`.
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    /// The global id of the cover asset, a photo the caller may see.
    pub(crate) cover: Option<String>,
    /// Whether `cover` is one the owner chose. False while the album shows its newest photo,
    /// also while a chosen one is out of sight. Always sent; optional so that a client can
    /// read an older server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cover_chosen: Option<bool>,
    /// `taken_desc`, `taken_asc` or `added_desc`.
    pub(crate) sort: String,
    /// Counts every change to the album.
    pub(crate) revision: i64,
    /// The caller's role: `owner`; of an album shared with them, `contributor` if they may
    /// add to it, else `viewer`.
    pub(crate) role: &'static str,
    /// The owner, `stube:core:account:<uuid>`; their name is in the household's member list.
    /// Optional for clients, which may meet a server that does not send it yet.
    pub(crate) owner: Option<String>,
    /// The server's time of this read, what `POST …/seen` takes once the album was shown.
    /// Optional for clients, which may meet a server that does not send it yet.
    #[serde(with = "stube_sdk::time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub(crate) read_at: Option<OffsetDateTime>,
    /// Who can view the album, told to whoever may add to it, so that they know whom they
    /// add for. Absent for everyone else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) audience: Option<PhotosAlbumAudience>,
    /// For who added photos to a shared album, how many of theirs others do not see.
    pub(crate) not_shown_to_others: Option<i64>,
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub(crate) created_at: OffsetDateTime,
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub(crate) updated_at: OffsetDateTime,
}

impl Album {
    /// The strong entity tag of this revision, `"<revision>"`.
    pub(crate) fn etag(&self) -> ETag {
        ETag::strong(u64::try_from(self.revision).unwrap_or_default())
    }

    /// [`Self::etag`] as a header value, for a stored replay.
    pub(crate) fn etag_text(&self) -> String {
        self.etag()
            .header_value()
            .to_str()
            .unwrap_or_default()
            .to_owned()
    }

    /// The REST path that names the album, which `201 Location` carries.
    pub(crate) fn location(&self) -> String {
        let id = self.id.rsplit(':').next().unwrap_or_default();
        format!("/api/photos/v1/albums/{id}")
    }
}

/// [`create`] in its own household transaction, as the routes and tools call it. A route
/// that holds an idempotency `completion` has the replay stored in that transaction, so the
/// album and its replay commit together or not at all.
pub(crate) async fn create_album(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    new: NewAlbum,
    completion: Option<&IdempotencyCompletion>,
) -> Result<Album, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let album = create(ctx, &mut tx, principal, new).await?;
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&album).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::CREATED.as_u16(),
            headers: vec![
                ("content-type".to_owned(), "application/json".to_owned()),
                ("location".to_owned(), album.location()),
                ("etag".to_owned(), album.etag_text()),
            ],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(album)
}

/// [`get`] in its own household transaction, as the routes and tools call it.
pub(crate) async fn get_album(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
) -> Result<Album, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let album = get(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(album)
}

pub(crate) const MAX_TITLE: usize = 200;
pub(crate) const MAX_DESCRIPTION: usize = 2000;
/// The orders an album lists its photos in; the first is the default.
pub(crate) const SORTS: [&str; 3] = ["taken_desc", "taken_asc", "added_desc"];
pub(crate) const COLLECTION: &str = "photos/albums";

/// Creates an album owned by `principal`: the row, its owner tuple, the `Create` activity,
/// the change and the event, in the caller's household transaction.
pub(crate) async fn create(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    new: NewAlbum,
) -> Result<Album, Problem> {
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    crate::state::ensure_member(principal)?;
    // An allowlist: a token that names no household role, or a guest's, cannot create.
    if !holds_role(principal) {
        return Err(forbidden());
    }
    let account = principal.account_id().ok_or_else(forbidden)?.uuid();
    let title = new.title.trim().to_owned();
    let description = new.description.unwrap_or_default();
    let mut faults = Vec::new();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        faults.push(FieldError::new(
            "/title",
            format!("a title is 1 to {MAX_TITLE} characters"),
        ));
    }
    if description.chars().count() > MAX_DESCRIPTION {
        faults.push(FieldError::new(
            "/description",
            format!("a description is at most {MAX_DESCRIPTION} characters"),
        ));
    }
    if !faults.is_empty() {
        return Err(Problem::validation(faults));
    }

    let id = Uuid::now_v7();
    let (created_at, updated_at): (OffsetDateTime, OffsetDateTime) = sqlx::query_as(
        "INSERT INTO albums (household_id, id, owner_account, title, description) \
         VALUES (core.current_household(), $1, $2, $3, $4) RETURNING created_at, updated_at",
    )
    .bind(id)
    .bind(account)
    .bind(&title)
    .bind(&description)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    crate::album_search::sync(ctx, tx, id).await?;

    let global = global_id(id)?;
    let owner = TupleWrite::permanent(TupleKey::new(
        ObjectRef::new("photos/album", id),
        "owner",
        SubjectRef::new("core/account", account),
    ));
    ctx.authz()?.write(tx, principal, &[owner], &[]).await?;
    let actor = GlobalId::from_parts("core", "account", account)
        .map_err(|error| Problem::internal(&error))?;
    ctx.activity()
        .map_err(|error| Problem::internal(&error))?
        .record(
            tx,
            NewActivity::new(ActivityType::Create, actor, global.clone()),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(
            tx,
            NewEvent::new(ALBUM_CREATED, global.clone(), r#"{"revision":1}"#).subject_version(1),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    // Last: the collection's counter stays locked until commit.
    ctx.changes()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, COLLECTION, &[(global.clone(), ChangeKind::Created)])
        .await?;

    Ok(Album {
        id: global.to_string(),
        title,
        description,
        cover: None,
        cover_chosen: Some(false),
        sort: "taken_desc".to_owned(),
        revision: 1,
        role: "owner",
        owner: Some(account_id(account)?),
        // Nobody else sees an album that was just made.
        audience: Some(PhotosAlbumAudience {
            everyone: false,
            accounts: Vec::new(),
        }),
        not_shown_to_others: None,
        read_at: Some(created_at),
        created_at,
        updated_at,
    })
}

/// The album `id` as the caller may see it: their own, or one shared with them. Anyone else,
/// and an unknown id, gets the same `404`.
pub(crate) async fn get(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<Album, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    if !holds_role(principal) {
        return Err(not_found());
    }
    let readable = readable_album(ctx, tx, principal, id, false).await?;
    let row: AlbumRow = sqlx::query_as(
        "SELECT title, description, sort, revision, created_at, updated_at, now() AS read_at \
         FROM albums WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let account = readable.account;
    let choice = visible_choices(ctx, tx, principal, &[id], account)
        .await?
        .remove(&id);
    let (cover, not_shown_to_others) =
        if readable.mine() || album_viewer::added_to(tx, id, account).await? {
            let not_shown = not_shown(ctx, tx, principal, id, readable.owner, account).await?;
            let own = cover_of(ctx, tx, principal, id, choice).await?;
            let others = album_viewer::from_others(tx, id, account).await?;
            (cover_among(tx, choice, own, &others).await?, not_shown)
        } else {
            let seen = album_viewer::from_others(tx, id, account).await?;
            (seen.first().copied(), None)
        };
    let role = role(ctx, tx, principal, id, account, readable.owner).await?;
    Ok(Album {
        id: global_id(id)?.to_string(),
        title: row.title,
        description: row.description,
        cover: cover.map(asset_id).transpose()?,
        cover_chosen: Some(is_chosen(tx, choice, cover).await?),
        sort: row.sort,
        revision: row.revision,
        role,
        owner: Some(account_id(readable.owner)?),
        audience: match role {
            "viewer" => None,
            _ => Some(audience(ctx, tx, id, account).await?),
        },
        not_shown_to_others,
        read_at: Some(row.read_at),
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

async fn role(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    owner: Uuid,
) -> Result<&'static str, Problem> {
    if account == owner {
        return Ok("owner");
    }
    let authz = ctx.authz()?;
    let object = ObjectRef::new("photos/album", album);
    let adds = authz.check(tx, principal, "add", &object).await?
        && !crate::members::owner_gone(tx, authz, album, owner).await?;
    Ok(if adds { "contributor" } else { "viewer" })
}

/// Who can view `album`, without `caller`. A share whose account has since become a guest or
/// left gives no view, so each is asked.
async fn audience(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    caller: Uuid,
) -> Result<PhotosAlbumAudience, Problem> {
    let authz = ctx.authz()?;
    let object = ObjectRef::new("photos/album", album);
    let household = SubjectRef::new("core/household", tx.household().uuid());
    let everyone = authz
        .has_subject(tx, &object, &household.clone().with_relation("edit"))
        .await?
        || authz
            .has_subject(tx, &object, &household.with_relation("view"))
            .await?;
    let named: std::collections::BTreeSet<Uuid> = authz
        .list_subjects(tx, &object, "view")
        .await?
        .into_iter()
        .filter(|subject| subject.type_name == "core/account" && subject.id != caller)
        .map(|subject| subject.id)
        .collect();
    let asked = std::slice::from_ref(&object);
    let mut accounts = Vec::with_capacity(named.len());
    for id in named {
        let account =
            stube_sdk::AccountId::from_uuid(id).map_err(|error| Problem::internal(&error))?;
        if authz.check_batch_as(tx, account, "view", asked).await? == [true] {
            accounts.push(account_id(id)?);
        }
    }
    Ok(PhotosAlbumAudience { everyone, accounts })
}

/// The cover of an album whose caller has photos of their own in it (`own` is the cover
/// among those) beside what others added: the [`visible_choices`] one if there is one, else
/// the one taken last.
async fn cover_among(
    tx: &mut HouseholdTx,
    chosen: Option<Uuid>,
    own: Option<Uuid>,
    others: &[Uuid],
) -> Result<Option<Uuid>, Problem> {
    if others.is_empty() {
        return Ok(own);
    }
    if let Some(chosen) = chosen {
        // The caller's copy first: the album lists it in place of the one someone else added.
        if let Some(own) = own {
            let content = crate::curation::content_of(tx, &[own, chosen]).await?;
            let copy = content
                .get(&own)
                .is_some_and(|key| content.get(&chosen) == Some(key));
            if own == chosen || copy {
                return Ok(Some(own));
            }
        }
        if others.contains(&chosen) {
            return Ok(Some(chosen));
        }
    }
    let candidates: Vec<Uuid> = own.into_iter().chain(others.iter().copied()).collect();
    sqlx::query_scalar(
        "SELECT id FROM assets WHERE id = ANY($1) ORDER BY taken_local DESC, id DESC LIMIT 1",
    )
    .bind(candidates)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The chosen cover of each of `albums`, only while that photo itself is in the album for
/// this caller: one they added, hold and have not hidden, or one passed on to them, not in the
/// trash either way. Any other choice counts as none, so that nothing is read from a photo
/// they cannot see, its content included.
async fn visible_choices(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    albums: &[Uuid],
    account: Uuid,
) -> Result<HashMap<Uuid, Uuid>, Problem> {
    // Each choice, whether it is theirs to see as its adder, and the still that withholds it.
    let chosen: Vec<(Uuid, Uuid, bool, Option<Uuid>)> = sqlx::query_as(concat!(
        "SELECT al.id, x.id, \
                EXISTS (SELECT 1 FROM album_items i \
                         WHERE i.album_id = al.id AND i.asset_id = x.id AND i.added_by = $2) \
                AND NOT EXISTS (SELECT 1 FROM m_photos.asset_account_state s \
                      JOIN m_photos.assets h \
                        ON h.household_id = s.household_id AND h.id = s.asset_id \
                     WHERE s.household_id = x.household_id AND s.account_id = $2 AND s.hidden \
                       AND (h.id = x.id OR h.content_blake3 = x.content_blake3)), \
                (SELECT still.id FROM m_photos.assets still \
                  WHERE still.household_id = x.household_id AND still.id = x.motion_of \
                    AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("x", "still"),
        ") \
           FROM albums al \
           JOIN assets x ON x.household_id = al.household_id AND x.id = al.cover_asset_id \
          WHERE al.id = ANY($1) AND x.trashed_at IS NULL"
    ))
    .bind(albums)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if chosen.is_empty() {
        return Ok(HashMap::new());
    }
    let asked: Vec<Uuid> = chosen.iter().map(|(album, ..)| *album).collect();
    let passed = album_viewer::from_others_in(tx, &asked, account).await?;
    let authz = ctx.authz()?;
    let mut visible = HashMap::new();
    for (album, photo, own, still) in chosen {
        let mut seen = passed.get(&album).is_some_and(|ids| ids.contains(&photo));
        if !seen && own {
            let holds = |id| ObjectRef::new("photos/asset", id);
            seen = authz.check(tx, principal, "library", &holds(photo)).await?
                && match still {
                    Some(still) => !authz.check(tx, principal, "library", &holds(still)).await?,
                    None => true,
                };
        }
        if seen {
            visible.insert(album, photo);
        }
    }
    Ok(visible)
}

/// Whether the photo shown as the cover is the chosen one, or an identical copy that stands in
/// for it. `chosen` is one of [`visible_choices`].
async fn is_chosen(
    tx: &mut HouseholdTx,
    chosen: Option<Uuid>,
    shown: Option<Uuid>,
) -> Result<bool, Problem> {
    let (Some(chosen), Some(shown)) = (chosen, shown) else {
        return Ok(false);
    };
    if chosen == shown {
        return Ok(true);
    }
    let content = crate::curation::content_of(tx, &[shown, chosen]).await?;
    Ok(content
        .get(&shown)
        .is_some_and(|key| content.get(&chosen) == Some(key)))
}

pub(crate) fn account_id(account: Uuid) -> Result<String, Problem> {
    GlobalId::from_parts("core", "account", account)
        .map(|id| id.to_string())
        .map_err(|error| Problem::internal(&error))
}

/// How many of the photos `account` added and sees in a shared album others do not, worked
/// out from their rights now rather than the grants the curation check has written so far.
/// Nothing for an album nobody else can see, or a library too large to list.
async fn not_shown(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    owner: Uuid,
    account: Uuid,
) -> Result<Option<i64>, Problem> {
    let authz = ctx.authz()?;
    if account == owner && !crate::curation::shared(tx, authz, album, owner).await? {
        return Ok(None);
    }
    let library = match library_ids(tx, authz, principal, library_limit(ctx)?).await {
        Ok(library) => library,
        Err(problem) if problem.type_uri() == LIBRARY_TOO_LARGE => return Ok(None),
        Err(problem) => return Err(problem),
    };
    let listed = crate::copies::listed(tx, authz, principal, &library).await?;
    let own = held_items(tx, &[album], account, &listed, &HashMap::new())
        .await?
        .remove(&album)
        .map_or(0, |held| held.count);
    let passed = crate::curation::passed_on_by(tx, authz, album, owner, account).await?;
    let seen = album_viewer::visible(tx, album, &passed).await?.count();
    Ok(Some((own - seen).max(0)))
}

/// How many of an album's items `get` checks one at a time before it lists the library.
const COVER_PROBE: usize = 64;

/// The cover of one album for `principal`, without listing the library: the explicit cover
/// if it is a live item that `principal` has not hidden (design D8), then the newest live items
/// by `taken_local`, the greater id first on a tie, each checked for `library` in turn. A Live
/// Photo clip whose still the caller holds is not an asset of its own, so it costs a second
/// check, on the still, and is skipped. The probe makes at most [`COVER_PROBE`] checks, and
/// never decides a clip from a partial check. Past that, the library is listed and the cover
/// chosen as [`held_items`] does.
///
/// After [`COVER_PROBE`] checks without a cover, if the caller's library exceeds
/// `max_library_set`, `get` returns `cover: null` even when a later item is accessible; this
/// is an exception to D11's newest-item default. Every other failure, of authorization or the
/// database, is returned.
async fn cover_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    chosen: Option<Uuid>,
) -> Result<Option<Uuid>, Problem> {
    let authz = ctx.authz()?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?
        .uuid();
    // `pair_still` is the live still that withholds a clip, if its pair holds.
    let items: Vec<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(concat!(
        "SELECT x.id, CASE WHEN x.motion_of IS NOT NULL AND EXISTS ( \
                SELECT 1 FROM m_photos.assets still \
                 WHERE still.household_id = x.household_id AND still.id = x.motion_of \
                   AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("x", "still"),
        ") THEN x.motion_of END AS pair_still, COALESCE(x.id = a.cover_asset_id, false) \
         FROM (SELECT household_id, album_id, asset_id FROM album_items \
                WHERE album_id = $1 AND added_by = $3) i \
         JOIN albums a ON a.household_id = i.household_id AND a.id = i.album_id \
         JOIN assets x ON x.household_id = i.household_id AND x.id = i.asset_id \
         WHERE x.trashed_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM m_photos.asset_account_state s \
                            WHERE s.household_id = x.household_id AND s.asset_id = x.id \
                              AND s.account_id = $3 AND s.hidden) \
         ORDER BY COALESCE(x.id = a.cover_asset_id, false) DESC, x.taken_local DESC, x.id DESC \
         LIMIT $2"
    ))
    .bind(album)
    .bind(i64::try_from(COVER_PROBE).unwrap_or(i64::MAX))
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if let Some(chosen) = chosen
        && let Some(stand_in) =
            stand_in_for_chosen(ctx, tx, principal, album, account, chosen).await?
    {
        return Ok(Some(stand_in));
    }
    let mut checks = 0;
    let mut examined = true;
    'probe: for (id, pair_still, explicit) in &items {
        for (n, object) in [Some(*id), *pair_still].into_iter().flatten().enumerate() {
            if checks == COVER_PROBE {
                examined = false;
                break 'probe;
            }
            checks += 1;
            let held = authz
                .check(
                    tx,
                    principal,
                    "library",
                    &ObjectRef::new("photos/asset", object),
                )
                .await?;
            // An unheld item is passed over; a held still withholds its clip.
            if held == (n == 1) {
                continue 'probe;
            }
        }
        let cover = cover_for(ctx, tx, principal, album, account, *id, *explicit).await?;
        if cover.is_some() {
            return Ok(cover);
        }
    }
    if examined && items.len() < COVER_PROBE {
        return Ok(None);
    }
    match library_ids(tx, authz, principal, library_limit(ctx)?).await {
        Ok(library) => {
            let listed = crate::copies::listed(tx, authz, principal, &library).await?;
            let choices = chosen.map(|chosen| (album, chosen)).into_iter().collect();
            Ok(held_items(tx, &[album], account, &listed, &choices)
                .await?
                .remove(&album)
                .and_then(|held| held.cover))
        }
        Err(problem) if problem.type_uri() == LIBRARY_TOO_LARGE => Ok(None),
        Err(problem) => Err(problem),
    }
}

/// Which albums a list shows: the caller's own, those shared with them, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AlbumFilter {
    Owned,
    Shared,
    All,
}

impl AlbumFilter {
    fn parse(filter: Option<&str>) -> Result<Self, Problem> {
        match filter {
            None | Some("owned") => Ok(Self::Owned),
            Some("shared") => Ok(Self::Shared),
            Some("all") => Ok(Self::All),
            Some(_) => Err(Problem::validation([FieldError::new(
                "/filter",
                "one of owned, shared, all",
            )])),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Owned => "owned",
            Self::Shared => "shared",
            Self::All => "all",
        }
    }
}

/// The `filter`, `cursor` and `limit` parameters of the list.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct AlbumsQuery {
    /// `owned` (the default), `shared` or `all`.
    pub(crate) filter: Option<String>,
    #[serde(flatten)]
    pub(crate) page: PageRequest,
}

/// One album in a list.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub(crate) struct PhotosAlbumSummary {
    /// The global album id, `stube:photos:album:<uuid>`.
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    /// The photos in the album the caller may see that are not in the trash.
    pub(crate) count: i64,
    /// The global id of the cover asset; see [`held_items`].
    pub(crate) cover: Option<String>,
    /// The caller's role: `owner`, `contributor` or `viewer`.
    pub(crate) role: &'static str,
    /// The owner, `stube:core:account:<uuid>`; optional as on [`Album`].
    pub(crate) owner: Option<String>,
    /// Whether anyone but the owner can see the album.
    pub(crate) shared: bool,
    /// Whether an album shared with the caller was never opened by them.
    /// Optional for clients, as on [`Album::owner`].
    pub(crate) never_opened: Option<bool>,
    /// How many photos others added that the caller has not seen, up to 100. Optional for
    /// clients, as on [`Album::owner`].
    pub(crate) new_count: Option<i64>,
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub(crate) updated_at: OffsetDateTime,
}

const LIST_OP: &str = "photos.albums.list";

#[derive(Serialize, Deserialize)]
struct AlbumCursor {
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    updated_at: OffsetDateTime,
    id: Uuid,
}

/// [`list`] in its own household transaction, as the routes and tools call it.
pub(crate) async fn list_albums(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    query: &AlbumsQuery,
) -> Result<Page<PhotosAlbumSummary>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let page = list(ctx, &mut tx, principal, query, library_limit(ctx)?).await?;
    tx.commit().await?;
    Ok(page)
}

/// The caller's albums and those shared with them, as `filter` asks, newest change first, with
/// the count and cover the caller sees of each.
///
/// A reader needs a non-guest household role and, for another's album, album `view` (the ids
/// come from `list_objects`). A caller without the role gets an empty page before
/// any query, so no title, count or cover reaches them. `max_set` caps both the viewable
/// albums and the library, and past it the answer is `503 library-too-large`.
pub(crate) async fn list(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    query: &AlbumsQuery,
    max_set: u32,
) -> Result<Page<PhotosAlbumSummary>, Problem> {
    crate::state::ensure_member(principal)?;
    let filter = AlbumFilter::parse(query.filter.as_deref())?;
    let empty = || Page {
        items: Vec::new(),
        next_cursor: None,
    };
    let Some(account) = principal.account_id().map(|account| account.uuid()) else {
        return Ok(empty());
    };
    if !holds_role(principal) {
        return Ok(empty());
    }
    let fingerprint = query_fingerprint(&serde_json::json!({ "filter": filter.name() }))?;
    let after: Option<AlbumCursor> = query
        .page
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx
                .cursors()
                .open(principal, LIST_OP, fingerprint, cursor)?;
            serde_json::from_value(keyset).map_err(|error| {
                Problem::validation([FieldError::new("/cursor", error.to_string())])
            })
        })
        .transpose()?;
    let limit = i64::from(query.page.limit());
    let viewable = viewable_albums(tx, ctx.authz()?, principal, max_set).await?;
    let mut rows: Vec<ListRow> = sqlx::query_as(
        "SELECT id, owner_account, title, description, updated_at FROM albums \
         WHERE ((owner_account = $1 AND $6 AND ($2::uuid[] IS NULL OR id = ANY($2))) \
             OR (owner_account <> $1 AND $7 AND id = ANY($2))) \
           AND ($3::timestamptz IS NULL OR (updated_at, id) < ($3, $4)) \
         ORDER BY updated_at DESC, id DESC LIMIT $5",
    )
    .bind(account)
    .bind(viewable)
    .bind(after.as_ref().map(|after| after.updated_at))
    .bind(after.as_ref().map(|after| after.id))
    .bind(limit + 1)
    .bind(filter != AlbumFilter::Shared)
    .bind(filter != AlbumFilter::Owned)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let has_more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
    if has_more {
        rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    }
    let next_cursor = match rows.last() {
        Some(last) if has_more => {
            let keyset = serde_json::to_value(AlbumCursor {
                updated_at: last.updated_at,
                id: last.id,
            })
            .map_err(|error| Problem::internal(&error))?;
            Some(
                ctx.cursors()
                    .seal(principal, LIST_OP, fingerprint, &keyset)?,
            )
        }
        _ => None,
    };
    if rows.is_empty() {
        return Ok(empty());
    }
    let items = summaries_of(ctx, tx, principal, account, rows, max_set).await?;
    Ok(Page { items, next_cursor })
}

/// The summary of each of `rows` as `account` sees it: of their own albums what they hold, of
/// one shared with them what is passed on.
async fn summaries_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    account: Uuid,
    rows: Vec<ListRow>,
    max_set: u32,
) -> Result<Vec<PhotosAlbumSummary>, Problem> {
    // Albums the caller's library counts towards: their own and those they added to.
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let added = album_viewer::added_among(tx, &ids, account).await?;
    let (reads, others_only): (Vec<Uuid>, Vec<Uuid>) =
        rows.iter().map(|row| row.id).partition(|id| {
            added.contains(id)
                || rows
                    .iter()
                    .any(|row| row.id == *id && row.owner_account == account)
        });
    let choices = visible_choices(ctx, tx, principal, &reads, account).await?;
    let (listed, mut held) = if reads.is_empty() {
        (None, HashMap::new())
    } else {
        let library = library_ids(tx, ctx.authz()?, principal, max_set).await?;
        let listed = crate::copies::listed(tx, ctx.authz()?, principal, &library).await?;
        let held = held_items(tx, &reads, account, &listed, &choices).await?;
        (Some(listed), held)
    };
    let visits = crate::album_visits::visits(tx, account, &ids).await?;
    // The photos of the whole page at once: album by album is seconds with many albums.
    let mut shown = album_viewer::shown_in(tx, &reads, account, listed.as_deref()).await?;
    let mut viewed = album_viewer::from_others_in(tx, &others_only, account).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mine = row.owner_account == account;
        let looked_at = visits.get(&row.id).copied();
        let (held, shared, others) = if reads.contains(&row.id) {
            let own = held.remove(&row.id).unwrap_or_default();
            let shown = shown.remove(&row.id).unwrap_or_default();
            let others = &shown.ids[shown.own..];
            let chosen = choices.get(&row.id).copied();
            let cover = cover_among(tx, chosen, own.cover, others).await?;
            let count = i64::try_from(shown.ids.len()).unwrap_or(i64::MAX);
            let shared = !mine
                || crate::curation::shared(tx, ctx.authz()?, row.id, row.owner_account).await?;
            (Held { count, cover }, shared, others.to_vec())
        } else {
            let seen = viewed.remove(&row.id).unwrap_or_default();
            let held = Held {
                count: i64::try_from(seen.len()).unwrap_or(i64::MAX),
                cover: seen.first().copied(),
            };
            (held, true, seen)
        };
        let never_opened = !mine && looked_at.is_none();
        let new_count = if never_opened || !shared {
            0
        } else {
            crate::album_visits::added_since(tx, row.id, account, looked_at, &others).await?
        };
        items.push(PhotosAlbumSummary {
            id: global_id(row.id)?.to_string(),
            title: row.title,
            description: row.description,
            count: held.count,
            cover: held.cover.map(asset_id).transpose()?,
            role: role(ctx, tx, principal, row.id, account, row.owner_account).await?,
            owner: Some(account_id(row.owner_account)?),
            shared,
            never_opened: Some(never_opened),
            new_count: Some(new_count),
            updated_at: row.updated_at,
        });
    }
    Ok(items)
}

/// The albums the caller holds `view` on, or `None` when authorization grants all of them
/// (no rule does today, so the owner row alone then limits a list).
async fn viewable_albums(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    max: u32,
) -> Result<Option<Vec<Uuid>>, Problem> {
    let mut cursor = None;
    let mut ids = Vec::new();
    loop {
        let page = authz
            .list_objects(
                tx,
                principal,
                "view",
                "photos/album",
                cursor.as_deref(),
                500,
            )
            .await
            .map_err(Problem::from)?;
        if page.all_objects {
            return Ok(None);
        }
        ids.extend(page.items);
        ensure_library_size(ids.len(), max)?;
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => return Ok(Some(ids)),
        }
    }
}

#[derive(sqlx::FromRow)]
struct ListRow {
    id: Uuid,
    owner_account: Uuid,
    title: String,
    description: String,
    updated_at: OffsetDateTime,
}

/// What the caller holds of one album.
#[derive(Debug, Default, sqlx::FromRow)]
struct Held {
    count: i64,
    cover: Option<Uuid>,
}

/// An album's explicit cover and its items, newest first.
#[derive(Default)]
struct Members {
    cover: Option<Uuid>,
    items: Vec<(Uuid, i32)>,
}

/// The count and cover of each of `albums` over the photos the caller lists. An item counts
/// if it is held, not in the trash, not a Live Photo clip that its still withholds and not a
/// photo `listed` marks hidden (design D8), and copies of one photo count once, as in the
/// timeline. The cover is the photo `choices` names for the album when it is one of those,
/// and otherwise the one with the latest `taken_local`, the greater id breaking a tie; an
/// album with none has no cover.
async fn held_items(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
    account: Uuid,
    listed: &Listed,
    choices: &HashMap<Uuid, Uuid>,
) -> Result<HashMap<Uuid, Held>, Problem> {
    let rows: Vec<(Uuid, Uuid, i32)> = sqlx::query_as(concat!(
        "SELECT al.id, a.id, ",
        crate::copies::rank!("a"),
        " \
           FROM albums al \
           JOIN (SELECT household_id, album_id, asset_id FROM album_items \
                  WHERE album_id = ANY($1) AND added_by = $2) i \
             ON i.household_id = al.household_id AND i.album_id = al.id \
           JOIN assets a ON a.household_id = i.household_id AND a.id = i.asset_id \
          WHERE al.id = ANY($1) AND a.trashed_at IS NULL \
          ORDER BY a.taken_local DESC, a.id DESC"
    ))
    .bind(albums)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut albums: HashMap<Uuid, Members> = HashMap::new();
    for (album, id, rank) in rows {
        let members = albums.entry(album).or_default();
        members.cover = choices.get(&album).copied();
        members.items.push((id, rank));
    }
    let mut held = HashMap::new();
    for (album, members) in albums {
        let shown: HashSet<Uuid> = listed
            .among(members.items.iter().copied())
            .ids
            .into_iter()
            .collect();
        let mut explicit = members.cover.and_then(|explicit| {
            let wanted = listed.shown_of(explicit);
            shown
                .iter()
                .find(|id| listed.shown_of(**id) == wanted)
                .copied()
        });
        if explicit.is_none()
            && let Some(chosen) = members.cover
        {
            explicit = own_copy(tx, chosen, &members.items, &shown).await?;
        }
        let cover = explicit.or_else(|| {
            members
                .items
                .iter()
                .map(|(id, _)| *id)
                .find(|id| shown.contains(id))
        });
        let count = i64::try_from(shown.len()).unwrap_or(i64::MAX);
        held.insert(album, Held { count, cover });
    }
    Ok(held)
}

/// The caller's photo that stands for a chosen cover someone else added: the same content,
/// picked as [`cover_for`] picks.
async fn own_copy(
    tx: &mut HouseholdTx,
    chosen: Uuid,
    items: &[(Uuid, i32)],
    shown: &HashSet<Uuid>,
) -> Result<Option<Uuid>, Problem> {
    if items.iter().any(|(id, _)| *id == chosen) {
        return Ok(None);
    }
    let ids: Vec<Uuid> = shown.iter().copied().chain([chosen]).collect();
    let content = crate::curation::content_of(tx, &ids).await?;
    let Some(wanted) = content.get(&chosen) else {
        return Ok(None);
    };
    Ok(items
        .iter()
        .filter(|(id, _)| shown.contains(id) && content.get(id) == Some(wanted))
        .min_by_key(|(id, rank)| (*rank, *id))
        .map(|(id, _)| *id))
}

/// The caller's own copy of the chosen cover, when the chosen one is someone else's.
/// `chosen` is one of [`visible_choices`].
async fn stand_in_for_chosen(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    chosen: Uuid,
) -> Result<Option<Uuid>, Problem> {
    let copy = cover_for(ctx, tx, principal, album, account, chosen, true).await?;
    let Some(copy) = copy.filter(|copy| *copy != chosen) else {
        return Ok(None);
    };
    let object = ObjectRef::new("photos/asset", copy);
    let held = ctx
        .authz()?
        .check(tx, principal, "library", &object)
        .await?;
    Ok(held.then_some(copy))
}

/// The cover `candidate` stands for in `album`, by the rules of [`held_items`] but looking
/// only at its copies. Nothing when its photo is hidden, or when a copy later in the probe's
/// order stands for it; an explicit cover stands for its photo whatever the order.
async fn cover_for(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    candidate: Uuid,
    explicit: bool,
) -> Result<Option<Uuid>, Problem> {
    let copies: Vec<Uuid> = crate::copies::copies_of(tx, ctx.authz()?, principal, &[candidate])
        .await?
        .into_values()
        .flatten()
        .collect();
    let (hidden, shown): (bool, Option<Uuid>) = sqlx::query_as(concat!(
        "SELECT EXISTS (SELECT 1 FROM m_photos.asset_account_state \
                         WHERE asset_id = ANY($2) AND account_id = $3 AND hidden), \
           (SELECT a.id FROM album_items i JOIN assets a \
              ON a.household_id = i.household_id AND a.id = i.asset_id \
             WHERE i.album_id = $1 AND i.added_by = $3 AND a.id = ANY($2) \
               AND a.trashed_at IS NULL \
             ORDER BY ",
        crate::copies::rank!("a"),
        ", a.id LIMIT 1)"
    ))
    .bind(album)
    .bind(&copies)
    .bind(account)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(shown.filter(|shown| !hidden && (explicit || *shown == candidate)))
}

pub(crate) fn asset_id(id: Uuid) -> Result<String, Problem> {
    GlobalId::from_parts("photos", "asset", id)
        .map(|id| id.to_string())
        .map_err(|error| Problem::internal(&error))
}

/// Whether the caller holds a household role that may use albums: not a guest, not roleless.
pub(crate) fn holds_role(principal: &Principal) -> bool {
    matches!(
        principal.membership_role(),
        Some(Role::Owner | Role::Admin | Role::Member)
    )
}

fn library_limit(ctx: &ModuleCtx) -> Result<u32, Problem> {
    Ok(crate::http::config(ctx)?.max_library_set)
}

#[derive(sqlx::FromRow)]
struct AlbumRow {
    title: String,
    description: String,
    sort: String,
    revision: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    read_at: OffsetDateTime,
}

pub(crate) fn global_id(id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("photos", "album", id).map_err(|error| Problem::internal(&error))
}

/// Declares the album event type.
pub(crate) fn contribute(contributions: &mut Contributions) {
    contributions.add(EventType::new(ALBUM_CREATED));
    contributions.add(EventType::new(crate::album_items::ALBUM_UPDATED));
    contributions.add(EventType::new(crate::album_delete::ALBUM_DELETED));
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use sqlx::AssertSqlSafe;
    use stube_sdk::activity::{
        Activity, ActivityError, ActivityType, FeedPage, FeedQuery, NewActivity,
    };
    use stube_sdk::authz::{
        Access, Authz, AuthzError, ListedObjects, ObjectRef, SubjectRef, TupleKey, TupleWrite,
    };
    use stube_sdk::changes::{ChangeFilter, ChangeKind, ChangeSet, Changes, SyncState};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::household_modules::HouseholdModules;
    use stube_sdk::principal::{Jti, PrincipalKind};
    use stube_sdk::problem::CoreProblem;
    use stube_sdk::{
        BoxFuture, Capability, GlobalId, HouseholdId, Manifest, ModuleCtx, Principal, Problem,
    };
    use uuid::Uuid;

    use super::{ALBUM_CREATED, Album, AlbumsQuery, NewAlbum, create, get, list};
    use crate::http::tests::asset;
    use crate::ingest::tests::EventRecorder;
    use crate::test_support::{begin, household, member, migrated};

    #[derive(Debug, Default)]
    pub(crate) struct ActivityRecorder(pub(crate) Mutex<Vec<NewActivity>>);

    impl Activity for ActivityRecorder {
        fn record<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            activity: NewActivity,
        ) -> BoxFuture<'a, Result<Uuid, ActivityError>> {
            Box::pin(async move {
                self.0.lock().unwrap().push(activity);
                Ok(Uuid::now_v7())
            })
        }

        fn feed<'a>(
            &'a self,
            _: &'a Principal,
            _: FeedQuery,
        ) -> BoxFuture<'a, Result<FeedPage, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) })
        }
    }

    type Recorded = Vec<(String, Vec<(GlobalId, ChangeKind)>)>;

    #[derive(Debug, Default)]
    pub(crate) struct ChangesRecorder(pub(crate) Mutex<Recorded>);

    impl Changes for ChangesRecorder {
        fn record<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            collection: &'a str,
            changes: &'a [(GlobalId, ChangeKind)],
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async move {
                self.0
                    .lock()
                    .unwrap()
                    .push((collection.to_owned(), changes.to_vec()));
                Ok(())
            })
        }

        fn state<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
        ) -> BoxFuture<'a, Result<SyncState, Problem>> {
            Box::pin(async { Ok(SyncState::new("s")) })
        }

        fn since<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a SyncState,
            _: u32,
            _: &'a dyn ChangeFilter,
        ) -> BoxFuture<'a, Result<ChangeSet, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::CannotCalculateChanges)) })
        }
    }

    #[derive(Debug, Clone, Copy)]
    struct AllEnabled;

    impl HouseholdModules for AllEnabled {
        fn is_enabled<'a>(
            &'a self,
            _: HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            Box::pin(async { Ok(true) })
        }

        fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(BTreeSet::new()) })
        }
    }

    pub(crate) struct Harness {
        pub(crate) ctx: ModuleCtx,
        pub(crate) authz: Arc<dyn Authz>,
        pub(crate) events: Arc<EventRecorder>,
        pub(crate) activity: Arc<ActivityRecorder>,
        pub(crate) changes: Arc<ChangesRecorder>,
        /// The album documents and removals the index was asked to queue.
        pub(crate) search: Arc<crate::search::tests::Queue>,
    }

    pub(crate) fn harness(db: &stube_db::Db) -> Harness {
        harness_with(db, serde_json::json!({}), |authz| authz)
    }

    /// The harness with `content` as the module's view of Files' bytes.
    pub(crate) fn harness_content(
        db: &stube_db::Db,
        content: Arc<dyn stube_sdk::content::Content>,
    ) -> Harness {
        build_harness(db, serde_json::json!({}), |authz| authz, Some(content))
    }

    fn harness_with(
        db: &stube_db::Db,
        config: serde_json::Value,
        wrap: fn(Arc<dyn Authz>) -> Arc<dyn Authz>,
    ) -> Harness {
        build_harness(db, config, wrap, None)
    }

    fn build_harness(
        db: &stube_db::Db,
        config: serde_json::Value,
        wrap: fn(Arc<dyn Authz>) -> Arc<dyn Authz>,
        content: Option<Arc<dyn stube_sdk::content::Content>>,
    ) -> Harness {
        let capabilities: &'static [Capability] = if content.is_some() {
            &[
                Capability::Db,
                Capability::Events,
                Capability::Authz,
                Capability::Activity,
                Capability::Jobs,
                Capability::Search,
                Capability::Blobs,
                Capability::Notify,
            ]
        } else {
            &[
                Capability::Db,
                Capability::Events,
                Capability::Authz,
                Capability::Activity,
                Capability::Jobs,
                Capability::Search,
                Capability::Notify,
            ]
        };
        let manifest = Manifest::new("photos", "0.1.0").capabilities(capabilities);
        let search = Arc::new(crate::search::tests::Queue::default());
        let jobs: Arc<dyn stube_sdk::jobs::Jobs> =
            Arc::new(crate::extract::tests::JobsRecorder::default());
        let authz: Arc<dyn Authz> = wrap(Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(crate::test_support::engine()),
            "photos",
        )));
        let events = Arc::new(EventRecorder::default());
        let activity = Arc::new(ActivityRecorder::default());
        let changes = Arc::new(ChangesRecorder::default());
        let events_service: Arc<dyn stube_sdk::events::Events> = events.clone();
        let activity_service: Arc<dyn Activity> = activity.clone();
        let changes_service: Arc<dyn Changes> = changes.clone();
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let mut builder = ModuleCtxBuilder::new(&manifest, config, metrics);
        if let Some(content) = content {
            builder = builder
                .service::<dyn stube_sdk::Blobs>(
                    Capability::Blobs,
                    Arc::new(crate::http::tests::TestBlobs),
                )
                .content(content);
        }
        let ctx = builder
            .service(Capability::Authz, Arc::clone(&authz))
            .service(Capability::Events, events_service)
            .service(Capability::Jobs, jobs)
            .activity(activity_service)
            .changes(changes_service)
            .search(search.clone())
            .notify(Arc::new(crate::album_notices::tests::Inbox::default()))
            .tx_source(Arc::new(
                stube_db::ModuleTxSource::new(db.clone(), crate::MODULE_ID).unwrap(),
            ))
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(AllEnabled))
            .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::new(
                stube_db::sealer::PgSealer::new(stube_db::sealer::KeyRing::generate(1).unwrap().0),
            ))))
            .build()
            .unwrap();
        Harness {
            ctx,
            authz,
            events,
            activity,
            changes,
            search,
        }
    }

    pub(crate) fn new_album(title: &str) -> NewAlbum {
        NewAlbum {
            title: title.to_owned(),
            description: None,
        }
    }

    pub(crate) fn id_of(album: &Album) -> Uuid {
        album.id.parse::<GlobalId>().unwrap().uuid()
    }

    pub(crate) fn status(problem: &Problem) -> u16 {
        problem.status().as_u16()
    }

    use stube_sdk::HouseholdTx;

    #[tokio::test]
    async fn create_makes_owner_and_activity() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let album = create(&h.ctx, &mut tx, &owner, new_album("  Summer  "))
            .await
            .unwrap();

        assert_eq!(album.title, "Summer");
        assert_eq!(album.revision, 1);
        assert_eq!(album.role, "owner");
        let object = ObjectRef::new("photos/album", id_of(&album));
        assert!(
            h.authz
                .check(&mut tx, &owner, "delete", &object)
                .await
                .unwrap()
        );
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM albums WHERE id = $1")
            .bind(id_of(&album))
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(rows, 1);
        let activities = h.activity.0.lock().unwrap();
        assert_eq!(activities.len(), 1);
        assert_eq!(activities[0].kind, ActivityType::Create);
        assert_eq!(activities[0].object.uuid(), id_of(&album));
        assert_eq!(
            activities[0].actor.uuid(),
            owner.account_id().unwrap().uuid()
        );
        let changes = h.changes.0.lock().unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].0, "photos/albums");
        assert_eq!(changes[0].1.len(), 1);
        assert_eq!(changes[0].1[0].1, ChangeKind::Created);
        let events = h.events.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].type_, ALBUM_CREATED);
        assert_eq!(events[0].subject.uuid(), id_of(&album));
    }

    #[tokio::test]
    async fn guest_create_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let guest = member(db, home, "guest").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = create(&h.ctx, &mut tx, &guest, new_album("Mine"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
        assert!(h.events.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn link_principal_create_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("link"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_household_id(home);
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = create(&h.ctx, &mut tx, &link, new_album("Mine"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
        drop(owner);
    }

    #[tokio::test]
    async fn blank_title_is_validation_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);

        for (new, pointer) in [
            (new_album("   "), "/title"),
            (new_album(&"t".repeat(201)), "/title"),
            (
                NewAlbum {
                    title: "ok".to_owned(),
                    description: Some("d".repeat(2001)),
                },
                "/description",
            ),
        ] {
            let mut tx = begin(db, home).await;
            let problem = create(&h.ctx, &mut tx, &owner, new).await.unwrap_err();
            assert_eq!(status(&problem), 400);
            let body = serde_json::to_string(&problem).unwrap();
            assert!(body.contains(pointer), "{body}");
        }
        assert!(h.events.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn owner_gets_album() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let made = create(&h.ctx, &mut tx, &owner, new_album("Summer"))
            .await
            .unwrap();

        let got = get(&h.ctx, &mut tx, &owner, id_of(&made)).await.unwrap();

        assert_eq!(got.id, made.id);
        assert_eq!(got.title, "Summer");
        assert_eq!(got.description, "");
        assert_eq!(got.cover, None);
        assert_eq!(got.sort, "taken_desc");
        assert_eq!(got.role, "owner");
    }

    async fn made_by_owner(
        h: &Harness,
        db: &stube_db::Db,
        home: HouseholdId,
        owner: &Principal,
    ) -> Uuid {
        let mut tx = begin(db, home).await;
        let album = create(&h.ctx, &mut tx, owner, new_album("Private"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id_of(&album)
    }

    #[tokio::test]
    async fn admin_private_album_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let mut tx = begin(db, home).await;

        let problem = get(&h.ctx, &mut tx, &admin, id).await.unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn other_member_get_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let guest = member(db, home, "guest").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;

        for who in [&other, &guest] {
            let mut tx = begin(db, home).await;
            let problem = get(&h.ctx, &mut tx, who, id).await.unwrap_err();
            assert_eq!(status(&problem), 404);
        }
    }

    #[tokio::test]
    async fn cross_household_get_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let a = household(db, "A").await;
        let b = household(db, "B").await;
        let owner = member(db, a, "member").await;
        let stranger = member(db, b, "owner").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, a, &owner).await;
        let mut tx = begin(db, b).await;

        let problem = get(&h.ctx, &mut tx, &stranger, id).await.unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn unknown_album_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = get(&h.ctx, &mut tx, &owner, Uuid::now_v7())
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    /// The permission gate behind the feed: the activity names the album, and the core
    /// shows it only to a viewer who holds `view` on that object, which is the owner's
    /// alone. This does not read the feed;
    /// `album_create_activity_hidden_from_other_member_and_admin_in_feed` in
    /// `server/crates/stube/tests/photos_albums.rs` reads the real feed.
    #[tokio::test]
    async fn activity_target_gate_denies_other_member_and_admin() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let named = h.activity.0.lock().unwrap()[0].object.uuid();
        assert_eq!(named, id);
        let mut tx = begin(db, home).await;
        let object = ObjectRef::new("photos/album", named);

        assert!(
            h.authz
                .check(&mut tx, &owner, "view", &object)
                .await
                .unwrap()
        );
        for who in [&other, &admin] {
            assert!(!h.authz.check(&mut tx, who, "view", &object).await.unwrap());
        }
    }

    /// The permission gate behind `/changes`: the change names the album, and the core
    /// folds it into a delta only for a viewer who holds `view` on that object. This does
    /// not read a delta; `album_change_hidden_from_other_member_and_admin_in_changes` in
    /// `server/crates/stube/tests/photos_albums.rs` reads the real change log through the
    /// production filter.
    #[tokio::test]
    async fn change_target_gate_denies_other_member_and_admin() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let changed = h.changes.0.lock().unwrap()[0].1[0].0.uuid();
        assert_eq!(changed, id);
        let mut tx = begin(db, home).await;
        let object = ObjectRef::new("photos/album", changed);

        for who in [&other, &admin] {
            assert!(!h.authz.check(&mut tx, who, "view", &object).await.unwrap());
        }
    }

    #[tokio::test]
    async fn forced_rls_blocks_other_household_rows() {
        let test_db = migrated().await;
        let db = test_db.db();
        let a = household(db, "A").await;
        let b = household(db, "B").await;
        let owner = member(db, a, "member").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, a, &owner).await;
        let mut tx = begin(db, a).await;
        let asset = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO assets (household_id, id, file_id, content_version, origin, kind, \
             media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source) VALUES (core.current_household(), $1, $1, 1, 'managed', 'photo', \
             'image/jpeg', 4, 'a.jpg', 'Photos', 'pending', now(), now(), 'mtime')",
        )
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
             VALUES (core.current_household(), $1, $2, $3)",
        )
        .bind(id)
        .bind(asset)
        .bind(owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = begin(db, b).await;
        for table in ["albums", "album_items"] {
            let seen: i64 =
                sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            assert_eq!(seen, 0, "{table}");
        }
        let updated = sqlx::query("UPDATE albums SET title = 'x' WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(updated, 0);
        let forged = sqlx::query(
            "INSERT INTO albums (household_id, id, owner_account, title) \
             VALUES ($1, $2, $2, 'x')",
        )
        .bind(a.uuid())
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await;
        assert!(forged.is_err());
    }

    #[tokio::test]
    async fn owner_tuple_only() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let mut tx = begin(db, home).await;

        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT relation, subject_type, subject_id::text FROM core.authz_tuples \
             WHERE object_type = 'photos/album' AND object_id = $1",
        )
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        let in_album: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples WHERE relation = 'in_album'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();

        assert_eq!(
            rows,
            [(
                "owner".to_owned(),
                "core/account".to_owned(),
                owner.account_id().unwrap().uuid().to_string()
            )]
        );
        assert_eq!(in_album, 0);
    }

    /// R1: a token that names no household role is not a household member.
    #[tokio::test]
    async fn principal_without_membership_role_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let account = member(db, home, "member").await.account_id().unwrap();
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("roleless"),
            ["photos:write"].into_iter().collect(),
        )
        .with_account_id(account)
        .with_household_id(home);
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = create(&h.ctx, &mut tx, &roleless, new_album("No"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
        assert!(h.events.0.lock().unwrap().is_empty());
    }

    /// R2: a cover shows only while it is live and in the caller's library.
    #[tokio::test]
    async fn cover_hidden_without_library() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = id_of(
            &create(&h.ctx, &mut tx, &owner, new_album("Covers"))
                .await
                .unwrap(),
        );
        let mine = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        let trashed = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 12:00:00").await;
        sqlx::query("UPDATE assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();

        for (cover, shown) in [(mine, true), (theirs, false), (trashed, false)] {
            sqlx::query("DELETE FROM album_items WHERE album_id = $1")
                .bind(album)
                .execute(tx.conn())
                .await
                .unwrap();
            item(&mut tx, album, cover, &owner).await;
            sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
                .bind(cover)
                .bind(album)
                .execute(tx.conn())
                .await
                .unwrap();
            let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();
            let expected = shown.then(|| format!("stube:photos:asset:{cover}"));
            assert_eq!(got.cover, expected, "cover {cover}");
        }
    }

    /// A cover that was allowed and then revoked: losing the source file's `view` takes the
    /// cover away on the next read, because the library check is live.
    #[tokio::test]
    async fn cover_hidden_after_library_revoked() {
        use stube_sdk::authz::{SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = id_of(
            &create(&h.ctx, &mut tx, &owner, new_album("Covers"))
                .await
                .unwrap(),
        );
        let file = Uuid::now_v7();
        let cover = asset(&mut tx, &owner, file, "2026-07-12 10:00:00").await;
        item(&mut tx, album, cover, &owner).await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
            .bind(cover)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();
        let shown = Some(format!("stube:photos:asset:{cover}"));
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
            shown
        );

        let viewer = TupleKey::new(
            ObjectRef::new("files/file", file),
            "viewer",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[viewer])
            .await
            .unwrap();

        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();
        assert_eq!(got.cover, None);
        assert_eq!(got.title, "Covers");
    }

    /// R3: the role comes from the row, so a row that names another owner is not found.
    #[tokio::test]
    async fn role_derived_from_owner() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = id_of(
            &create(&h.ctx, &mut tx, &owner, new_album("Mine"))
                .await
                .unwrap(),
        );
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().role,
            "owner"
        );
        sqlx::query("UPDATE albums SET owner_account = $1 WHERE id = $2")
            .bind(other.account_id().unwrap().uuid())
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();

        let problem = get(&h.ctx, &mut tx, &owner, album).await.unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    const MAX_SET: u32 = 1000;

    fn query(filter: Option<&str>) -> AlbumsQuery {
        AlbumsQuery {
            filter: filter.map(str::to_owned),
            page: PageRequest::default(),
        }
    }

    pub(crate) async fn item(tx: &mut HouseholdTx, album: Uuid, asset: Uuid, who: &Principal) {
        sqlx::query(
            "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
             VALUES (core.current_household(), $1, $2, $3)",
        )
        .bind(album)
        .bind(asset)
        .bind(who.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    }

    /// A photo `who` holds, placed in `album`.
    pub(crate) async fn held(
        tx: &mut HouseholdTx,
        album: Uuid,
        who: &Principal,
        taken: &str,
    ) -> Uuid {
        let id = asset(tx, who, Uuid::now_v7(), taken).await;
        item(tx, album, id, who).await;
        id
    }

    pub(crate) async fn album_of(
        h: &Harness,
        tx: &mut HouseholdTx,
        who: &Principal,
        title: &str,
    ) -> Uuid {
        id_of(&create(&h.ctx, tx, who, new_album(title)).await.unwrap())
    }

    async fn titles(
        h: &Harness,
        tx: &mut HouseholdTx,
        who: &Principal,
        f: Option<&str>,
    ) -> Vec<String> {
        let page = list(&h.ctx, tx, who, &query(f), MAX_SET).await.unwrap();
        page.items.into_iter().map(|album| album.title).collect()
    }

    pub(crate) fn global_asset(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    #[tokio::test]
    async fn list_owned_returns_only_callers_albums() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (owner, other) = (
            member(db, home, "member").await,
            member(db, home, "member").await,
        );
        let h = harness(db);
        let mut tx = begin(db, home).await;
        album_of(&h, &mut tx, &owner, "Mine").await;
        album_of(&h, &mut tx, &other, "Theirs").await;

        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();

        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Mine");
        assert_eq!((page.items[0].role, page.items[0].shared), ("owner", false));
        assert!(page.next_cursor.is_none());
    }

    #[tokio::test]
    async fn list_hidden_from_other_member_admin_and_other_household() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (home, away) = (household(db, "A").await, household(db, "B").await);
        let owner = member(db, home, "member").await;
        let (other, admin) = (
            member(db, home, "member").await,
            member(db, home, "admin").await,
        );
        let stranger = member(db, away, "owner").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        album_of(&h, &mut tx, &owner, "Private").await;
        for who in [&other, &admin] {
            assert_eq!(titles(&h, &mut tx, who, None).await, Vec::<String>::new());
        }
        tx.commit().await.unwrap();
        let mut away_tx = begin(db, away).await;
        assert_eq!(
            titles(&h, &mut away_tx, &stranger, None).await,
            Vec::<String>::new()
        );
    }

    #[tokio::test]
    async fn link_list_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("l"),
            ["photos:read"].into_iter().collect(),
        )
        .with_household_id(home);
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = list(&h.ctx, &mut tx, &link, &query(None), MAX_SET)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
    }

    #[tokio::test]
    async fn guest_list_is_empty() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let guest = member(db, home, "guest").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let page = list(&h.ctx, &mut tx, &guest, &query(None), MAX_SET)
            .await
            .unwrap();

        assert!(page.items.is_empty() && page.next_cursor.is_none());
    }

    #[tokio::test]
    async fn shared_filter_is_empty_and_all_equals_owned() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        album_of(&h, &mut tx, &owner, "Mine").await;

        assert_eq!(
            titles(&h, &mut tx, &owner, Some("shared")).await,
            Vec::<String>::new()
        );
        let mine = titles(&h, &mut tx, &owner, Some("owned")).await;
        assert_eq!(mine, ["Mine"]);
        assert_eq!(titles(&h, &mut tx, &owner, Some("all")).await, mine);
        assert_eq!(titles(&h, &mut tx, &owner, None).await, mine);
    }

    #[tokio::test]
    async fn unknown_filter_is_validation_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = list(&h.ctx, &mut tx, &owner, &query(Some("mine")), MAX_SET)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 400);
        assert!(format!("{problem:?}").contains("/filter"), "{problem:?}");
    }

    #[tokio::test]
    async fn count_excludes_trashed_and_non_library_items() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (owner, other) = (
            member(db, home, "member").await,
            member(db, home, "member").await,
        );
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Counts").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let trashed = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 12:00:00").await;
        item(&mut tx, album, theirs, &owner).await;
        sqlx::query("UPDATE assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();

        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();

        assert_eq!(page.items[0].count, 1);
    }

    #[tokio::test]
    async fn count_and_cover_follow_library_revocation() {
        use stube_sdk::authz::{SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        let file = Uuid::now_v7();
        let photo = asset(&mut tx, &owner, file, "2026-07-12 10:00:00").await;
        item(&mut tx, album, photo, &owner).await;
        let first = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();
        assert_eq!(
            (first.items[0].count, first.items[0].cover.clone()),
            (1, Some(global_asset(photo)))
        );

        let viewer = TupleKey::new(
            ObjectRef::new("files/file", file),
            "viewer",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[viewer])
            .await
            .unwrap();

        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();
        assert_eq!(
            (page.items[0].count, page.items[0].cover.clone()),
            (0, None)
        );
    }

    #[tokio::test]
    async fn cover_defaults_to_newest_held_item() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Newest").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let newest = held(&mut tx, album, &owner, "2026-07-14 10:00:00").await;
        let trashed = held(&mut tx, album, &owner, "2026-07-15 10:00:00").await;
        sqlx::query("UPDATE assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();

        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();

        assert_eq!(page.items[0].cover, Some(global_asset(newest)));
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
            Some(global_asset(newest))
        );
    }

    #[tokio::test]
    async fn explicit_cover_wins_while_held() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Chosen").await;
        let chosen = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let newest = held(&mut tx, album, &owner, "2026-07-14 10:00:00").await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
            .bind(chosen)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();
        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();
        assert_eq!(page.items[0].cover, Some(global_asset(chosen)));
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
            Some(global_asset(chosen))
        );

        sqlx::query("UPDATE assets SET trashed_at = now() WHERE id = $1")
            .bind(chosen)
            .execute(tx.conn())
            .await
            .unwrap();
        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();
        assert_eq!(page.items[0].cover, Some(global_asset(newest)));
    }

    #[tokio::test]
    async fn explicit_cover_outside_album_is_ignored() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let empty = album_of(&h, &mut tx, &owner, "Empty").await;
        let full = album_of(&h, &mut tx, &owner, "Full").await;
        let inside = held(&mut tx, full, &owner, "2026-07-12 10:00:00").await;
        let outside = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-14 10:00:00").await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1")
            .bind(outside)
            .execute(tx.conn())
            .await
            .unwrap();

        let page = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();

        let cover = |title: &str| {
            page.items
                .iter()
                .find(|a| a.title == title)
                .unwrap()
                .cover
                .clone()
        };
        assert_eq!(cover("Empty"), None);
        assert_eq!(cover("Full"), Some(global_asset(inside)));
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, empty).await.unwrap().cover,
            None
        );
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, full).await.unwrap().cover,
            Some(global_asset(inside))
        );
    }

    #[tokio::test]
    async fn pages_by_updated_at_with_cursor() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        for (title, days) in [("Old", 3), ("Mid", 2), ("New", 1)] {
            let id = album_of(&h, &mut tx, &owner, title).await;
            sqlx::query(
                "UPDATE albums SET updated_at = now() - make_interval(days => $1) WHERE id = $2",
            )
            .bind(days)
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        let mut asked = query(None);
        asked.page.limit = Some(2);

        let first = list(&h.ctx, &mut tx, &owner, &asked, MAX_SET)
            .await
            .unwrap();
        assert_eq!(
            first
                .items
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>(),
            ["New", "Mid"]
        );
        asked.page.cursor = first.next_cursor;
        let second = list(&h.ctx, &mut tx, &owner, &asked, MAX_SET)
            .await
            .unwrap();

        assert_eq!(
            second
                .items
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>(),
            ["Old"]
        );
        assert!(second.next_cursor.is_none());
    }

    async fn first_cursor(
        h: &Harness,
        tx: &mut HouseholdTx,
        who: &Principal,
        filter: &str,
    ) -> String {
        for title in ["One", "Two"] {
            album_of(h, tx, who, title).await;
        }
        let mut asked = query(Some(filter));
        asked.page.limit = Some(1);
        list(&h.ctx, tx, who, &asked, MAX_SET)
            .await
            .unwrap()
            .next_cursor
            .unwrap()
    }

    #[tokio::test]
    async fn cursor_for_other_filter_is_rejected() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let cursor = first_cursor(&h, &mut tx, &owner, "owned").await;
        let mut asked = query(Some("all"));
        asked.page.cursor = Some(cursor);

        let problem = list(&h.ctx, &mut tx, &owner, &asked, MAX_SET)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 400);
    }

    #[tokio::test]
    async fn cursor_from_other_caller_is_rejected() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (owner, other) = (
            member(db, home, "member").await,
            member(db, home, "member").await,
        );
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let cursor = first_cursor(&h, &mut tx, &owner, "owned").await;
        let mut asked = query(Some("owned"));
        asked.page.cursor = Some(cursor);

        let problem = list(&h.ctx, &mut tx, &other, &asked, MAX_SET)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 400);
    }

    #[tokio::test]
    async fn missing_owner_tuple_hides_album_from_list_and_get() {
        use stube_sdk::authz::{SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Orphan").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let tuple = TupleKey::new(
            ObjectRef::new("photos/album", album),
            "owner",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[tuple])
            .await
            .unwrap();

        assert_eq!(
            titles(&h, &mut tx, &owner, None).await,
            Vec::<String>::new()
        );
        let problem = get(&h.ctx, &mut tx, &owner, album).await.unwrap_err();
        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn guest_former_owner_sees_no_albums() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Before").await;
        let demoted = owner
            .clone()
            .with_membership_role(stube_sdk::principal::Role::Guest);

        assert_eq!(
            titles(&h, &mut tx, &demoted, None).await,
            Vec::<String>::new()
        );
        let problem = get(&h.ctx, &mut tx, &demoted, album).await.unwrap_err();
        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn roleless_former_owner_sees_no_albums() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Before").await;
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("r"),
            ["photos:read"].into_iter().collect(),
        )
        .with_account_id(owner.account_id().unwrap())
        .with_household_id(home);

        assert_eq!(
            titles(&h, &mut tx, &roleless, None).await,
            Vec::<String>::new()
        );
        let problem = get(&h.ctx, &mut tx, &roleless, album).await.unwrap_err();
        assert_eq!(status(&problem), 404);
    }

    /// What `get` reads when the library is too large to list: the owner holds three photos,
    /// and the limit is two.
    const TIGHT: &str = r#"{"max_library_set": 2}"#;

    /// An authorization service whose library listing fails with a problem that is not about
    /// size.
    struct FailingList(Arc<dyn Authz>);

    impl Authz for FailingList {
        fn check<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            permission: &'a str,
            object: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<bool, AuthzError>> {
            self.0.check(tx, p, permission, object)
        }

        fn check_batch<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            permission: &'a str,
            objects: &'a [ObjectRef],
        ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
            self.0.check_batch(tx, p, permission, objects)
        }

        fn access<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            required: &'a str,
            object: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<Access, AuthzError>> {
            self.0.access(tx, p, required, object)
        }

        fn list_objects<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            permission: &'a str,
            type_name: &'a str,
            cursor: Option<&'a str>,
            limit: u16,
        ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
            if permission == "library" {
                return Box::pin(async { Err(AuthzError::Forbidden) });
            }
            self.0
                .list_objects(tx, p, permission, type_name, cursor, limit)
        }

        fn list_subjects<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            object: &'a ObjectRef,
            permission: &'a str,
        ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
            self.0.list_subjects(tx, object, permission)
        }

        fn write<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            actor: &'a Principal,
            add: &'a [TupleWrite],
            remove: &'a [TupleKey],
        ) -> BoxFuture<'a, Result<(), AuthzError>> {
            self.0.write(tx, actor, add, remove)
        }

        fn remove_object<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            actor: &'a Principal,
            object: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<(), AuthzError>> {
            self.0.remove_object(tx, actor, object)
        }

        fn acl_epoch<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<u64, AuthzError>> {
            self.0.acl_epoch(tx)
        }
    }

    /// `n` photos nobody holds, the newest first in time, all items of `album`.
    async fn unheld_items(tx: &mut HouseholdTx, album: Uuid, owner: &Principal, n: i32) {
        sqlx::query(
            "WITH new AS (INSERT INTO m_photos.assets (household_id, id, file_id, \
               content_version, origin, kind, media_type, size, file_name, folder_path, state, \
               width, height, taken_local, taken_at, taken_source, thumbhash) \
             SELECT core.current_household(), gen_random_uuid(), gen_random_uuid(), 1, 'managed', \
               'photo', 'image/jpeg', 4, 'a.jpg', 'Photos', 'ready', 320, 240, \
               '2026-08-01 00:00:00'::timestamp + make_interval(secs => k), \
               '2026-08-01 00:00:00'::timestamp + make_interval(secs => k), 'mtime', \
               decode('010203', 'hex') FROM generate_series(1, $3) k RETURNING id) \
             INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
             SELECT core.current_household(), $1, id, $2 FROM new",
        )
        .bind(album)
        .bind(owner.account_id().unwrap().uuid())
        .bind(n)
        .execute(tx.conn())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn get_album_does_not_load_library() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness_with(db, serde_json::from_str(TIGHT).unwrap(), |authz| authz);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Big").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let newest = held(&mut tx, album, &owner, "2026-07-14 10:00:00").await;
        asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-15 10:00:00").await;

        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(newest)));
    }

    #[tokio::test]
    async fn get_cover_probe_skips_unheld_newer_items() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (owner, other) = (
            member(db, home, "member").await,
            member(db, home, "member").await,
        );
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Mixed").await;
        let older = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-14 10:00:00").await;
        item(&mut tx, album, theirs, &owner).await;

        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(older)));
    }

    #[tokio::test]
    async fn get_cover_null_when_probe_exhausted_and_library_too_large() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let tight = harness_with(db, serde_json::from_str(TIGHT).unwrap(), |authz| authz);
        let roomy = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&tight, &mut tx, &owner, "Deep").await;
        let oldest = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        unheld_items(&mut tx, album, &owner, 64).await;
        for day in 2..4 {
            asset(
                &mut tx,
                &owner,
                Uuid::now_v7(),
                &format!("2026-07-0{day} 10:00:00"),
            )
            .await;
        }

        // 64 newer photos the owner does not hold hide the one they do, past the probe.
        let got = get(&tight.ctx, &mut tx, &owner, album).await.unwrap();
        assert_eq!((got.title.as_str(), got.cover), ("Deep", None));
        // With room to list the library, the same album finds it.
        let got = get(&roomy.ctx, &mut tx, &owner, album).await.unwrap();
        assert_eq!(got.cover, Some(global_asset(oldest)));
    }

    #[tokio::test]
    async fn get_cover_probe_propagates_non_size_errors() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness_with(db, serde_json::json!({}), |authz| {
            Arc::new(FailingList(authz))
        });
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Deep").await;
        held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        unheld_items(&mut tx, album, &owner, 64).await;

        let problem = get(&h.ctx, &mut tx, &owner, album).await.unwrap_err();

        assert_eq!(status(&problem), 403);
    }

    #[tokio::test]
    async fn pages_through_tied_updated_at() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let mut ids = Vec::new();
        for title in ["A", "B", "C", "D"] {
            ids.push(album_of(&h, &mut tx, &owner, title).await);
        }
        sqlx::query("UPDATE albums SET updated_at = '2026-01-01T00:00:00Z'")
            .execute(tx.conn())
            .await
            .unwrap();
        let mut asked = query(None);
        asked.page.limit = Some(1);
        let mut seen = Vec::new();

        loop {
            let page = list(&h.ctx, &mut tx, &owner, &asked, MAX_SET)
                .await
                .unwrap();
            seen.extend(
                page.items
                    .iter()
                    .map(|album| album.id.parse::<GlobalId>().unwrap().uuid()),
            );
            match page.next_cursor {
                Some(cursor) => asked.page.cursor = Some(cursor),
                None => break,
            }
        }

        ids.sort_unstable_by(|a, b| b.cmp(a));
        assert_eq!(seen, ids);
    }

    /// Marks `photo` hidden for `who`: their own state, which no other account shares.
    pub(crate) async fn hide(tx: &mut HouseholdTx, photo: Uuid, who: &Principal) {
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             VALUES (core.current_household(), $1, $2, true) \
             ON CONFLICT (household_id, asset_id, account_id) DO UPDATE SET hidden = true",
        )
        .bind(photo)
        .bind(who.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    }

    async fn summary(h: &Harness, tx: &mut HouseholdTx, who: &Principal) -> (i64, Option<String>) {
        let page = list(&h.ctx, tx, who, &query(None), MAX_SET).await.unwrap();
        (page.items[0].count, page.items[0].cover.clone())
    }

    #[tokio::test]
    async fn hidden_item_not_counted() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Counts").await;
        held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let hidden = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        assert_eq!(summary(&h, &mut tx, &owner).await.0, 2);

        hide(&mut tx, hidden, &owner).await;

        assert_eq!(summary(&h, &mut tx, &owner).await.0, 1);
    }

    #[tokio::test]
    async fn hidden_cover_falls_back_to_next_visible() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Covers").await;
        let oldest = held(&mut tx, album, &owner, "2026-07-12 09:00:00").await;
        let middle = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let newest = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
            .bind(middle)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();

        hide(&mut tx, middle, &owner).await;
        let explicit = (
            summary(&h, &mut tx, &owner).await.1,
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
        );
        hide(&mut tx, newest, &owner).await;
        let fallback = (
            summary(&h, &mut tx, &owner).await.1,
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
        );
        hide(&mut tx, oldest, &owner).await;
        let none = (
            summary(&h, &mut tx, &owner).await.1,
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
        );

        // The hidden explicit cover gives way to the newest visible photo, then the next.
        assert_eq!(
            explicit,
            (Some(global_asset(newest)), Some(global_asset(newest)))
        );
        assert_eq!(
            fallback,
            (Some(global_asset(oldest)), Some(global_asset(oldest)))
        );
        assert_eq!(none, (None, None));
    }

    #[tokio::test]
    async fn get_probe_skips_hidden() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        // A library limit of 2 keeps `get` from listing the library past the probe.
        let tight = harness_with(db, serde_json::from_str(TIGHT).unwrap(), |authz| authz);
        let mut tx = begin(db, home).await;
        let album = album_of(&tight, &mut tx, &owner, "Shy").await;
        let visible = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        for minute in 0..super::COVER_PROBE + 2 {
            let taken = format!("2026-07-02 10:{:02}:{:02}", minute / 60, minute % 60);
            let photo = held(&mut tx, album, &owner, &taken).await;
            hide(&mut tx, photo, &owner).await;
        }

        // More hidden, newer photos than the probe checks must not hide the visible one.
        let got = get(&tight.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(visible)));
    }

    thread_local! {
        /// The `library` checks the current test made, and the object whose check fails.
        static LIBRARY_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        static FAIL_CHECK_OF: std::cell::Cell<Option<Uuid>> = const { std::cell::Cell::new(None) };
    }

    /// An authorization service that counts the `library` checks of the test's thread and fails
    /// the one on `FAIL_CHECK_OF`.
    struct ProbeAuthz(Arc<dyn Authz>);

    impl Authz for ProbeAuthz {
        fn check<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            permission: &'a str,
            object: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<bool, AuthzError>> {
            if permission == "library" {
                LIBRARY_CHECKS.with(|n| n.set(n.get() + 1));
                if FAIL_CHECK_OF.with(std::cell::Cell::get) == Some(object.id) {
                    return Box::pin(async { Err(AuthzError::Forbidden) });
                }
            }
            self.0.check(tx, p, permission, object)
        }

        fn check_batch<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            permission: &'a str,
            objects: &'a [ObjectRef],
        ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
            self.0.check_batch(tx, p, permission, objects)
        }

        fn access<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            required: &'a str,
            object: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<Access, AuthzError>> {
            self.0.access(tx, p, required, object)
        }

        fn list_objects<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            p: &'a Principal,
            permission: &'a str,
            type_name: &'a str,
            cursor: Option<&'a str>,
            limit: u16,
        ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>> {
            self.0
                .list_objects(tx, p, permission, type_name, cursor, limit)
        }

        fn list_subjects<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            object: &'a ObjectRef,
            permission: &'a str,
        ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>> {
            self.0.list_subjects(tx, object, permission)
        }

        fn write<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            actor: &'a Principal,
            add: &'a [TupleWrite],
            remove: &'a [TupleKey],
        ) -> BoxFuture<'a, Result<(), AuthzError>> {
            self.0.write(tx, actor, add, remove)
        }

        fn remove_object<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            actor: &'a Principal,
            object: &'a ObjectRef,
        ) -> BoxFuture<'a, Result<(), AuthzError>> {
            self.0.remove_object(tx, actor, object)
        }

        fn acl_epoch<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<u64, AuthzError>> {
            self.0.acl_epoch(tx)
        }
    }

    /// `n` Live Photos of `owner` (still and clip, both held), the clips taken at `taken`, in
    /// the clip ids' order.
    async fn live_clips(
        db: &stube_db::Db,
        home: HouseholdId,
        owner: &Principal,
        n: usize,
    ) -> Vec<(Uuid, Uuid)> {
        let mut pairs = Vec::new();
        for _ in 0..n {
            let (still, clip, _) = crate::http::tests::live_photo(db, home, owner).await;
            pairs.push((still, clip));
        }
        pairs
    }

    #[tokio::test]
    async fn get_probe_skips_withheld_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let (_, clip) = live_clips(db, home, &owner, 1).await[0];
        let tight = harness_with(db, serde_json::from_str(TIGHT).unwrap(), |authz| authz);
        let mut tx = begin(db, home).await;
        let album = album_of(&tight, &mut tx, &owner, "Live").await;
        item(&mut tx, album, clip, &owner).await;
        let visible = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;

        // The clip is newer, but its still is held, so the clip is not an asset of its own.
        let got = get(&tight.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(visible)));
    }

    #[tokio::test]
    async fn get_probe_counts_still_checks_toward_the_64_cap() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let pairs = live_clips(db, home, &owner, 40).await;
        let h = harness_with(db, serde_json::json!({}), |authz| {
            Arc::new(ProbeAuthz(authz))
        });
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Many").await;
        for (_, clip) in &pairs {
            item(&mut tx, album, *clip, &owner).await;
        }
        let visible = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        LIBRARY_CHECKS.with(|n| n.set(0));

        // 40 withheld clips need two checks each; the probe stops at 64 and lists the library.
        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(visible)));
        assert!(LIBRARY_CHECKS.with(std::cell::Cell::get) <= super::COVER_PROBE);
    }

    #[tokio::test]
    async fn fallback_never_picks_withheld_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let (_, clip) = live_clips(db, home, &owner, 1).await[0];
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Deep").await;
        let visible = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        item(&mut tx, album, clip, &owner).await;
        // 64 newer photos nobody holds use up the probe; the library is then listed.
        unheld_items(&mut tx, album, &owner, 64).await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
            .bind(clip)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();

        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(visible)));
    }

    #[tokio::test]
    async fn probe_still_check_error_propagates() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let (still, clip) = live_clips(db, home, &owner, 1).await[0];
        let h = harness_with(db, serde_json::json!({}), |authz| {
            Arc::new(ProbeAuthz(authz))
        });
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, clip, &owner).await;
        held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        FAIL_CHECK_OF.with(|id| id.set(Some(still)));

        let problem = get(&h.ctx, &mut tx, &owner, album).await.unwrap_err();

        assert_eq!(status(&problem), 403);
    }

    #[tokio::test]
    async fn explicit_cover_on_withheld_clip_falls_back() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let (_, clip) = live_clips(db, home, &owner, 1).await[0];
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, clip, &owner).await;
        let visible = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
            .bind(clip)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();

        let listed = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();
        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(listed.items[0].cover, Some(global_asset(visible)));
        assert_eq!(listed.items[0].count, 1);
        assert_eq!(got.cover, Some(global_asset(visible)));
    }

    #[tokio::test]
    async fn get_probe_cap_hit_between_clip_and_still_falls_back() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let (_, clip) = live_clips(db, home, &owner, 1).await[0];
        let h = harness_with(db, serde_json::json!({}), |authz| {
            Arc::new(ProbeAuthz(authz))
        });
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Edge").await;
        let visible = held(&mut tx, album, &owner, "2026-07-01 10:00:00").await;
        item(&mut tx, album, clip, &owner).await;
        // 63 newer photos nobody holds make 63 checks; the held clip's own check is the 64th, so
        // the check on its still would be the 65th and the probe must not decide the clip.
        unheld_items(&mut tx, album, &owner, 63).await;
        LIBRARY_CHECKS.with(|n| n.set(0));

        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(got.cover, Some(global_asset(visible)));
        assert!(LIBRARY_CHECKS.with(std::cell::Cell::get) <= super::COVER_PROBE);
    }

    #[tokio::test]
    async fn hidden_still_outside_album_withholds_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let (still, clip) = live_clips(db, home, &owner, 1).await[0];
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Clip only").await;
        item(&mut tx, album, clip, &owner).await;
        hide(&mut tx, still, &owner).await;

        // The still is not in the album and the owner hides it, but it still withholds its clip.
        let listed = list(&h.ctx, &mut tx, &owner, &query(None), MAX_SET)
            .await
            .unwrap();
        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(listed.items[0].count, 0);
        assert_eq!(listed.items[0].cover, None);
        assert_eq!(got.cover, None);
    }

    use stube_sdk::PageRequest;
    use stube_sdk::scope::TxScope;

    /// Shares `album` of `owner` with `friend` and grants `passed`, as the share route and the
    /// curation check do.
    pub(crate) async fn share_album(
        tx: &mut HouseholdTx,
        owner: &Principal,
        album: Uuid,
        friend: &Principal,
        passed: &[Uuid],
    ) {
        let account = SubjectRef::new("core/account", friend.account_id().unwrap().uuid());
        let mut add = vec![TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/album", album),
            "viewer",
            account,
        ))];
        for asset in passed {
            sqlx::query(
                "INSERT INTO m_photos.album_grants (household_id, album_id, asset_id) \
                 VALUES (core.current_household(), $1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(album)
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
            add.push(TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", *asset),
                "in_album",
                SubjectRef::new("photos/album", album),
            )));
        }
        crate::album_visits::first_shown(tx, album, passed)
            .await
            .unwrap();
        crate::test_support::engine()
            .write(tx, owner, &add, &[])
            .await
            .unwrap();
    }

    async fn content_of(tx: &mut HouseholdTx, ids: &[Uuid]) {
        sqlx::query(
            "UPDATE m_photos.assets SET content_blake3 = decode(repeat('ab', 32), 'hex') \
             WHERE id = ANY($1)",
        )
        .bind(ids)
        .execute(tx.conn())
        .await
        .unwrap();
    }

    async fn shown(h: &Harness, tx: &mut HouseholdTx, who: &Principal, album: Uuid) -> Vec<String> {
        crate::album_listing::list_assets(&h.ctx, tx, who, album, &PageRequest::default(), MAX_SET)
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|item| item.id)
            .collect()
    }

    #[tokio::test]
    async fn viewer_sees_passed_on_photos_only() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Trip").await;
        let passed = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let kept = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        share_album(&mut tx, &owner, album, &bob, &[passed]).await;
        // Holding the other photo through their own library adds nothing to the album.
        let file: Uuid = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(kept)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        crate::test_support::engine()
            .write(
                &mut tx,
                &owner,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", file),
                    "viewer",
                    SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();

        let page = list(&h.ctx, &mut tx, &bob, &query(Some("shared")), MAX_SET)
            .await
            .unwrap();
        let summary = &page.items[0];
        assert_eq!(
            (summary.count, summary.role, summary.shared),
            (1, "viewer", true)
        );
        assert_eq!(summary.cover, Some(global_asset(passed)));
        assert_eq!(
            summary.owner,
            Some(format!(
                "stube:core:account:{}",
                owner.account_id().unwrap().uuid()
            )),
        );
        let seen = get(&h.ctx, &mut tx, &bob, album).await.unwrap();
        assert_eq!((seen.role, seen.not_shown_to_others), ("viewer", None));
        assert_eq!(seen.cover, Some(global_asset(passed)));
        assert_eq!(
            shown(&h, &mut tx, &bob, album).await,
            [global_asset(passed)]
        );
        assert_eq!(titles(&h, &mut tx, &bob, None).await, [""; 0]);
        assert_eq!(titles(&h, &mut tx, &bob, Some("all")).await, ["Trip"]);
        assert_eq!(titles(&h, &mut tx, &owner, Some("shared")).await, [""; 0]);
    }

    #[tokio::test]
    async fn member_without_share_gets_not_found() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let carol = member(db, home, "admin").await;
        let guest = member(db, home, "guest").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Private").await;
        let photo = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        share_album(&mut tx, &owner, album, &guest, &[photo]).await;

        for who in [&carol, &guest] {
            assert_eq!(
                status(&get(&h.ctx, &mut tx, who, album).await.unwrap_err()),
                404
            );
            let listed = crate::album_listing::list_assets(
                &h.ctx,
                &mut tx,
                who,
                album,
                &PageRequest::default(),
                MAX_SET,
            )
            .await
            .unwrap_err();
            assert_eq!(status(&listed), 404);
            assert_eq!(titles(&h, &mut tx, who, Some("shared")).await, [""; 0]);
        }
    }

    #[tokio::test]
    async fn own_copy_changes_nothing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let carol = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Trip").await;
        let photo = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        share_album(&mut tx, &owner, album, &bob, &[photo]).await;
        share_album(&mut tx, &owner, album, &carol, &[]).await;
        let copy = asset(&mut tx, &bob, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        content_of(&mut tx, &[photo, copy]).await;

        let mine = get(&h.ctx, &mut tx, &bob, album).await.unwrap();
        let theirs = get(&h.ctx, &mut tx, &carol, album).await.unwrap();

        assert_eq!(mine.etag_text(), theirs.etag_text());
        assert_eq!(mine.cover, theirs.cover);
        assert_eq!(shown(&h, &mut tx, &bob, album).await, [global_asset(photo)]);
        assert_eq!(
            shown(&h, &mut tx, &carol, album).await,
            [global_asset(photo)]
        );
    }

    #[tokio::test]
    async fn viewer_cannot_change() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Trip").await;
        let photo = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        share_album(&mut tx, &owner, album, &bob, &[photo]).await;
        tx.commit().await.unwrap();
        let scope = TxScope::for_job(home, "test");

        let request = serde_json::json!({"assets": [global_asset(photo)], "favourite": true});
        let request = crate::state::parse(&serde_json::to_vec(&request).unwrap()).unwrap();
        let state = crate::state::set_state(&h.ctx, &scope, &bob, &request)
            .await
            .unwrap();
        let mut tx = begin(db, home).await;
        let removed = crate::album_items::remove(
            &h.ctx,
            &mut tx,
            &bob,
            album,
            crate::album_items::PhotosRemoveAssets {
                assets: vec![global_asset(photo)],
            },
        )
        .await
        .unwrap();

        assert_eq!(
            serde_json::to_value(&state).unwrap()["results"][0]["status"],
            "not-found"
        );
        // A removal takes out only what the caller added, and Bob added nothing.
        assert_eq!(
            serde_json::to_value(&removed).unwrap(),
            serde_json::json!({
                "removed": [],
                "skipped": [{ "id": global_asset(photo), "reason": "not-found" }],
            })
        );
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM album_items WHERE album_id = $1")
            .bind(album)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// The owner's album with a photo of theirs and one of the contributor Bob, both passed
    /// on, one more of Bob's that he may not pass on, and the viewer Carol.
    struct Contributed {
        test_db: stube_db::testing::TestDb,
        home: HouseholdId,
        h: Harness,
        owner: Principal,
        bob: Principal,
        carol: Principal,
        album: Uuid,
        owners: Uuid,
        bobs: Uuid,
        unpassed: Uuid,
    }

    async fn contributed() -> Contributed {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let carol = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Trip").await;
        let owners = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let bobs = asset(&mut tx, &bob, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        let unpassed = asset(&mut tx, &bob, Uuid::now_v7(), "2026-07-12 09:00:00").await;
        item(&mut tx, album, bobs, &bob).await;
        item(&mut tx, album, unpassed, &bob).await;
        share_album(&mut tx, &owner, album, &carol, &[owners, bobs]).await;
        let may_add = TupleKey::new(
            ObjectRef::new("photos/album", album),
            "contributor",
            SubjectRef::new("core/account", bob.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[TupleWrite::permanent(may_add)], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Contributed {
            test_db,
            home,
            h,
            owner,
            bob,
            carol,
            album,
            owners,
            bobs,
            unpassed,
        }
    }

    /// An album without the time of the read, which no two reads share.
    fn without_read_time(mut album: serde_json::Value) -> serde_json::Value {
        assert!(album.as_object_mut().unwrap().remove("read_at").is_some());
        album
    }

    /// The album as `who` reads it: itself, its card in the list, and `(id, added_by)` of
    /// each photo.
    async fn read_as(
        w: &Contributed,
        who: &Principal,
    ) -> (serde_json::Value, serde_json::Value, Vec<(String, String)>) {
        let scope = TxScope::for_job(w.home, "test");
        let album = super::get_album(&w.h.ctx, &scope, who, w.album)
            .await
            .unwrap();
        let every = AlbumsQuery {
            filter: Some("all".to_owned()),
            ..AlbumsQuery::default()
        };
        let cards = super::list_albums(&w.h.ctx, &scope, who, &every)
            .await
            .unwrap();
        let items = crate::album_listing::list_album_assets(
            &w.h.ctx,
            &scope,
            who,
            w.album,
            &PageRequest {
                cursor: None,
                limit: None,
            },
            None,
        )
        .await
        .unwrap();
        let items = serde_json::to_value(items.items)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["id"].as_str().unwrap().to_owned(),
                    item["added_by"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        (
            serde_json::to_value(album).unwrap(),
            serde_json::to_value(&cards.items[0]).unwrap(),
            items,
        )
    }

    fn by(photo: Uuid, who: &Principal) -> (String, String) {
        (
            global_asset(photo),
            super::account_id(who.account_id().unwrap().uuid()).unwrap(),
        )
    }

    #[tokio::test]
    async fn everyone_sees_contributed_photos_with_their_adder() {
        let w = contributed().await;

        for (who, role) in [(&w.owner, "owner"), (&w.carol, "viewer")] {
            let (album, card, items) = read_as(&w, who).await;

            assert_eq!(items, [by(w.bobs, &w.bob), by(w.owners, &w.owner)]);
            assert_eq!(card["count"], 2);
            assert_eq!(card["cover"], global_asset(w.bobs));
            assert_eq!(album["cover"], global_asset(w.bobs));
            assert_eq!(album["role"], role);
            assert_eq!(card["role"], role);
        }
    }

    #[tokio::test]
    async fn contents_say_what_the_whole_list_shows_each_person() {
        let w = contributed().await;
        let db = w.test_db.db();
        let (still, clip, _) = crate::http::tests::live_photo(db, w.home, &w.owner).await;
        let mut tx = begin(db, w.home).await;
        item(&mut tx, w.album, still, &w.owner).await;
        item(&mut tx, w.album, clip, &w.owner).await;
        let trashed = held(&mut tx, w.album, &w.owner, "2026-07-20 10:00:00").await;
        let hidden = held(&mut tx, w.album, &w.owner, "2026-07-01 10:00:00").await;
        let archived = held(&mut tx, w.album, &w.owner, "2026-07-02 09:00:00").await;
        let twin = held(&mut tx, w.album, &w.owner, "2026-07-13 10:00:00").await;
        let other = held(&mut tx, w.album, &w.owner, "2026-07-13 10:00:00").await;
        hide(&mut tx, hidden, &w.owner).await;
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query("UPDATE m_photos.assets SET content_blake3 = $2 WHERE id = ANY($1)")
            .bind([twin, other].as_slice())
            .bind(vec![7u8; 32])
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query("UPDATE m_photos.assets SET kind = 'video' WHERE id = $1")
            .bind(w.bobs)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, archived) \
             VALUES (core.current_household(), $1, $2, true)",
        )
        .bind(archived)
        .bind(w.owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let scope = TxScope::for_job(w.home, "test");

        let mut totals = Vec::new();
        for who in [&w.owner, &w.bob, &w.carol] {
            let mut page = PageRequest {
                cursor: None,
                limit: Some(1),
            };
            let mut walked = Vec::new();
            let mut first = None;
            loop {
                let listed = crate::album_listing::list_album_assets(
                    &w.h.ctx, &scope, who, w.album, &page, None,
                )
                .await
                .unwrap();
                let listed =
                    serde_json::to_value(crate::albums_rest::PhotosAlbumAssetPage::from(listed))
                        .unwrap();
                if page.cursor.is_none() {
                    first = Some(listed["totals"].clone());
                } else {
                    assert!(listed.get("totals").is_none());
                }
                walked.extend(listed["items"].as_array().unwrap().iter().cloned());
                let Some(next) = listed["next_cursor"].as_str() else {
                    break;
                };
                page.cursor = Some(next.to_owned());
            }
            let videos = walked.iter().filter(|item| item["kind"] == "video").count();
            let mut taken: Vec<&str> = walked
                .iter()
                .map(|item| item["taken_local"].as_str().unwrap())
                .collect();
            // The hour is not padded, so the text alone does not sort.
            taken.sort_unstable_by_key(|at| {
                let (date, time) = at.split_once(' ').unwrap();
                (date, format!("{time:0>10}"))
            });

            let mut first = first.unwrap();
            // What is new is counted over every page: as many as are marked, fewer than a hundred.
            let marked = walked.iter().filter(|item| item["new"] == true).count();
            let fields = first.as_object_mut().unwrap();
            assert_eq!(fields.remove("new").unwrap(), marked);
            fields.remove("never_opened");
            fields.remove("new_since");
            assert_eq!(
                first,
                serde_json::json!({
                    "photos": walked.len() - videos,
                    "videos": videos,
                    "first_taken": taken.first().unwrap(),
                    "last_taken": taken.last().unwrap(),
                })
            );
            totals.push(first);
        }
        // Each sees their own measure of it.
        assert_ne!(totals[0], totals[1]);
        assert_ne!(totals[1], totals[2]);
    }

    #[tokio::test]
    async fn contributor_sees_what_they_added_and_hold() {
        let w = contributed().await;

        let (album, card, items) = read_as(&w, &w.bob).await;

        assert_eq!(
            items,
            [
                by(w.bobs, &w.bob),
                by(w.owners, &w.owner),
                by(w.unpassed, &w.bob)
            ]
        );
        assert_eq!(card["count"], 3);
        assert_eq!(album["role"], "contributor");
        assert_eq!(card["role"], "contributor");
        // Two of his own: both held without the right to pass them on.
        assert_eq!(album["not_shown_to_others"], 2);
        let (owners, _, _) = read_as(&w, &w.owner).await;
        assert_eq!(owners["not_shown_to_others"], 1);
        let (viewers, _, _) = read_as(&w, &w.carol).await;
        assert_eq!(viewers["not_shown_to_others"], serde_json::Value::Null);
        drop(w.test_db);
    }

    #[tokio::test]
    async fn only_those_who_may_add_learn_the_audience() {
        let w = contributed().await;
        let id = |who: &Principal| super::account_id(who.account_id().unwrap().uuid()).unwrap();

        let (owners, ..) = read_as(&w, &w.owner).await;
        let (bobs, ..) = read_as(&w, &w.bob).await;
        let (carols, ..) = read_as(&w, &w.carol).await;

        let mut both = [id(&w.bob), id(&w.carol)];
        both.sort_unstable();
        assert_eq!(
            owners["audience"],
            serde_json::json!({ "everyone": false, "accounts": both })
        );
        let mut both = [id(&w.owner), id(&w.carol)];
        both.sort_unstable();
        assert_eq!(
            bobs["audience"],
            serde_json::json!({ "everyone": false, "accounts": both })
        );
        assert_eq!(carols.get("audience"), None);

        // The owner learns it of an album nobody else sees, which says the server lets
        // others add.
        let mut tx = begin(w.test_db.db(), w.home).await;
        let alone = album_of(&w.h, &mut tx, &w.owner, "Alone").await;
        let read = get(&w.h.ctx, &mut tx, &w.owner, alone).await.unwrap();
        assert_eq!(
            serde_json::to_value(read).unwrap()["audience"],
            serde_json::json!({ "everyone": false, "accounts": [] })
        );
    }

    #[tokio::test]
    async fn chosen_cover_is_the_same_in_the_list_and_the_opened_album() {
        let w = contributed().await;
        let mut tx = begin(w.test_db.db(), w.home).await;
        // The owner holds Bob's photo too, older than it, and one newer than both.
        content_of(&mut tx, &[w.owners, w.bobs]).await;
        let newest = held(&mut tx, w.album, &w.owner, "2026-07-12 12:00:00").await;
        sqlx::query("UPDATE albums SET cover_asset_id = $2 WHERE id = $1")
            .bind(w.album)
            .bind(w.bobs)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        for passed_on in [true, false] {
            if !passed_on {
                let mut tx = begin(w.test_db.db(), w.home).await;
                sqlx::query("DELETE FROM m_photos.album_grants")
                    .execute(tx.conn())
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
            }
            let (album, card, _) = read_as(&w, &w.owner).await;

            // The owner's copy stands in while Bob's photo is shown to them; after that the
            // choice does not count, and the copy it would have picked is one photo of many.
            let cover = if passed_on { w.owners } else { newest };
            assert_eq!(card["cover"], global_asset(cover), "{passed_on}");
            assert_eq!(album["cover"], global_asset(cover), "{passed_on}");
        }
    }

    #[tokio::test]
    async fn rest_and_mcp_agree_for_a_contributor() {
        struct Call(Principal, TxScope);
        impl stube_sdk::mcp::ToolCallCtx for Call {
            fn principal(&self) -> &Principal {
                &self.0
            }
            fn scope(&self) -> &TxScope {
                &self.1
            }
            fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}
            fn is_cancelled(&self) -> bool {
                false
            }
        }
        let w = contributed().await;
        let scope = TxScope::for_job(w.home, "test");
        let call = |who: &Principal| Call(who.clone(), TxScope::for_job(w.home, "test"));
        let id = serde_json::json!({ "id": format!("stube:photos:album:{}", w.album) });
        let named = serde_json::json!({
            "id": format!("stube:photos:album:{}", w.album),
            "assets": [global_asset(w.bobs)],
        });
        let tool = |who: &Principal, action: &'static str, args: serde_json::Value| {
            let call = call(who);
            let ctx = w.h.ctx.clone();
            async move { crate::albums_mcp::call_tool(&ctx, &call, action, args).await }
        };

        let (rest, _, items) = read_as(&w, &w.bob).await;
        let read = tool(&w.bob, "get_album", id.clone()).await.unwrap();
        assert_eq!(without_read_time(read), without_read_time(rest));
        let listed = tool(&w.bob, "list_album_assets", id.clone()).await.unwrap();
        let listed: Vec<(String, String)> = listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["id"].as_str().unwrap().to_owned(),
                    item["added_by"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        assert_eq!(listed, items);

        let removed = tool(&w.bob, "remove_from_album", named.clone())
            .await
            .unwrap();
        assert_eq!(
            removed["removed"],
            serde_json::json!([global_asset(w.bobs)])
        );
        let added = tool(&w.bob, "add_to_album", named.clone()).await.unwrap();
        // Bob holds it through a file he may not pass on.
        assert_eq!(added["skipped"][0]["reason"], "forbidden");

        let denied = tool(&w.carol, "add_to_album", named.clone())
            .await
            .unwrap_err();
        let request =
            crate::album_items::PhotosAddAssets::parse(br#"{"assets":["stube:photos:asset:x"]}"#)
                .unwrap();
        let rest =
            crate::album_items::add_assets(&w.h.ctx, &scope, &w.carol, w.album, request, None)
                .await
                .unwrap_err();
        assert_eq!((status(&denied), status(&rest)), (403, 403));
    }

    #[tokio::test]
    async fn rest_and_mcp_agree() {
        struct Call(Principal, TxScope);
        impl stube_sdk::mcp::ToolCallCtx for Call {
            fn principal(&self) -> &Principal {
                &self.0
            }
            fn scope(&self) -> &TxScope {
                &self.1
            }
            fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}
            fn is_cancelled(&self) -> bool {
                false
            }
        }
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let carol = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Trip").await;
        let photo = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        share_album(&mut tx, &owner, album, &bob, &[photo]).await;
        tx.commit().await.unwrap();
        let scope = TxScope::for_job(home, "test");
        let call = |who: &Principal| Call(who.clone(), TxScope::for_job(home, "test"));
        let id = serde_json::json!({ "id": format!("stube:photos:album:{album}") });

        let rest = super::get_album(&h.ctx, &scope, &bob, album).await.unwrap();
        let tool = crate::albums_mcp::call_tool(&h.ctx, &call(&bob), "get_album", id.clone())
            .await
            .unwrap();
        let rest = serde_json::to_value(&rest).unwrap();
        assert_eq!(without_read_time(tool), without_read_time(rest));
        let items =
            crate::albums_mcp::call_tool(&h.ctx, &call(&bob), "list_album_assets", id.clone())
                .await
                .unwrap();
        assert_eq!(items["items"][0]["id"], global_asset(photo));
        for action in ["get_album", "list_album_assets"] {
            let denied = crate::albums_mcp::call_tool(&h.ctx, &call(&carol), action, id.clone())
                .await
                .unwrap_err();
            assert_eq!(status(&denied), 404);
        }
    }

    #[tokio::test]
    async fn owner_learns_how_many_others_do_not_see() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Trip").await;
        let edited = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        // The owner may only view this one.
        held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        let file: Uuid = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(edited)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        crate::test_support::engine()
            .write(
                &mut tx,
                &owner,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", file),
                    "editor",
                    SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
                ))],
                &[],
            )
            .await
            .unwrap();
        let unshared = get(&h.ctx, &mut tx, &owner, album).await.unwrap();
        share_album(&mut tx, &owner, album, &bob, &[]).await;

        let shared = get(&h.ctx, &mut tx, &owner, album).await.unwrap();

        assert_eq!(unshared.not_shown_to_others, None);
        assert_eq!(shared.not_shown_to_others, Some(1));
    }

    async fn seen(w: &Contributed, who: &Principal, through: time::OffsetDateTime) {
        let scope = TxScope::for_job(w.home, "test");
        crate::album_visits::mark_seen_in_own_tx(&w.h.ctx, &scope, who, w.album, through)
            .await
            .unwrap();
    }

    /// `(never_opened, new_count)` of the album on `who`'s list.
    async fn marker(w: &Contributed, who: &Principal) -> (bool, i64) {
        let (_, card, _) = read_as(w, who).await;
        (
            card["never_opened"].as_bool().unwrap(),
            card["new_count"].as_i64().unwrap(),
        )
    }

    fn later() -> time::OffsetDateTime {
        time::OffsetDateTime::now_utc() + time::Duration::days(1)
    }

    /// The owner adds `count` new photos, which the album passes on.
    async fn owner_adds(w: &Contributed, count: usize) -> Vec<Uuid> {
        let mut tx = begin(w.test_db.db(), w.home).await;
        let mut added = Vec::new();
        for _ in 0..count {
            added.push(held(&mut tx, w.album, &w.owner, "2026-07-13 10:00:00").await);
        }
        share_album(&mut tx, &w.owner, w.album, &w.carol, &added).await;
        tx.commit().await.unwrap();
        added
    }

    #[tokio::test]
    async fn a_shared_album_is_new_until_opened_and_then_counts_what_others_add() {
        let w = contributed().await;

        assert_eq!(marker(&w, &w.carol).await, (true, 0));
        // The owner has nothing to open: what Bob added and the album shows is new to them.
        assert_eq!(marker(&w, &w.owner).await, (false, 1));

        seen(&w, &w.carol, later()).await;
        seen(&w, &w.owner, later()).await;
        seen(&w, &w.bob, later()).await;
        assert_eq!(marker(&w, &w.carol).await, (false, 0));
        assert_eq!(marker(&w, &w.owner).await, (false, 0));

        owner_adds(&w, 2).await;

        assert_eq!(marker(&w, &w.carol).await, (false, 2));
        assert_eq!(marker(&w, &w.bob).await, (false, 2));
        assert_eq!(marker(&w, &w.owner).await, (false, 0), "their own");
    }

    #[tokio::test]
    async fn a_photo_removed_hidden_or_trashed_before_looking_does_not_count() {
        let w = contributed().await;
        seen(&w, &w.carol, later()).await;
        let added = owner_adds(&w, 4).await;
        let mut tx = begin(w.test_db.db(), w.home).await;
        sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
            .bind(added[0])
            .execute(tx.conn())
            .await
            .unwrap();
        hide(&mut tx, added[1], &w.carol).await;
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(added[2])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(marker(&w, &w.carol).await, (false, 1));
    }

    #[tokio::test]
    async fn the_count_stops_at_a_hundred() {
        let w = contributed().await;
        seen(&w, &w.carol, later()).await;
        owner_adds(&w, 103).await;

        assert_eq!(marker(&w, &w.carol).await, (false, 100));
    }

    async fn check(w: &Contributed) {
        let scope = TxScope::for_job(w.home, "test");
        let mut tx = begin(w.test_db.db(), w.home).await;
        crate::curation::check_album(&w.h.ctx, &mut tx, &scope, w.album, 1000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Lets the owner pass `photo` on, as the curation check asks.
    async fn may_pass_on(w: &Contributed, tx: &mut HouseholdTx, photo: Uuid) {
        let file: Uuid = sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(photo)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let editor = TupleKey::new(
            ObjectRef::new("files/file", file),
            "editor",
            SubjectRef::new("core/account", w.owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(tx, &w.owner, &[TupleWrite::permanent(editor)], &[])
            .await
            .unwrap();
    }

    async fn granted_to_viewers(w: &Contributed) -> Vec<Uuid> {
        let mut tx = begin(w.test_db.db(), w.home).await;
        crate::album_viewer::granted(&mut tx, w.album)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_photo_shown_only_after_the_look_counts() {
        let w = contributed().await;
        let mut tx = begin(w.test_db.db(), w.home).await;
        let photo = held(&mut tx, w.album, &w.owner, "2026-07-13 10:00:00").await;
        may_pass_on(&w, &mut tx, photo).await;
        tx.commit().await.unwrap();
        // Carol looks before the curation check passes the photo on.
        seen(&w, &w.carol, later()).await;
        assert_eq!(marker(&w, &w.carol).await, (false, 0));

        check(&w).await;

        assert!(granted_to_viewers(&w).await.contains(&photo));
        assert_eq!(marker(&w, &w.carol).await, (false, 1));
    }

    #[tokio::test]
    async fn a_seen_photo_passed_on_again_is_not_new() {
        let w = contributed().await;
        let mut tx = begin(w.test_db.db(), w.home).await;
        may_pass_on(&w, &mut tx, w.owners).await;
        tx.commit().await.unwrap();
        check(&w).await;
        seen(&w, &w.carol, later()).await;
        for trashed in [true, false] {
            let mut tx = begin(w.test_db.db(), w.home).await;
            sqlx::query(
                "UPDATE m_photos.assets SET trashed_at = CASE WHEN $2 THEN now() END WHERE id = $1",
            )
            .bind(w.owners)
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            check(&w).await;
            assert_eq!(granted_to_viewers(&w).await.contains(&w.owners), !trashed);
        }

        assert_eq!(marker(&w, &w.carol).await, (false, 0));
    }

    #[tokio::test]
    async fn looking_never_moves_back_or_into_the_future() {
        let w = contributed().await;
        seen(&w, &w.carol, later()).await;
        // Clamped to now, so what comes next is still new; an older view changes nothing.
        owner_adds(&w, 1).await;
        assert_eq!(marker(&w, &w.carol).await, (false, 1));
        seen(&w, &w.carol, later()).await;
        seen(&w, &w.carol, time::OffsetDateTime::UNIX_EPOCH).await;
        assert_eq!(marker(&w, &w.carol).await, (false, 0));
    }

    #[tokio::test]
    async fn only_who_can_view_an_album_marks_it() {
        let w = contributed().await;
        let outsider = member(w.test_db.db(), w.home, "member").await;
        let scope = TxScope::for_job(w.home, "test");

        let refused =
            crate::album_visits::mark_seen_in_own_tx(&w.h.ctx, &scope, &outsider, w.album, later())
                .await;

        assert_eq!(refused.unwrap_err().status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn an_album_shared_again_is_new_again() {
        let w = contributed().await;
        seen(&w, &w.carol, later()).await;
        let viewer = TupleKey::new(
            ObjectRef::new("photos/album", w.album),
            "viewer",
            SubjectRef::new("core/account", w.carol.account_id().unwrap().uuid()),
        );
        let scope = TxScope::for_job(w.home, "test");
        let mut tx = begin(w.test_db.db(), w.home).await;
        crate::test_support::engine()
            .write(&mut tx, &w.owner, &[], std::slice::from_ref(&viewer))
            .await
            .unwrap();
        crate::curation::check_album(&w.h.ctx, &mut tx, &scope, w.album, 1000)
            .await
            .unwrap();
        share_album(&mut tx, &w.owner, w.album, &w.carol, &[w.owners]).await;
        tx.commit().await.unwrap();

        assert_eq!(marker(&w, &w.carol).await, (true, 0));
    }
    /// A photo the viewer hid is not listed, so the card neither counts nor shows it.
    #[tokio::test]
    async fn a_card_counts_and_covers_what_its_viewer_sees() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let carol = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let older = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-01 10:00:00").await;
        let hidden = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-02 10:00:00").await;
        let trip = album_of(&h, &mut tx, &owner, "Trip").await;
        item(&mut tx, trip, older, &owner).await;
        item(&mut tx, trip, hidden, &owner).await;
        share_album(&mut tx, &owner, trip, &carol, &[older, hidden]).await;
        hide(&mut tx, hidden, &carol).await;
        tx.commit().await.unwrap();

        let scope = TxScope::for_job(home, "test");
        let every = AlbumsQuery {
            filter: Some("all".to_owned()),
            ..AlbumsQuery::default()
        };
        let page = super::list_albums(&h.ctx, &scope, &carol, &every)
            .await
            .unwrap();
        let card = &page.items[0];
        assert_eq!(card.count, 1);
        assert_eq!(card.cover.as_deref(), Some(global_asset(older).as_str()));

        let mut tx = begin(db, home).await;
        let album = get(&h.ctx, &mut tx, &carol, trip).await.unwrap();
        assert_eq!(album.cover.as_deref(), Some(global_asset(older).as_str()));
    }

    /// Every card and photo list of a household with all the kinds of album the list treats
    /// differently. The expected lines were recorded from the list read album by album, so
    /// that reading a page at once answers the same.
    #[tokio::test]
    #[expect(
        clippy::too_many_lines,
        reason = "one household with every kind of album"
    )]
    async fn a_page_of_mixed_albums_answers_as_each_album_alone_did() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let bob = member(db, home, "member").await;
        let carol = member(db, home, "member").await;
        let dave = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        // `p1`, `p2`, ... by the order the photos are made, which is also the order taken.
        let mut photos: Vec<Uuid> = Vec::new();
        for (n, who) in [
            &owner, &owner, &owner, &owner, &bob, &bob, &bob, &owner, &owner, &owner, &owner,
            &owner, &owner, &owner, &bob, &owner,
        ]
        .into_iter()
        .enumerate()
        {
            let taken = format!("2026-07-{:02} 10:00:00", n + 1);
            photos.push(asset(&mut tx, who, Uuid::now_v7(), &taken).await);
        }
        let p = |n: usize| photos[n - 1];
        // `p7` is Bob's copy of `p3`.
        content_of(&mut tx, &[p(3), p(7)]).await;
        // Two Live Photos: `p11` moves `p10`, and `p13` moves `p12`.
        sqlx::query(
            "UPDATE m_photos.assets SET space_id = $1, folder_path = 'Photos' WHERE id = ANY($2)",
        )
        .bind(Uuid::now_v7())
        .bind(vec![p(10), p(11), p(12), p(13)])
        .execute(tx.conn())
        .await
        .unwrap();
        for (still, clip) in [(p(10), p(11)), (p(12), p(13))] {
            sqlx::query(
                "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/quicktime', \
                 file_etag = 'e', motion_of = $1 WHERE id = $2",
            )
            .bind(still)
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        }

        let private = album_of(&h, &mut tx, &owner, "Private").await;
        for n in [1, 2] {
            item(&mut tx, private, p(n), &owner).await;
        }
        let trip = album_of(&h, &mut tx, &owner, "Trip").await;
        for n in [3, 4, 8, 9] {
            item(&mut tx, trip, p(n), &owner).await;
        }
        for n in [5, 6, 7] {
            item(&mut tx, trip, p(n), &bob).await;
        }
        share_album(
            &mut tx,
            &owner,
            trip,
            &carol,
            &[p(3), p(4), p(5), p(7), p(8), p(9)],
        )
        .await;
        share_album(&mut tx, &owner, trip, &bob, &[]).await;
        let motion = album_of(&h, &mut tx, &owner, "Motion").await;
        for n in [10, 11, 12, 13] {
            item(&mut tx, motion, p(n), &owner).await;
        }
        share_album(&mut tx, &owner, motion, &carol, &[p(10), p(11), p(13)]).await;
        let everyone = album_of(&h, &mut tx, &owner, "Everyone").await;
        item(&mut tx, everyone, p(14), &owner).await;
        share_album(&mut tx, &owner, everyone, &carol, &[p(14)]).await;
        let empty = album_of(&h, &mut tx, &owner, "Empty").await;
        share_album(&mut tx, &owner, empty, &carol, &[]).await;
        let bobs = album_of(&h, &mut tx, &bob, "Bobs").await;
        item(&mut tx, bobs, p(15), &bob).await;
        item(&mut tx, bobs, p(16), &owner).await;
        share_album(&mut tx, &bob, bobs, &owner, &[p(15), p(16)]).await;

        let relation = |album, relation, subject| {
            TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/album", album),
                relation,
                subject,
            ))
        };
        let account =
            |who: &Principal| SubjectRef::new("core/account", who.account_id().unwrap().uuid());
        let household = SubjectRef::new("core/household", home.uuid()).with_relation("edit");
        crate::test_support::engine()
            .write(
                &mut tx,
                &owner,
                &[relation(everyone, "viewer", household)],
                &[],
            )
            .await
            .unwrap();
        crate::test_support::engine()
            .write(
                &mut tx,
                &owner,
                &[relation(trip, "contributor", account(&bob))],
                &[],
            )
            .await
            .unwrap();
        for (album, cover) in [(trip, p(4)), (private, p(1))] {
            sqlx::query("UPDATE m_photos.albums SET cover_asset_id = $2 WHERE id = $1")
                .bind(album)
                .bind(cover)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(p(8))
            .execute(tx.conn())
            .await
            .unwrap();
        hide(&mut tx, p(9), &carol).await;
        // Carol and Bob opened `Trip` long ago, so the list counts for them.
        for who in [&carol, &bob] {
            sqlx::query(
                "INSERT INTO m_photos.album_visits (household_id, account_id, album_id, \
                 looked_at) VALUES (core.current_household(), $1, $2, 'epoch')",
            )
            .bind(who.account_id().unwrap().uuid())
            .bind(trip)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let label = |id: &str| {
            let n = photos.iter().position(|photo| global_asset(*photo) == id);
            format!("p{}", n.unwrap() + 1)
        };
        let scope = TxScope::for_job(home, "test");
        let mut lines = Vec::new();
        for (name, who) in [
            ("owner", &owner),
            ("bob", &bob),
            ("carol", &carol),
            ("dave", &dave),
        ] {
            let every = AlbumsQuery {
                filter: Some("all".to_owned()),
                ..AlbumsQuery::default()
            };
            let page = super::list_albums(&h.ctx, &scope, who, &every)
                .await
                .unwrap();
            let mut cards: Vec<_> = page.items.iter().collect();
            cards.sort_by(|a, b| a.title.cmp(&b.title));
            for card in cards {
                let id: Uuid = card.id.rsplit(':').next().unwrap().parse().unwrap();
                let listed = crate::album_listing::list_album_assets(
                    &h.ctx,
                    &scope,
                    who,
                    id,
                    &PageRequest {
                        cursor: None,
                        limit: None,
                    },
                    None,
                )
                .await
                .unwrap();
                let listed: Vec<String> = serde_json::to_value(listed.items)
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| label(item["id"].as_str().unwrap()))
                    .collect();
                lines.push(format!(
                    "{name} {}: count {} cover {} shared {} {} never {:?} new {:?} [{}]",
                    card.title,
                    card.count,
                    card.cover.as_deref().map_or("-".to_owned(), label),
                    card.shared,
                    card.role,
                    card.never_opened.unwrap(),
                    card.new_count.unwrap(),
                    listed.join(" "),
                ));
            }
        }
        assert_eq!(lines.join("\n"), EXPECTED_MIXED);
    }

    const EXPECTED_MIXED: &str = "\
        owner Bobs: count 2 cover p16 shared true viewer never true new 0 [p16 p15]\n\
        owner Empty: count 0 cover - shared true owner never false new 0 []\n\
        owner Everyone: count 1 cover p14 shared true owner never false new 0 [p14]\n\
        owner Motion: count 2 cover p12 shared true owner never false new 0 [p12 p10]\n\
        owner Private: count 2 cover p1 shared false owner never false new 0 [p2 p1]\n\
        owner Trip: count 4 cover p4 shared true owner never false new 1 [p9 p5 p4 p3]\n\
        bob Bobs: count 2 cover p16 shared true owner never false new 1 [p16 p15]\n\
        bob Everyone: count 1 cover p14 shared true viewer never true new 0 [p14]\n\
        bob Trip: count 5 cover p4 shared true contributor never false new 2 [p9 p7 p6 p5 p4]\n\
        carol Empty: count 0 cover - shared true viewer never true new 0 []\n\
        carol Everyone: count 1 cover p14 shared true viewer never true new 0 [p14]\n\
        carol Motion: count 2 cover p13 shared true viewer never true new 0 [p13 p10]\n\
        carol Trip: count 4 cover p4 shared true viewer never false new 4 [p7 p5 p4 p3]\n\
        dave Everyone: count 1 cover p14 shared true viewer never true new 0 [p14]";

    /// `who`'s page of the album: the ids marked new, `totals` and the next cursor.
    async fn marks(
        w: &Contributed,
        who: &Principal,
        limit: Option<u32>,
        cursor: Option<String>,
        since: Option<&str>,
    ) -> Result<(Vec<String>, serde_json::Value, Option<String>), Problem> {
        let mut tx = begin(w.test_db.db(), w.home).await;
        let page = crate::album_listing::list_assets_since(
            &w.h.ctx,
            &mut tx,
            who,
            w.album,
            &PageRequest { cursor, limit },
            since,
            MAX_SET,
        )
        .await?;
        tx.commit().await.unwrap();
        let marked = page
            .items
            .into_iter()
            .filter(|item| item.is_new == Some(true))
            .map(|item| item.id)
            .collect();
        Ok((
            marked,
            serde_json::to_value(page.totals).unwrap(),
            page.next_cursor,
        ))
    }

    fn globals(ids: &[Uuid]) -> BTreeSet<String> {
        ids.iter()
            .map(|id| format!("stube:photos:asset:{id}"))
            .collect()
    }

    fn set(ids: &[String]) -> BTreeSet<String> {
        ids.iter().cloned().collect()
    }

    #[tokio::test]
    async fn an_album_marks_as_many_photos_as_the_list_counts() {
        let w = contributed().await;

        let (marked, totals, _) = marks(&w, &w.carol, None, None, None).await.unwrap();
        assert!(marked.is_empty(), "never opened marks nothing");
        assert_eq!(
            (totals["new"].as_i64(), totals["never_opened"].as_bool()),
            (Some(0), Some(true))
        );
        assert!(totals.get("new_since").is_none());
        let (marked, totals, _) = marks(&w, &w.owner, None, None, None).await.unwrap();
        assert_eq!(
            i64::try_from(marked.len()).unwrap(),
            marker(&w, &w.owner).await.1
        );
        assert_eq!(
            (totals["new"].as_i64(), totals["never_opened"].as_bool()),
            (Some(1), Some(false))
        );

        seen(&w, &w.carol, later()).await;
        seen(&w, &w.owner, later()).await;
        seen(&w, &w.bob, later()).await;
        let added = owner_adds(&w, 2).await;

        for viewer in [&w.carol, &w.bob] {
            let (marked, totals, _) = marks(&w, viewer, None, None, None).await.unwrap();
            assert_eq!(set(&marked), globals(&added));
            assert_eq!(totals["new"].as_i64(), Some(marker(&w, viewer).await.1));
        }
        let (marked, totals, _) = marks(&w, &w.owner, None, None, None).await.unwrap();
        assert!(marked.is_empty(), "their own");
        assert_eq!(totals["new"].as_i64(), Some(0));
    }

    #[tokio::test]
    async fn a_visit_keeps_its_marks_after_the_album_is_seen() {
        let w = contributed().await;
        seen(&w, &w.carol, later()).await;
        // Back to now, so what follows is after the look.
        looked_now(&w, &w.carol).await;
        let added = owner_adds(&w, 2).await;

        let (first, totals, cursor) = marks(&w, &w.carol, Some(1), None, None).await.unwrap();
        let since = totals["new_since"].as_str().unwrap().to_owned();
        seen(&w, &w.carol, later()).await;
        let (second, _, _) = marks(&w, &w.carol, Some(1), cursor, None).await.unwrap();

        assert_eq!(set(&[first, second].concat()), globals(&added));
        // Another device, after the first one looked.
        let (other, totals, _) = marks(&w, &w.carol, None, None, None).await.unwrap();
        assert_eq!(other, Vec::<String>::new());
        assert_eq!(totals["new"].as_i64(), Some(0));
        // The open window reads again from the start.
        let (again, totals, _) = marks(&w, &w.carol, None, None, Some(&since)).await.unwrap();
        assert_eq!(set(&again), globals(&added));
        assert_eq!(totals["new_since"].as_str(), Some(since.as_str()));
    }

    #[tokio::test]
    async fn an_owner_who_never_looked_can_count_from_the_start_again() {
        let w = contributed().await;
        let (first, totals, _) = marks(&w, &w.owner, None, None, None).await.unwrap();
        let since = totals["new_since"].as_str().unwrap().to_owned();
        seen(&w, &w.owner, later()).await;

        let (again, _, _) = marks(&w, &w.owner, None, None, Some(&since)).await.unwrap();

        assert_eq!(first.len(), 1);
        assert_eq!(again, first);
    }

    #[tokio::test]
    async fn a_photo_added_during_a_visit_is_marked_and_a_gone_one_is_not() {
        let w = contributed().await;
        looked_now(&w, &w.carol).await;
        let added = owner_adds(&w, 4).await;
        let (_, totals, _) = marks(&w, &w.carol, None, None, None).await.unwrap();
        let since = totals["new_since"].as_str().unwrap().to_owned();
        seen(&w, &w.carol, later()).await;
        let during = owner_adds(&w, 1).await;
        let mut tx = begin(w.test_db.db(), w.home).await;
        sqlx::query("DELETE FROM m_photos.album_items WHERE asset_id = $1")
            .bind(added[0])
            .execute(tx.conn())
            .await
            .unwrap();
        hide(&mut tx, added[1], &w.carol).await;
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(added[2])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let (marked, totals, _) = marks(&w, &w.carol, None, None, Some(&since)).await.unwrap();

        assert_eq!(set(&marked), globals(&[added[3], during[0]]));
        assert_eq!(totals["new"].as_i64(), Some(2));
    }

    #[tokio::test]
    async fn the_number_stops_at_a_hundred_and_every_new_photo_is_marked() {
        let w = contributed().await;
        looked_now(&w, &w.carol).await;
        owner_adds(&w, 103).await;

        let (marked, totals, _) = marks(&w, &w.carol, Some(200), None, None).await.unwrap();

        assert_eq!((marked.len(), totals["new"].as_i64()), (103, Some(100)));
    }

    #[tokio::test]
    async fn a_cursor_from_before_there_were_marks_still_pages_without_them() {
        let w = contributed().await;
        looked_now(&w, &w.carol).await;
        owner_adds(&w, 2).await;
        let (_, _, cursor) = marks(&w, &w.carol, Some(1), None, None).await.unwrap();
        let old = crate::album_listing::tests::without_reference(
            &w.h,
            &w.carol,
            w.album,
            &cursor.unwrap(),
        );

        let (marked, _, _) = marks(&w, &w.carol, Some(1), Some(old), None).await.unwrap();

        assert_eq!(marked, Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_new_since_that_is_no_past_time_is_refused() {
        let w = contributed().await;
        let future = later()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        for since in ["yesterday", future.as_str()] {
            let refused = marks(&w, &w.carol, None, None, Some(since))
                .await
                .unwrap_err();
            assert_eq!(refused.status().as_u16(), 400, "{since}");
        }
    }

    /// `who` looked just now, by the database's clock.
    async fn looked_now(w: &Contributed, who: &Principal) {
        seen(w, who, time::OffsetDateTime::now_utc()).await;
    }
}
