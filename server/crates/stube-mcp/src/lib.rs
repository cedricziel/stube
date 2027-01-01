//! The MCP host: the contribution rules a module's tools, resources and prompts must
//! satisfy (mcp-host design D3), and the endpoint that serves them.

pub mod aggregate;
pub mod approvals;
pub mod audit;
pub mod auth;
pub mod catalog;
pub mod config;
pub mod confirm;
pub mod consent;
pub mod core_tools;
pub mod endpoint;
pub mod limits;
pub mod peek;
pub mod pipeline;
mod published;
mod replay;
mod sessions;
pub mod validate;

use stube_db::migrate::MigrationSource;
use stube_sdk::contributions::Contributions;
use stube_sdk::events::EventType;
use stube_sdk::{Migration, ModuleError};

/// The migrations of `core/mcp`, applied after `core/db`.
const MIGRATIONS: [Migration; 3] = [
    Migration {
        version: 1,
        name: "mcp_approvals",
        sql: include_str!("../migrations/0001_mcp_approvals.sql"),
    },
    Migration {
        version: 2,
        name: "mcp_confirmation_sweep",
        sql: include_str!("../migrations/0002_mcp_confirmation_sweep.sql"),
    },
    Migration {
        version: 3,
        name: "approval_account_cascade",
        sql: include_str!("../migrations/0003_approval_account_cascade.sql"),
    },
];

/// The MCP tables' migrations, tracked as `core/mcp` in schema `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("mcp", &MIGRATIONS)
}

/// The core's MCP contributions (design D8): the approval events it publishes.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(contributions: &mut Contributions) -> Result<(), ModuleError> {
    contributions.add(EventType::new(consent::APPROVAL_CREATED));
    contributions.add(approvals::choice_subscriber());
    for tool in core_tools::tools().map_err(|error| ModuleError(error.to_string()))? {
        contributions.add(tool);
    }
    Ok(())
}
