//! The MCP host: the contribution rules a module's tools, resources and prompts must
//! satisfy (mcp-host design D3), and the endpoint that serves them.

pub mod approvals;
pub mod auth;
pub mod config;
pub mod consent;
pub mod endpoint;
pub mod limits;
pub mod peek;
pub mod validate;

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/mcp`, applied after `core/db`.
const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "mcp_approvals",
    sql: include_str!("../migrations/0001_mcp_approvals.sql"),
}];

/// The MCP tables' migrations, tracked as `core/mcp` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("mcp", &MIGRATIONS)
}
