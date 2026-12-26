//! The album search source (`photos-search-albums`): one document per album, built from
//! what everyone who may view the album reads in the app, its title and its description,
//! and nothing of its photos or its members.
//!
//! Core search checks `view` on the album when a query runs, so sharing, unsharing and a
//! member leaving need no reindex, and a private album is found by nobody without a view
//! tuple. A hit opens the album; its count and cover come from the album routes, which
//! already show them as the viewer sees them.

use std::sync::{Arc, OnceLock};

use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::search::{DocumentPage, DocumentSource, IndexDocument, SearchSource};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, ModuleCtx, ObjectResolver,
    ObjectSummary, Problem, SearchSummaries, TxScope,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// The object type of an album.
pub(crate) const ALBUM_TYPE: &str = "photos/album";

/// The permission a caller needs to find an album: to view it.
const PERMISSION: &str = "view";

/// The version of an album document: its title and description. It starts at `2`, not `1`:
/// the type was added to households that already have albums, and a household that has one
/// document by the job's first run (an album made or edited within five minutes of the
/// update) and no record counts as holding version `1`, so only a higher declared version
/// rebuilds the albums made before. A household without albums is only recorded.
const DOCUMENT_VERSION: u32 = 2;

/// The most documents one reindex page carries.
const PAGE: i64 = 200;

/// Adds the album source, paged by `context` once the module has started.
pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        SearchSource::new(ALBUM_TYPE, Arc::new(AlbumDocuments(context)))
            .permission(PERMISSION)
            .version(DOCUMENT_VERSION)
            .summaries(Arc::new(AlbumSummaries)),
    );
}

struct AlbumDocuments(Arc<OnceLock<ModuleCtx>>);

impl DocumentSource for AlbumDocuments {
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async move {
            let ctx = self
                .0
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            let mut tx = ctx.begin(scope).await?;
            let page = page_in(&mut tx, cursor.as_deref()).await?;
            tx.commit().await?;
            Ok(page)
        })
    }
}

/// Renders a hit with the title the resolver gives, the album's own row being the only thing
/// read: nothing of its photos reaches a hit.
struct AlbumSummaries;

impl SearchSummaries for AlbumSummaries {
    fn object_type(&self) -> &'static str {
        ALBUM_TYPE
    }

    fn summaries<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        crate::resolver::AlbumResolver.resolve(ctx, scope, ids)
    }
}

/// The columns a document is built from, and no others.
#[derive(sqlx::FromRow)]
struct AlbumRow {
    id: Uuid,
    revision: i64,
    title: String,
    description: String,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

const COLUMNS: &str = "id, revision, title, description, created_at, updated_at";

async fn page_in(tx: &mut HouseholdTx, cursor: Option<&str>) -> Result<DocumentPage, Problem> {
    let after = cursor
        .map(|cursor| {
            Uuid::parse_str(cursor).map_err(|_| {
                Problem::validation([FieldError::new("/cursor", "must be a document cursor")])
            })
        })
        .transpose()?;
    let rows = sqlx::query_as::<_, AlbumRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM m_photos.albums \
          WHERE household_id = core.current_household() AND ($1::uuid IS NULL OR id > $1) \
          ORDER BY id LIMIT $2"
    )))
    .bind(after)
    .bind(PAGE)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let next = (i64::try_from(rows.len()).unwrap_or(PAGE) == PAGE)
        .then(|| rows.last().map(|row| row.id.to_string()))
        .flatten();
    let documents = rows.iter().map(document).collect::<Result<_, _>>()?;
    Ok(DocumentPage::new(documents, next))
}

/// The one builder of an album's document. The description is a word because everyone who
/// holds `view` reads it in the album list and on the album page.
fn document(row: &AlbumRow) -> Result<IndexDocument, Problem> {
    let id = GlobalId::from_parts("photos", "album", row.id)
        .map_err(|error| Problem::internal(&error))?;
    Ok(IndexDocument::new(
        id,
        row.revision,
        row.title.clone(),
        row.description.clone(),
        row.created_at,
        row.updated_at,
    ))
}

/// Queues the document of `album` in `tx` from its current row: after it was created and
/// after its title or description changed. An album that is gone submits nothing.
pub(crate) async fn sync(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
) -> Result<(), Problem> {
    let row = sqlx::query_as::<_, AlbumRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM m_photos.albums \
          WHERE household_id = core.current_household() AND id = $1"
    )))
    .bind(album)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
        return Ok(());
    };
    let document = document(&row)?;
    ctx.search()
        .map_err(|error| Problem::internal(&error))?
        .index(tx, document)
        .await
        .map_err(|error| Problem::internal(&error))
}

/// Removes the document of a deleted album at `revision`, a revision above any it had.
pub(crate) async fn remove(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: &GlobalId,
    revision: i64,
) -> Result<(), Problem> {
    ctx.search()
        .map_err(|error| Problem::internal(&error))?
        .remove(tx, album, revision)
        .await
        .map_err(|error| Problem::internal(&error))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::{ALBUM_TYPE, page_in};
    use crate::album_edit::{PhotosUpdateAlbum, expecting, update};
    use crate::albums::tests::{harness, id_of, new_album};
    use crate::albums::{NewAlbum, create};
    use crate::test_support::{begin, household, member, migrated};

    #[tokio::test]
    async fn an_album_is_indexed_by_its_title_and_description_and_nothing_else() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let album = NewAlbum {
            title: "Urlaub".to_owned(),
            description: Some("Cinque Terre".to_owned()),
        };
        let made = create(&h.ctx, &mut tx, &owner, album).await.unwrap();
        tx.commit().await.unwrap();

        let documents = h.search.documents.lock().unwrap();
        assert_eq!(documents.len(), 1);
        let document = &documents[0];
        assert_eq!(document.id.uuid(), id_of(&made));
        assert_eq!(document.revision, 1);
        assert_eq!(document.title, "Urlaub");
        assert_eq!(document.body, "Cinque Terre");
        assert_eq!(ALBUM_TYPE, "photos/album");
    }

    #[tokio::test]
    async fn a_rename_queues_the_new_title_at_the_new_revision() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let made = create(&h.ctx, &mut tx, &owner, new_album("Urlaub"))
            .await
            .unwrap();
        let patch = PhotosUpdateAlbum::parse(br#"{"title":"Ferien"}"#).unwrap();
        update(&h.ctx, &mut tx, &owner, id_of(&made), expecting(1), patch)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let documents = h.search.documents.lock().unwrap();
        let last = documents.last().unwrap();
        assert_eq!((last.title.as_str(), last.revision), ("Ferien", 2));
    }

    #[tokio::test]
    async fn a_delete_queues_the_removal_above_every_revision_the_album_had() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let made = create(&h.ctx, &mut tx, &owner, new_album("Urlaub"))
            .await
            .unwrap();
        crate::album_delete::delete_row(&h.ctx, &mut tx, id_of(&made))
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(*h.search.removals.lock().unwrap(), [(id_of(&made), 2)]);
    }

    #[tokio::test]
    async fn an_index_that_refuses_the_document_fails_the_create_whole() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        h.search.fail.store(true, Ordering::SeqCst);
        let mut tx = begin(db, home).await;

        assert!(
            create(&h.ctx, &mut tx, &owner, new_album("Urlaub"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn the_source_pages_the_albums_of_one_household_in_id_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (home, elsewhere) = (household(db, "A").await, household(db, "B").await);
        let (owner, stranger) = (
            member(db, home, "member").await,
            member(db, elsewhere, "member").await,
        );
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let first = create(&h.ctx, &mut tx, &owner, new_album("Eins"))
            .await
            .unwrap();
        let second = create(&h.ctx, &mut tx, &owner, new_album("Zwei"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut other = begin(db, elsewhere).await;
        create(&h.ctx, &mut other, &stranger, new_album("Fremd"))
            .await
            .unwrap();
        other.commit().await.unwrap();

        let mut tx = begin(db, home).await;
        let page = page_in(&mut tx, None).await.unwrap();
        let mut want = [id_of(&first), id_of(&second)];
        want.sort();
        let got: Vec<_> = page.documents.iter().map(|d| d.id.uuid()).collect();
        assert_eq!(got, want);
        assert!(page.next_cursor.is_none());
    }
}
