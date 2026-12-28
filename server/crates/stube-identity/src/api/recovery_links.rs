//! `/admin/accounts` (the `accounts` spec, "Admin-issued account recovery"): an instance
//! admin lets a locked-out person back in with the link `stube admin recovery-link` makes.
//!
//! The link takes the account over, so making or revoking one needs authentication within 10
//! minutes and never works for an administrator; only the answer that makes it carries it.
//! There is no MCP tool: `/mcp` tokens never carry `instance:admin`, and a credential must
//! not reach a model.

use axum::extract::Path;
use axum::routing::{get, post};
use axum::{Extension, Json};
use http::header::{CACHE_CONTROL, HeaderName};
use http::{Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};
use stube_db::InstanceTx;
use stube_sdk::{AccountId, CoreProblem, Principal, Problem};
use time::OffsetDateTime;

use super::household::target;
use super::{ApiHandle, Route, internal};
use crate::bootstrap::{issue_recovery_link_in, live_link, revoke_recovery_link_in};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (Method::GET, "/accounts", "listAccounts", get(list)),
        (
            Method::POST,
            "/accounts/{id}/recovery-link",
            "createRecoveryLink",
            post(create),
        ),
        (
            Method::DELETE,
            "/accounts/{id}/recovery-link",
            "revokeRecoveryLink",
            axum::routing::delete(revoke),
        ),
    ]
}

/// Locks the active person `account`; refuses one who administers the instance.
async fn lock_target(tx: &mut InstanceTx, account: AccountId) -> Result<(), Problem> {
    let administers: Option<bool> = sqlx::query_scalar(
        "SELECT instance_admin FROM core.accounts \
         WHERE id = $1 AND kind = 'person' AND status = 'active' FOR UPDATE",
    )
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(internal)?;
    match administers {
        None => Err(Problem::core(CoreProblem::NotFound)),
        Some(true) => Err(Problem::core(CoreProblem::Conflict).with_detail(
            "only `stube admin recovery-link` on the server itself makes or replaces a \
             recovery link for an administrator of this server",
        )),
        Some(false) => Ok(()),
    }
}

#[derive(Serialize, sqlx::FromRow)]
struct AccountBody {
    id: AccountId,
    username: String,
    display_name: String,
    status: String,
    instance_admin: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    recovery_link_expires_at: Option<OffsetDateTime>,
}

async fn list(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    services.instance_admin(&principal).await?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let items: Vec<AccountBody> = sqlx::query_as(concat!(
        "SELECT a.id, a.username, a.display_name, a.status, a.instance_admin, \
                (SELECT max(l.expires_at) FROM core.one_time_links l \
                 WHERE l.account_id = a.id AND ",
        live_link!(),
        ") AS recovery_link_expires_at \
         FROM core.accounts a WHERE a.kind = 'person' ORDER BY a.display_name, a.id"
    ))
    .bind(services.clock.now())
    .fetch_all(tx.conn())
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}

#[derive(Serialize)]
struct LinkBody {
    url: String,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
}

async fn create(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<(StatusCode, [(HeaderName, &'static str); 1], Json<LinkBody>), Problem> {
    let services = handle.get()?;
    let admin = services.stepped_up_admin(&principal).await?;
    let account = target(&id)?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    lock_target(&mut tx, account).await?;
    let link = issue_recovery_link_in(
        &mut tx,
        &services.public_url,
        account,
        Some(admin),
        services.clock.now(),
    )
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    tracing::warn!(
        account = %account.uuid(),
        issued_by = %admin.uuid(),
        "an instance admin made a recovery link"
    );
    Ok((
        StatusCode::CREATED,
        [(CACHE_CONTROL, "no-store")],
        Json(LinkBody {
            url: link.url,
            expires_at: link.expires_at,
        }),
    ))
}

async fn revoke(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let admin = services.stepped_up_admin(&principal).await?;
    let account = target(&id)?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    lock_target(&mut tx, account).await?;
    let revoked = revoke_recovery_link_in(&mut tx, account, services.clock.now())
        .await
        .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    if !revoked {
        return Err(Problem::core(CoreProblem::NotFound)
            .with_detail("this person has no unused recovery link"));
    }
    tracing::info!(
        account = %account.uuid(),
        revoked_by = %admin.uuid(),
        "an instance admin revoked a recovery link"
    );
    Ok(StatusCode::NO_CONTENT)
}
