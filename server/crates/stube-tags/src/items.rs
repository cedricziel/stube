//! Puts tags on objects, takes them off and reads them (object-tags design D2 and D3).
//!
//! An object counts only while the caller can open it. Every other one is in `not_found`,
//! whether it exists or not.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use stube_sdk::authz::MAX_BATCH;
use stube_sdk::{BoxFuture, CoreProblem, FieldError, GlobalId, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use crate::service::{Replay, Row, Tag, Tags, failed};

/// The most objects one request names.
pub(crate) const MAX_OBJECTS: usize = 100;
/// The most tags one request names.
pub(crate) const MAX_CHANGES: usize = 50;
/// The most items that one person puts under one tag.
const MAX_ITEMS: i64 = 5_000;

/// Objects in pairs, as the function says.
pub type Pairs<'a> = BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>>;

/// The objects that the caller can open, each with the one that its tags are on. That is its
/// original, or itself when it is made from nothing. Nobody is told of an original.
type Subjects = BTreeMap<GlobalId, GlobalId>;

/// The objects that people can tag.
pub trait Objects: Send + Sync {
    /// Those of `ids` that `principal` can open now, with the read scope of their module, each
    /// with its summary as `SummaryDto` JSON. The others are absent.
    fn openable<'a>(
        &'a self,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<(GlobalId, Value)>, Problem>>;

    /// The type from which objects of `type_name` are made.
    fn original_type(&self, type_name: &str) -> Option<&'static str>;

    /// What those of `ids` are made from that are made from something, as `(object, original)`.
    /// Checks no access.
    fn originals<'a>(&'a self, principal: &'a Principal, ids: &'a [GlobalId]) -> Pairs<'a>;

    /// What is made from `originals`, as `(original, object)`. Checks no access.
    fn made_from<'a>(&'a self, principal: &'a Principal, originals: &'a [GlobalId]) -> Pairs<'a>;
}

/// The slot the server fills once the modules' resolvers exist.
#[derive(Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Arc<dyn Objects>>>);

impl std::fmt::Debug for ApiHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiHandle").finish_non_exhaustive()
    }
}

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, objects: Arc<dyn Objects>) {
        let _ = self.0.set(objects);
    }

    pub(crate) async fn openable(
        &self,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<BTreeMap<GlobalId, Value>, Problem> {
        let mut open = BTreeMap::new();
        for ids in ids.chunks(MAX_BATCH) {
            open.extend(self.objects()?.openable(principal, ids).await?);
        }
        Ok(open)
    }

    pub(crate) fn objects(&self) -> Result<&dyn Objects, Problem> {
        let objects = self.0.get().map(AsRef::as_ref);
        objects.ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    async fn subjects(&self, principal: &Principal, ids: &[GlobalId]) -> Result<Subjects, Problem> {
        let open = self.openable(principal, ids).await?.into_keys();
        let open: Vec<GlobalId> = open.collect();
        let originals = self.objects()?.originals(principal, &open).await?;
        let mut subjects: Subjects = open.into_iter().map(|id| (id.clone(), id)).collect();
        subjects.extend(originals);
        Ok(subjects)
    }
}

/// An object and the tags on it that the caller sees.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub(crate) struct TaggedObject {
    /// The global ID of the object.
    pub object: String,
    /// The caller's private tags and those of the household, by name.
    pub tags: Vec<Tag>,
}

/// The tags on some objects.
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub(crate) struct TagAssignments {
    /// The objects that the caller can open, in the order of the request.
    pub items: Vec<TaggedObject>,
    /// The others, whether they exist or not.
    pub not_found: Vec<String>,
}

/// Tags to put on objects and to take off them.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TagAssignmentChange {
    /// 1 to 100 global IDs of objects of any kind.
    objects: Vec<String>,
    /// The IDs of the tags to put on all of them.
    #[serde(default)]
    #[schema(required = false)]
    add: Vec<String>,
    /// The IDs of the tags to take off all of them.
    #[serde(default)]
    #[schema(required = false)]
    remove: Vec<String>,
}

/// The objects of a request, each once.
fn parsed(raw: &[String]) -> Result<Vec<GlobalId>, Problem> {
    let refused = |at: String, why: &str| Problem::validation([FieldError::new(at, why)]);
    if raw.is_empty() || raw.len() > MAX_OBJECTS {
        return Err(refused("/objects".to_owned(), "give 1 to 100 ids"));
    }
    let mut ids = Vec::new();
    for (index, raw) in raw.iter().enumerate() {
        let id: GlobalId = raw
            .parse()
            .map_err(|_| refused(format!("/objects/{index}"), "not a global id"))?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

pub(crate) async fn read(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    objects: &[String],
) -> Result<TagAssignments, Problem> {
    let ids = parsed(objects)?;
    // Before the transaction, because the resolvers open their own.
    let open = handle.subjects(principal, &ids).await?;
    let mut tags = Tags::open(ctx, principal).await?;
    let answer = tags.on(&ids, &open).await?;
    tags.tx.commit().await?;
    Ok(answer)
}

pub(crate) async fn change(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    change: TagAssignmentChange,
    replay: Replay<'_>,
) -> Result<TagAssignments, Problem> {
    let ids = parsed(&change.objects)?;
    let refused = |at: &str, why: &str| Err(Problem::validation([FieldError::new(at, why)]));
    if !(1..=MAX_CHANGES).contains(&(change.add.len() + change.remove.len())) {
        return refused("/add", "give 1 to 50 tags to add or remove");
    }
    if change.add.iter().any(|tag| change.remove.contains(tag)) {
        return refused("/remove", "has a tag that is also in add");
    }
    let open = handle.subjects(principal, &ids).await?;
    let mut tags = Tags::open(ctx, principal).await?;
    let add = tags.usable(&change.add).await?;
    let remove = tags.usable(&change.remove).await?;
    tags.one_at_a_time("items").await?;
    tags.keep([add.as_slice(), remove.as_slice()].concat())
        .await?;
    tags.take_off(&remove, &open).await?;
    tags.put_on(&add, &open).await?;
    let answer = tags.on(&ids, &open).await?;
    replay.save(&mut tags.tx, 200, Some(&answer)).await?;
    tags.tx.commit().await?;
    Ok(answer)
}

/// The stored answer to a retry, while the caller can still open every object in it.
pub(crate) async fn again(
    handle: &ApiHandle,
    principal: &Principal,
    answer: TagAssignments,
) -> Result<TagAssignments, Problem> {
    let ids: Vec<GlobalId> = answer
        .items
        .iter()
        .filter_map(|item| item.object.parse().ok())
        .collect();
    if handle.openable(principal, &ids).await?.len() == ids.len() {
        Ok(answer)
    } else {
        Err(Problem::core(CoreProblem::NotFound))
    }
}

fn texts<'a>(ids: impl Iterator<Item = &'a GlobalId>) -> Vec<String> {
    ids.map(ToString::to_string).collect()
}

impl Tags {
    /// The IDs of `tags`, when the caller may put each on objects and take it off.
    async fn usable(&mut self, tags: &[String]) -> Result<Vec<Uuid>, Problem> {
        let mut usable = Vec::new();
        for id in tags {
            let row = self.find(id).await?;
            if row.owner_id.is_none() && !self.member {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            usable.push(row.id);
        }
        Ok(usable)
    }

    /// Lets nobody delete `tags` before this request ends.
    async fn keep(&mut self, mut tags: Vec<Uuid>) -> Result<(), Problem> {
        tags.sort_unstable();
        tags.dedup();
        let kept: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM core.tags WHERE household_id = $1 AND id = ANY($2) \
             ORDER BY id FOR KEY SHARE",
        )
        .bind(self.tx.household().uuid())
        .bind(&tags)
        .fetch_all(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        if kept == tags {
            Ok(())
        } else {
            Err(Problem::core(CoreProblem::NotFound))
        }
    }

    async fn take_off(&mut self, tags: &[Uuid], open: &Subjects) -> Result<(), Problem> {
        sqlx::query(
            "DELETE FROM core.tag_items \
             WHERE household_id = $1 AND tag_id = ANY($2) AND subject = ANY($3)",
        )
        .bind(self.tx.household().uuid())
        .bind(tags)
        .bind(texts(open.values()))
        .execute(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        Ok(())
    }

    /// The limit counts only the caller's own items. One for the whole tag would tell how many
    /// items the others have.
    async fn put_on(&mut self, tags: &[Uuid], open: &Subjects) -> Result<(), Problem> {
        sqlx::query(
            "INSERT INTO core.tag_items (household_id, tag_id, subject, added_by, shown_as) \
             SELECT $1, tag, subject, $4, nullif(object, subject) \
             FROM unnest($2::uuid[]) tag, unnest($3::text[], $5::text[]) items(subject, object) \
             ON CONFLICT DO NOTHING",
        )
        .bind(self.tx.household().uuid())
        .bind(tags)
        .bind(texts(open.values()))
        .bind(self.account.uuid())
        .bind(texts(open.keys()))
        .execute(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        let full: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM core.tag_items \
               WHERE household_id = $1 AND tag_id = ANY($2) AND added_by = $3 \
               GROUP BY tag_id HAVING count(*) > $4)",
        )
        .bind(self.tx.household().uuid())
        .bind(tags)
        .bind(self.account.uuid())
        .bind(MAX_ITEMS)
        .fetch_one(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        if full {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        Ok(())
    }

    /// The tags on those `ids` that are `open`, among the tags that exist for the caller.
    async fn on(&mut self, ids: &[GlobalId], open: &Subjects) -> Result<TagAssignments, Problem> {
        let seen = self.seen(None).await?;
        let pairs: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT subject, tag_id FROM core.tag_items \
             WHERE household_id = $1 AND subject = ANY($2) AND tag_id = ANY($3)",
        )
        .bind(self.tx.household().uuid())
        .bind(texts(open.values()))
        .bind(seen.iter().map(|row| row.id).collect::<Vec<_>>())
        .fetch_all(self.tx.conn())
        .await
        .map_err(|error| failed(&error))?;
        let mut tagged: BTreeMap<String, BTreeSet<Uuid>> = BTreeMap::new();
        for (subject, tag) in pairs {
            tagged.entry(subject).or_default().insert(tag);
        }
        let mut answer = TagAssignments {
            items: Vec::new(),
            not_found: Vec::new(),
        };
        for id in ids {
            let object = id.to_string();
            let Some(subject) = open.get(id) else {
                answer.not_found.push(object);
                continue;
            };
            let on = tagged.get(&subject.to_string());
            let on = |row: &&Row| on.is_some_and(|on| on.contains(&row.id));
            let on = seen.iter().filter(on);
            let tags = on.cloned().map(|row: Row| self.shown(row)).collect();
            answer.items.push(TaggedObject { object, tags });
        }
        Ok(answer)
    }
}
