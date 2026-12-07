//! The MCP host: the contribution rules a module's tools, resources and prompts must
//! satisfy (mcp-host design D3), and the endpoint that serves them.

pub mod auth;
pub mod config;
pub mod endpoint;
pub mod limits;
pub mod peek;
pub mod validate;
