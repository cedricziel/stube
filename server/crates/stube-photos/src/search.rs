//! The Photos search source (online-search design, "Document and summary contract"): one
//! document per eligible asset and the paging a reindex walks them by.
//!
//! A document holds what finds a photo for its viewers: description, file name, camera and
//! capture month. Nothing that names a place, a path, a person or a per-account choice.

use std::sync::{Arc, OnceLock};

use crate::summaries::AssetSummaries;
use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::search::{
    DocumentPage, DocumentSource, IndexDocument, MAX_BODY_BYTES, MAX_TITLE_BYTES, SearchSource,
};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, ModuleCtx, Problem, TxScope,
};
use time::{OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

/// The object type of an asset.
pub(crate) const ASSET_TYPE: &str = "photos/asset";

/// The permission a caller needs to find an asset: the library, not an album share.
const PERMISSION: &str = "library";

/// Which assets are searchable, shared by the document builder and the reindex paging.
pub(crate) const ELIGIBLE: &str = "trashed_at IS NULL AND state = 'ready' AND motion_of IS NULL";

/// The most documents one reindex page carries.
const PAGE: i64 = 200;

/// Adds the asset source, paged by `context` once the module has started.
pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        SearchSource::new(ASSET_TYPE, Arc::new(AssetDocuments(context)))
            .permission(PERMISSION)
            .summaries(Arc::new(AssetSummaries)),
    );
}

struct AssetDocuments(Arc<OnceLock<ModuleCtx>>);

impl DocumentSource for AssetDocuments {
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

/// The columns a document is built from, and no others.
#[derive(sqlx::FromRow)]
pub(crate) struct AssetRow {
    id: Uuid,
    revision: i64,
    kind: String,
    file_name: String,
    description: Option<String>,
    camera_make: Option<String>,
    camera_model: Option<String>,
    lens: Option<String>,
    taken_local: Option<PrimitiveDateTime>,
    taken_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

/// The next page of eligible assets of the transaction's household, in id order.
async fn page_in(tx: &mut HouseholdTx, cursor: Option<&str>) -> Result<DocumentPage, Problem> {
    let after = cursor
        .map(|cursor| {
            Uuid::parse_str(cursor).map_err(|_| {
                Problem::validation([FieldError::new("/cursor", "must be a document cursor")])
            })
        })
        .transpose()?;
    let rows = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "SELECT id, revision, kind, file_name, description, camera_make, camera_model, lens, \
                taken_local, taken_at, updated_at \
           FROM m_photos.assets \
          WHERE household_id = core.current_household() AND {ELIGIBLE} \
            AND ($1::uuid IS NULL OR id > $1) \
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

/// The one builder of an asset's document: no language, no facets, no embeddings.
pub(crate) fn document(row: &AssetRow) -> Result<IndexDocument, Problem> {
    let id = GlobalId::from_parts("photos", "asset", row.id)
        .map_err(|error| Problem::internal(&error))?;
    Ok(IndexDocument::new(
        id,
        row.revision,
        title_of(row.description.as_deref(), &row.file_name),
        body_of(row),
        row.taken_at,
        row.updated_at,
    ))
}

/// The first non-empty line of the description, else the file name.
pub(crate) fn title_of(description: Option<&str>, file_name: &str) -> String {
    let line = description
        .and_then(|text| text.lines().map(str::trim).find(|line| !line.is_empty()))
        .unwrap_or(file_name);
    cut(line, MAX_TITLE_BYTES)
}

fn body_of(row: &AssetRow) -> String {
    let month = row
        .taken_local
        .map(|taken| format!("{} {}", taken.month(), taken.year()));
    let video = (row.kind == "video").then(|| "video".to_owned());
    let parts = [
        row.description.clone(),
        Some(row.file_name.clone()),
        row.camera_make.clone(),
        row.camera_model.clone(),
        row.lens.clone(),
        month,
        video,
    ];
    let body = parts
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    cut(&body, MAX_BODY_BYTES)
}

/// `text` cut to at most `max` bytes on a character boundary.
fn cut(text: &str, max: usize) -> String {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.get(..end).unwrap_or_default().to_owned()
}

#[cfg(test)]
pub(crate) mod tests {
    use time::macros::datetime;

    use super::*;

    fn row() -> AssetRow {
        AssetRow {
            id: Uuid::now_v7(),
            revision: 3,
            kind: "photo".to_owned(),
            file_name: "IMG_0001.jpg".to_owned(),
            description: Some("Beach day\nsecond line".to_owned()),
            camera_make: Some("Canon".to_owned()),
            camera_model: Some("EOS R5".to_owned()),
            lens: Some("RF 24-70mm".to_owned()),
            taken_local: Some(datetime!(2026-07-14 09:30)),
            taken_at: datetime!(2026-07-14 07:30 UTC),
            updated_at: datetime!(2026-08-01 10:00 UTC),
        }
    }

    #[test]
    fn source_requires_library_permission_and_declares_no_space() {
        let manifest = crate::manifest::manifest();
        let mut registry = stube_sdk::Registry::default();
        for capability in manifest.capabilities {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(crate::Photos::default()))
            .unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();

        let collected =
            stube_sdk::contributions::collect(&order, &crate::test_support::unchecked_validators())
                .unwrap();
        let sources: Vec<_> = collected.contributions.get::<SearchSource>().collect();

        assert_eq!(sources.len(), 1);
        let (module, source) = sources[0];
        assert_eq!(module, "photos");
        assert_eq!(source.type_name, "photos/asset");
        assert_eq!(source.permission, "library");
        assert_eq!(source.spaces.len(), 0);
    }

    #[test]
    fn document_fields_are_the_allowed_set() {
        let asset = row();
        let video = AssetRow {
            kind: "video".to_owned(),
            ..row()
        };

        let document = document(&asset).unwrap();

        assert_eq!(
            document.id.to_string(),
            format!("stube:photos:asset:{}", asset.id)
        );
        assert_eq!(document.revision, 3);
        assert_eq!(document.title, "Beach day");
        assert_eq!(
            document.body,
            "Beach day\nsecond line\nIMG_0001.jpg\nCanon\nEOS R5\nRF 24-70mm\nJuly 2026"
        );
        assert_eq!(document.created_at, asset.taken_at);
        assert_eq!(document.updated_at, asset.updated_at);
        assert_eq!(document.language, None);
        assert!(super::document(&video).unwrap().body.ends_with("\nvideo"));
    }

    #[test]
    fn document_has_no_facets() {
        let document = document(&row()).unwrap();

        assert_eq!(document.facets.len(), 0);
    }

    #[test]
    fn title_is_first_description_line_else_file_name() {
        assert_eq!(
            title_of(Some("\n  \n  Beach day \nrest"), "a.jpg"),
            "Beach day"
        );
        assert_eq!(title_of(Some("  \n"), "a.jpg"), "a.jpg");
        assert_eq!(title_of(None, "a.jpg"), "a.jpg");
    }

    #[test]
    fn title_is_cut_on_a_character_boundary() {
        // 1,200 bytes of three-byte characters: the cut at 1,024 falls inside one.
        let title = title_of(Some(&"€".repeat(400)), "a.jpg");

        assert_eq!(title, "€".repeat(341));
        assert!(title.len() <= MAX_TITLE_BYTES);
    }

    #[test]
    fn capture_month_comes_from_taken_local() {
        let body = document(&row()).unwrap().body;

        assert!(body.lines().any(|line| line == "July 2026"), "{body}");
    }

    #[test]
    fn no_month_words_without_taken_local() {
        let asset = AssetRow {
            taken_local: None,
            ..row()
        };

        let body = document(&asset).unwrap().body;

        assert!(!body.contains("2026") && !body.contains("July"), "{body}");
    }

    use crate::test_support::{begin, household, migrated};

    /// What varies between the seeded assets.
    pub(crate) struct New {
        pub(crate) kind: &'static str,
        pub(crate) state: &'static str,
        pub(crate) trashed: bool,
        pub(crate) motion_of: Option<Uuid>,
    }

    pub(crate) const READY: New = New {
        kind: "photo",
        state: "ready",
        trashed: false,
        motion_of: None,
    };

    /// Seeds one asset whose private columns all hold canaries; returns its file id, which
    /// also fills `space_id`.
    pub(crate) async fn insert(tx: &mut HouseholdTx, id: Uuid, new: &New) -> Uuid {
        let file = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, trashed_at, taken_local, \
             taken_at, taken_source, latitude, longitude, place_city, camera_make, description, \
             motion_of, content_blake3, space_id) VALUES (core.current_household(), $1, $2, 1, \
             'managed', $3, 'image/jpeg', 4, 'beach.jpg', 'FolderCanary/Sub', $4, \
             CASE WHEN $5 THEN now() END, '2026-07-14 09:30', '2026-07-14 07:30', \
             'SourceCanary', 48.1, 11.5, 'PlaceCanary', 'Canon', 'Beach day', $6, \
             decode(repeat('ab', 32), 'hex'), $2)",
        )
        .bind(id)
        .bind(file)
        .bind(new.kind)
        .bind(new.state)
        .bind(new.trashed)
        .bind(new.motion_of)
        .execute(tx.conn())
        .await
        .unwrap();
        file
    }

    async fn paged(tx: &mut HouseholdTx, cursor: Option<&str>) -> Vec<Uuid> {
        let page = page_in(tx, cursor).await.unwrap();
        page.documents.iter().map(|doc| doc.id.uuid()).collect()
    }

    #[tokio::test]
    async fn document_source_pages_only_eligible_assets_of_one_household() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let mut tx = begin(db.db(), home).await;
        let ids: Vec<Uuid> = (0..6).map(|_| Uuid::now_v7()).collect();
        let clip = New {
            kind: "video",
            motion_of: Some(ids[0]),
            ..READY
        };
        insert(&mut tx, ids[0], &READY).await;
        insert(
            &mut tx,
            ids[1],
            &New {
                state: "pending",
                ..READY
            },
        )
        .await;
        insert(
            &mut tx,
            ids[2],
            &New {
                state: "failed",
                ..READY
            },
        )
        .await;
        insert(
            &mut tx,
            ids[3],
            &New {
                trashed: true,
                ..READY
            },
        )
        .await;
        insert(&mut tx, ids[4], &clip).await;
        insert(&mut tx, ids[5], &READY).await;

        assert_eq!(paged(&mut tx, None).await, [ids[0], ids[5]]);
        assert_eq!(paged(&mut tx, Some(&ids[0].to_string())).await, [ids[5]]);
    }

    #[tokio::test]
    async fn document_source_other_household_assets_are_not_paged() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let other = household(db.db(), "other").await;
        let (mine, theirs) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db.db(), home).await;
        insert(&mut tx, mine, &READY).await;
        tx.commit().await.unwrap();
        let mut tx = begin(db.db(), other).await;
        insert(&mut tx, theirs, &READY).await;
        tx.commit().await.unwrap();

        assert_eq!(paged(&mut begin(db.db(), home).await, None).await, [mine]);
        assert_eq!(
            paged(&mut begin(db.db(), other).await, None).await,
            [theirs]
        );
    }

    /// The document of one seeded asset and its file id (also its `space_id`).
    async fn seeded() -> (IndexDocument, Uuid) {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let mut tx = begin(db.db(), home).await;
        let file = insert(&mut tx, Uuid::now_v7(), &READY).await;
        let page = page_in(&mut tx, None).await.unwrap();
        (page.documents.into_iter().next().unwrap(), file)
    }

    fn assert_absent(document: &IndexDocument, canaries: &[&str]) {
        let text = format!("{}\n{}", document.title, document.body);
        for canary in canaries {
            assert!(!text.contains(canary), "{canary} in {text}");
        }
    }

    #[tokio::test]
    async fn no_folder_path_or_file_path_in_document() {
        let (document, file) = seeded().await;

        assert_absent(&document, &["FolderCanary", "Sub", &file.to_string()]);
    }

    #[tokio::test]
    async fn no_place_location_or_source_in_document() {
        let (document, _) = seeded().await;

        let canaries = ["PlaceCanary", "48.1", "11.5", "SourceCanary", "managed"];
        assert_absent(&document, &canaries);
    }

    #[tokio::test]
    async fn no_person_or_embedding_data_in_document() {
        let (document, file) = seeded().await;

        // Photos has no person data to index yet, and no space, so no vector either; the
        // content hash and the space id are not text.
        assert_eq!(document.embeddings.len(), 0);
        assert_absent(&document, &["abab", &file.to_string()]);
    }

    #[tokio::test]
    async fn malformed_cursor_is_a_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let mut tx = begin(db.db(), home).await;

        let error = page_in(&mut tx, Some("not-a-uuid")).await.err().unwrap();

        assert_eq!(error.type_uri(), "urn:stube:problem:validation");
    }

    #[tokio::test]
    async fn source_without_a_started_module_is_internal() {
        let scope = TxScope::for_job(stube_sdk::HouseholdId::new(), "photos.test");

        let error = AssetDocuments(Arc::default())
            .page(&scope, None)
            .await
            .err()
            .unwrap();

        assert_eq!(error.type_uri(), CoreProblem::Internal.type_uri());
    }
}
