//! The `[mcp]` section (mcp-host design D13). The endpoint stays off until a later group
//! turns it on by default.

use serde::Deserialize;

/// The MCP host's configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpConfig {
    /// Whether `/mcp` is served.
    #[serde(default)]
    pub enabled: bool,
    /// Origins allowed to reach the endpoint beyond the server's own.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
    /// The largest request body accepted.
    #[serde(default = "default_max_request_bytes")]
    pub max_request_bytes: usize,
    /// How long audit rows are kept.
    #[serde(default = "default_audit_retention_days")]
    pub audit_retention_days: u32,
    /// Per-client and per-account limits.
    #[serde(default)]
    pub rate_limit: McpRateLimit,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            allowed_origins: Vec::new(),
            max_request_bytes: default_max_request_bytes(),
            audit_retention_days: default_audit_retention_days(),
            rate_limit: McpRateLimit::default(),
        }
    }
}

const fn default_max_request_bytes() -> usize {
    4 * 1024 * 1024
}

const fn default_audit_retention_days() -> u32 {
    180
}

impl McpConfig {
    /// The section name.
    pub const SECTION: &'static str = "mcp";
    /// No setting holds a secret.
    pub const SECRET_KEYS: &'static [&'static str] = &[];
}

/// The MCP request limits.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpRateLimit {
    /// Requests per client per minute.
    #[serde(default = "default_requests")]
    pub requests_per_minute: u32,
    /// Tool calls per client per minute.
    #[serde(default = "default_tool_calls")]
    pub tool_calls_per_minute: u32,
    /// Tool calls a client may burst.
    #[serde(default = "default_burst")]
    pub tool_call_burst: u32,
    /// Tool calls per account per minute across clients.
    #[serde(default = "default_account_calls")]
    pub account_tool_calls_per_minute: u32,
}

impl Default for McpRateLimit {
    fn default() -> Self {
        Self {
            requests_per_minute: default_requests(),
            tool_calls_per_minute: default_tool_calls(),
            tool_call_burst: default_burst(),
            account_tool_calls_per_minute: default_account_calls(),
        }
    }
}

const fn default_requests() -> u32 {
    600
}

const fn default_tool_calls() -> u32 {
    120
}

const fn default_burst() -> u32 {
    30
}

const fn default_account_calls() -> u32 {
    300
}
