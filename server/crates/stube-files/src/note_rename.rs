//! Renaming a note together with the links that lead to it (notes-app D6), in one
//! transaction: either the note and its links have the new name, or nothing changed.

use std::collections::HashMap;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json};
use bytes::Bytes;
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::blobs::{BATCH_BYTES, BATCH_COUNT};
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
    BlobMeta, CoreProblem, FieldError, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal,
    Problem, PutReceipt, RouteMeta, RouteSpec, StoredResponse, TxScope,
};
use uuid::Uuid;

use crate::events::Verb;
use crate::names::{Name, name_key};
use crate::nodes::PatchNode;
use crate::note_index::{self, Stored};
use crate::note_links::{Target, addresses, place, resolve, sources, targets, viewable};
use crate::note_marks::{self, Address, Link};
use crate::notebooks::{answer, member};
use crate::resolvers::by_others;
use crate::scan::problem_response;
use crate::tree::{Chain, Kind, OnConflict, global_id};

const PATH: &str = "/files/{id}/note-rename";

/// The most notes whose links one rename changes. With more it is refused: whoever saves one of
/// these notes meanwhile waits for the rename. On a slow disk that is about 5 seconds for 200
/// notes and 10 for 500, as long as an app waits for an answer.
pub(crate) const LIMIT: usize = 200;
/// The most bytes of text one rename reads and writes.
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The notes read first, so that a link saved a moment ago is known.
const FRESH: note_index::Budget = note_index::Budget {
    notes: 50,
    time: Duration::from_secs(2),
    // After an update the job reads every note again, and nobody waits for that.
    rules: 0,
};
/// How often they are looked up: again when one was saved while it was read.
const FRESH_RUNS: usize = 3;

/// The body of `POST /files/{id}/note-rename`.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameNote {
    /// The new name. The ending of the file stays, unless the name has one.
    pub name: String,
    /// Only answer how many notes would change.
    #[serde(default)]
    pub dry_run: bool,
    /// Whether the links to the note get the new name too. With `false` only the note is
    /// renamed, however many notes link to it.
    #[serde(default = "yes")]
    #[schema(default = true)]
    pub change_links: bool,
}

const fn yes() -> bool {
    true
}

/// What a rename did, or would do.
#[derive(Debug, Serialize, ToSchema)]
pub struct RenamedNote {
    /// The note's global ID.
    pub id: String,
    /// The new name of its file.
    pub name: String,
    /// How many notes have the new name in their links.
    pub changed: usize,
    /// How many notes keep a link to the old name: the caller may not change them, somebody
    /// saved them meanwhile, or there were too many for one request.
    pub not_changed: usize,
    /// Whether links to the note were looked for. `false` when the caller did not want them
    /// changed or may not view the whole notebook, or the note is in none; the last two are
    /// not told apart.
    pub links_checked: bool,
    /// Whether more notes link here than one rename can change. Only `dry_run` says so, with
    /// their number in `not_changed`: the rename itself is refused unless `change_links` is
    /// `false`.
    pub too_many_links: bool,
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// How many of `notes` the caller may view. No answer counts another one.
pub(crate) async fn seen(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    notes: impl Iterator<Item = &Uuid>,
) -> Result<usize, Problem> {
    let object = |id: &Uuid| ObjectRef::new(Kind::File.type_name(), *id);
    let notes = notes.map(object).collect();
    Ok(viewable(ctx, tx, principal, notes).await?.len())
}

/// `409 files:too-many-links`: nothing was changed. `notes` are those the caller may view.
pub(crate) fn too_many(notes: usize) -> Problem {
    Problem::module(
        "files",
        "too-many-links",
        StatusCode::CONFLICT,
        "Too many notes link to this note",
    )
    .with_detail(format!(
        "{notes} notes have links to change, and at most {LIMIT} can change at once. Nothing was \
         changed. You can change only this note. Links in the others may then stop working."
    ))
    .with_extension("notes", notes)
    .with_extension("limit", LIMIT)
}

/// The new text of a note that links to the renamed one.
pub(crate) struct Change {
    pub(crate) id: Uuid,
    pub(crate) version: i64,
    pub(crate) text: Bytes,
}

/// What a rename has to do.
struct Plan {
    /// The new name of the file.
    name: String,
    changes: Vec<Change>,
    not_changed: usize,
    links_checked: bool,
    too_many: bool,
}

/// The new file name, with the ending of `old`.
fn new_name(old: &str, wanted: &str) -> Result<Name, Problem> {
    let wanted = wanted.trim();
    let invalid = |why: &str| Problem::validation([FieldError::new("/name", why)]);
    let words = note_marks::stem(wanted).trim();
    if words.is_empty() {
        return Err(invalid("must have a name"));
    }
    if words.contains(['[', ']', '|', '#']) {
        return Err(invalid(
            "must not contain `[`, `]`, `|` or `#`, which end a link to it",
        ));
    }
    if words == wanted {
        Name::parse(
            &format!("{wanted}{}", &old[note_marks::stem(old).len()..]),
            "/name",
        )
    } else {
        Name::parse(wanted, "/name")
    }
}

/// How a link in a note of `folder` names the renamed note: as before with the new name, and
/// with more of its path when that leads to another note.
fn rewritten(link: &Link, new: &str, note: &Target, targets: &[Target], folder: Uuid) -> String {
    let last = link.name.rsplit('/').next().unwrap_or(&link.name);
    let ending = &last[note_marks::stem(last).len()..];
    let before = &link.name[..link.name.len() - last.len()];
    let leads = |name: &String| resolve(targets, name, Some(folder)) == Some(note.id);
    let mut name = format!("{before}{new}{ending}");
    let mut path = format!("{new}{ending}");
    let mut above = note.names.iter();
    while !leads(&name) {
        let Some(folder) = above.next() else { break };
        path = format!("{folder}/{path}");
        name.clone_from(&path);
    }
    name
}

/// `text` with `rename` put in the place of the names it answers for, and `lead` in the place of
/// the paths of ordinary links; `None` when that would change anything else in how the note
/// reads, or make it longer than `most` bytes.
pub(crate) fn replace(
    text: &str,
    most: usize,
    rename: impl Fn(&Link) -> Option<String>,
    lead: impl Fn(&Address) -> Option<NewAddress>,
) -> Option<String> {
    let mut wanted = note_marks::read(text);
    let mut edits = Vec::new();
    for link in &mut wanted.links {
        if let Some(name) = rename(link) {
            edits.push((link.at.clone(), name.clone()));
            link.name = name;
        }
    }
    for address in &mut wanted.addresses {
        if let Some(new) = lead(address) {
            let folders = text[address.at.clone()].rfind('/').filter(|_| !new.whole);
            let last = folders.map_or(0, |at| at + 1);
            edits.push((address.at.start + last..address.at.end, new.written));
            address.path = new.path;
        }
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_unstable_by_key(|(at, _)| at.start);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, new) in edits {
        out.push_str(&text[done..at.start]);
        out.push_str(&new);
        done = at.end;
        if out.len() + text.len() - done > most {
            return None;
        }
    }
    out.push_str(&text[done..]);
    let mut read = note_marks::read(&out);
    let same =
        read.links.len() == wanted.links.len() && read.addresses.len() == wanted.addresses.len();
    for (new, old) in read.links.iter_mut().zip(&wanted.links) {
        new.at = old.at.clone();
    }
    for (new, old) in read.addresses.iter_mut().zip(&wanted.addresses) {
        new.at = old.at.clone();
    }
    (same && read == wanted).then_some(out)
}

/// What an ordinary link names instead.
pub(crate) struct NewAddress {
    pub(crate) path: String,
    /// What is written in the place of the last part of the path, or of all of it.
    pub(crate) written: String,
    pub(crate) whole: bool,
}

/// The address of the note after its file got the name `new`.
fn readdressed(address: &Address, new: &str) -> NewAddress {
    let folders = address.path.rfind('/').map_or(0, |at| at + 1);
    NewAddress {
        path: format!("{}{new}", &address.path[..folders]),
        written: note_marks::encoded(new),
        whole: false,
    }
}

/// Whether the path in a note of `folder` names the file `place`; both from the notebook down.
fn names(folder: &[String], path: &str, place: &[String]) -> bool {
    let same = |a: &Vec<String>| {
        a.iter()
            .map(|part| name_key(part))
            .eq(place.iter().cloned())
    };
    note_marks::leads(folder, path).as_ref().is_some_and(same)
}

/// The folders each of `notes` is in, from the notebook `root` down.
pub(crate) async fn folders(
    tx: &mut HouseholdTx,
    root: Uuid,
    notes: &[Uuid],
) -> Result<HashMap<Uuid, Vec<String>>, Problem> {
    let mut found = HashMap::new();
    for notes in notes.chunks(MAX_BATCH) {
        for (id, chain) in Chain::load_many(tx, notes).await? {
            let above = chain.nodes()[1..].iter();
            let mut names: Vec<String> = above
                .take_while(|folder| folder.id != root)
                .map(|folder| folder.name.clone())
                .collect();
            names.reverse();
            found.insert(id, names);
        }
    }
    Ok(found)
}

/// Whether the caller may rename the note, and to what.
async fn renamable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    wanted: &str,
) -> Result<(Chain, Name), Problem> {
    member(principal)?;
    let chain = Chain::load(tx, id)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(missing)?;
    let note = chain.node().object();
    let authz = ctx.authz()?;
    let access = authz.access(tx, principal, "delete", &note).await?;
    access.require()?;
    // As for every rename: the folder gets a new name in it.
    let folder = chain.nodes().get(1).ok_or_else(missing)?.object();
    let access = authz.access(tx, principal, "edit", &folder).await?;
    access.require()?;
    if chain.node().kind != Kind::File || !note_marks::is_note(&chain.node().name) {
        return Err(missing());
    }
    if crate::mounts::external_entry(tx, id).await? {
        return Err(crate::mounts::read_only());
    }
    let name = new_name(&chain.node().name, wanted)?;
    Ok((chain, name))
}

/// Those of `notes` the caller may edit, in one order for everybody, so that two renames never
/// wait for each other.
pub(crate) async fn editable(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    notes: impl Iterator<Item = &Uuid>,
) -> Result<Vec<Uuid>, Problem> {
    let objects = notes
        .map(|id| ObjectRef::new(Kind::File.type_name(), *id))
        .collect();
    let may = crate::note_links::allowed(ctx, tx, principal, "edit", objects).await?;
    let mut ids: Vec<Uuid> = may.into_iter().map(|object| object.id).collect();
    ids.sort_unstable();
    Ok(ids)
}

/// The content each of `ids` has now, in their order.
pub(crate) async fn stored(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<Vec<Stored>, Problem> {
    sqlx::query_as(
        "SELECT id, content_version, blob_hash, size FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1) \
           AND blob_hash IS NOT NULL ORDER BY id",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// Reads `notes` and answers what `change` makes of their texts, up to [`MAX_BYTES`], and the
/// notes that stay. `change` gets the most bytes its text may have.
pub(crate) async fn rewrite(
    ctx: &ModuleCtx,
    scope: &TxScope,
    notes: Vec<Stored>,
    change: impl Fn(Uuid, &str, usize) -> Option<String>,
) -> Result<(Vec<Change>, Vec<Uuid>), Problem> {
    let (mut changes, mut stay) = (Vec::new(), Vec::new());
    let mut bytes = 0;
    for stored in notes {
        let text = if bytes > MAX_BYTES {
            None
        } else {
            note_index::content(ctx, scope, &stored).await?
        };
        let read = text.as_ref().map_or(0, String::len);
        bytes += read;
        let text = text.filter(|_| bytes <= MAX_BYTES);
        // A long name can make a note with many links much longer.
        match text.and_then(|text| change(stored.id, &text, MAX_BYTES - bytes + read)) {
            Some(text) => {
                bytes += text.len().saturating_sub(read);
                changes.push(Change {
                    id: stored.id,
                    version: stored.content_version,
                    text: text.into(),
                });
            }
            None => stay.push(stored.id),
        }
    }
    Ok((changes, stay))
}

/// Finds the links that mean the note now, and what they become.
async fn plan(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    request: &RenameNote,
) -> Result<Plan, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let (chain, name) = renamable(ctx, &mut tx, principal, id, &request.name).await?;
    let mut plan = Plan {
        name: name.as_str().to_owned(),
        changes: Vec::new(),
        not_changed: 0,
        links_checked: false,
        too_many: false,
    };
    if !request.change_links {
        return Ok(plan);
    }
    let old_key = note_marks::key(&chain.node().name);
    let new = note_marks::stem(name.as_str());
    let new_key = note_marks::key(name.as_str());
    let place = place(&mut tx, &chain).await?;
    // A link may mean a nearer note that this person cannot see, unless they see them all.
    let root = ObjectRef::new(Kind::Folder.type_name(), place.root);
    if !place.book
        || viewable(ctx, &mut tx, principal, vec![root])
            .await?
            .is_empty()
    {
        return Ok(plan);
    }
    plan.links_checked = true;
    let old_file = name_key(&chain.node().name);
    if old_key == new_key && old_file == name_key(name.as_str()) {
        return Ok(plan);
    }
    let now = targets(ctx, &mut tx, principal, &place, &old_key).await?;
    let mut then = targets(ctx, &mut tx, principal, &place, &new_key).await?;
    let Some(target) = now.iter().find(|target| target.id == id) else {
        return Ok(plan);
    };
    let target = target.renamed(&new_key);
    then.push(target.clone());
    let mut from: HashMap<Uuid, Option<Uuid>> = HashMap::new();
    // Another ending, as `.markdown`, changes only what ordinary links name.
    if old_key != new_key {
        let linked = sources(&mut tx, &place, &old_key).await?.into_iter();
        from.extend(
            linked
                .filter(|source| resolve(&now, &source.text, source.folder) == Some(id))
                .map(|source| (source.id, source.folder)),
        );
    }
    let addressed = addresses(&mut tx, &place, &old_key).await?;
    let mut ids: Vec<Uuid> = from.keys().copied().collect();
    ids.extend(addressed.iter().map(|source| source.id));
    let folders = folders(&mut tx, place.root, &ids).await?;
    // The person may view the whole notebook, so no name in this path is hidden from them.
    let above = target.names.iter().rev();
    let mut file: Vec<String> = above.map(|name| name_key(name)).collect();
    file.push(old_file);
    let leads = |source: Uuid, path: &str| {
        let folder = folders.get(&source);
        folder.is_some_and(|folder| names(folder, path, &file))
    };
    from.extend(
        addressed
            .into_iter()
            .filter(|source| leads(source.id, &source.text))
            .map(|source| (source.id, source.folder)),
    );
    let ids = editable(ctx, &mut tx, principal, from.keys()).await?;
    let seen = seen(ctx, &mut tx, principal, from.keys()).await?;
    if ids.len() > LIMIT {
        if !request.dry_run {
            return Err(too_many(seen));
        }
        plan.not_changed = seen;
        plan.too_many = true;
        return Ok(plan);
    }
    let notes = stored(&mut tx, &ids).await?;
    tx.commit().await?;
    plan.not_changed = seen.saturating_sub(notes.len());
    let change = |note: Uuid, text: &str, most: usize| {
        let folder = from.get(&note).copied().flatten()?;
        let named = |link: &Link| {
            let means = old_key != new_key
                && note_marks::key(&link.name) == old_key
                && resolve(&now, &link.name, Some(folder)) == Some(id);
            means.then(|| rewritten(link, new, &target, &then, folder))
        };
        let addressed = |address: &Address| {
            leads(note, &address.path).then(|| readdressed(address, name.as_str()))
        };
        replace(text, most, named, addressed)
    };
    let (changes, stay) = rewrite(ctx, scope, notes, change).await?;
    plan.changes = changes;
    plan.not_changed += stay.len();
    Ok(plan)
}

/// Where the answer is kept for a repeated request.
pub(crate) enum Keep<'a> {
    Rest(Option<IdempotencyCompletion>),
    Tool(Option<&'a ToolReplay>),
}

impl Keep<'_> {
    pub(crate) async fn store(
        &self,
        tx: &mut HouseholdTx,
        body: &impl Serialize,
    ) -> Result<(), Problem> {
        match self {
            Self::Rest(Some(completion)) => {
                let response = StoredResponse {
                    status: 200,
                    headers: vec![("content-type".into(), "application/json".into())],
                    body: serde_json::to_vec(body)
                        .map_err(|e| Problem::internal(&e))?
                        .into(),
                };
                completion.complete(tx.conn(), &response).await?;
            }
            Self::Tool(Some(replay)) => {
                let body = serde_json::to_value(body).map_err(|e| Problem::internal(&e))?;
                replay.complete(tx, &body).await?;
            }
            _ => {}
        }
        Ok(())
    }
}

async fn rename(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    request: &RenameNote,
    keep: &Keep<'_>,
) -> Result<RenamedNote, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    renamable(ctx, &mut tx, principal, id, &request.name).await?;
    tx.commit().await?;
    if request.change_links {
        refresh(ctx, &scope).await?;
    }
    let plan = plan(ctx, &scope, principal, id, request).await?;
    let mut answer = RenamedNote {
        id: global_id(Kind::File, id),
        name: plan.name,
        changed: plan.changes.len(),
        not_changed: plan.not_changed,
        links_checked: plan.links_checked,
        too_many_links: plan.too_many,
    };
    if request.dry_run {
        let mut tx = ctx.begin(&scope).await?;
        keep.store(&mut tx, &answer).await?;
        tx.commit().await?;
        return Ok(answer);
    }
    let stored = keep_texts(ctx, &scope, plan.changes).await?;
    let mut tx = ctx.begin(&scope).await?;
    let to = PatchNode {
        name: Some(answer.name.clone()),
        parent: None,
        on_conflict: OnConflict::Fail,
    };
    let (_, stay) = write(ctx, &mut tx, principal, id, to, &stored).await?;
    answer.changed -= stay.len();
    answer.not_changed += stay.len();
    keep.store(&mut tx, &answer).await?;
    tx.commit().await?;
    Ok(answer)
}

/// The new text of a note, with the version it was made from.
pub(crate) type Text = (Uuid, i64, (BlobMeta, PutReceipt));

/// Stores the texts of `changes`, before anything is locked.
pub(crate) async fn keep_texts(
    ctx: &ModuleCtx,
    scope: &TxScope,
    changes: Vec<Change>,
) -> Result<Vec<Text>, Problem> {
    let mut stored = Vec::with_capacity(changes.len());
    for group in groups(changes) {
        let texts = group.iter().map(|change| change.text.clone()).collect();
        let blobs = ctx.blobs().map_err(|e| Problem::internal(&e))?;
        // One refused, as when the storage is full, ends the rename before it changed anything.
        // What was stored by then has no owner, and the clean-up of blobs removes it.
        let kept = blobs.put_all(scope, texts, None).await?;
        stored.extend(
            group
                .iter()
                .zip(kept)
                .map(|(change, blob)| (change.id, change.version, blob)),
        );
    }
    Ok(stored)
}

/// `changes` in their order, in parts that [`stube_sdk::Blobs::put_all`] takes at once.
pub(crate) fn groups(changes: Vec<Change>) -> Vec<Vec<Change>> {
    let mut groups: Vec<Vec<Change>> = Vec::new();
    let mut bytes = 0;
    for change in changes {
        let size = change.text.len() as u64;
        match groups.last_mut() {
            Some(group) if group.len() < BATCH_COUNT && bytes + size <= BATCH_BYTES => {
                group.push(change);
                bytes += size;
            }
            _ => {
                groups.push(vec![change]);
                bytes = size;
            }
        }
    }
    groups
}

/// Reads the notes again that were saved a moment ago, so that their links are known.
pub(crate) async fn refresh(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    for _ in 0..FRESH_RUNS {
        if !note_index::run(ctx, scope, FRESH).await? {
            break;
        }
    }
    Ok(())
}

/// Renames or moves the file and saves the notes. Answers the notes that were saved, and those
/// that have another version by now and stay as they are.
///
/// The locks are taken in the order of every other write, or two of them wait for each other:
/// the folders, the notes, their contents, the storage counters, and the list of changes last.
pub(crate) async fn write(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    to: PatchNode,
    notes: &[Text],
) -> Result<(Vec<Uuid>, Vec<Uuid>), Problem> {
    let parent = to
        .parent
        .as_deref()
        .map(crate::nodes::node_id)
        .transpose()?;
    let locked = crate::nodes::lock_move(tx, id, parent).await?;
    let ids: Vec<Uuid> = notes.iter().map(|(note, ..)| *note).collect();
    sqlx::query(
        "SELECT FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let texts = notes.iter().map(|(.., (meta, _))| meta.hash);
    crate::history::lock_for_save(ctx, tx, &ids, texts).await?;
    let (mut saved, mut stay) = (Vec::with_capacity(notes.len()), Vec::new());
    for (note, version, (meta, receipt)) in notes {
        let done = crate::uploads::replace_in(ctx, tx, principal, *note, *version, meta, receipt);
        match done.await {
            Ok(true) => saved.push(*note),
            Ok(false) => {}
            // Saved by somebody, locked by another program or taken away meanwhile.
            Err(problem) if problem.status().is_client_error() => stay.push(*note),
            Err(problem) => return Err(problem),
        }
    }
    crate::nodes::patch_in(ctx, tx, principal, id, None, to, Some(locked)).await?;
    for note in &saved {
        crate::uploads::published(ctx, tx, principal, *note, Verb::Updated).await?;
    }
    Ok((saved, stay))
}

/// A repeated answer names a note, so it needs the same access as the first.
pub(crate) async fn still_visible(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(())
}

async fn route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let request: RenameNote = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    if let Some(Extension(stored)) = replay {
        let scope = TxScope::from_principal(&principal)?;
        still_visible(&ctx, &scope, &principal, id).await?;
        return crate::nodes::original(stored);
    }
    let keep = Keep::Rest(completion.map(|Extension(completion)| completion));
    Ok(Json(rename(&ctx, &principal, id, &request, &keep).await?).into_response())
}

pub(crate) fn spec() -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("RenameNote".into(), RenameNote::schema());
    components
        .schemas
        .insert("RenamedNote".into(), RenamedNote::schema());
    let operation = OperationBuilder::new()
        .operation_id(Some("renameNote"))
        .tag("files")
        .description(Some(
            "Renames a note and, when the caller may view its whole notebook, puts the new name \
             into the `[[links]]` and `[links](to.md)` that lead to it, in every note there the caller may edit. Each \
             of those notes keeps its earlier version. Notes with a link that stay as they are \
             are counted. Otherwise, or with `change_links` false, only the note is renamed and \
             `links_checked` is false. When more than 200 notes would change, nothing is renamed \
             and the answer is `files:too-many-links` with their number in `notes`. `dry_run` \
             only counts, and says so in `too_many_links`.",
        ))
        .request_body(Some(
            RequestBody::builder()
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(Ref::from_schema_name("RenameNote"))),
                )
                .build(),
        ))
        .response("200", answer("What was renamed", "RenamedNote"))
        .response("403", problem_response("The caller may only view the note"))
        .response("404", problem_response("No such note"))
        .response(
            "409",
            problem_response(
                "The name is taken, or too many notes link to this one (`files:too-many-links`)",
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
    ToolSpec::builder(
        "rename_note",
        "Rename note",
        "Renames a note and the [[links]] and [links](to.md) to it in the notes of its notebook that you may edit. dry_run only counts those notes. When too_many_links is true, the rename is refused: ask the person whether to rename only the note, with change_links false. Links to the old name then stop working. When links_checked is false, no links were changed: tell the person.",
    ).title_in("de", "Notiz umbenennen")
    .input_schema(json!({"type":"object","required":["id","name"],"additionalProperties":false,
        "properties":{"id":{"type":"string","description":"The note's global file ID"},
        "name":{"type":"string","description":"The new name; .md is added"},
        "dry_run":{"type":"boolean"},
        "change_links":{"type":"boolean","default":true,"description":"false renames only the note"}}}))
    .output_schema(json!(RenamedNote::schema()))
    .extra_scopes(["core:write"])
    .transactional_replay()
    .annotations(ToolAnnotations::new(false, true, true, false))
    .output_trust(OutputTrust::UserControlled)
    .rest_counterpart("POST", PATH)
    .build()
}

/// What the person is asked to agree to: which of the two renames, then the note's name
/// when the caller may view it.
pub(crate) async fn target(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> String {
    let what = if args["change_links"] == false {
        "Only this note, links to it stop working"
    } else {
        "This note and the links to it in other notes"
    };
    match called(ctx, principal, &args["id"]).await {
        Ok((name, true)) => format!("{what} (added or changed by someone else): {name}"),
        Ok((name, false)) => format!("{what}: {name}"),
        Err(_) => what.to_owned(),
    }
}

/// The name of the note `id`, and whether somebody else added or last changed it.
pub(crate) async fn called(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &Value,
) -> Result<(String, bool), Problem> {
    let id = crate::nodes::node_id(id.as_str().unwrap_or_default())?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let note = crate::nodes::item_in(ctx, &mut tx, principal, id).await?;
    let others = by_others(&mut tx, &scope, &[id]).await?;
    tx.commit().await?;
    Ok((note.name, others.contains(&id)))
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let id = crate::nodes::node_id(args["id"].as_str().unwrap_or_default())?;
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_visible(ctx, call.scope(), call.principal(), id).await?;
        return Ok(value.clone());
    }
    if let Some(fields) = args.as_object_mut() {
        fields.remove("id");
    }
    let request: RenameNote = serde_json::from_value(args)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    let keep = Keep::Tool(call.replay());
    Ok(json!(
        rename(ctx, call.principal(), id, &request, &keep).await?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_stays_within_the_limit() {
        let text = "[[List]] [[List]] end";
        let new = |most| replace(text, most, |_| Some("Shoes".into()), |_| None);
        assert_eq!(new(23).as_deref(), Some("[[Shoes]] [[Shoes]] end"));
        assert_eq!(new(22), None);
    }

    #[test]
    fn the_texts_are_stored_in_parts_that_fit() {
        let parts = |sizes: &[usize]| -> Vec<Vec<usize>> {
            let changes = sizes.iter().map(|size| Change {
                id: Uuid::nil(),
                version: 1,
                text: vec![b'a'; *size].into(),
            });
            let size = |change: &Change| change.text.len();
            let groups = groups(changes.collect());
            groups
                .iter()
                .map(|group| group.iter().map(size).collect())
                .collect()
        };
        assert_eq!(parts(&[]), Vec::<Vec<usize>>::new());
        assert_eq!(parts(&[1; 51]), [vec![1; 50], vec![1]]);
        let most = usize::try_from(BATCH_BYTES).unwrap();
        assert_eq!(parts(&[most - 1, 1, 1]), [vec![most - 1, 1], vec![1]]);
    }

    #[test]
    fn only_the_name_changes() {
        let text = "---\nup: \"[[List]]\"\n---\r\n# [[list#Shoes|shoes]] `[[List]]`\r\n\
                    | a |\n| - |\n| [[ Trips/List.md \\| x]] |\n\n[[Lists]] ![[List]] &amp;";
        let list = |link: &Link| {
            (note_marks::key(&link.name) == "list").then(|| link.name.replace("ist", "ist 2"))
        };
        let new = replace(text, usize::MAX, list, |_| None);
        let wanted = "---\nup: \"[[List]]\"\n---\r\n# [[list 2#Shoes|shoes]] `[[List]]`\r\n\
                      | a |\n| - |\n| [[ Trips/List 2.md \\| x]] |\n\n[[Lists]] ![[List 2]] &amp;";
        assert_eq!(new.as_deref(), Some(wanted));
        assert_eq!(replace(text, usize::MAX, |_| None, |_| None), None);
    }

    #[test]
    fn a_name_that_would_read_as_something_else_is_not_written() {
        let read = |name: &str| {
            let name = |_: &Link| Some(name.to_owned());
            replace("**[[List]]**", usize::MAX, name, |_| None)
        };
        assert_eq!(read("A <b>").as_deref(), None);
        assert_eq!(read("A `b`").as_deref(), None);
        assert_eq!(read("a_b * c").as_deref(), Some("**[[a_b * c]]**"));
    }

    #[test]
    fn the_ending_stays() {
        let name = |old, new| new_name(old, new).map(|name| name.as_str().to_owned());
        assert_eq!(
            name("List.markdown", " Shoes ").ok().as_deref(),
            Some("Shoes.markdown")
        );
        assert_eq!(
            name("List.md", "Shoes.MD").ok().as_deref(),
            Some("Shoes.MD")
        );
        for wrong in ["", " .md", "a|b", "a#b", "[a]", "a/b"] {
            assert!(name("List.md", wrong).is_err(), "{wrong}");
        }
    }
}
