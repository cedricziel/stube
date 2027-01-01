//! The tools that merge, correct and delete people: the same functions, and so the same access,
//! as the routes (photo-intelligence design D12).

use std::collections::{BTreeSet, HashMap};

use axum::http::StatusCode;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_sdk::mcp::{
    Exposure, IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
    ToolSpecBuilder,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{IdempotencyCompletion, Principal, Problem, StoredResponse};
use uuid::Uuid;

use super::people;
use super::people_api::{faces_are_on, gate, uuid_of};
use super::people_correct::{self, PhotosAssignFace, PhotosSplitPerson};
use super::people_delete;
use super::people_edit::{as_json, faces_disabled, still_theirs};
use super::people_mcp::{object, output, take_id};
use super::people_merge::{self, MAX_SOURCES, PhotosMergePersons};
use super::people_take_off::{self, PhotosTakeOffPerson};
use crate::intelligence::PhotosStore;

/// How much of a name a question shows.
const MOST_SHOWN: usize = 40;

pub(super) fn tools() -> Result<[ToolSpec; 5], IncompleteTool> {
    let person = json!({"type": "string", "description": "The global person id, `stube:photos:person:<uuid>`."});
    let face =
        json!({"type": "string", "description": "The global face id, `stube:photos:face:<uuid>`."});
    // The functions behind the routes judge the values.
    let some =
        |item: &Value, what: &str| json!({"type": "array", "items": item, "description": what});
    let cannot_be_undone = ToolAnnotations::new(false, true, false, false);
    let changes = ToolAnnotations::new(false, false, false, false);
    let repeatable = ToolAnnotations::new(false, false, true, false);
    Ok([
        take_off_tool(&person, repeatable)?,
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
            cannot_be_undone,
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
                    "name": {"type": ["string", "null"], "description": "The new person's name: 1 to 100 characters, trimmed."},
                }),
                &["person", "faces"],
            ))
            .output_schema(output("PhotosPerson"))
            .rest_counterpart("POST", "/persons/{id}/split"),
            changes,
        )?,
        write(
            ToolSpec::builder(
                "assign_face",
                "Say whose face it is",
                "Gives a face to a person, for the whole household, and returns the face. With \
                 `person` as `null` alone it is not the person it was given to, and Stube never \
                 gives it to them again. With a `name` as well it is somebody new, called so. A \
                 person without a name who has no face left is gone. Use only a name the user \
                 gave.",
            )
            .title_in("de", "Gesicht einer Person zuordnen")
            .input_schema(object(
                &json!({
                    "face": face,
                    "person": {"type": ["string", "null"], "description": "The global person id, or `null`."},
                    "name": {"type": ["string", "null"], "description": "Only with `person` as `null`: the new person's name, 1 to 100 characters, trimmed."},
                }),
                &["face", "person"],
            ))
            .output_schema(output("PhotosAssetFace"))
            .rest_counterpart("PUT", "/faces/{id}/person"),
            repeatable,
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
            cannot_be_undone,
        )?,
    ])
}

fn take_off_tool(person: &Value, hints: ToolAnnotations) -> Result<ToolSpec, IncompleteTool> {
    write(
        ToolSpec::builder(
            "take_off_person",
            "Say that photos do not show a person",
            "Takes `person` off photos that show somebody else, for the whole household, and \
             returns the photos that are changed. Stube never gives the faces in them back. The \
             photos stay in the library. Photos that did not show the person, or that the caller \
             does not see, are left out of the answer. A person without a name who has no face \
             left is gone.",
        )
        .title_in("de", "Fotos von einer Person nehmen")
        .input_schema(object(
            &json!({
                "person": person,
                "assets": {
                    "type": "array",
                    "items": {"type": "string", "description": "The global photo id, `stube:photos:asset:<uuid>`."},
                    "description": "1 to 500 photos.",
                },
            }),
            &["person", "assets"],
        ))
        .output_schema(output("PhotosTakenOffPerson"))
        .rest_counterpart("POST", "/persons/{id}/assets/remove"),
        hints,
    )
}

/// A tool that changes people. One that cannot be undone asks each time, also when the person
/// lets the assistant write without being asked.
fn write(tool: ToolSpecBuilder, hints: ToolAnnotations) -> Result<ToolSpec, IncompleteTool> {
    let tool = tool
        .annotations(hints)
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay();
    if hints.destructive {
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
            let whose = PhotosAssignFace::parse(&body(&args)?)?;
            let face =
                people_correct::assign(store, scope, principal, face, &whose, completion).await?;
            as_json(&face)
        }
        "take_off_person" => {
            let person = take_id(&mut args, "person")?;
            let photos = PhotosTakeOffPerson::parse(&body(&args)?)?;
            let changed =
                people_take_off::take_off(store, scope, principal, person, &photos, completion);
            as_json(&changed.await?)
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
        "take_off_person" => people_take_off::still_allowed(store, scope, principal).await?,
        // Says nothing about anybody.
        "delete_person" => {}
        _ => return Ok(None),
    }
    Ok(Some(answer))
}

/// Whom `action` deletes or merges, by their names, for the question before it. Whom the caller
/// does not see and who does not exist are the same.
pub(super) async fn target(
    store: &PhotosStore,
    tool: &dyn ToolCallCtx,
    action: &str,
    args: &Value,
) -> Option<String> {
    let sources = match action {
        "delete_person" => &[],
        "merge_persons" => args["sources"].as_array().map_or(&[][..], Vec::as_slice),
        _ => return None,
    };
    let people = [&args["person"]].into_iter().chain(sources);
    let people: Option<Vec<Uuid>> = people.map(|id| uuid_of(id.as_str()?, "person")).collect();
    let names = match people {
        Some(people) if people.len() <= MAX_SOURCES + 1 => {
            names_of(store, tool.scope(), tool.principal(), &people)
                .await
                .ok()
        }
        _ => None,
    };
    let Some((person, sources)) = names.as_deref().and_then(<[String]>::split_first) else {
        return Some("Unknown person".to_owned());
    };
    Some(if action == "delete_person" {
        person.clone()
    } else {
        format!("{} into {person}", listed(sources))
    })
}

/// The first few of `names` and how many more there are.
fn listed(names: &[String]) -> String {
    let (shown, more) = names.split_at(names.len().min(3));
    let shown = shown.join(", ");
    match more.len() {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// What to call each of `people`, all of whom the caller must see.
async fn names_of(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    people: &[Uuid],
) -> Result<Vec<String>, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "view").await?;
    if !is_on {
        return Err(faces_disabled());
    }
    let photos = store.seen(&mut tx, principal).await?.1.seen().0;
    let each: BTreeSet<Uuid> = people.iter().copied().collect();
    people::all_seen(&mut tx, &photos, &Vec::from_iter(each)).await?;
    let names: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, name FROM m_photos.ml_persons WHERE household_id = $1 AND id = ANY($2)",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let names: HashMap<Uuid, Option<String>> = names.into_iter().collect();
    let called = people.iter().map(|person| {
        let name = names.get(person).cloned().flatten();
        name.map_or_else(|| "Somebody without a name".to_owned(), |name| short(&name))
    });
    Ok(called.collect())
}

fn short(name: &str) -> String {
    let mut shown: String = name.chars().take(MOST_SHOWN).collect();
    if shown.len() < name.len() {
        shown.push('…');
    }
    shown
}

fn named(answer: &Value, pointer: &str) -> Option<Uuid> {
    uuid_of(answer.pointer(pointer)?.as_str()?, "person")
}

fn body(args: &Value) -> Result<Vec<u8>, Problem> {
    serde_json::to_vec(args).map_err(|error| Problem::internal(&error))
}
