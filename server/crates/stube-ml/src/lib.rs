//! The Stube ML worker (photo-intelligence design D1 and D3): a separate process that
//! runs the photo and face models on the household's own machine.

pub mod auth;
pub mod config;
pub mod faces;
pub mod fetch;
pub mod healthcheck;
pub mod http;
pub mod inference;
pub mod logging;
pub mod metrics;
pub mod models;
pub mod preprocess;
pub mod state;

/// The worker's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
