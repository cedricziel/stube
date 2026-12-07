//! The search index, its embedding spaces and the activity feed tables for the Stube
//! core (the `search-and-activity` change). Owns `core.search_*` and `core.activities`.

pub mod config;

pub use config::{SearchConfig, SearchConfigError};
