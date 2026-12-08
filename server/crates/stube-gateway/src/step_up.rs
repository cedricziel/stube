//! Step-up for instance-admin routes (files design D25): an unsafe method needs an
//! authentication at most [`STEP_UP_MAX_AGE`] old, so a leaked admin token cannot
//! change instance state long after its owner last signed in (RFC 9470).

use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use http::HeaderValue;
use http::header::WWW_AUTHENTICATE;
use stube_sdk::{CoreProblem, Principal, Problem};
use time::OffsetDateTime;

use crate::errors::rejection;
use crate::table::RouteEntry;

/// How recent `auth_time` must be for an unsafe method on an instance-admin route; the
/// same window identity and the blob store use.
pub(crate) const STEP_UP_MAX_AGE: time::Duration = time::Duration::minutes(10);

/// The `WWW-Authenticate` challenge of a stale authentication (RFC 9470 §3).
const CHALLENGE: &str = "Bearer error=\"insufficient_user_authentication\", max_age=600";

/// Puts the step-up check around `routes`; the scope check must wrap the result, and the
/// authentication layer that one.
pub(crate) fn with_step_up(routes: Router) -> Router {
    routes.layer(middleware::from_fn(require_step_up))
}

async fn require_step_up(request: Request, next: Next) -> Response {
    let Some(entry) = request.extensions().get::<Arc<RouteEntry>>() else {
        // The route lookup layer answers `500` for a request without metadata.
        return next.run(request).await;
    };
    if !entry.instance_admin || is_safe(request.method()) {
        return next.run(request).await;
    }
    let Some(principal) = request.extensions().get::<Principal>() else {
        // The authentication layer refuses an anonymous request first.
        return next.run(request).await;
    };
    if authenticated_recently(principal) {
        return next.run(request).await;
    }
    rejection(
        Problem::core(CoreProblem::StepUpRequired)
            .with_header(WWW_AUTHENTICATE, HeaderValue::from_static(CHALLENGE)),
    )
}

/// Whether the principal authenticated at most [`STEP_UP_MAX_AGE`] ago.
fn authenticated_recently(principal: &Principal) -> bool {
    principal
        .auth_time()
        .is_some_and(|at| OffsetDateTime::now_utc() - at <= STEP_UP_MAX_AGE)
}

/// `GET` and `HEAD` change nothing; every other method on an instance-admin route needs
/// the recent authentication.
fn is_safe(method: &http::Method) -> bool {
    matches!(
        *method,
        http::Method::GET | http::Method::HEAD | http::Method::OPTIONS
    )
}
