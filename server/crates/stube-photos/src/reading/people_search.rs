//! People in the search of the household: one document for everybody who has a name and is not
//! hidden, with the name and nothing else.
//!
//! The index holds the names of all. Who gets one is decided when a hit is shown, by the rule
//! of the list of people: recognition is on, and the caller sees a photo of them.

use std::sync::Arc;

use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::search::{DocumentPage, DocumentSource, IndexDocument, SearchSource};
use stube_sdk::{
    Actor, BoxFuture, Contributions, FieldError, GlobalId, ModuleCtx, ObjectSummary, Problem,
    SearchSummaries, TxScope,
};
use time::OffsetDateTime;
use uuid::Uuid;

use super::people::may;
use super::people_api::faces_are_on;
use crate::intelligence::PhotosStore;
use crate::library::LIBRARY_TOO_LARGE;

const TYPE: &str = "photos/person";

/// The version of a person's document. It starts at `2`, not `1`: households named people before
/// they were searched, and one that has a single document by the first run of the version job and
/// no record counts as holding version `1`, so only a higher one brings in the earlier names.
pub(super) const DOCUMENT_VERSION: u32 = 2;

/// The most documents one page of a rebuild carries.
const PAGE: i64 = 200;

pub(super) fn contribute(contributions: &mut Contributions, store: &PhotosStore) {
    contributions.add(
        SearchSource::new(TYPE, Arc::new(Documents(store.clone())))
            .permission("view")
            .version(DOCUMENT_VERSION)
            .summaries(Arc::new(Summaries(store.clone()))),
    );
}

#[derive(sqlx::FromRow)]
struct Named {
    id: Uuid,
    name: String,
    revision: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl Named {
    fn global(&self) -> Result<GlobalId, Problem> {
        global(self.id)
    }

    fn document(self) -> Result<IndexDocument, Problem> {
        let id = self.global()?;
        Ok(IndexDocument::new(
            id,
            self.revision,
            self.name,
            "",
            self.created_at,
            self.updated_at,
        ))
    }
}

fn global(person: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts(crate::MODULE_ID, "person", person)
        .map_err(|error| Problem::internal(&error))
}

/// Brings the documents of `people` in line with who they are in `tx`. Somebody without a name,
/// hidden or deleted has none.
pub(super) async fn follow(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    people: &[Uuid],
) -> Result<(), Problem> {
    let found: Vec<Named> = sqlx::query_as(
        "SELECT id, name, revision, created_at, updated_at FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) AND name IS NOT NULL AND NOT hidden",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let others: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, revision FROM m_photos.ml_persons \
         WHERE household_id = $1 AND id = ANY($2) AND (name IS NULL OR hidden)",
    )
    .bind(tx.household())
    .bind(people)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let search = ctx.search().map_err(|error| Problem::internal(&error))?;
    for person in people {
        if found.iter().any(|named| named.id == *person) {
            continue;
        }
        // Nobody comes back with the ID of somebody who was deleted.
        let revision = others.iter().find(|(id, _)| id == person);
        let revision = revision.map_or(i64::MAX, |(_, revision)| *revision);
        search
            .remove(tx, &global(*person)?, revision)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    for named in found {
        search
            .index(tx, named.document()?)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    Ok(())
}

pub(super) struct Documents(pub(super) PhotosStore);

impl DocumentSource for Documents {
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async move {
            let after = cursor.map(|cursor| Uuid::parse_str(&cursor)).transpose();
            let after = after.map_err(|_| {
                Problem::validation([FieldError::new("/cursor", "must be a document cursor")])
            })?;
            let mut tx = self.0.ctx()?.begin(scope).await?;
            let people: Vec<Named> = sqlx::query_as(
                "SELECT id, name, revision, created_at, updated_at FROM m_photos.ml_persons \
                 WHERE household_id = $1 AND name IS NOT NULL AND NOT hidden \
                   AND ($2::uuid IS NULL OR id > $2) ORDER BY id LIMIT $3",
            )
            .bind(tx.household())
            .bind(after)
            .bind(PAGE)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            tx.commit().await?;
            let is_full = i64::try_from(people.len()) == Ok(PAGE);
            let next = people.last().filter(|_| is_full);
            let next = next.map(|person| person.id.to_string());
            let documents = people.into_iter().map(Named::document);
            Ok(DocumentPage::new(
                documents.collect::<Result<_, _>>()?,
                next,
            ))
        })
    }
}

struct Summaries(PhotosStore);

impl SearchSummaries for Summaries {
    fn object_type(&self) -> &'static str {
        TYPE
    }

    fn summaries<'a>(
        &'a self,
        _: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(summaries(&self.0, scope, ids))
    }
}

/// Those of `ids` whom the caller sees in a photo.
pub(super) async fn summaries(
    store: &PhotosStore,
    scope: &TxScope,
    ids: &[GlobalId],
) -> Result<Vec<ObjectSummary>, Problem> {
    let Actor::Principal(principal) = scope.actor() else {
        return Ok(Vec::new());
    };
    let ctx = store.ctx()?;
    if !faces_are_on(ctx, scope).await? {
        return Ok(Vec::new());
    }
    let mut tx = ctx.begin(scope).await?;
    if !may(ctx, &mut tx, principal, "view").await? {
        return Ok(Vec::new());
    }
    let seen = match store.seen(&mut tx, principal).await {
        Ok((_, seen)) => seen,
        // The rest of the search still answers.
        Err(problem) if problem.type_uri() == LIBRARY_TOO_LARGE => return Ok(Vec::new()),
        Err(problem) => return Err(problem),
    };
    let people: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
    let people: Vec<Named> = sqlx::query_as(
        "SELECT id, name, revision, created_at, updated_at FROM m_photos.ml_persons p \
         WHERE household_id = $1 AND id = ANY($2) AND name IS NOT NULL AND NOT hidden \
           AND EXISTS (SELECT FROM m_photos.ml_faces f \
                       WHERE f.household_id = $1 AND f.person_id = p.id AND f.asset_id = ANY($3))",
    )
    // A kept plan would expect a few photos, not a library.
    .persistent(false)
    .bind(tx.household())
    .bind(people)
    .bind(seen.seen().0)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    people
        .into_iter()
        .map(|person| {
            let id = person.global()?;
            let link = format!("/photos/person/{id}");
            let (name, at) = (person.name, person.updated_at);
            Ok(ObjectSummary::new(id, TYPE, name, "user", at, link))
        })
        .collect()
}
