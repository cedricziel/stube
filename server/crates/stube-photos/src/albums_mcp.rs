//! `photos_create_album` and `photos_get_album` (photo-albums, owner-only phase): the same
//! services and the same authorization as `POST /albums` and `GET /albums/{id}`.

use stube_sdk::ModuleCtx;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use uuid::Uuid;

use crate::albums::{self, Album, NewAlbum};

/// The two album tools.
pub(crate) fn tools() -> Result<[ToolSpec; 2], IncompleteTool> {
    let output = serde_json::to_value(Album::schema()).unwrap_or_default();
    let create = ToolSpec::builder(
        "create_album",
        "Create album",
        "Creates an album that only the caller can see and returns it. Guests, share-link \
         callers and callers without a household role are refused. The title is trimmed and \
         is 1 to 200 characters; the description is at most 2000. A repeated call creates another \
         album.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "minLength": 1, "maxLength": 200},
            "description": {"type": "string", "maxLength": 2000},
        },
        "required": ["title"],
        "additionalProperties": false,
    }))
    .output_schema(output.clone())
    // Not idempotent: a retried call creates another album. The host only reserves
    // `idempotency_key` so far; replaying a retry waits on mcp-host 10.1 and 10.2.
    .annotations(ToolAnnotations::new(false, false, false, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("POST", "/albums")
    .build()?;
    let get = ToolSpec::builder(
        "get_album",
        "Get album",
        "Reads one of the caller's albums. An album that is unknown or not the caller's is \
         `not-found`, whatever the reason. The cover is shown only while the caller holds that \
         photo in their library.",
    )
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "The global album id, `stube:photos:album:<uuid>`."},
        },
        "required": ["id"],
        "additionalProperties": false,
    }))
    .output_schema(output)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/albums/{id}")
    .build()?;
    Ok([create, get])
}

/// Serves the album tools: the arguments are the REST body or path, the answer the REST body.
pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    action: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, Problem> {
    let album = match action {
        "create_album" => {
            let body = serde_json::to_vec(&args).map_err(|error| Problem::internal(&error))?;
            let new = NewAlbum::parse(&body)?;
            albums::create_album(ctx, tool.scope(), tool.principal(), new, None).await?
        }
        "get_album" => {
            let id = album_id(&args)?;
            albums::get_album(ctx, tool.scope(), tool.principal(), id).await?
        }
        _ => return Err(Problem::core(CoreProblem::NotFound)),
    };
    serde_json::to_value(album).map_err(|error| Problem::internal(&error))
}

fn album_id(args: &serde_json::Value) -> Result<Uuid, Problem> {
    args.get("id")
        .and_then(serde_json::Value::as_str)
        .and_then(|id| id.parse::<stube_sdk::GlobalId>().ok())
        .filter(|id| id.module() == "photos" && id.type_name() == "album")
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::validation([FieldError::new("/id", "not a photos album id")]))
}
