//! The core's own MCP tools (mcp-host design D10): `core_whoami`,
//! `core_list_households` and `core_resolve`, each mirroring a REST operation.

use stube_sdk::mcp::{OutputTrust, ToolAnnotations, ToolSpec};

/// The tool that reports the caller's session.
pub const WHOAMI: &str = "whoami";

/// The tool that lists the caller's households.
pub const LIST_HOUSEHOLDS: &str = "list_households";

/// The tool that resolves global IDs into summaries.
pub const RESOLVE: &str = "resolve";

/// The most IDs [`RESOLVE`] accepts.
pub const MAX_RESOLVE_IDS: usize = 100;

/// An empty object, the input of the tools that take no arguments.
fn no_arguments() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false,
    })
}

/// The core's tools, for the `core` module to contribute.
///
/// # Errors
///
/// [`IncompleteTool`](stube_sdk::mcp::IncompleteTool) if a builder misses a schema; the
/// core tools all declare theirs.
pub fn tools() -> Result<Vec<ToolSpec>, stube_sdk::mcp::IncompleteTool> {
    let annotations = ToolAnnotations::new(true, false, true, false);
    Ok(vec![
        ToolSpec::builder(
            WHOAMI,
            "Who am I",
            "Reports the signed-in account, household, role, client and scopes.",
        )
        .input_schema(no_arguments())
        .output_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "account_id": {"type": ["string", "null"]},
                "household_id": {"type": ["string", "null"]},
                "role": {"type": ["string", "null"]},
                "client_id": {"type": ["string", "null"]},
                "scopes": {"type": "array", "items": {"type": "string"}},
                "kind": {"type": "string"},
            },
            "required": [
                "account_id", "household_id", "role", "client_id", "scopes", "kind"
            ],
            "additionalProperties": false,
        }))
        .annotations(annotations)
        .output_trust(OutputTrust::Trusted)
        .rest_counterpart("GET", "/me/session")
        .build()?,
        ToolSpec::builder(
            LIST_HOUSEHOLDS,
            "List households",
            "Lists the households the account belongs to and marks the current one.",
        )
        .input_schema(no_arguments())
        .output_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string"},
                            "name": {"type": "string"},
                            "role": {"type": "string"},
                            "current": {"type": "boolean"},
                        },
                        "required": ["id", "name", "role", "current"],
                        "additionalProperties": false,
                    },
                },
                "next_cursor": {"type": ["string", "null"]},
            },
            "required": ["items", "next_cursor"],
            "additionalProperties": false,
        }))
        .annotations(annotations)
        // Household names are written by owners and admins, so they are user content.
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/me/households")
        .build()?,
        ToolSpec::builder(
            RESOLVE,
            "Resolve objects",
            "Resolves global IDs into the summaries the client renders.",
        )
        .input_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "items": {"type": "string"},
                    "minItems": 1,
                    "maxItems": MAX_RESOLVE_IDS,
                },
            },
            "required": ["ids"],
            "additionalProperties": false,
        }))
        .output_schema(serde_json::json!({
            "type": "object",
            "properties": {
                "items": {"type": "array", "items": {"type": "object"}},
                "not_found": {"type": "array", "items": {"type": "string"}},
            },
            "required": ["items", "not_found"],
            "additionalProperties": false,
        }))
        .annotations(annotations)
        // Summaries can carry titles from user content.
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST", "/objects/resolve")
        .build()?,
    ])
}
