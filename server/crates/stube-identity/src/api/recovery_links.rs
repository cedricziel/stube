//! `/admin/accounts` (the `accounts` spec, "Admin-issued account recovery"): an instance
//! admin lets a locked-out person back in with the link `stube admin recovery-link` makes.
//!
//! The link takes the account over, so making one needs step-up every time, never works for
//! another administrator, and only the one answer that makes it carries it.
//! There is no MCP tool: `/mcp` tokens never carry `instance:admin`, and a credential must
//! not reach a model.

use axum::extract::Path;
use axum::routing::post;
use axum::{Extension, Json};
use http::header::{CACHE_CONTROL, HeaderName};
use http::{Method, StatusCode};
use serde::Serialize;
use stube_sdk::{CoreProblem, Principal, Problem};
use time::OffsetDateTime;

use super::household::target;
use super::{ApiHandle, Route, internal};
use crate::bootstrap::{issue_recovery_link_in, revoke_recovery_link_in};

pub(super) fn routes() -> Vec<Route> {
    vec![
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
    let administers: Option<bool> = sqlx::query_scalar(
        "SELECT instance_admin FROM core.accounts \
         WHERE id = $1 AND kind = 'person' AND status = 'active' FOR UPDATE",
    )
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .map_err(internal)?;
    match administers {
        None => return Err(Problem::core(CoreProblem::NotFound)),
        Some(true) => {
            return Err(Problem::core(CoreProblem::Conflict).with_detail(
                "a recovery link for an administrator of this server can only be made on the \
                 server itself, with `stube admin recovery-link`",
            ));
        }
        Some(false) => {}
    }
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
    let revoked = revoke_recovery_link_in(&mut tx, account)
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
