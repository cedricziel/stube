//! Moving a note within its notebook together with the links (notes-app D6a): every link that
//! led somewhere before leads to the same place after. It shares the steps of
//! [`crate::note_rename`].

use std::collections::{HashMap, HashSet};

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json};
use bytes::Bytes;
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::route::IdempotencyMode;
use stube_sdk::{
    CoreProblem, FieldError, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal, Problem,
    RouteMeta, RouteSpec, StoredResponse, TxScope,
};
use uuid::Uuid;

use crate::names::name_key;
use crate::nodes::PatchNode;
use crate::note_index;
use crate::note_links::{
    LinkedNote, Place, Target, addresses, place, resolve, sources, targets, targets_of, viewable,
};
use crate::note_marks::{self, Address, Link, Marks};
use crate::note_rename::{
    self as shared, Change, Keep, LIMIT, NewAddress, called, editable, folders, stored, too_many,
};
use crate::notebooks::{answer, member};
use crate::scan::problem_response;
use crate::tree::{Chain, Kind, OnConflict, global_id};

const PATH: &str = "/files/{id}/note-move";
/// The most bytes of earlier texts one Undo reads.
const UNDO_BYTES: usize = 32 * 1024 * 1024;

/// The body of `POST /files/{id}/note-move`.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveNote {
    /// The global ID of the folder it goes to, in the same notebook.
    pub parent: String,
    /// Only answer what would change.
    #[serde(default)]
    pub dry_run: bool,
    /// Whether links are changed so that they lead where they led. With `false` only the note is
    /// moved.
    #[serde(default = "yes")]
    #[schema(default = true)]
    pub change_links: bool,
    /// To undo a move: its `changes`. Each of these notes gets its text from before, unless
    /// somebody saved it since or that text differs in more than what links and pictures lead to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undo: Vec<SavedNote>,
}

const fn yes() -> bool {
    true
}

/// A note that a move saved.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedNote {
    /// The note's global ID.
    pub id: String,
    /// The content version it got.
    pub version: i64,
}

/// What a move did, or would do.
#[derive(Debug, Serialize, ToSchema)]
pub struct MovedNote {
    /// The note's global ID.
    pub id: String,
    /// The folder it is in now, or would be in.
    pub parent: String,
    /// How many notes have changed links, the moved one included.
    pub changed: usize,
    /// How many notes have a link that may lead elsewhere now: the caller may not change them,
    /// somebody saved them meanwhile, there were too many, or the link would need a folder that
    /// it cannot name.
    pub not_changed: usize,
    /// These notes, by name; at most 200.
    pub kept: Vec<LinkedNote>,
    /// The notes that were saved, for `undo`. Empty for `dry_run`.
    pub changes: Vec<SavedNote>,
    /// Whether links were looked for. `false` when the caller did not want them changed or may
    /// not view the whole notebook, or the note is in none; the last two are not told apart.
    pub links_checked: bool,
    /// Whether more notes would change than one move can. Only `dry_run` says so: the move itself
    /// is refused unless `change_links` is `false`.
    pub too_many_links: bool,
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// `409 files:other-notebook`: nothing was changed.
fn other_notebook() -> Problem {
    Problem::module(
        "files",
        "other-notebook",
        StatusCode::CONFLICT,
        "This folder is not in the notebook of the note",
    )
    .with_detail(
        "Links look only inside their notebook, so they would stop working. Nothing was moved. \
         You can move the note in Files.",
    )
}

/// What a move has to do.
#[derive(Default)]
struct Plan {
    /// The notebook, once links were looked for in it.
    book: Option<Uuid>,
    changes: Vec<Change>,
    /// The notes with a link that may lead elsewhere afterwards.
    kept: HashSet<Uuid>,
    links_checked: bool,
    too_many: bool,
}

/// Whether the caller may move the note, and into the folder.
async fn movable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    parent: Uuid,
) -> Result<(Chain, Chain), Problem> {
    member(principal)?;
    let live = |chain: Option<Chain>| chain.filter(Chain::is_live).ok_or_else(missing);
    let chain = live(Chain::load(tx, id).await?)?;
    let authz = ctx.authz()?;
    let note = chain.node().object();
    let access = authz.access(tx, principal, "delete", &note).await?;
    access.require()?;
    if chain.node().kind != Kind::File || !note_marks::is_note(&chain.node().name) {
        return Err(missing());
    }
    let folder = live(Chain::load(tx, parent).await?)?;
    let into = folder.node().object();
    let access = authz.access(tx, principal, "edit", &into).await?;
    access.require()?;
    if folder.node().kind != Kind::Folder {
        return Err(missing());
    }
    if crate::mounts::external_entry(tx, id).await? || crate::mounts::external(tx, parent).await? {
        return Err(crate::mounts::read_only());
    }
    Ok((chain, folder))
}

/// The names of the folders of `chain` below `root`, the nearest first; `None` when it is not in
/// the notebook, or below a folder that Notes does not show.
fn below(chain: &Chain, root: Uuid) -> Option<Vec<String>> {
    let at = chain.nodes().iter().position(|folder| folder.id == root)?;
    let names = chain.nodes()[..at].iter().map(|folder| folder.name.clone());
    let names: Vec<String> = names.collect();
    (!names.iter().any(|name| name.starts_with('.'))).then_some(names)
}

/// What becomes of a link.
#[derive(Debug, PartialEq, Eq)]
enum Fix {
    Same,
    New(String),
    /// No name leads to the same note.
    Lost,
}

/// A name's notes before and after the move.
struct Notes<'a> {
    now: &'a [Target],
    then: &'a [Target],
}

impl Notes<'_> {
    /// How a link written `name` leads to the same note after the move, when its own note is in
    /// `before` now and in `after` then. A link that led nowhere stays.
    fn fix(&self, name: &str, before: Uuid, after: Uuid) -> Fix {
        let Some(meant) = resolve(self.now, name, Some(before)) else {
            return Fix::Same;
        };
        let leads = |name: &str| resolve(self.then, name, Some(after)) == Some(meant);
        if leads(name) {
            return Fix::Same;
        }
        let Some(target) = self.then.iter().find(|target| target.id == meant) else {
            return Fix::Lost;
        };
        let last = name.rsplit('/').next().unwrap_or(name).trim();
        let mut path = last.to_owned();
        for folder in &target.names {
            path = format!("{folder}/{path}");
            if leads(&path) {
                return Fix::New(path);
            }
        }
        if leads(last) {
            return Fix::New(last.to_owned());
        }
        Fix::Lost
    }
}

/// The address of the file `to` in a note of `folder`; both from the notebook down.
fn relative(folder: &[String], to: &[String]) -> String {
    let pairs = folder
        .iter()
        .zip(to.iter().take(to.len().saturating_sub(1)));
    let same = pairs
        .take_while(|(a, b)| name_key(a) == name_key(b))
        .count();
    let mut parts = vec!["..".to_owned(); folder.len() - same];
    parts.extend(to[same..].iter().map(|name| note_marks::encoded(name)));
    parts.join("/")
}

/// The address `path` of a note that goes from the folder `old` to `new`, so that it names the
/// same place; `None` when it does already. Whether something is there is not looked at.
fn carried(path: &str, old: &[String], new: &[String], file: &str) -> Option<String> {
    let mut place = old.to_vec();
    // How far it leads out of the notebook.
    let mut out = 0;
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if place.pop().is_none() {
                    out += 1;
                }
            }
            name => place.push(name.to_owned()),
        }
    }
    let end = if path.ends_with('/') && !place.is_empty() {
        "/"
    } else {
        ""
    };
    if out > 0 {
        let mut parts = vec!["..".to_owned(); new.len() + out];
        parts.extend(place.iter().map(|name| note_marks::encoded(name)));
        return (old.len() != new.len()).then(|| parts.join("/") + end);
    }
    let same = |a: &[String], b: &[String]| {
        a.iter()
            .map(|name| name_key(name))
            .eq(b.iter().map(|name| name_key(name)))
    };
    // A link of the note to itself.
    if let Some((last, folders)) = place.split_last()
        && name_key(last) == name_key(file)
        && same(folders, old)
    {
        let last = last.clone();
        place = [new, &[last]].concat();
    }
    if note_marks::leads(new, path).is_some_and(|leads| same(&leads, &place)) {
        return None;
    }
    if place.is_empty() || same(&place, new) {
        let up = vec![".."; new.len() - place.len()];
        return Some(if up.is_empty() {
            "./".to_owned()
        } else {
            up.join("/") + "/"
        });
    }
    Some(relative(new, &place) + end)
}

fn whole(path: String) -> NewAddress {
    let meant = percent_encoding::percent_decode_str(&path).decode_utf8_lossy();
    NewAddress {
        path: meant.into_owned(),
        written: path,
        whole: true,
    }
}

/// Where the note is and where it goes.
struct Way {
    id: Uuid,
    /// The compared name, and the name of the file.
    key: String,
    file: String,
    from: Uuid,
    to: Uuid,
    /// The folders from the notebook down.
    old: Vec<String>,
    new: Vec<String>,
}

impl Way {
    /// The note among the notes `now` of its name, after the move.
    fn then(&self, now: &[Target]) -> Vec<Target> {
        let names: Vec<String> = self.new.iter().rev().cloned().collect();
        let all = now.iter().map(|target| {
            if target.id == self.id {
                target.moved(self.to, names.clone(), &self.key)
            } else {
                target.clone()
            }
        });
        all.collect()
    }

    /// Whether an address in a note of `folder` names the note where it is now.
    fn named(&self, folder: &[String], path: &str) -> bool {
        note_marks::leads(folder, path).is_some_and(|place| {
            let now = self.old.iter().chain([&self.file]);
            let now = now.map(|name| name_key(name));
            place.iter().map(|name| name_key(name)).eq(now)
        })
    }

    /// What an address in the moved note becomes.
    fn carried(&self, address: &Address) -> Option<String> {
        carried(&address.path, &self.old, &self.new, &self.file)
    }

    fn new_address(&self, folder: &[String]) -> NewAddress {
        let mut to = self.new.clone();
        to.push(self.file.clone());
        whole(relative(folder, &to))
    }
}

/// The notes that the links of the moved note name, by name.
struct Own {
    now: HashMap<String, Vec<Target>>,
    then: HashMap<String, Vec<Target>>,
}

impl Own {
    async fn load(
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        place: &Place,
        way: &Way,
        marks: &Marks,
    ) -> Result<Self, Problem> {
        let named = marks.links.iter().filter(|link| !link.name.is_empty());
        let keys: HashSet<String> = named.map(|link| note_marks::key(&link.name)).collect();
        let keys: Vec<String> = keys.into_iter().collect();
        let pictures = marks.links.iter().any(|link| link.embed);
        let now = targets_of(ctx, tx, principal, place, &keys, pictures).await?;
        let mut then = now.clone();
        if let Some(notes) = then.get_mut(&way.key) {
            *notes = way.then(notes);
        }
        Ok(Self { now, then })
    }

    /// Whether the text changes, and whether a link in it cannot be kept working.
    fn changes(&self, marks: &Marks, way: &Way) -> (bool, bool) {
        let fixes = marks.links.iter().map(|link| self.fix(link, way));
        let fixes: Vec<Fix> = fixes.collect();
        let new = fixes.iter().any(|fix| matches!(fix, Fix::New(_)));
        let carried = marks.addresses.iter().any(|to| way.carried(to).is_some());
        (new || carried, fixes.contains(&Fix::Lost))
    }

    fn fix(&self, link: &Link, way: &Way) -> Fix {
        let key = note_marks::key(&link.name);
        let of = |all: &HashMap<String, Vec<Target>>| all.get(&key).cloned().unwrap_or_default();
        let (now, then) = (of(&self.now), of(&self.then));
        let notes = Notes {
            now: &now,
            then: &then,
        };
        notes.fix(&link.name, way.from, way.to)
    }
}

/// The other notes with a link to change.
struct Others {
    /// The notes of the moved one's name, before and after.
    now: Vec<Target>,
    then: Vec<Target>,
    /// The notes to change, with their folder.
    found: HashMap<Uuid, Uuid>,
    /// The folders of each note from the notebook down.
    folders: HashMap<Uuid, Vec<String>>,
}

impl Others {
    /// Notes with a link that cannot be kept working go into `kept`.
    async fn find(
        tx: &mut HouseholdTx,
        place: &Place,
        way: &Way,
        now: Vec<Target>,
        kept: &mut HashSet<Uuid>,
    ) -> Result<Self, Problem> {
        let then = way.then(&now);
        let notes = Notes {
            now: &now,
            then: &then,
        };
        let mut found = HashMap::new();
        for source in sources(tx, place, &way.key).await? {
            let Some(folder) = source.folder.filter(|_| source.id != way.id) else {
                continue;
            };
            match notes.fix(&source.text, folder, folder) {
                Fix::Same => continue,
                Fix::New(_) => {}
                Fix::Lost => {
                    kept.insert(source.id);
                }
            }
            found.insert(source.id, folder);
        }
        let addressed = addresses(tx, place, &way.key).await?;
        let mut ids: Vec<Uuid> = found.keys().copied().collect();
        ids.extend(addressed.iter().map(|source| source.id));
        let folders = folders(tx, place.root, &ids).await?;
        for source in addressed.into_iter().filter(|source| source.id != way.id) {
            let named = folders.get(&source.id);
            if named.is_some_and(|folder| way.named(folder, &source.text))
                && let Some(folder) = source.folder
            {
                found.insert(source.id, folder);
            }
        }
        Ok(Self {
            now,
            then,
            found,
            folders,
        })
    }

    fn fix(&self, note: Uuid, link: &Link, way: &Way) -> Fix {
        let folder = self.found.get(&note);
        let Some(folder) = folder.filter(|_| note_marks::key(&link.name) == way.key) else {
            return Fix::Same;
        };
        let notes = Notes {
            now: &self.now,
            then: &self.then,
        };
        notes.fix(&link.name, *folder, *folder)
    }
}

/// Finds the links that would lead elsewhere after the move, and what they become.
async fn plan(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    parent: Uuid,
    request: &MoveNote,
) -> Result<Plan, Problem> {
    let mut plan = Plan::default();
    let mut tx = ctx.begin(scope).await?;
    let (chain, folder) = movable(ctx, &mut tx, principal, id, parent).await?;
    let place = place(&mut tx, &chain).await?;
    let root = ObjectRef::new(Kind::Folder.type_name(), place.root);
    let seen = viewable(ctx, &mut tx, principal, vec![root]).await?;
    // As for a rename: only who may view the whole notebook knows what a link means there.
    if !place.book || seen.is_empty() {
        return Ok(plan);
    }
    let new = below(&folder, place.root).ok_or_else(other_notebook)?;
    if !request.change_links {
        return Ok(plan);
    }
    plan.links_checked = true;
    plan.book = Some(place.root);
    let from = chain.node().parent.ok_or_else(missing)?;
    let key = note_marks::key(&chain.node().name);
    let now = targets(ctx, &mut tx, principal, &place, &key).await?;
    let Some(note) = now.iter().find(|target| target.id == id) else {
        return Ok(plan);
    };
    let way = Way {
        id,
        key,
        file: chain.node().name.clone(),
        from,
        to: parent,
        old: note.names.iter().rev().cloned().collect(),
        new: new.into_iter().rev().collect(),
    };
    if way.from == way.to {
        return Ok(plan);
    }
    let others = Others::find(&mut tx, &place, &way, now, &mut plan.kept).await?;
    let found = &others.found;
    let ids = editable(ctx, &mut tx, principal, found.keys().chain([&id])).await?;
    plan.kept
        .extend(found.keys().filter(|note| !ids.contains(note)));
    if ids.iter().filter(|note| **note != id).count() > LIMIT {
        if !request.dry_run {
            return Err(too_many(
                shared::seen(ctx, &mut tx, principal, found.keys()).await?,
            ));
        }
        plan.kept.extend(found.keys());
        plan.too_many = true;
        return Ok(plan);
    }
    let mut texts = stored(&mut tx, &ids).await?;
    tx.commit().await?;

    let mut own = None;
    if let Some(at) = texts.iter().position(|note| note.id == id) {
        let text = note_index::content(ctx, scope, &texts[at]).await?;
        let unread = text.as_ref().is_none_or(String::is_empty) && texts[at].size > 0;
        let marks = note_marks::read(text.as_deref().unwrap_or_default());
        let mut tx = ctx.begin(scope).await?;
        let links = Own::load(ctx, &mut tx, principal, &place, &way, &marks).await?;
        tx.commit().await?;
        let (changes, lost) = links.changes(&marks, &way);
        if unread || lost {
            plan.kept.insert(id);
        }
        if !changes {
            texts.remove(at);
        }
        own = Some(links);
    }
    let change = |note: Uuid, text: &str, most: usize| {
        let link = |link: &Link| {
            let fix = if note == id {
                own.as_ref()?.fix(link, &way)
            } else {
                others.fix(note, link, &way)
            };
            match fix {
                Fix::New(name) => Some(name),
                Fix::Same | Fix::Lost => None,
            }
        };
        let address = |address: &Address| {
            if note == id {
                return way.carried(address).map(whole);
            }
            let folder = others.folders.get(&note)?;
            way.named(folder, &address.path)
                .then(|| way.new_address(folder))
        };
        shared::replace(text, most, link, address)
    };
    let (changes, stay) = shared::rewrite(ctx, scope, texts, change).await?;
    plan.changes = changes;
    plan.kept.extend(stay);
    Ok(plan)
}

/// Those of `notes` that are live notes of the notebook.
async fn of_book(tx: &mut HouseholdTx, book: Uuid, notes: &[Uuid]) -> Result<Vec<Uuid>, Problem> {
    let chains = Chain::load_many(tx, notes).await?;
    let inside = |chain: &Chain| {
        chain.is_live()
            && note_marks::is_note(&chain.node().name)
            && chain.nodes()[1..].iter().any(|folder| folder.id == book)
    };
    let mut notes = notes.to_vec();
    notes.retain(|id| chains.get(id).is_some_and(inside));
    Ok(notes)
}

/// Puts the texts from before a move into `plan`, for the notes nobody saved since.
///
/// The list comes from the caller and proves nothing. So a text comes back only in a note of this
/// notebook, and only when it differs from the present one in nothing but the targets of links.
/// Any other note stays as `plan` has it: with its text, and its links corrected.
async fn undo(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    saved: &[SavedNote],
    plan: &mut Plan,
) -> Result<(), Problem> {
    let mut versions = HashMap::new();
    for note in saved {
        versions.insert(crate::nodes::node_id(&note.id)?, note.version);
    }
    let mut tx = ctx.begin(scope).await?;
    let Some(book) = plan.book else {
        return Ok(());
    };
    let ids = editable(ctx, &mut tx, principal, versions.keys()).await?;
    let ids = of_book(&mut tx, book, &ids).await?;
    let now = stored(&mut tx, &ids).await?;
    tx.commit().await?;
    let mut bytes = 0;
    for note in now {
        let version = note.content_version;
        if versions.get(&note.id) != Some(&version) || bytes > UNDO_BYTES {
            continue;
        }
        let before = crate::versions::text_before(ctx, scope, principal, note.id, version);
        let Some(text) = before.await? else { continue };
        bytes += text.len();
        let present = note_index::content(ctx, scope, &note).await?;
        if !present.is_some_and(|present| note_marks::same_words(&text, &present)) {
            continue;
        }
        plan.kept.remove(&note.id);
        plan.changes.retain(|change| change.id != note.id);
        plan.changes.push(Change {
            id: note.id,
            version,
            text: text.into(),
        });
    }
    // The order in which every rename and move takes them.
    plan.changes.sort_unstable_by_key(|change| change.id);
    Ok(())
}

/// Those of `notes` the caller may view, by name.
async fn named(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    notes: &HashSet<Uuid>,
) -> Result<Vec<LinkedNote>, Problem> {
    let ids: Vec<Uuid> = notes.iter().copied().collect();
    let object = |id: Uuid| ObjectRef::new(Kind::File.type_name(), id);
    let objects = ids.iter().map(|id| object(*id)).collect();
    let seen = viewable(ctx, tx, principal, objects).await?;
    let mut found: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    found.retain(|(id, _)| seen.contains(&object(*id)));
    found.sort_by_cached_key(|(id, name)| (name_key(name), *id));
    let notes = found.into_iter().map(|(id, name)| LinkedNote {
        id: global_id(Kind::File, id),
        name,
    });
    Ok(notes.collect())
}

async fn move_note(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    request: &MoveNote,
    keep: &Keep<'_>,
) -> Result<MovedNote, Problem> {
    let parent = crate::nodes::node_id(&request.parent)?;
    if request.undo.len() > LIMIT + 1 {
        let why = format!("must name at most {} notes", LIMIT + 1);
        return Err(Problem::validation([FieldError::new("/undo", why)]));
    }
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    movable(ctx, &mut tx, principal, id, parent).await?;
    tx.commit().await?;
    if request.change_links {
        shared::refresh(ctx, &scope).await?;
    }
    let mut plan = plan(ctx, &scope, principal, id, parent, request).await?;
    if plan.links_checked && !plan.too_many {
        undo(ctx, &scope, principal, &request.undo, &mut plan).await?;
    }
    let mut answer = MovedNote {
        id: global_id(Kind::File, id),
        parent: global_id(Kind::Folder, parent),
        changed: plan.changes.len(),
        not_changed: 0,
        kept: Vec::new(),
        changes: Vec::new(),
        links_checked: plan.links_checked,
        too_many_links: plan.too_many,
    };
    let texts = if request.dry_run {
        Vec::new()
    } else {
        shared::keep_texts(ctx, &scope, plan.changes).await?
    };
    let mut tx = ctx.begin(&scope).await?;
    if !request.dry_run {
        let to = PatchNode {
            name: None,
            parent: Some(answer.parent.clone()),
            on_conflict: OnConflict::Fail,
        };
        let (saved, stay) = shared::write(ctx, &mut tx, principal, id, to, &texts).await?;
        answer.changed -= stay.len();
        plan.kept.extend(stay);
        let versions = stored(&mut tx, &saved).await?.into_iter();
        let saved = versions.map(|note| SavedNote {
            id: global_id(Kind::File, note.id),
            version: note.content_version,
        });
        answer.changes = saved.collect();
    }
    answer.kept = named(ctx, &mut tx, principal, &plan.kept).await?;
    answer.not_changed = answer.kept.len();
    answer.kept.truncate(LIMIT);
    keep.store(&mut tx, &answer).await?;
    tx.commit().await?;
    Ok(answer)
}

async fn route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let request: MoveNote = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    if let Some(Extension(stored)) = replay {
        let scope = TxScope::from_principal(&principal)?;
        shared::still_visible(&ctx, &scope, &principal, id).await?;
        return crate::nodes::original(stored);
    }
    let keep = Keep::Rest(completion.map(|Extension(completion)| completion));
    Ok(Json(move_note(&ctx, &principal, id, &request, &keep).await?).into_response())
}

pub(crate) fn spec() -> RouteSpec {
    let mut components = Components::new();
    for (name, schema) in [
        ("MoveNote", MoveNote::schema()),
        ("MovedNote", MovedNote::schema()),
        ("SavedNote", SavedNote::schema()),
        ("LinkedNote", LinkedNote::schema()),
    ] {
        components.schemas.insert(name.into(), schema);
    }
    let operation = OperationBuilder::new()
        .operation_id(Some("moveNote"))
        .tag("files")
        .description(Some(
            "Moves a note to another folder of its notebook. When the caller may view the whole \
             notebook, links are changed where needed, in every note there the caller may edit \
             and in the note itself, so that each leads to the same note or file as before. Each \
             changed note keeps its earlier version. Notes with a link that may lead elsewhere \
             are named in `kept`. Otherwise, or with `change_links` false, only the note is \
             moved and `links_checked` is false. A folder outside the notebook is refused with \
             `files:other-notebook`, more than 200 other notes with `files:too-many-links`; \
             nothing is moved then. `dry_run` only says what would change. To undo a move, move \
             the note back and give the `changes` of the first answer as `undo`.",
        ))
        .request_body(Some(
            RequestBody::builder()
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(Ref::from_schema_name("MoveNote"))),
                )
                .build(),
        ))
        .response("200", answer("What was moved and changed", "MovedNote"))
        .response(
            "403",
            problem_response("The caller may only view the note or the folder"),
        )
        .response("404", problem_response("No such note or folder"))
        .response(
            "409",
            problem_response(
                "The name is taken there, the folder is not in the notebook \
                 (`files:other-notebook`), or too many notes would change \
                 (`files:too-many-links`)",
            ),
        )
        .build();
    RouteSpec::new(1, Method::POST, PATH, post(route), operation)
        .with_components(components)
        .with_meta(
            // It stores new content, like the content routes.
            RouteMeta::rest(&Method::POST)
                .with_extra_scope("core:write")
                .with_idempotency(IdempotencyMode::ReplayAuthorized),
        )
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut output = json!(MovedNote::schema());
    output["properties"]["kept"]["items"] = json!(LinkedNote::schema());
    output["properties"]["changes"]["items"] = json!(SavedNote::schema());
    ToolSpec::builder(
        "move_note",
        "Move note",
        "Moves a note to another folder of its notebook and changes links, also in other notes that you may edit, so that each leads to the same note or file as before. dry_run only says what would change. kept names the notes with a link that may lead elsewhere: tell the person. When too_many_links is true, the move is refused: ask the person whether to move only the note, with change_links false. When links_checked is false, no links were changed: tell the person. To undo, move it back with undo set to the changes of the first answer.",
    ).title_in("de", "Notiz verschieben")
    .input_schema(json!({"type":"object","required":["id","parent"],"additionalProperties":false,
        "properties":{"id":{"type":"string","description":"The note's global file ID"},
        "parent":{"type":"string","description":"The global ID of the folder, in the same notebook"},
        "dry_run":{"type":"boolean"},
        "change_links":{"type":"boolean","default":true,"description":"false moves only the note"},
        "undo":{"type":"array","maxItems":LIMIT + 1,"description":"changes of the move to undo",
            "items":{"type":"object","required":["id","version"],"additionalProperties":false,
                "properties":{"id":{"type":"string"},"version":{"type":"integer"}}}}}}))
    .output_schema(output)
    .extra_scopes(["core:write"])
    .transactional_replay()
    .annotations(ToolAnnotations::new(false, true, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("POST", PATH)
    .build()
}

/// What the person is asked to agree to, then the note's name when the caller may view it.
pub(crate) async fn target(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> String {
    let back = args["undo"]
        .as_array()
        .is_some_and(|notes| !notes.is_empty());
    let what = if args["change_links"] == false {
        "Only this note, links may stop working"
    } else if back {
        "Take a move back: this note, and links in it and in other notes"
    } else {
        "This note, and links in it and in other notes"
    };
    match called(ctx, principal, &args["id"]).await {
        Ok((name, true)) => format!("{what} (added or changed by someone else): {name}"),
        Ok((name, false)) => format!("{what}: {name}"),
        Err(_) => what.to_owned(),
    }
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let id = crate::nodes::node_id(args["id"].as_str().unwrap_or_default())?;
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        shared::still_visible(ctx, call.scope(), call.principal(), id).await?;
        return Ok(value.clone());
    }
    if let Some(fields) = args.as_object_mut() {
        fields.remove("id");
    }
    let request: MoveNote = serde_json::from_value(args)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    let keep = Keep::Tool(call.replay());
    Ok(json!(
        move_note(ctx, call.principal(), id, &request, &keep).await?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_names_the_same_place_from_another_folder() {
        let parts = |path: &str| -> Vec<String> {
            let parts = path.split('/').filter(|part| !part.is_empty());
            parts.map(str::to_owned).collect()
        };
        let to =
            |path: &str, old: &str, new: &str| carried(path, &parts(old), &parts(new), "Bread.md");
        let some = |path: &str| Some(path.to_owned());
        assert_eq!(
            to("Map.png", "Recipes", "Baking"),
            some("../Recipes/Map.png")
        );
        assert_eq!(to("My map.png", "", "Baking"), some("../My%20map.png"));
        assert_eq!(
            to("../Baking/Oven.md", "Recipes", "Baking"),
            None,
            "still the same place"
        );
        assert_eq!(
            to("../List.md", "Recipes", "Baking"),
            None,
            "the same from both"
        );
        assert_eq!(to("bread.md", "Recipes", "Baking"), None, "the note itself");
        assert_eq!(to("a/Map.png", "Recipes", "Recipes/a"), some("Map.png"));
        assert_eq!(
            to("../../x.png", "Recipes", "Baking"),
            None,
            "out of the notebook"
        );
        assert_eq!(to("../../x.png", "Recipes", "A/B"), some("../../../x.png"));
        assert_eq!(
            to("Pictures/", "Recipes", "Baking"),
            some("../Recipes/Pictures/")
        );
        assert_eq!(to("..", "Recipes", "A/B"), some("../../"));
        assert_eq!(to("../A/B", "Recipes", "A/B"), some("./"));
    }
}
