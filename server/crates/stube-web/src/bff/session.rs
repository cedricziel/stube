//! `GET /bff/session` (design D16, session endpoint): what the shell boots
//! with, or `401 unauthenticated`.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use http::HeaderMap;
use http::header::CACHE_CONTROL;
use serde_json::json;
use stube_sdk::problem::{CoreProblem, Problem};
use time::format_description::well_known::Rfc3339;

use super::{BffServices, NO_STORE, cookies, store};
use crate::serve::base_headers;

pub(super) async fn session(State(bff): State<Arc<BffServices>>, headers: HeaderMap) -> Response {
    let cookie = cookies(&headers).find(|(name, _)| *name == store::COOKIE);
    let found = match cookie {
        Some((_, value)) => store::find(&bff, value).await,
        None => Ok(None),
    };
    let mut response = match found {
        Ok(Some(session)) => {
            let rfc3339 = |t: time::OffsetDateTime| t.format(&Rfc3339).ok();
            Json(json!({
                "account_id": session.account,
                "household_id": session.household,
                "display_name": session.display_name,
                "language": session.language,
                "role": session.role,
                "scopes": session.scopes,
                "csrf_token": session.csrf_token,
                "admin": session.has_admin.then(|| json!({
                    "active": true,
                    "auth_time": session.admin_auth_time.and_then(rfc3339),
                })),
                "idle_expires_at": rfc3339(session.idle_expires_at),
            }))
            .into_response()
        }
        Ok(None) => Problem::core(CoreProblem::Unauthenticated).into_response(),
        Err(error) => {
            tracing::error!(%error, "could not read a web session");
            Problem::core(CoreProblem::NotReady).into_response()
        }
    };
    let headers = response.headers_mut();
    base_headers(headers);
    // A session answer is per browser and must never be reused.
    headers.insert(CACHE_CONTROL, NO_STORE);
    response
}
