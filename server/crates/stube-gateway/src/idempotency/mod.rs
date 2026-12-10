//! The idempotency store (design §8): `core.idempotency_keys`, the REST request
//! fingerprint, `PgIdempotency` and the layer that uses it.

mod fingerprint;
mod layer;
mod store;
mod sweep;

pub use fingerprint::rest_fingerprint;
pub(crate) use layer::with_idempotency;
pub use layer::{IDEMPOTENCY_KEY, IDEMPOTENCY_REPLAYED, IdempotencyCompletion};
pub use store::PgIdempotency;
pub use sweep::sweep_expired;

#[cfg(test)]
mod tests;
