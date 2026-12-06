//! `POST /bff/logout` (design D16, sign-out): revokes the session's token
//! families through identity, ends identity's login session, deletes the
//! web session and clears the cookies. It answers 204 whether or not there
//! was a session, so a retried sign-out is harmless; with a session it
//! needs the request to pass the gateway's CSRF check for unsafe API
//! requests: from this origin, with the session's CSRF token.

use std::sync::Arc;

use axum::extract::State;
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, SET_COOKIE};
use http::{HeaderMap, StatusCode};
use stube_gateway::{carries_csrf_token, csrf_failed, same_origin};
use stube_identity::authn::session::{SESSION_COOKIE, Sessions};
use stube_sdk::problem::{CoreProblem, Problem};

use super::store::{self, Family, StoreError};
use super::{BffServices, NO_STORE, cookie, set_cookie};
use crate::serve::base_headers;

/// Why a sign-out was refused.
enum Refused {
    /// Not from this origin, or without the session's CSRF token.
    Csrf,
    /// The database or identity failed; the session is kept for a retry.
    Unavailable,
}

impl From<StoreError> for Refused {
    fn from(error: StoreError) -> Self {
        tracing::error!(%error, "could not end a web session");
        Self::Unavailable
    }
}

impl From<stube_identity::web::WebTokenError> for Refused {
    fn from(error: stube_identity::web::WebTokenError) -> Self {
        tracing::error!(%error, "identity could not end a web session's tokens");
        Self::Unavailable
    }
}

pub(super) async fn logout(State(bff): State<Arc<BffServices>>, headers: HeaderMap) -> Response {
    let mut response = match end(&bff, &headers).await {
        Ok(login_ended) => signed_out(login_ended),
        Err(Refused::Csrf) => csrf_failed().into_response(),
        Err(Refused::Unavailable) => Problem::core(CoreProblem::NotReady).into_response(),
    };
    let headers = response.headers_mut();
    base_headers(headers);
    headers.insert(CACHE_CONTROL, NO_STORE);
    response
}

/// Ends what the request's cookies name; returns whether it ended a login
/// session. The origin is checked before anything is looked up, so a forged
/// request touches nothing; the web session, under its row lock, needs its
/// CSRF token too. Its families are revoked before the row is deleted, so a
/// failure leaves a session a retry can end. Identity's login session is
/// ended last, also when the web session is already gone.
async fn end(bff: &BffServices, headers: &HeaderMap) -> Result<bool, Refused> {
    let web = cookie(headers, store::COOKIE);
    let login = cookie(headers, SESSION_COOKIE);
    if web.is_none() && login.is_none() {
        return Ok(false);
    }
    if !same_origin(headers, bff.origin()) {
        return Err(Refused::Csrf);
    }
    if let Some(web) = web {
        end_web_session(bff, headers, web).await?;
    }
    if let Some(login) = login {
        bff.tokens.end_browser_session(login).await?;
    }
    Ok(login.is_some())
}

async fn end_web_session(
    bff: &BffServices,
    headers: &HeaderMap,
    cookie: &str,
) -> Result<(), Refused> {
    // Identity revokes on a second connection while the row stays locked.
    let Some(_permit) = bff.second_connection_permit().await else {
        return Err(Refused::Unavailable);
    };
    let mut tx = bff.db.instance_tx().await.map_err(StoreError::Db)?;
    let Some((id, csrf_token)) = store::lock_for_logout(&mut tx, cookie).await? else {
        tx.commit().await.map_err(StoreError::Db)?;
        return Ok(());
    };
    if !carries_csrf_token(headers, &csrf_token) {
        return Err(Refused::Csrf);
    }
    for family in [Family::Household, Family::Admin] {
        match store::lock_refresh(bff, &mut tx, id, family).await {
            Ok(Some(refresh)) => bff.tokens.revoke(&refresh).await?,
            Ok(None) => {}
            // A token that no longer opens cannot be used either, and the
            // family lapses on its own: sign out all the same.
            Err(StoreError::Open) => {
                tracing::warn!(?family, "a web session's refresh token does not open");
            }
            Err(error) => return Err(error.into()),
        }
    }
    store::delete_id(&mut tx, id).await?;
    tx.commit().await.map_err(StoreError::Db)?;
    // After the commit, so a refresh that ended just before cannot put a
    // token back for the deleted session.
    bff.forget_access_tokens(id);
    Ok(())
}

/// 204, clearing the web session's cookie and, when it ended one, identity's
/// login cookie.
fn signed_out(login_ended: bool) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    let headers = response.headers_mut();
    if let Some(clear) = set_cookie(store::COOKIE, "", 0, "Strict") {
        headers.append(SET_COOKIE, clear);
    }
    if login_ended {
        headers.append(SET_COOKIE, Sessions::clear_cookie());
    }
    response
}
