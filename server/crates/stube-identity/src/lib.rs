//! Identity for the Stube core: accounts, households and memberships,
//! authentication, the OAuth 2.1/OpenID Connect provider and token
//! verification (the `identity` change).

pub mod config;
pub mod crypto;

pub use config::{HouseholdCreation, IdentityConfig};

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
