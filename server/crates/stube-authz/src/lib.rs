//! Relationship-based authorization for the Stube core (the `authorization` change):
//! the compiled schema of every declared object type, and (in later groups) the tuple
//! store, the check engine, sharing and share links.

pub mod builtins;
pub mod config;
pub mod schema;
pub mod validator;

pub use config::AuthzConfig;
pub use schema::CompiledSchema;
pub use validator::AuthzTypeValidator;
