//! Lists what has a tag (object-tags design D7).
//!
//! The list answers as if the objects that the caller cannot open did not exist: no number,
//! page length or cursor tells of them.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::time::OffsetDateTime;
use stube_sdk::openapi::openapi::schema::Schema;
use stube_sdk::openapi::openapi::{Ref, RefOr};
use stube_sdk::page::{MAX_LIMIT, PageRequest, query_fingerprint};
use stube_sdk::{FieldError, GlobalId, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use crate::items::ApiHandle;
use crate::service::{Tags, failed};

/// The operation that the cursors are sealed for.
const OPERATION: &str = "tags.objects";
/// How many items one step of the walk reads.
const STEP: usize = 100;
/// The same after a step in which the caller could open almost nothing. Most of the time of a
/// step does not depend on its size, and this is the most that one check of access takes.
const LONG_STEP: usize = stube_sdk::authz::MAX_BATCH;
/// A step with fewer open items than this is followed by a long one.
const FEW: usize = 10;
/// How long a walk past hidden items may take.
const AT_MOST: Duration = Duration::from_secs(5);

/// What to list of a tag.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListQuery {
    /// Only objects of this type, for example `files/file`.
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(flatten)]
    page: PageRequest,
}

/// Something that has a tag.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct TaggedItem {
    /// The object, as it is now.
    #[schema(schema_with = summary)]
    object: Value,
}

fn summary() -> RefOr<Schema> {
    RefOr::Ref(Ref::from_schema_name("SummaryDto"))
}

/// One page of what has a tag.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub(crate) struct TaggedList {
    /// What the caller can open, the newest tagged first.
    items: Vec<TaggedItem>,
    /// The cursor of the next page; null on the last page.
    next_cursor: Option<String>,
}

/// Where an item is in the list.
#[derive(Clone, sqlx::FromRow)]
struct Place {
    added_at: OffsetDateTime,
    subject: String,
    /// What got the tag, when it is made from the subject.
    shown_as: Option<String>,
}

impl Place {
    fn keyset(&self) -> Value {
        json!({"at": self.added_at.unix_timestamp_nanos().to_string(), "subject": self.subject})
    }

    fn from_keyset(keyset: &Value) -> Option<Self> {
        let nanos = keyset["at"].as_str()?.parse().ok()?;
        Some(Self {
            added_at: OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?,
            subject: keyset["subject"].as_str()?.to_owned(),
            shown_as: None,
        })
    }
}

/// Which objects to list.
struct Only {
    kind: Option<String>,
    /// How the IDs start that the tags of such objects are on.
    starts: Vec<String>,
}

impl Only {
    fn new(handle: &ApiHandle, kind: Option<&str>) -> Result<Self, Problem> {
        let mut starts = Vec::new();
        if let Some(kind) = kind {
            starts.push(start(kind)?);
            if let Some(original) = handle.objects()?.original_type(kind) {
                starts.push(start(original)?);
            }
        }
        let kind = kind.map(str::to_owned);
        Ok(Self { kind, starts })
    }

    fn holds(&self, id: &GlobalId) -> bool {
        let is = |kind: &String| *kind == format!("{}/{}", id.module(), id.type_name());
        self.kind.as_ref().is_none_or(is)
    }
}

/// How the IDs of a type start.
fn start(kind: &str) -> Result<String, Problem> {
    let is_name = |name: &str| {
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_".contains(c);
        !name.is_empty() && name.chars().all(allowed)
    };
    match kind.split_once('/') {
        Some((module, name)) if is_name(module) && is_name(name) => {
            Ok(format!("stube:{module}:{name}:"))
        }
        _ => Err(Problem::validation([FieldError::new(
            "type",
            "must be a type such as files/file",
        )])),
    }
}

pub(crate) async fn list(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    id: &str,
    query: &ListQuery,
) -> Result<TaggedList, Problem> {
    let only = Only::new(handle, query.kind.as_deref())?;
    let mut tags = Tags::open(ctx, principal).await?;
    let tag = tags.find(id).await?.id;
    tags.tx.commit().await?;
    let bound_to = query_fingerprint(&json!({"tag": tag, "type": query.kind}))?;
    let after = match &query.page.cursor {
        None => None,
        Some(cursor) => {
            let keyset = ctx.cursors().open(principal, OPERATION, bound_to, cursor)?;
            let place = Place::from_keyset(&keyset);
            Some(place.ok_or_else(|| {
                Problem::validation([FieldError::new("cursor", "is not valid for this list")])
            })?)
        }
    };
    let limit = usize::try_from(query.page.limit().min(MAX_LIMIT))
        .map_err(|error| Problem::internal(&error))?;
    let walk = walk(ctx, handle, principal, tag, &only, after, limit + 1);
    let mut found = tokio::time::timeout(AT_MOST, walk)
        .await
        .map_err(|error| {
            tracing::error!("reading what has a tag took too long");
            Problem::internal(&error)
        })??;
    let more = found.len() > limit;
    found.truncate(limit);
    let next_cursor = match found.last() {
        Some((place, _)) if more => {
            Some(
                ctx.cursors()
                    .seal(principal, OPERATION, bound_to, &place.keyset())?,
            )
        }
        _ => None,
    };
    let items = found.into_iter();
    Ok(TaggedList {
        items: items.map(|(_, object)| TaggedItem { object }).collect(),
        next_cursor,
    })
}

/// The first `wanted` items after a place that the caller can open.
async fn walk(
    ctx: &ModuleCtx,
    handle: &ApiHandle,
    principal: &Principal,
    tag: Uuid,
    only: &Only,
    mut after: Option<Place>,
    wanted: usize,
) -> Result<Vec<(Place, Value)>, Problem> {
    let mut found = Vec::new();
    let mut step = STEP;
    loop {
        let places = batch(ctx, principal, tag, only, after.as_ref(), step).await?;
        let mut open = forms(handle, principal, only, &places).await?;
        let is_last = places.len() < step;
        step = if open.len() < FEW { LONG_STEP } else { STEP };
        after = places.last().cloned();
        for place in places {
            if let Some(summary) = open.remove(&place.subject) {
                found.push((place, summary));
                if found.len() == wanted {
                    return Ok(found);
                }
            }
        }
        if is_last {
            return Ok(found);
        }
    }
}

/// What to show of each place, by its subject: what got the tag when the caller can open that,
/// otherwise another form of it that they can open. A place without one is left out.
async fn forms(
    handle: &ApiHandle,
    principal: &Principal,
    only: &Only,
    places: &[Place],
) -> Result<BTreeMap<String, Value>, Problem> {
    let tagged = places.iter().filter_map(|place| {
        let tagged = place.shown_as.as_ref().unwrap_or(&place.subject);
        Some((place.subject.clone(), tagged.parse().ok()?))
    });
    let mut shown = open_forms(handle, principal, only, tagged.collect()).await?;
    let hidden = places
        .iter()
        .filter(|place| !shown.contains_key(&place.subject));
    let originals: Vec<GlobalId> = hidden
        .filter_map(|place| place.subject.parse().ok())
        .collect();
    // What is made from an object of the wanted type has another type.
    let may_be_made = |id: &&GlobalId| only.kind.is_none() || !only.holds(id);
    let asked: Vec<GlobalId> = originals.iter().filter(may_be_made).cloned().collect();
    let made = handle.objects()?.made_from(principal, &asked).await?;
    let itself = originals.into_iter().map(|id| (id.clone(), id));
    let others = itself.chain(made);
    let others = others.map(|(original, form)| (original.to_string(), form));
    shown.extend(open_forms(handle, principal, only, others.collect()).await?);
    Ok(shown)
}

/// The first of the `forms` of each subject that is to be listed and that the caller can open.
async fn open_forms(
    handle: &ApiHandle,
    principal: &Principal,
    only: &Only,
    mut forms: Vec<(String, GlobalId)>,
) -> Result<BTreeMap<String, Value>, Problem> {
    forms.retain(|(_, id)| only.holds(id));
    let ids: Vec<GlobalId> = forms.iter().map(|(_, id)| id.clone()).collect();
    let open = handle.openable(principal, &ids).await?;
    let mut shown = BTreeMap::new();
    for (subject, id) in forms {
        if let Some(summary) = open.get(&id) {
            shown.entry(subject).or_insert_with(|| summary.clone());
        }
    }
    Ok(shown)
}

/// The next items, whether the caller can open them or not. Each batch has a transaction of its
/// own, because the resolvers open theirs.
async fn batch(
    ctx: &ModuleCtx,
    principal: &Principal,
    tag: Uuid,
    only: &Only,
    after: Option<&Place>,
    step: usize,
) -> Result<Vec<Place>, Problem> {
    let mut tx = ctx
        .begin(&stube_sdk::TxScope::from_principal(principal)?)
        .await?;
    let places = sqlx::query_as(
        "SELECT added_at, subject, shown_as FROM core.tag_items \
         WHERE household_id = $1 AND tag_id = $2 \
           AND ($3 = '{}'::text[] \
                OR EXISTS (SELECT FROM unnest($3) start WHERE starts_with(subject, start))) \
           AND ($4::timestamptz IS NULL OR (added_at, subject) < ($4, $5)) \
         ORDER BY added_at DESC, subject DESC LIMIT $6",
    )
    .bind(tx.household().uuid())
    .bind(tag)
    .bind(&only.starts)
    .bind(after.map(|place| place.added_at))
    .bind(after.map(|place| &place.subject))
    .bind(i64::try_from(step).map_err(|error| Problem::internal(&error))?)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| failed(&error))?;
    tx.commit().await?;
    Ok(places)
}
