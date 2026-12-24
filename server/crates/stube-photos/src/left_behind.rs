//! Left-behind albums as the household's owners see them: enough to end one, and nothing of
//! what it shows (change `photos-family-albums`, decision 2).

use serde::{Deserialize, Serialize};
use stube_sdk::authz::{Authz, ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    ChangeKind, CoreProblem, IdempotencyCompletion, ModuleCtx, Page, PageRequest, Principal,
    Problem, StoredResponse, query_fingerprint,
};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::albums::{COLLECTION, account_id, global_id};

const LIST_OP: &str = "photos.albums.left-behind";

/// A shared album whose owner left, as a household owner sees it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub(crate) struct PhotosLeftBehindAlbum {
    /// The global album id, `stube:photos:album:<uuid>`.
    pub(crate) id: String,
    pub(crate) title: String,
    /// Who left, `stube:core:account:<uuid>`.
    pub(crate) left_by: String,
    /// Whether everyone in the household sees it, people who join later included.
    pub(crate) everyone_in_household: bool,
    /// How many people see it; `null` for everyone in the household.
    pub(crate) people: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    title: String,
    owner_account: Uuid,
    left_at: OffsetDateTime,
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    left_at: OffsetDateTime,
    id: Uuid,
}

async fn owns_household(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
) -> Result<bool, Problem> {
    let household = ObjectRef::new("core/household", tx.household().uuid());
    Ok(authz.check(tx, principal, "own", &household).await?)
}

/// Who sees `album` besides its `owner`: everyone in the household, or how many people.
async fn audience(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
) -> Result<(bool, i64), Problem> {
    let object = ObjectRef::new("photos/album", album);
    let household = SubjectRef::new("core/household", tx.household().uuid());
    let everyone = authz
        .has_subject(tx, &object, &household.clone().with_relation("edit"))
        .await?
        || authz
            .has_subject(tx, &object, &household.with_relation("view"))
            .await?;
    let owner = SubjectRef::new("core/account", owner);
    let people = authz
        .list_subjects(tx, &object, "view")
        .await?
        .iter()
        .filter(|viewer| viewer.type_name == "core/account" && **viewer != owner)
        .count();
    Ok((everyone, i64::try_from(people).unwrap_or(i64::MAX)))
}

/// One page of the shared albums left behind, longest left first. An album nobody sees is
/// nobody's business, so it is not listed and a page may be short.
pub(crate) async fn list(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    page: &PageRequest,
) -> Result<Page<PhotosLeftBehindAlbum>, Problem> {
    let authz = ctx.authz()?;
    if !owns_household(tx, authz, principal).await? {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let fingerprint = query_fingerprint(&serde_json::json!({}))?;
    let after: Option<Cursor> = page
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx
                .cursors()
                .open(principal, LIST_OP, fingerprint, cursor)?;
            serde_json::from_value(keyset).map_err(|error| Problem::internal(&error))
        })
        .transpose()?;
    let limit = usize::try_from(page.limit()).unwrap_or(usize::MAX);
    let mut rows: Vec<Row> = sqlx::query_as(
        "SELECT a.id, a.title, a.owner_account, l.left_at FROM m_photos.left_albums l \
           JOIN m_photos.albums a ON a.household_id = l.household_id AND a.id = l.album_id \
          WHERE $1::timestamptz IS NULL OR (l.left_at, a.id) > ($1, $2) \
          ORDER BY l.left_at, a.id LIMIT $3",
    )
    .bind(after.as_ref().map(|after| after.left_at))
    .bind(after.as_ref().map(|after| after.id))
    .bind(i64::from(page.limit()) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let has_more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = match rows.last() {
        Some(last) if has_more => {
            let keyset = serde_json::to_value(Cursor {
                left_at: last.left_at,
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
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let (everyone, people) = audience(tx, authz, row.id, row.owner_account).await?;
        if everyone || people > 0 {
            items.push(PhotosLeftBehindAlbum {
                id: global_id(row.id)?.to_string(),
                title: row.title,
                left_by: account_id(row.owner_account)?,
                everyone_in_household: everyone,
                people: (!everyone).then_some(people),
            });
        }
    }
    Ok(Page { items, next_cursor })
}

/// Deletes the left-behind `album` for a household owner. Anyone else who sees it is told
/// they may not; for everyone else, and for any other album, there is nothing here.
pub(crate) async fn delete(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
) -> Result<(), Problem> {
    let authz = ctx.authz()?;
    let not_found = || Problem::core(CoreProblem::NotFound);
    let owner: Uuid =
        sqlx::query_scalar("SELECT owner_account FROM m_photos.albums WHERE id = $1 FOR UPDATE")
            .bind(album)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
            .ok_or_else(not_found)?;
    if !crate::members::settle(tx, authz, album, owner).await? {
        return Err(not_found());
    }
    let object = ObjectRef::new("photos/album", album);
    if !owns_household(tx, authz, principal).await? {
        return Err(if authz.check(tx, principal, "view", &object).await? {
            Problem::core(CoreProblem::Forbidden)
        } else {
            not_found()
        });
    }
    let (everyone, people) = audience(tx, authz, album, owner).await?;
    if !everyone && people == 0 {
        return Err(not_found());
    }
    authz.remove_object(tx, principal, &object).await?;
    let global = crate::album_delete::delete_row(ctx, tx, album).await?;
    // Last: the collection's counter stays locked until commit.
    ctx.changes()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, COLLECTION, &[(global, ChangeKind::Destroyed)])
        .await
}

/// [`list`] in its own household transaction, as the route calls it.
pub(crate) async fn list_left_behind(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    page: &PageRequest,
) -> Result<Page<PhotosLeftBehindAlbum>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let found = list(ctx, &mut tx, principal, page).await?;
    tx.commit().await?;
    Ok(found)
}

/// [`delete`] in its own household transaction, completing the request's idempotency key
/// with it.
pub(crate) async fn delete_left_behind(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    album: Uuid,
    completion: Option<&IdempotencyCompletion>,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    delete(ctx, &mut tx, principal, album).await?;
    if let Some(completion) = completion {
        let stored = StoredResponse {
            status: 204,
            headers: Vec::new(),
            body: Vec::new().into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(())
}
