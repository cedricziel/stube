//! The web desktop's server side (client-architecture design D1, D2): the shell document
//! with its import map and Content-Security-Policy, the shell's assets, and the `[web]`
//! configuration section.

pub mod config;

pub use config::{WebConfig, WebConfigError};
