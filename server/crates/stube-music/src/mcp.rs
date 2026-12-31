//! Read-only library tools (Music D11). The source file determines visibility on every read.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::{CoreProblem, FieldError, GlobalId, ModuleCtx, Problem};
use uuid::Uuid;

use crate::http;

pub(crate) fn tools() -> Result<Vec<ToolSpec>, IncompleteTool> {
    let mut tools = Vec::new();
    for (kind, components, page, detail) in [
        (
            "artist",
            http::artist_components(),
            "ArtistPage",
            "ArtistDetail",
        ),
        (
            "album",
            http::album_components(),
            "AlbumPage",
            "AlbumDetail",
        ),
        (
            "track",
            http::track_components(),
            "TrackPage",
            "TrackDetail",
        ),
    ] {
        // Keep the REST schema's local references resolvable in the tool document.
        let output = |name: &str| {
            let mut schema = json!(components.schemas[name]);
            schema["components"] = json!(components);
            schema
        };
        let mut properties = json!({
            "cursor":{"type":"string","description":"The previous page's next_cursor."},
            "limit":{"type":"integer","description":"Page size, 1 to 200."}
        });
        if kind == "track" {
            properties["q"] =
                json!({"type":"string","description":"Literal text in the track title."});
            properties["file"] = json!({"type":"string","description":"Global Files file ID."});
            properties["sort"] = json!({"type":"string","enum":["title"]});
        } else if kind == "album" {
            properties["sort"] = json!({"type":"string","enum":["title","year"]});
        }
        tools.push(
            ToolSpec::builder(
                format!("list_{kind}s"),
                format!("List {kind}s"),
                format!("List a page of {kind}s visible in the caller's music library."),
            )
            .title_in("de", german_titles(kind).0)
            .input_schema(
                json!({"type":"object","properties":properties,"additionalProperties":false}),
            )
            .output_schema(output(page))
            .annotations(ToolAnnotations::new(true, false, true, false))
            .output_trust(OutputTrust::UserControlled)
            .rest_counterpart("GET", format!("/{kind}s"))
            .build()?,
        );
        let id = json!({"type": "string", "description": format!("stube:music:{kind}:<uuid>")});
        tools.push(
            ToolSpec::builder(
                format!("get_{kind}"),
                format!("Get {kind}"),
                format!("Read a visible music {kind} by its global ID."),
            )
            .title_in("de", german_titles(kind).1)
            .input_schema(json!({
                "type": "object", "properties": {"id": id},
                "required": ["id"], "additionalProperties": false
            }))
            .output_schema(output(detail))
            .annotations(ToolAnnotations::new(true, false, true, false))
            .output_trust(OutputTrust::UserControlled)
            .rest_counterpart("GET", format!("/{kind}s/{{id}}"))
            .build()?,
        );
    }
    Ok(tools)
}

fn query<T: DeserializeOwned>(args: Value) -> Result<T, Problem> {
    serde_json::from_value(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

fn id(args: &Value, kind: &str) -> Result<Uuid, Problem> {
    args["id"]
        .as_str()
        .and_then(|value| value.parse::<GlobalId>().ok())
        .filter(|id| id.module() == crate::MODULE_ID && id.type_name() == kind)
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    let principal = call.principal();
    let mut tx = ctx.begin(call.scope()).await?;
    let result = match action {
        "list_artists" => serde_json::to_value(
            http::list_artists_in(ctx, &mut tx, principal, &query(args)?).await?,
        ),
        "list_albums" => {
            serde_json::to_value(http::list_in(ctx, &mut tx, principal, &query(args)?).await?)
        }
        "list_tracks" => serde_json::to_value(
            http::list_tracks_in(ctx, &mut tx, principal, &query(args)?).await?,
        ),
        "get_artist" => serde_json::to_value(
            http::detail_artist_in(ctx, &mut tx, principal, id(&args, "artist")?).await?,
        ),
        "get_album" => serde_json::to_value(
            http::detail_in(ctx, &mut tx, principal, id(&args, "album")?).await?,
        ),
        "get_track" => serde_json::to_value(
            http::detail_track_in(ctx, &mut tx, principal, id(&args, "track")?).await?,
        ),
        _ => return Err(Problem::core(CoreProblem::NotFound)),
    }
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(result)
}

/// The titles of the list and get tools of `kind` on the German consent page.
fn german_titles(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "artist" => ("Interpreten auflisten", "Interpret lesen"),
        "album" => ("Alben auflisten", "Album lesen"),
        "track" => ("Titel auflisten", "Titel lesen"),
        _ => ("", ""),
    }
}
