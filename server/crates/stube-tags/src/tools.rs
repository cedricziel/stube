//! The tools for tags. They run the same service as the routes.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::{CoreProblem, FieldError, ModuleCtx, Problem};

use crate::items::{self, ApiHandle, MAX_CHANGES, MAX_OBJECTS, TagAssignments};
use crate::list;
use crate::service::{Replay, Tags};

/// Lists the tags that exist for the caller.
const LIST: &str = "list_tags";
/// Makes a tag.
const CREATE: &str = "create_tag";
/// Renames or recolours a tag.
const UPDATE: &str = "update_tag";
/// Deletes a tag. The person is always asked.
const DELETE: &str = "delete_tag";

/// Reads the tags on objects.
const READ: &str = "read_tags";
/// Puts tags on objects and takes them off.
const PUT: &str = "tag_objects";
/// Lists what has a tag.
const FIND: &str = "list_tagged";

const ID: &str =
    "^stube:core:tag:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$";

/// Whether `action` is one of the tools for tags.
#[must_use]
pub fn has(action: &str) -> bool {
    [LIST, CREATE, UPDATE, DELETE, READ, PUT, FIND].contains(&action)
}

pub(crate) fn deleted() -> Value {
    json!({"deleted": true})
}

/// Answers the call of `action`, which [`has`] knows.
///
/// # Errors
///
/// As the route of the same name, and `not-found` for another action.
pub async fn call(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    call: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Result<Value, Problem> {
    let principal = call.principal();
    if action == READ {
        let objects: Vec<String> = arguments(args["objects"].take())?;
        return answer(&items::read(ctx, handle, principal, &objects).await?);
    }
    if action == FIND {
        let id: String = arguments(args["id"].take())?;
        let query = arguments(args)?;
        return answer(&list::list(ctx, handle, principal, &id, &query).await?);
    }
    if action == LIST {
        return answer(&Tags::open(ctx, principal).await?.list().await?);
    }
    let replay = call
        .replay()
        .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
    if action == PUT {
        if let ToolReplay::Stored(value) = replay {
            let stored: TagAssignments = arguments(value.clone())?;
            return answer(&items::again(handle, principal, stored).await?);
        }
        let change = arguments(args)?;
        let replay = Replay::Tool(replay);
        return answer(&items::change(ctx, handle, principal, change, replay).await?);
    }
    let tags = Tags::open(ctx, principal).await?;
    // The same person asked before, and a tag that they could change never turns private for
    // someone else, so the first answer tells them nothing new.
    if let ToolReplay::Stored(value) = replay {
        return Ok(value.clone());
    }
    let replay = Replay::Tool(replay);
    if action == CREATE {
        return answer(&tags.create(arguments(args)?, replay).await?);
    }
    let id = args.as_object_mut().and_then(|args| args.remove("id"));
    let id = id.as_ref().and_then(Value::as_str).unwrap_or_default();
    match action {
        UPDATE => answer(&tags.update(id, arguments(args)?, replay).await?),
        DELETE => tags.delete(id, replay).await.map(|()| deleted()),
        _ => Err(Problem::core(CoreProblem::NotFound)),
    }
}

/// What a call changes and who sees it, for the question before it runs. None when it names a
/// tag that the caller does not see.
pub async fn target(ctx: &ModuleCtx, call: &dyn ToolCallCtx, args: &Value) -> Option<String> {
    let mut tags = Tags::open(ctx, call.principal()).await.ok()?;
    if args["objects"].is_array() {
        let mut parts = Vec::new();
        for (key, verb) in [("add", "put on"), ("remove", "take off")] {
            let mut named = Vec::new();
            for id in args[key].as_array().into_iter().flatten() {
                named.push(tag_in_words(&mut tags, id.as_str()?).await?);
            }
            if !named.is_empty() {
                parts.push(format!("{verb} {}", named.join("; ")));
            }
        }
        return Some(parts.join(". "));
    }
    let what = tag_in_words(&mut tags, args["id"].as_str()?).await?;
    let colour = args.get("colour").map(|colour| match colour.as_str() {
        Some(colour) => format!("colour {colour}"),
        None => "no colour".to_owned(),
    });
    let name_after = args["name"].as_str().map(|name| format!("new name {name}"));
    let changes: Vec<String> = name_after.into_iter().chain(colour).collect();
    Some(if changes.is_empty() {
        what
    } else {
        format!("{what}: {}", changes.join(", "))
    })
}

async fn tag_in_words(tags: &mut Tags, id: &str) -> Option<String> {
    let (name, household) = tags.named(id).await?;
    let whose = if household {
        "for everyone in the household"
    } else {
        "only for you"
    };
    Some(format!("{name}, {whose}"))
}

fn arguments<T: DeserializeOwned>(args: Value) -> Result<T, Problem> {
    serde_json::from_value(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

pub(crate) fn answer(value: &impl serde::Serialize) -> Result<Value, Problem> {
    serde_json::to_value(value).map_err(|error| Problem::internal(&error))
}

fn colour(description: &str) -> Value {
    json!({
        "enum": ["red", "orange", "green", "teal", "blue", "purple", "grey", null],
        "description": description
    })
}

fn tag() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string"},
            "name": {"type": "string"},
            "colour": colour("null: none"),
            "household": {"type": "boolean", "description": "true: everyone in the household sees it. false: only you"},
            "can_change": {"type": "boolean", "description": "Whether you may rename, recolour and delete it"}
        },
        "required": ["id", "name", "colour", "household", "can_change"],
        "additionalProperties": false
    })
}

fn object(properties: &Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

fn assignments() -> Value {
    object(
        &json!({
            "items": {
                "type": "array",
                "items": object(
                    &json!({"object": {"type": "string"}, "tags": {"type": "array", "items": tag()}}),
                    &["object", "tags"],
                )
            },
            "not_found": {
                "type": "array",
                "items": {"type": "string"},
                "description": "Objects that do not exist or that you cannot open"
            }
        }),
        &["items", "not_found"],
    )
}

fn find() -> Result<ToolSpec, IncompleteTool> {
    let text = |description: &str| json!({"type": "string", "description": description});
    ToolSpec::builder(
        FIND,
        "List what has a tag",
        "Lists the files, photos, contacts and other objects that have a tag and that you can open, the newest tagged first. An object that you cannot open is left out without a word.",
    )
    .title_in("de", "Objekte mit einem Schlagwort auflisten")
    .input_schema(object(
        &json!({
            "id": {"type": "string", "pattern": ID, "description": "The id from core_list_tags"},
            "type": text("Only objects of this type, such as files/file, files/folder, photos/asset or contacts/card"),
            "cursor": text("The next_cursor of the page before"),
            "limit": {"type": "integer", "minimum": 1, "maximum": 200}
        }),
        &["id"],
    ))
    .output_schema(object(
        &json!({
            "items": {
                "type": "array",
                "items": object(&json!({"object": {"type": "object"}}), &["object"])
            },
            "next_cursor": {"type": ["string", "null"]}
        }),
        &["items", "next_cursor"],
    ))
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", "/tags/{id}/objects")
    .build()
}

fn object_tools() -> Result<[ToolSpec; 2], IncompleteTool> {
    let objects = json!({
        "type": "array",
        "items": {"type": "string"},
        "minItems": 1,
        "maxItems": MAX_OBJECTS,
        "description": "Global IDs of any kind, such as files, folders, photos or contacts"
    });
    let tags = |description: &str| {
        json!({
            "type": "array",
            "items": {"type": "string", "pattern": ID},
            "maxItems": MAX_CHANGES,
            "description": description
        })
    };
    Ok([
        ToolSpec::builder(
            READ,
            "Show the tags on things",
            "Reads which of your tags and of the household's tags are on each object.",
        )
        .title_in("de", "Schlagwörter an Objekten anzeigen")
        .input_schema(object(&json!({"objects": objects}), &["objects"]))
        .output_schema(assignments())
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/tag-assignments")
        .build()?,
        ToolSpec::builder(
            PUT,
            "Tag things",
            "Puts tags on objects or takes them off. The objects themselves do not change. Everyone in the household who can open an object sees the household's tags on it. Take the IDs of tags from core_list_tags.",
        )
        .title_in("de", "Schlagwörter vergeben und entfernen")
        .input_schema(object(
            &json!({
                "objects": objects,
                "add": tags("Tags to put on all of them"),
                "remove": tags("Tags to take off all of them")
            }),
            &["objects"],
        ))
        .output_schema(assignments())
        .annotations(ToolAnnotations::new(false, true, true, false))
        .transactional_replay()
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST", "/tag-assignments")
        .build()?,
    ])
}

pub(crate) fn specs() -> Result<Vec<ToolSpec>, IncompleteTool> {
    let change = ToolAnnotations::new(false, true, true, false);
    let id = json!({"type": "string", "pattern": ID, "description": "The id from core_list_tags"});
    let name = json!({"type": "string", "description": "1 to 50 characters"});
    let mut specs = vec![
        ToolSpec::builder(
            LIST,
            "List tags",
            "Lists your private tags and the tags of the household.",
        )
        .title_in("de", "Schlagwörter auflisten")
        .input_schema(object(&json!({}), &[]))
        .output_schema(object(
            &json!({"items": {"type": "array", "items": tag()}}),
            &["items"],
        ))
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/tags")
        .build()?,
        ToolSpec::builder(
            CREATE,
            "Make a tag",
            "Makes a tag. It is private unless household is true; then everyone in the household sees its name. Look in core_list_tags first, because a name can be used once.",
        )
        .title_in("de", "Schlagwort anlegen")
        .input_schema(object(
            &json!({
                "name": name,
                "colour": colour("Left out or null: none"),
                "household": {"type": "boolean", "description": "true: everyone in the household sees and uses it. Left out: only you"}
            }),
            &["name"],
        ))
        .output_schema(tag())
        .annotations(ToolAnnotations::new(false, false, false, false))
        .transactional_replay()
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST", "/tags")
        .build()?,
        ToolSpec::builder(
            UPDATE,
            "Rename or recolour a tag",
            "Changes the name or the colour of a tag everywhere. What is left out stays as it is. A tag of the household can be changed by who made it and by who manages the household.",
        )
        .title_in("de", "Schlagwort umbenennen oder umfärben")
        .input_schema(object(
            &json!({"id": id, "name": name, "colour": colour("null: none")}),
            &["id"],
        ))
        .output_schema(tag())
        .annotations(change)
        .transactional_replay()
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("PATCH", "/tags/{id}")
        .build()?,
        ToolSpec::builder(
            DELETE,
            "Delete a tag for good",
            "Deletes a tag and takes it off everything. It cannot be brought back. What had the tag stays. The person confirms every call.",
        )
        .title_in("de", "Schlagwort endgültig löschen")
        .input_schema(object(&json!({"id": id}), &["id"]))
        .output_schema(object(
            &json!({"deleted": {"type": "boolean", "const": true}}),
            &["deleted"],
        ))
        .annotations(change)
        .always_confirm()
        .transactional_replay()
        .output_trust(OutputTrust::Trusted)
        .rest_counterpart("DELETE", "/tags/{id}")
        .build()?,
    ];
    specs.extend(object_tools()?);
    specs.push(find()?);
    Ok(specs)
}
