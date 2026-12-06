//! Identity for the Stube core: accounts, households and memberships,
//! authentication, the OAuth 2.1/OpenID Connect provider and token
//! verification (the `identity` change).

pub mod accounts;
pub mod authn;
pub mod bootstrap;
pub mod clock;
pub mod config;
pub mod crypto;
pub mod pages;

pub use config::{HouseholdCreation, IdentityConfig};

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/identity`, applied after `core/db`.
const MIGRATIONS: [Migration; 5] = [
    Migration {
        version: 1,
        name: "accounts",
        sql: include_str!("../migrations/0001_accounts.sql"),
    },
    Migration {
        version: 2,
        name: "credentials",
        sql: include_str!("../migrations/0002_credentials.sql"),
    },
    Migration {
        version: 3,
        name: "rate_limits",
        sql: include_str!("../migrations/0003_rate_limits.sql"),
    },
    Migration {
        version: 4,
        name: "passkeys",
        sql: include_str!("../migrations/0004_passkeys.sql"),
    },
    Migration {
        version: 5,
        name: "sessions",
        sql: include_str!("../migrations/0005_sessions.sql"),
    },
];

/// The identity tables' migrations, tracked as `core/identity` in schema
/// `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("identity", &MIGRATIONS)
}

/// The identity services the server binary wires into its routers.
#[derive(Debug, Clone)]
pub struct Identity {
    config: IdentityConfig,
}

impl Identity {
    /// Creates the identity services from the `[identity]` section.
    #[must_use]
    pub fn new(config: IdentityConfig) -> Self {
        Self { config }
    }

    /// The `[identity]` section the services run with.
    #[must_use]
    pub fn config(&self) -> &IdentityConfig {
        &self.config
    }
}
