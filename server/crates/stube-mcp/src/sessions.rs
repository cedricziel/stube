//! Whose session a 2025-11-25 session is (mcp-host design D9). rmcp hands a session to
//! whoever knows its ID; here it answers only the account, client and household that
//! opened it, so nobody else can answer a question put to them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use http::header::{HeaderName, HeaderValue};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use stube_sdk::{AccountId, HouseholdId, Principal};

const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");

/// An ID no session has.
const UNKNOWN: HeaderValue = HeaderValue::from_static("unknown");

/// Who opened a session.
type Owner = (Option<HouseholdId>, Option<AccountId>, Option<String>);

/// The owners of the open sessions.
#[derive(Debug)]
pub(crate) struct Sessions {
    manager: Arc<LocalSessionManager>,
    owners: Mutex<HashMap<String, Owner>>,
}

impl Sessions {
    pub(crate) fn new(manager: Arc<LocalSessionManager>) -> Self {
        Self {
            manager,
            owners: Mutex::default(),
        }
    }

    fn owns(&self, id: &str, owner: &Owner) -> bool {
        self.owners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            == Some(owner)
    }

    /// Notes who opened `id`, and forgets the sessions that ended.
    async fn opened(&self, id: &str, owner: Owner) {
        let open = self.manager.sessions.read().await;
        let mut owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
        owners.retain(|id, _| open.contains_key(id.as_str()));
        owners.entry(id.to_owned()).or_insert(owner);
    }
}

/// Makes a session somebody else opened unknown to the request: a legacy request gets the
/// `404` of an ended session, and a 2026-07-28 request ignores the header as always.
pub(crate) async fn own_session(
    State(sessions): State<Arc<Sessions>>,
    mut request: Request,
    next: Next,
) -> Response {
    let owner: Owner =
        request
            .extensions()
            .get::<Principal>()
            .map_or((None, None, None), |principal| {
                (
                    principal.household_id(),
                    principal.account_id(),
                    principal.client_id().map(|id| id.as_str().to_owned()),
                )
            });
    if let Some(id) = request.headers().get(&SESSION)
        && !id.to_str().is_ok_and(|id| sessions.owns(id, &owner))
    {
        request.headers_mut().insert(SESSION, UNKNOWN);
    }
    let response = next.run(request).await;
    if let Some(id) = response
        .headers()
        .get(&SESSION)
        .and_then(|id| id.to_str().ok())
    {
        sessions.opened(id, owner).await;
    }
    response
}
