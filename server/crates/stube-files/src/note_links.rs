//! "Linked from" (notes-app D5): the notes whose `[[links]]` lead to a note, among those the
//! caller may view.

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, State};
use axum::routing::get;
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::{CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem, RouteSpec, TxScope};
use uuid::Uuid;

use crate::names::name_key;
use crate::note_marks;
use crate::notebooks::{answer, inside, levels, member};
use crate::scan::problem_response;
use crate::tree::{Chain, Kind, global_id};

const PATH: &str = "/files/{id}/note-links";

/// The most notes in one answer.
const LIMIT: usize = 200;

/// A note that links to the one asked for.
#[derive(Debug, Serialize, ToSchema)]
pub struct LinkedNote {
    /// The note's global ID.
    pub id: String,
    /// The name of its file.
    pub name: String,
}

/// The notes that link to a note.
#[derive(Debug, Serialize, ToSchema)]
pub struct NoteLinks {
    /// By name. Notes the caller may not view are left out.
    pub linked_from: Vec<LinkedNote>,
    /// There are more than fit.
    pub truncated: bool,
}

/// A live note with the name looked for.
#[derive(Clone)]
pub(crate) struct Target {
    pub(crate) id: Uuid,
    parent: Option<Uuid>,
    /// The names of the folders above that the caller may view, the nearest first.
    pub(crate) names: Vec<String>,
    /// The same as they are compared.
    above: Vec<String>,
    path: String,
}

impl Target {
    fn new(id: Uuid, parent: Option<Uuid>, names: Vec<String>, key: &str) -> Self {
        let mut path: Vec<&str> = names.iter().rev().map(String::as_str).collect();
        path.push(key);
        Self {
            id,
            parent,
            path: path.join("/"),
            above: names.iter().map(|name| name_key(name)).collect(),
            names,
        }
    }

    /// The same note under another name.
    pub(crate) fn renamed(&self, key: &str) -> Self {
        Self::new(self.id, self.parent, self.names.clone(), key)
    }

    /// The same note, called `key`, in the folder `parent`; `names` as in the field.
    pub(crate) fn moved(&self, parent: Uuid, names: Vec<String>, key: &str) -> Self {
        Self::new(self.id, Some(parent), names, key)
    }
}

/// Where the links of a note look for notes.
pub(crate) struct Place {
    pub(crate) root: Uuid,
    /// How many levels to look down.
    depth: i32,
    /// It is a notebook, and not only the folder of the note.
    pub(crate) book: bool,
}

/// A note that names another one of a certain name.
#[derive(sqlx::FromRow)]
pub(crate) struct Source {
    pub(crate) id: Uuid,
    pub(crate) folder: Option<Uuid>,
    name: String,
    /// The link as written.
    pub(crate) text: String,
}

/// Where a link written `text` in a note of `folder` leads, as `resolve` in the web's `tree.ts`:
/// the note in the same folder, then the one with the shortest path, then the first by path.
pub(crate) fn resolve(targets: &[Target], text: &str, folder: Option<Uuid>) -> Option<Uuid> {
    let mut folders: Vec<String> = text
        .split('/')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(name_key)
        .collect();
    folders.pop();
    folders.reverse();
    targets
        .iter()
        .filter(|target| target.above.starts_with(&folders))
        .min_by_key(|target| (target.parent != folder, target.above.len(), &target.path))
        .map(|target| target.id)
}

/// Which of `objects` the caller may view.
pub(crate) async fn viewable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    objects: Vec<ObjectRef>,
) -> Result<HashSet<ObjectRef>, Problem> {
    allowed(ctx, tx, principal, "view", objects).await
}

pub(crate) async fn allowed(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    permission: &str,
    objects: Vec<ObjectRef>,
) -> Result<HashSet<ObjectRef>, Problem> {
    let mut found = HashSet::new();
    for objects in objects.chunks(MAX_BATCH) {
        let view = ctx
            .authz()?
            .check_batch(tx, principal, permission, objects)
            .await?;
        found.extend(
            objects
                .iter()
                .zip(view)
                .filter(|one| one.1)
                .map(|one| one.0.clone()),
        );
    }
    Ok(found)
}

/// The highest notebook above the node, or its folder alone.
/// Whether the caller may view that folder does not matter: only notes they may view count.
pub(crate) async fn place(tx: &mut HouseholdTx, chain: &Chain) -> Result<Place, Problem> {
    let above: Vec<Uuid> = chain.nodes()[1..].iter().map(|node| node.id).collect();
    let books: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT folder_id FROM m_files.notebooks \
         WHERE household_id = core.current_household() AND folder_id = ANY($1)",
    )
    .bind(&above)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .into_iter()
    .collect();
    if let Some(book) = above.iter().rev().find(|id| books.contains(id)) {
        return Ok(Place {
            root: *book,
            depth: levels(),
            book: true,
        });
    }
    let folder = above.first().ok_or_else(missing)?;
    Ok(Place {
        root: *folder,
        depth: 1,
        book: false,
    })
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn file(id: Uuid) -> ObjectRef {
    ObjectRef::new(Kind::File.type_name(), id)
}

async fn links(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<NoteLinks, Problem> {
    member(principal)?;
    let chain = Chain::load(tx, id)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(missing)?;
    let note = chain.node();
    if viewable(ctx, tx, principal, vec![note.object()])
        .await?
        .is_empty()
        || note.kind != Kind::File
        || !note_marks::is_note(&note.name)
    {
        return Err(missing());
    }
    let key = note_marks::key(&note.name);
    let place = place(tx, &chain).await?;
    let mut sources = sources(tx, &place, &key).await?;
    sources.retain(|source| source.id != id);
    if sources.is_empty() {
        return Ok(NoteLinks {
            linked_from: Vec::new(),
            truncated: false,
        });
    }
    let targets = targets(ctx, tx, principal, &place, &key).await?;
    let ids: HashSet<Uuid> = sources.iter().map(|source| source.id).collect();
    let seen = viewable(ctx, tx, principal, ids.into_iter().map(file).collect()).await?;
    let found: HashMap<Uuid, String> = sources
        .into_iter()
        .filter(|source| {
            seen.contains(&file(source.id))
                && resolve(&targets, &source.text, source.folder) == Some(id)
        })
        .map(|source| (source.id, source.name))
        .collect();
    let mut found: Vec<(Uuid, String)> = found.into_iter().collect();
    found.sort_by_cached_key(|(id, name)| (name_key(name), *id));
    let truncated = found.len() > LIMIT;
    found.truncate(LIMIT);
    Ok(NoteLinks {
        linked_from: found
            .into_iter()
            .map(|(id, name)| LinkedNote {
                id: global_id(Kind::File, id),
                name,
            })
            .collect(),
        truncated,
    })
}

/// The live notes of `place` that name a note `key` in a link.
pub(crate) async fn sources(
    tx: &mut HouseholdTx,
    place: &Place,
    key: &str,
) -> Result<Vec<Source>, Problem> {
    sqlx::query_as(concat!(
        inside!(),
        "SELECT i.id, i.parent_id AS folder, i.name, m.text FROM inside i \
           JOIN m_files.note_marks m \
             ON m.household_id = core.current_household() AND m.note_id = i.id \
          WHERE m.key = $3 AND m.kind IN ('link', 'embed')"
    ))
    .bind(place.root)
    .bind(place.depth)
    .bind(key)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// The live notes of `place` with an ordinary link to a note `key`, and the path it names.
pub(crate) async fn addresses(
    tx: &mut HouseholdTx,
    place: &Place,
    key: &str,
) -> Result<Vec<Source>, Problem> {
    sqlx::query_as(concat!(
        inside!(),
        "SELECT i.id, i.parent_id AS folder, i.name, m.text FROM inside i \
           JOIN m_files.note_marks m \
             ON m.household_id = core.current_household() AND m.note_id = i.id \
          WHERE m.key = $3 AND m.kind = 'address'"
    ))
    .bind(place.root)
    .bind(place.depth)
    .bind(key)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// The notes of `place` with the name `key` that the caller may view.
pub(crate) async fn targets(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    place: &Place,
    key: &str,
) -> Result<Vec<Target>, Problem> {
    let mut found = targets_of(ctx, tx, principal, place, &[key.to_owned()], false).await?;
    Ok(found.remove(key).unwrap_or_default())
}

/// The same for several names at once, by name, and with the pictures of these names on request.
pub(crate) async fn targets_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    place: &Place,
    keys: &[String],
    pictures: bool,
) -> Result<HashMap<String, Vec<Target>>, Problem> {
    macro_rules! named {
        ($($files:tt)*) => {
            concat!(
                inside!($($files)*),
                "SELECT i.id FROM inside i JOIN m_files.nodes n \
                     ON n.household_id = core.current_household() AND n.id = i.id \
                  WHERE i.kind = 'file' AND n.name_key = ANY($3)"
            )
        };
    }
    let files: Vec<String> = keys
        .iter()
        .flat_map(|key| [format!("{key}.md"), format!("{key}.markdown")])
        .collect();
    let mut wanted = vec![(named!(), files.as_slice())];
    if pictures {
        wanted.push((named!(pictures), keys));
    }
    let mut ids: Vec<Uuid> = Vec::new();
    for (query, names) in wanted {
        let found: Vec<Uuid> = sqlx::query_scalar(query)
            .bind(place.root)
            .bind(place.depth)
            .bind(names)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
        ids.extend(found);
    }
    let mut chains = HashMap::new();
    for ids in ids.chunks(MAX_BATCH) {
        chains.extend(Chain::load_many(tx, ids).await?);
    }
    let objects: HashSet<ObjectRef> = chains
        .values()
        .flat_map(|chain| chain.nodes().iter().map(crate::tree::Ancestor::object))
        .collect();
    let seen = viewable(ctx, tx, principal, objects.into_iter().collect()).await?;
    let mut found: HashMap<String, Vec<Target>> = HashMap::new();
    for (id, chain) in chains {
        if !seen.contains(&chain.node().object()) {
            continue;
        }
        let above = chain.nodes()[1..].iter();
        let names = above
            .take_while(|folder| folder.id != place.root && seen.contains(&folder.object()))
            .map(|folder| folder.name.clone())
            .collect();
        let key = note_marks::key(&chain.node().name);
        let target = Target::new(id, chain.node().parent, names, &key);
        found.entry(key).or_default().push(target);
    }
    Ok(found)
}

async fn route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<NoteLinks>, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    let body = links(&ctx, &mut tx, &principal, id).await?;
    tx.commit().await?;
    Ok(Json(body))
}

pub(crate) fn spec() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("LinkedNote".into(), LinkedNote::schema());
    components
        .schemas
        .insert("NoteLinks".into(), NoteLinks::schema());
    let operation = OperationBuilder::new()
        .operation_id(Some("noteLinks"))
        .tag("files")
        .description(Some(
            "The notes that link to a note with `[[name]]`, in its notebook, or in its folder \
             when it is in no notebook. Only notes the caller may view are named or counted. A \
             note saved a moment ago may be missing for some seconds.",
        ))
        .response("200", answer("The notes that link to it", "NoteLinks"))
        .response("404", problem_response("No such note"))
        .build();
    RouteSpec::new(1, Method::GET, PATH, get(route), operation).with_components(components)
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut output = json!(NoteLinks::schema());
    output["properties"]["linked_from"]["items"] = json!(LinkedNote::schema());
    ToolSpec::builder(
        "note_links",
        "Links to a note",
        "Lists the notes that link to a note with [[name]]. Only notes you may open are listed.",
    )
    .title_in("de", "Links auf eine Notiz anzeigen")
    .input_schema(
        json!({"type":"object","required":["id"],"additionalProperties":false,
        "properties":{"id":{"type":"string","description":"The note's global file ID"}}}),
    )
    .output_schema(output)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("GET", PATH)
    .build()
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let id = crate::nodes::node_id(args["id"].as_str().unwrap_or_default())?;
    let mut tx = ctx.begin(call.scope()).await?;
    let body = links(ctx, &mut tx, call.principal(), id).await?;
    tx.commit().await?;
    Ok(json!(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: u128, parent: u128, folders: &[&str]) -> Target {
        let names = folders.iter().rev().map(|name| (*name).to_owned());
        let parent = Some(Uuid::from_u128(parent));
        Target::new(Uuid::from_u128(id), parent, names.collect(), "packing list")
    }

    #[test]
    fn the_nearest_note_wins() {
        let targets = [
            target(1, 10, &["Trips", "2026"]),
            target(2, 20, &["House"]),
            target(3, 30, &["Garden"]),
        ];
        let lead = |text: &str, folder: u128| {
            resolve(&targets, text, Some(Uuid::from_u128(folder))).map(|id| id.as_u128())
        };
        assert_eq!(lead("Packing list", 10), Some(1), "the same folder");
        assert_eq!(lead("Packing list", 99), Some(3), "then the first by path");
        assert_eq!(lead("house/Packing list", 10), Some(2), "a path decides");
        assert_eq!(lead("Trips / 2026/Packing list", 99), Some(1));
        assert_eq!(lead("Trips/Packing list", 99), None);
    }
}
