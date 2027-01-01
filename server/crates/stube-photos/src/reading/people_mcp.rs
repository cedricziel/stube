//! The tools for people and faces: the same functions, and so the same access, as the routes
//! of [`super::people_api`] and [`super::people_edit`] (photo-intelligence design D12).

use serde_json::{Value, json};
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::problem::{FieldError, Problem};
use stube_sdk::{GlobalId, PageRequest};
use uuid::Uuid;

use super::people_api::{
    PeopleQuery, PhotosPersonFacePage, PhotosPersonPage, components, faces_in, list, list_faces,
    read,
};
use super::people_edit::{self, PhotosUpdatePerson, as_json};
use crate::album_edit::expecting;
use crate::intelligence::PhotosStore;

pub(super) fn tools() -> Result<[ToolSpec; 5], IncompleteTool> {
    let person = json!({"type": "string", "description": "The global person id, `stube:photos:person:<uuid>`."});
    let cursor =
        json!({"type": "string", "description": "The `next_cursor` of the previous page."});
    let limit = json!({"type": "integer", "description": "The page size; 1 to 200, default 50."});
    let reads = ToolAnnotations::new(true, false, true, false);
    Ok([
        ToolSpec::builder(
            "list_persons",
            "List people in photos",
            "Lists the people whose faces Stube found in photos the caller sees, those in the \
             most of these photos first. `name` is `null` until somebody names them. Guests are \
             refused. Empty while the household does not let faces be recognised. Pass \
             `next_cursor` as `cursor` for the next page.",
        )
        .title_in("de", "Personen auf Fotos auflisten")
        .input_schema(object(
            &json!({
                "q": {"type": "string", "description": "What the name begins with, in any case."},
                "include_hidden": {"type": "boolean", "description": "Lists hidden people too."},
                "cursor": cursor,
                "limit": limit,
            }),
            &[],
        ))
        .output_schema(output("PhotosPersonPage"))
        .annotations(reads)
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/persons")
        .build()?,
        ToolSpec::builder(
            "get_person",
            "Get a person",
            "Reads one person, hidden or not. One who is in no photo that the caller sees is \
             `not-found`, like one who does not exist.",
        )
        .title_in("de", "Person lesen")
        .input_schema(object(&json!({"person": person}), &["person"]))
        .output_schema(output("PhotosPerson"))
        .annotations(reads)
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/persons/{id}")
        .build()?,
        ToolSpec::builder(
            "list_person_faces",
            "List the faces of a person",
            "Lists the faces of a person in photos the caller sees, the clearest first, each \
             with its photo and its place in it. `assignment` is `auto` when Stube found whose \
             face it is and `manual` when somebody said so.",
        )
        .title_in("de", "Gesichter einer Person auflisten")
        .input_schema(object(
            &json!({"person": person, "cursor": cursor, "limit": limit}),
            &["person"],
        ))
        .output_schema(output("PhotosPersonFacePage"))
        .annotations(reads)
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/persons/{id}/faces")
        .build()?,
        ToolSpec::builder(
            "list_asset_faces",
            "List the faces in a photo",
            "Lists the faces in a photo the caller sees and whose they are; `person` is `null` \
             while nobody knows. Guests are refused. Empty while the household does not let \
             faces be recognised.",
        )
        .title_in("de", "Gesichter auf einem Foto auflisten")
        .input_schema(object(
            &json!({
                "asset": {
                    "type": "string",
                    "description": "The global photo id, `stube:photos:asset:<uuid>`.",
                },
                "include_hidden": {
                    "type": "boolean",
                    "description": "Allow a photo the caller has hidden, after recent \
                                    authentication; defaults to false.",
                },
            }),
            &["asset"],
        ))
        .output_schema(output("PhotosAssetFaces"))
        .annotations(reads)
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/assets/{id}/faces")
        .build()?,
        update_tool(&person)?,
    ])
}

fn update_tool(person: &Value) -> Result<ToolSpec, IncompleteTool> {
    // `PhotosUpdatePerson::parse` judges the values, as for `PATCH`.
    ToolSpec::builder(
            "update_person",
            "Name or hide a person",
            "Names or hides a person for the whole household and returns them. `revision` is the \
             person's revision as last read; if somebody has changed them since, the answer is \
             `precondition-failed`, so read them again first. Give at least one of `name` and \
             `hidden`; one left out is kept. Hidden people are left out of the list. Use only a \
             name the user gave.",
        )
        .title_in("de", "Person benennen oder ausblenden")
        .input_schema(object(
            &json!({
                "person": person,
                "revision": {"type": "integer", "description": "The person's `revision` as last read."},
                "name": {"type": ["string", "null"], "description": "1 to 100 characters, trimmed; `null` takes the name away."},
                "hidden": {"type": "boolean", "description": "Whether the list leaves them out."},
            }),
            &["person", "revision"],
        ))
        .output_schema(output("PhotosPerson"))
        .annotations(ToolAnnotations::new(false, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("PATCH", "/persons/{id}")
        .build()
}

pub(super) fn object(properties: &Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// The schema `name` of the API document, complete in itself: a tool cannot refer to others.
pub(super) fn output(name: &str) -> Value {
    let schemas = serde_json::to_value(components().schemas).unwrap_or_default();
    let mut schema = schemas[name].clone();
    inline(&mut schema, &schemas);
    schema
}

fn inline(schema: &mut Value, schemas: &Value) {
    let name = schema["$ref"].as_str().and_then(|to| to.rsplit('/').next());
    if let Some(name) = name {
        *schema = schemas[name].clone();
    }
    match schema {
        Value::Object(fields) => fields.values_mut().for_each(|field| inline(field, schemas)),
        Value::Array(items) => items.iter_mut().for_each(|item| inline(item, schemas)),
        _ => {}
    }
}

/// Serves `action`, or gives `None` when it is no tool of these.
pub(super) async fn call(
    store: &PhotosStore,
    tool: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Option<Result<Value, Problem>> {
    let (scope, principal) = (tool.scope(), tool.principal());
    let answer = async {
        let answer = match action {
            "list_persons" => {
                let query: PeopleQuery = parsed(args)?;
                let page = list(store, scope, principal, &query).await?;
                as_json(&PhotosPersonPage::from(page))
            }
            "get_person" => {
                let person = take_id(&mut args, "person")?;
                as_json(&read(store, scope, principal, person).await?)
            }
            "list_person_faces" => {
                let person = take_id(&mut args, "person")?;
                let page: PageRequest = parsed(args)?;
                let page = list_faces(store, scope, principal, person, &page).await?;
                as_json(&PhotosPersonFacePage::from(page))
            }
            "list_asset_faces" => {
                let asset = take_id(&mut args, "asset")?;
                let hidden = args["include_hidden"].as_bool().unwrap_or(false);
                as_json(&faces_in(store, scope, principal, asset, hidden).await?)
            }
            "update_person" => {
                let person = take_id(&mut args, "person")?;
                let revision = args
                    .as_object_mut()
                    .and_then(|args| args.remove("revision"));
                let revision =
                    revision
                        .and_then(|revision| revision.as_i64())
                        .ok_or_else(|| {
                            Problem::validation([FieldError::new(
                                "/revision",
                                "an integer revision",
                            )])
                        })?;
                let body = serde_json::to_vec(&args).map_err(|error| Problem::internal(&error))?;
                let change = PhotosUpdatePerson::parse(&body)?;
                let precondition = expecting(revision);
                let person = people_edit::update(
                    store,
                    scope,
                    principal,
                    person,
                    precondition,
                    change,
                    None,
                );
                as_json(&person.await?)
            }
            _ => return Ok(None),
        };
        answer.map(Some)
    };
    answer.await.transpose()
}

fn parsed<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, Problem> {
    serde_json::from_value(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

/// Takes the argument `kind` out of `args`: the global id of one.
pub(super) fn take_id(args: &mut Value, kind: &str) -> Result<Uuid, Problem> {
    let id = args.as_object_mut().and_then(|args| args.remove(kind));
    id.as_ref()
        .and_then(Value::as_str)
        .and_then(|id| id.parse::<GlobalId>().ok())
        .filter(|id| id.module() == crate::MODULE_ID && id.type_name() == kind)
        .map(|id| id.uuid())
        .ok_or_else(|| {
            let what = format!("not a photos {kind} id");
            Problem::validation([FieldError::new(format!("/{kind}"), what)])
        })
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_tool_schema_refers_to_a_component() {
        let correct = super::super::people_correct_mcp::tools().unwrap();
        for tool in super::tools().unwrap().into_iter().chain(correct) {
            let schemas = format!("{}{}", tool.input_schema, tool.output_schema);
            assert!(!schemas.contains("$ref"), "{}: {schemas}", tool.action);
            // What a component that is missing would leave.
            assert!(!schemas.contains(":null"), "{}: {schemas}", tool.action);
            assert!(
                tool.output_schema["properties"].is_object(),
                "{}",
                tool.action
            );
        }
    }
}
