//! The tools a household admin's assistant uses for mounted folders (manage-mounts D5).
//!
//! Each calls the service of its REST route, which holds the only check. Two things stay
//! in the app, `ParityExemption`s without a tool to name: a scan that confirms removals or
//! another disk, because a person must look at the disk first, and every server admin
//! route, because an MCP token never carries `instance:admin` and cannot step up.

use serde_json::{Value, json};
use stube_sdk::mcp::{IncompleteTool, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec};
use stube_sdk::{FieldError, ModuleCtx, Principal, Problem};

use crate::mounts::{self, AttachRequest, ChangeMount};
use crate::scan::{self, RescanRequest};

/// A mount's ID in its canonical spelling. The host checks it before it asks the person.
const MOUNT: &str =
    "^stube:files:mount:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";

/// The tools' actions, for the dispatch in [`crate::Files`].
pub(crate) const ACTIONS: [&str; 5] = [
    "mounts",
    "mount_attach",
    "mount_reading",
    "mount_scan",
    "mount_detach",
];

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    let principal = call.principal();
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        mounts::require_manage(ctx, principal).await?;
        return Ok(value.clone());
    }
    let id = args["id"].as_str().unwrap_or_default();
    let answer = match action {
        "mounts" => Ok(json!({
            "items": mounts::list(ctx, principal).await?,
            "available": mounts::available(ctx, principal).await?,
        })),
        "mount_reading" => {
            let background_reading = args["background_reading"].as_bool().ok_or_else(|| {
                Problem::validation([FieldError::new("/background_reading", "is required")])
            })?;
            let change = ChangeMount { background_reading };
            serde_json::to_value(mounts::change(ctx, principal, id, change).await?)
        }
        "mount_scan" => {
            serde_json::to_value(scan::rescan(ctx, principal, id, &RescanRequest::default()).await?)
        }
        "mount_detach" => {
            serde_json::to_value(mounts::detach_once(ctx, principal, id, call.replay()).await?)
        }
        _ => {
            let request: AttachRequest = serde_json::from_value(args)
                .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
            serde_json::to_value(mounts::attach_once(ctx, principal, request, call.replay()).await?)
        }
    };
    answer.map_err(|error| Problem::internal(&error))
}

/// What the person is asked to attach: the folder's label and the name it gets in Files.
/// Someone who may not manage the household reads only what the call said.
pub(crate) async fn target(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> String {
    let said = |field: &str| args[field].as_str().unwrap_or_default().trim().to_owned();
    let folder = said("config_id");
    let offered = mounts::available(ctx, principal).await.unwrap_or_default();
    let label = offered
        .into_iter()
        .find(|mount| mount.config_id == folder)
        .map_or(folder, |mount| mount.label);
    format!("{label}, shown in Files as {}", said("name"))
}

/// One attached folder in an answer.
fn mount_schema() -> Value {
    let text = json!({"type": "string"});
    let count = json!({"type": ["integer", "null"]});
    json!({
        "type": "object",
        "required": [
            "id", "config_id", "folder", "state", "problem", "entries", "background_reading",
        ],
        "properties": {
            "id": text,
            "config_id": text,
            "folder": text,
            "state": {"enum": ["scanning", "ready", "unavailable", "removal_held", "detaching"]},
            "held_removals": count,
            "root_changed": {"type": "boolean"},
            "last_scan_at": {"type": ["string", "null"]},
            "problem": {"type": ["string", "null"]},
            "entries": {"type": "integer"},
            "last_scan": {"type": ["object", "null"]},
            "background_reading": {
                "type": "boolean",
                "description": "Whether Music may read the files in the background",
            },
        },
    })
}

pub(crate) fn tools() -> Result<[ToolSpec; 5], IncompleteTool> {
    let text = json!({"type": "string"});
    let mount = mount_schema();
    let job = json!({"type": "object", "required": ["job"], "properties": {"job": text}});
    let id = json!({
        "type": "object",
        "required": ["id"],
        "additionalProperties": false,
        "properties": {"id": {
            "type": "string",
            "pattern": MOUNT,
            "description": "Global mount ID from files_mounts",
        }},
    });
    Ok([
        ToolSpec::builder(
            "mounts",
            "Mounted folders",
            "Lists the folders of the server's disks attached to this household, what is wrong with each, and the ones that can be attached. Household owners and admins only.",
        ).title_in("de", "Eingebundene Ordner auflisten")
        .input_schema(json!({"type": "object", "additionalProperties": false, "properties": {}}))
        .output_schema(json!({
            "type": "object",
            "required": ["items", "available"],
            "properties": {
                "items": {"type": "array", "items": mount},
                "available": {"type": "array", "items": {
                    "type": "object",
                    "required": ["config_id", "label", "attached"],
                    "properties": {
                        "config_id": text, "label": text, "attached": {"type": "boolean"},
                    },
                }},
            },
        }))
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", "/mounts")
        .build()?,
        ToolSpec::builder(
            "mount_attach",
            "Attach a folder of the server's disk",
            "Shows a folder of the server's disk in Files, inside the folder parent. Whoever can see parent sees the files. Nothing on the disk changes.",
        ).title_in("de", "Ordner von der Festplatte des Servers einbinden")
        .input_schema(json!({
            "type": "object",
            "required": ["config_id", "parent", "name"],
            "additionalProperties": false,
            "properties": {
                "config_id": {"type": "string", "description": "From available in files_mounts"},
                "parent": {"type": "string", "description": "Global folder ID the mount appears in"},
                "name": {"type": "string", "description": "The name it gets in Files"},
            },
        }))
        .output_schema(mount.clone())
        .annotations(ToolAnnotations::new(false, false, false, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("POST", "/mounts")
        .build()?,
        ToolSpec::builder(
            "mount_reading",
            "Let Music read a mounted folder",
            "Switches on or off whether Music reads the songs in a mounted folder in the background to find titles and artists. Off keeps what it found. People can open the files either way.",
        ).title_in("de", "Musik einen eingebundenen Ordner lesen lassen")
        .input_schema(json!({
            "type": "object",
            "required": ["id", "background_reading"],
            "additionalProperties": false,
            "properties": {
                "id": id["properties"]["id"],
                "background_reading": {"type": "boolean"},
            },
        }))
        .output_schema(mount)
        .annotations(ToolAnnotations::new(false, false, true, false))
        .rest_counterpart("PATCH", "/mounts/{id}")
        .build()?,
        ToolSpec::builder(
            "mount_scan",
            "Check a mounted folder again",
            "Looks through a mounted folder for new and changed files, or for a disk that is back. When files_mounts shows removal_held or root_changed, the person decides on the Mounts page in Files.",
        ).title_in("de", "Eingebundenen Ordner erneut prüfen")
        .input_schema(id.clone())
        .output_schema(job.clone())
        .annotations(ToolAnnotations::new(false, false, true, false))
        .rest_counterpart("POST", "/mounts/{id}/scan")
        .build()?,
        ToolSpec::builder(
            "mount_detach",
            "Remove a mounted folder from Files",
            "Removes a mounted folder from Files for everyone. Shares and links to its files stop working. The files on the disk stay as they are.",
        ).title_in("de", "Eingebundenen Ordner aus Dateien entfernen")
        .input_schema(id)
        .output_schema(job)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("DELETE", "/mounts/{id}")
        .build()?,
    ])
}
