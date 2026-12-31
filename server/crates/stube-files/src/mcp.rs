//! Files tools for creating and checking a private copy.

use base64::Engine as _;
use serde_json::{Value, json};
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::{CoreProblem, FieldError, ModuleCtx, Problem};

use crate::scan_text::Reading;
use crate::{folders, nodes, uploads};

pub(crate) fn contribute(
    contributions: &mut stube_sdk::Contributions,
) -> Result<(), IncompleteTool> {
    contributions.add(stube_sdk::mcp::ResourceSpec::new(
        "file",
        "application/octet-stream",
        false,
    ));
    for tool in tools()? {
        contributions.add(tool);
    }
    Ok(())
}

/// Every field of a [`crate::items::NodeItem`] that every answer carries.
pub(crate) fn node_schema() -> Value {
    json!({"type":"object","required":["id","kind","name","size","blake3"],"properties":{
        "id":{"type":"string"},
        "kind":{"enum":["folder","file"]},
        "space":{"type":"string"},
        "parent":{"type":["string","null"],"description":"Null at the top of a space and when you cannot see the folder."},
        "name":{"type":"string"},
        "size":{"type":["integer","null"]},
        "media_type":{"type":["string","null"]},
        "created_at":{"type":"string"},
        "modified_at":{"type":"string"},
        "modified_by":{"type":["string","null"]},
        "version":{"type":"integer"},
        "content_version":{"type":"integer"},
        "origin":{"enum":["managed","external"]},
        "blake3":{"type":["string","null"]},
        "available":{"type":"boolean","description":"Whether the content can be read now."}}})
}

fn tools() -> Result<[ToolSpec; 6], IncompleteTool> {
    let node = node_schema();
    let mut listed = node.clone();
    let entries = json!({"type":"integer","description":"Stops at 1000, which then means that many or more."});
    listed["properties"]["child_count"] = json!({"type":"object","required":["shown"],"properties":{"shown":entries,"hidden":entries},
        "description":"Only on a folder: its entries, without and with a leading dot in the name."});
    listed["properties"]["scan_text"] = json!({"enum":Reading::ALL,
        "description":"Only on a PDF without a text layer: whether its printed words were read. Search finds the words of read and partial."});
    listed["properties"]["paperwork"] = json!({"type":"object","properties":crate::paperwork::properties(),
        "description":"Only on a file with supplier, date or amount."});
    let string = json!({"type":"string"});
    let guard = json!({"type":"boolean","description":"Require a fresh name in your Home with no other reader."});
    let list = ToolSpec::builder("list","List folder","Lists visible children of a Files folder by global ID. Pass next_cursor as cursor to continue. scan_text says whether a scanned PDF was read.").title_in("de", "Ordner auflisten")
        .input_schema(json!({"type":"object","required":["folder"],"additionalProperties":false,
          "properties":{"folder":string,"name":{"type":"string","description":"Only the child with this name, whatever its case."},"limit":{"type":"integer"},"cursor":string,
          "sort":{"enum":["name","modified","size"]},"order":{"enum":["asc","desc"]}}}))
        .output_schema(json!({"type":"object","required":["items","next_cursor"],
          "properties":{"items":{"type":"array","items":listed},"next_cursor":{"type":["string","null"]}}}))
        .annotations(ToolAnnotations::new(true,false,true,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET","/folders/{id}/children").build()?;
    let folder = ToolSpec::builder("create_folder","Create folder","Creates a folder below a parent global ID. Alternatively use space, path and ensure for an unguarded path.").title_in("de", "Ordner anlegen")
        .input_schema(json!({"type":"object","additionalProperties":false,
          "properties":{"parent":string,"name":string,"space":string,"path":string,
          "ensure":{"type":"boolean"},"private_home_only":guard}}))
        .output_schema(node.clone())
        .transactional_replay()
        .annotations(ToolAnnotations::new(false,false,false,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST","/folders").build()?;
    let write = ToolSpec::builder("write","Create file","Creates a file from text or base64 up to 3 MiB below a parent global ID. Conflicts fail by default. Use on_conflict rename to keep both files and reuse the idempotency key on retry. With skip_same, a file of that name with the same bytes stays as it is and is the answer.").title_in("de", "Datei anlegen")
        .input_schema(json!({"type":"object","required":["parent","name"],"additionalProperties":false,
          "properties":{"parent":string,"name":string,"content":string,"content_base64":string,
          "media_type":string,"private_home_only":guard,
          "on_conflict":{"type":"string","enum":["fail","rename"],"default":"fail",
            "description":"Private Home imports require fail. Rename returns the assigned sibling name."},
          "skip_same":{"type":"boolean","description":"Writes nothing when the folder has a file of that name with the same bytes that you may view, and returns it. Not for private Home imports."}}}))
        .output_schema(node.clone())
        .transactional_replay()
        .annotations(ToolAnnotations::new(false,false,false,false))
        .extra_scopes(["core:write"])
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST","/files").build()?;
    let read = ToolSpec::builder("read","Read file","Read stored bytes by global file ID. Returns UTF-8 content or content_base64 up to 1 MiB, with the content_etag of those bytes. Encrypted originals stay encrypted.").title_in("de", "Datei lesen")
        .input_schema(json!({"type":"object","required":["id"],"additionalProperties":false,
          "properties":{"id":string}}))
        .output_schema(json!({"type":"object","required":["id","content_etag"],"additionalProperties":false,
          "oneOf":[{"required":["content"]},{"required":["content_base64"]}],
          "properties":{"id":string,"content":string,"content_base64":string,"content_etag":string}}))
        .annotations(ToolAnnotations::new(true,false,true,false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET","/files/{id}/content").build()?;
    let mut replaced = node;
    replaced["properties"]["content_etag"] = string.clone();
    let replace = ToolSpec::builder("replace","Replace file content","Replaces a file's content from text or base64 up to 3 MiB, only while it is still at if_match, the content_etag from files_read. After precondition-failed, read the file again and merge; never drop the other change.").title_in("de", "Inhalt einer Datei ersetzen")
        .input_schema(json!({"type":"object","required":["id","if_match"],"additionalProperties":false,
          "properties":{"id":string,"if_match":{"type":"string","description":"The quoted content_etag from files_read"},
          "content":string,"content_base64":string,"media_type":string}}))
        .output_schema(replaced)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false,true,true,false))
        .extra_scopes(["core:write"])
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("PUT","/files/{id}/content").build()?;
    Ok([
        list,
        folder,
        write,
        read,
        replace,
        crate::document_text::tool()?,
    ])
}

/// The bytes of exactly one of `content` and `content_base64`, up to the inline limit.
fn inline(text: Option<String>, encoded: Option<String>) -> Result<bytes::Bytes, Problem> {
    let invalid = || {
        Problem::validation([FieldError::new(
            "/content",
            "supply either text or valid base64",
        )])
    };
    let bytes = match (text, encoded) {
        (Some(text), None) => text.into_bytes(),
        (None, Some(encoded)) => base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| invalid())?,
        _ => return Err(invalid()),
    };
    if bytes.len() > 3 * 1024 * 1024 {
        return Err(Problem::core(CoreProblem::PayloadTooLarge)
            .with_detail("Use /api/v1/uploads for files above 3 MiB."));
    }
    Ok(bytes.into())
}

/// A global file ID argument.
pub(crate) fn file_id(args: &Value) -> Result<stube_sdk::GlobalId, Problem> {
    args["id"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .ok()
        .filter(|id: &stube_sdk::GlobalId| {
            id.module() == crate::MODULE_ID && id.type_name() == "file"
        })
        .ok_or_else(|| Problem::validation([FieldError::new("/id", "expected a global file ID")]))
}

fn parse<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, Problem> {
    serde_json::from_value(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum CreateConflict {
    #[default]
    Fail,
    Rename,
}

#[derive(serde::Deserialize)]
struct Replace {
    if_match: String,
    media_type: Option<String>,
    content: Option<String>,
    content_base64: Option<String>,
}

#[derive(serde::Deserialize)]
struct Write {
    #[serde(default)]
    on_conflict: CreateConflict,
    #[serde(default)]
    skip_same: bool,
    parent: String,
    name: String,
    media_type: Option<String>,
    content: Option<String>,
    content_base64: Option<String>,
    #[serde(default)]
    private_home_only: bool,
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Result<Value, Problem> {
    let principal = call.principal();
    if action == "replace" {
        let id = file_id(&args)?.uuid();
        let request: Replace = parse(args)?;
        let bytes = inline(request.content, request.content_base64)?;
        return uploads::replace_inline(
            ctx,
            principal,
            id,
            &request.if_match,
            bytes,
            request.media_type.as_deref(),
            call.replay(),
        )
        .await;
    }
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        let id = nodes::node_id(value["id"].as_str().unwrap_or_default())?;
        let mut tx = ctx.begin(call.scope()).await?;
        if args["private_home_only"] == true {
            nodes::require_private(ctx, &mut tx, principal, id).await?;
        }
        let current = nodes::item_in(ctx, &mut tx, principal, id).await?;
        let visible = serde_json::to_value(current).map_err(|e| Problem::internal(&e))?;
        if visible != *value {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        tx.commit().await?;
        return Ok(visible);
    }
    let result = match action {
        "read" => {
            let id: stube_sdk::GlobalId =
                args["id"]
                    .as_str()
                    .unwrap_or_default()
                    .parse()
                    .map_err(|_| {
                        Problem::validation([FieldError::new("/id", "expected a global file ID")])
                    })?;
            let (_, bytes, tag) =
                crate::download::bounded_content(ctx, principal, &id, 1024 * 1024).await?;
            let tag = format!("\"{}\"", tag.opaque());
            return Ok(match String::from_utf8(bytes) {
                Ok(content) => json!({"id":id,"content":content,"content_etag":tag}),
                Err(binary) => {
                    json!({"id":id,"content_etag":tag,"content_base64":base64::engine::general_purpose::STANDARD.encode(binary.as_bytes())})
                }
            });
        }
        "list" => {
            let folder = nodes::node_id(args["folder"].as_str().unwrap_or_default())?;
            if let Some(fields) = args.as_object_mut() {
                fields.remove("folder");
            }
            serde_json::to_value(folders::children(ctx, principal, folder, parse(args)?).await?)
        }
        "create_folder" => {
            let mut tx = ctx.begin(call.scope()).await?;
            let item = folders::create_in(ctx, &mut tx, principal, parse(args)?)
                .await?
                .1;
            let value = serde_json::to_value(item).map_err(|e| Problem::internal(&e))?;
            if let Some(replay) = call.replay() {
                replay.complete(&mut tx, &value).await?;
            }
            tx.commit().await?;
            return Ok(value);
        }
        "write" => {
            let request: Write = parse(args)?;
            let bytes = inline(request.content, request.content_base64)?;
            let options = uploads::WriteOptions {
                name: &request.name,
                parent: nodes::creation_parent(&request.parent, request.private_home_only)?,
                media_type: request.media_type.as_deref(),
                on_conflict: match request.on_conflict {
                    CreateConflict::Fail => crate::tree::OnConflict::Fail,
                    CreateConflict::Rename => crate::tree::OnConflict::Rename,
                },
                skip_same: uploads::skips(request.skip_same, request.private_home_only)?,
                if_match: None,
                if_none_match: None,
                private_home_only: request.private_home_only,
            };
            let stream = Box::pin(futures_util::stream::iter([Ok(bytes)]));
            serde_json::to_value(
                uploads::write_mcp(ctx, principal, options, stream, call.replay())
                    .await?
                    .1,
            )
        }
        _ => return Err(Problem::core(CoreProblem::NotFound)),
    };
    result.map_err(|error| Problem::internal(&error))
}
