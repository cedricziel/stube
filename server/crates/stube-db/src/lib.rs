//! PostgreSQL for the Stube core: the connection pool, migrations and
//! household isolation.

pub mod migrate;
mod pool;
#[cfg(feature = "testing")]
pub mod testing;

pub use pool::{Db, DbError, DbSettings};
