//! The public Stube SDK: the module contract and the registry that holds modules.
//!
//! Every public item is part of the module contract, so every one is documented.

#![deny(missing_docs)]

pub mod contributions;
pub mod http;
pub mod ids;
mod migration;
mod module;
pub mod principal;
pub mod problem;
mod registry;
pub mod scope;
pub mod snapshot;
pub mod well_known;

/// The database types modules use, at the core's versions.
pub mod db {
    pub use sqlx;
}

/// The `semver` crate, whose `Version` the contract API uses.
pub use semver;
/// The `time` crate, whose `OffsetDateTime` the contract API uses.
pub use time;

pub use contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, Contributions,
    DuplicateValidator, Validators,
};
pub use ids::{AccountId, GlobalId, HouseholdId, Id, IdError, IdKind, SessionId};
pub use migration::Migration;
pub use module::{Capability, Hosts, MODULE_CONTRACT_VERSION, Manifest, Module, ModuleError};
pub use principal::{
    AppPasswordVerifier, BoxFuture, ClientId, Jti, LinkLookup, LinkState, Principal, PrincipalKind,
    Role, Scopes, TokenVerifier,
};
pub use problem::{CoreProblem, FieldError, Problem};
pub use registry::{ModulesConfig, RESERVED_IDS, Registry, RegistryError, StartupOrder};
pub use scope::{Actor, HouseholdTx, TxScope, TxSource};
pub use snapshot::{BackfillDecl, SnapshotRecord, SnapshotSource};
pub use well_known::WellKnownClaim;
