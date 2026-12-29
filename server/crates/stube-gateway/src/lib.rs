//! The Stube API gateway: one route table for core and module REST routes and module
//! protocol routes, mounted on one router behind one request pipeline (api-gateway
//! design §2, §3).

mod auth;
mod changes;
mod compression;
mod cors;
mod csrf;
mod cursors;
mod deprecation;
mod errors;
mod household;
mod idempotency;
mod limits;
mod link_form;
mod lookup;
mod migrations;
mod openapi;
mod ratelimit;
mod request_id;
mod scope;
mod sealed;
mod step_up;
mod stored;
mod sweeper;
mod table;
mod web_session;

#[cfg(test)]
mod testing;

pub use auth::{MissingVerifier, Verifiers, VerifiersBuilder};
pub use changes::{AclEpoch, AuthzEpoch, PgChanges, ZeroEpoch, prune_changes};
pub use compression::with_compression;
pub use cors::{CorsConfig, with_cors};
pub use csrf::{CSRF_HEADER, carries_csrf_token, csrf_failed, same_origin};
pub use cursors::SealedCursors;
pub use errors::with_error_rendering;
pub use household::HouseholdBinding;
pub use idempotency::{
    IDEMPOTENCY_KEY, IDEMPOTENCY_REPLAYED, IdempotencyCompletion, PgIdempotency, rest_fingerprint,
    sweep_expired,
};
pub use migrations::migrations;
pub use openapi::compose;
pub use ratelimit::{ClientIp, Quota, RateLimitConfig, RateLimits, ip_limited};
pub use request_id::{X_REQUEST_ID, acceptable_request_id, with_request_id};
pub use sweeper::Sweepers;
pub use table::{RouteEntry, RouteTable, register_validators};
pub use web_session::{WEB_SESSION_COOKIE, WebCredential, WebSessionAuthenticator};
