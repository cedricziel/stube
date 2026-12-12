//! The idempotency store (design §8): separate household and instance REST request
//! replay tables, the fingerprint, `PgIdempotency` and the layer that uses it.

mod fingerprint;
mod layer;
mod store;
mod sweep;

pub use fingerprint::rest_fingerprint;
pub(crate) use layer::with_idempotency;
pub use layer::{IDEMPOTENCY_KEY, IDEMPOTENCY_REPLAYED};
pub use store::PgIdempotency;
pub use stube_sdk::IdempotencyCompletion;
pub use sweep::sweep_expired;

#[cfg(test)]
mod tests;
