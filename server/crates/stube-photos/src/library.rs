//! The caller's library: the photos they hold, resolved live from authorization (design D9).

use axum::http::StatusCode;
use stube_sdk::authz::{Authz, ListedObjects};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Principal, Problem};
use uuid::Uuid;

const AUTHZ_PAGE_SIZE: u16 = 500;

/// The type of the problem that says the library is over the limit.
pub(crate) const LIBRARY_TOO_LARGE: &str = "urn:stube:problem:photos:library-too-large";

/// The ids of every photo the caller holds (`library`), at most `max`.
///
/// # Errors
///
/// `503 library-too-large` past `max`, or a problem when authorization or the database fails.
pub(crate) async fn library_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    max: u32,
) -> Result<Vec<Uuid>, Problem> {
    asset_ids(tx, authz, principal, "library", max).await
}

/// The ids of every photo the caller may view, those of albums shared with them included, at
/// most `max`.
///
/// # Errors
///
/// As [`library_ids`].
pub(crate) async fn viewable_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    max: u32,
) -> Result<Vec<Uuid>, Problem> {
    asset_ids(tx, authz, principal, "view", max).await
}

async fn asset_ids(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    principal: &Principal,
    permission: &str,
    max: u32,
) -> Result<Vec<Uuid>, Problem> {
    let mut cursor = None;
    let mut ids = Vec::new();
    loop {
        let page: ListedObjects = authz
            .list_objects(
                tx,
                principal,
                permission,
                "photos/asset",
                cursor.as_deref(),
                AUTHZ_PAGE_SIZE,
            )
            .await
            .map_err(Problem::from)?;
        if page.all_objects {
            let ids: Vec<Uuid> =
                sqlx::query_scalar("SELECT id FROM m_photos.assets ORDER BY id LIMIT $1")
                    .bind(i64::from(max) + 1)
                    .fetch_all(tx.conn())
                    .await
                    .map_err(|error| Problem::internal(&error))?;
            ensure_library_size(ids.len(), max)?;
            return Ok(ids);
        }
        ids.extend(page.items);
        ensure_library_size(ids.len(), max)?;
        let Some(next) = page.next_cursor else {
            return Ok(ids);
        };
        cursor = Some(next);
    }
}

pub(crate) fn ensure_library_size(len: usize, max: u32) -> Result<(), Problem> {
    if len > usize::try_from(max).unwrap_or(usize::MAX) {
        return Err(Problem::module(
            "photos",
            "library-too-large",
            StatusCode::SERVICE_UNAVAILABLE,
            "Library too large",
        ));
    }
    Ok(())
}
