//! The tools that merge, correct and delete people: the same functions, and so the same access,
//! as the routes (photo-intelligence design D12).

use axum::http::StatusCode;
use serde_json::{Value, json};
use stube_sdk::mcp::{
    Exposure, IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
    ToolSpecBuilder,
};
use stube_sdk::{IdempotencyCompletion, Problem, StoredResponse};
use uuid::Uuid;

use super::people_api::uuid_of;
use super::people_correct::{self, PhotosAssignFace, PhotosSplitPerson};
use super::people_delete;
use super::people_edit::{as_json, still_theirs};
use super::people_mcp::{object, output, take_id};
use super::people_merge::{self, PhotosMergePersons};
use crate::intelligence::PhotosStore;

pub(super) fn tools() -> Result<[ToolSpec; 4], IncompleteTool> {
    let person = json!({"type": "string", "description": "The global person id, `stube:photos:person:<uuid>`."});
    let face =
        json!({"type": "string", "description": "The global face id, `stube:photos:face:<uuid>`."});
    // The functions behind the routes judge the values.
    let some =
        |item: &Value, what: &str| json!({"type": "array", "items": item, "description": what});
    Ok([
        write(
            ToolSpec::builder(
                "merge_persons",
                "Merge people",
                "Makes one person of several, for the whole household: `person` gets all faces of \
                 `sources`, who are gone afterwards, and keeps the name or takes that of the first \
                 source that has one. Every one must be somebody the caller sees. This cannot be \
                 undone. Returns `person`.",
            )
            .title_in("de", "Personen zusammenführen")
            .input_schema(object(
                &json!({
                    "person": person,
                    "sources": some(&person, "1 to 50 people who are the same as `person`."),
                }),
                &["person", "sources"],
            ))
            .output_schema(output("PhotosPerson"))
            .rest_counterpart("POST", "/persons/{id}/merge"),
            true,
        )?,
        write(
            ToolSpec::builder(
                "split_person",
                "Split a person",
                "Makes a new person of some faces of `person`, for the whole household, and \
                 returns them. The caller must see each face. A person without a name who has no \
                 face left is gone. Use only a name the user gave.",
            )
            .title_in("de", "Gesichter einer Person abtrennen")
            .input_schema(object(
                &json!({
                    "person": person,
                    "faces": some(&face, "1 to 500 faces of `person`."),
                    "name": {"type": "string", "description": "The new person's name: 1 to 100 characters, trimmed."},
                }),
                &["person", "faces"],
            ))
            .output_schema(output("PhotosPerson"))
            .rest_counterpart("POST", "/persons/{id}/split"),
            false,
        )?,
        write(
            ToolSpec::builder(
                "assign_face",
                "Say whose face it is",
                "Gives a face to a person, for the whole household, and returns the face. With \
                 `person` as `null` it is not the person it was given to, and Stube never gives \
                 it to them again. A person without a name who has no face left is gone.",
            )
            .title_in("de", "Gesicht einer Person zuordnen")
            .input_schema(object(
                &json!({
                    "face": face,
                    "person": {"type": ["string", "null"], "description": "The global person id, or `null`."},
                }),
                &["face", "person"],
            ))
            .output_schema(output("PhotosAssetFace"))
            .rest_counterpart("PUT", "/faces/{id}/person"),
            false,
        )?,
        write(
            ToolSpec::builder(
                "delete_person",
                "Delete a person",
                "Deletes a person with the name and all faces, for the whole household. The photos \
                 stay, and Stube does not look for these faces in them again. This cannot be \
                 undone. Only who manages the household may do it.",
            )
            .title_in("de", "Person und ihre Gesichter löschen")
            .input_schema(object(&json!({"person": person}), &["person"]))
            .output_schema(object(&json!({"deleted": {"type": "boolean"}}), &["deleted"]))
            .rest_counterpart("DELETE", "/persons/{id}"),
            true,
        )?,
    ])
}

/// A tool that changes people. One that cannot be undone asks each time, also when the person
/// lets the assistant write without being asked.
fn write(tool: ToolSpecBuilder, is_final: bool) -> Result<ToolSpec, IncompleteTool> {
    let tool = tool
        .annotations(ToolAnnotations::new(false, is_final, false, false))
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay();
    if is_final {
        tool.exposure(Exposure::DeletesData).always_confirm()
    } else {
        tool
    }
    .build()
}

/// Serves `action`, or gives `None` when it is no tool of these.
pub(super) async fn call(
    store: &PhotosStore,
    tool: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Option<Result<Value, Problem>> {
    let answer = match tool.replay() {
        Some(ToolReplay::Stored(earlier)) => again(store, tool, action, args, earlier).await,
        Some(ToolReplay::Execute(completion)) => {
            change(store, tool, action, args, Some(completion)).await
        }
        None => change(store, tool, action, args, None).await,
    };
    answer.transpose()
}

async fn change(
    store: &PhotosStore,
    tool: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
    completion: Option<&IdempotencyCompletion>,
) -> Result<Option<Value>, Problem> {
    let (scope, principal) = (tool.scope(), tool.principal());
    let answer = match action {
        "merge_persons" => {
            let person = take_id(&mut args, "person")?;
            let sources = PhotosMergePersons::parse(&body(&args)?, person)?;
            let merged =
                people_merge::merge(store, scope, principal, person, &sources, completion).await?;
            as_json(&merged)
        }
        "split_person" => {
            let person = take_id(&mut args, "person")?;
            let (faces, name) = PhotosSplitPerson::parse(&body(&args)?)?;
            let what = (faces.as_slice(), name.as_deref());
            let new =
                people_correct::split(store, scope, principal, person, what, completion).await?;
            as_json(&new)
        }
        "assign_face" => {
            let face = take_id(&mut args, "face")?;
            let person = PhotosAssignFace::parse(&body(&args)?)?;
            let face =
                people_correct::assign(store, scope, principal, face, person, completion).await?;
            as_json(&face)
        }
        "delete_person" => {
            let person = take_id(&mut args, "person")?;
            let answer = json!({"deleted": true});
            let stored = StoredResponse {
                status: StatusCode::OK.as_u16(),
                headers: Vec::new(),
                body: body(&answer)?.into(),
            };
            people_delete::remove(store, scope, principal, person, completion, &stored).await?;
            Ok(answer)
        }
        _ => return Ok(None),
    };
    answer.map(Some)
}

/// The `earlier` answer, for a caller who may still have it, with a cover they see now.
async fn again(
    store: &PhotosStore,
    tool: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
    earlier: &Value,
) -> Result<Option<Value>, Problem> {
    let (scope, principal) = (tool.scope(), tool.principal());
    let mut answer = earlier.clone();
    match action {
        "merge_persons" | "split_person" => {
            let person = match named(earlier, "/id") {
                Some(person) => person,
                None => take_id(&mut args, "person")?,
            };
            let now = still_theirs(store, scope, principal, person).await?;
            answer["cover"] = as_json(&now.cover)?;
        }
        "assign_face" => {
            let face = take_id(&mut args, "face")?;
            let person = named(earlier, "/person/id");
            people_correct::still_assigned(store, scope, principal, face, person).await?;
        }
        // Says nothing about anybody.
        "delete_person" => {}
        _ => return Ok(None),
    }
    Ok(Some(answer))
}

fn named(answer: &Value, pointer: &str) -> Option<Uuid> {
    uuid_of(answer.pointer(pointer)?.as_str()?, "person")
}

fn body(args: &Value) -> Result<Vec<u8>, Problem> {
    serde_json::to_vec(args).map_err(|error| Problem::internal(&error))
}
