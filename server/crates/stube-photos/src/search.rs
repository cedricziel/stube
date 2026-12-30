//! The Photos search source (online-search design, "Document and summary contract"): one
//! document per eligible asset and the paging a reindex walks them by.
//!
//! A document holds what finds a photo for its viewers: description, file name, camera,
//! capture month and the place the asset detail shows (each in German and in English).
//! Nothing that names a path, a person or a per-account choice, and no coordinate.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use crate::summaries::AssetSummaries;
use stube_ml_proto::catalog::ModelKey;
use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::search::{
    DocumentPage, DocumentSource, Embedding, IndexDocument, MAX_BODY_BYTES, MAX_TITLE_BYTES,
    SearchSource,
};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, ModuleCtx, ModuleError, Problem,
    TxScope,
};
use time::{OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

/// The object type of an asset.
pub(crate) const ASSET_TYPE: &str = "photos/asset";

/// The permission a caller needs to find an asset: the library, not an album share.
const PERMISSION: &str = "library";

/// Which assets are searchable, shared by the document builder and the reindex paging.
pub(crate) const ELIGIBLE: &str = "trashed_at IS NULL AND state = 'ready' AND motion_of IS NULL";

/// The columns a document is built from.
const COLUMNS: &str = "id, revision, kind, file_name, description, camera_make, camera_model, \
                       lens, taken_local, taken_at, updated_at, place_city, place_region, \
                       place_country, place_geoname";

/// The code a job or delivery fails with, retryably, when a document cannot be queued.
pub(crate) const INDEX_FAILED: &str = "search-index-failed";

/// The most documents one reindex page carries.
const PAGE: i64 = 200;

/// The version of an asset document. 1: file name, description, camera and the month in
/// English; 2: the month in German too; 3: the place (city, region, country) in German and
/// English. Raise it when a document gets words it lacked: the
/// core then rebuilds the household's photo documents once, by itself.
const DOCUMENT_VERSION: u32 = 3;

/// Adds the asset source, paged by `context` once the module has started.
///
/// It declares the space of every model photos can be read with, whatever the configuration
/// names: a space without vectors changes nothing.
///
/// # Errors
///
/// A model the catalog does not have.
pub(crate) fn contribute(
    contributions: &mut Contributions,
    context: Arc<OnceLock<ModuleCtx>>,
) -> Result<(), ModuleError> {
    let source = SearchSource::new(ASSET_TYPE, Arc::new(AssetDocuments(context)))
        .permission(PERMISSION)
        .version(DOCUMENT_VERSION)
        .summaries(Arc::new(AssetSummaries));
    contributions.add(
        crate::ml::spaces()?
            .into_iter()
            .fold(source, SearchSource::space),
    );
    Ok(())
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
            let key = active_model(ctx)?;
            let page = page_in(&mut tx, cursor.as_deref(), key.as_ref()).await?;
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
    place_city: Option<String>,
    place_region: Option<String>,
    place_country: Option<String>,
    place_geoname: Option<i32>,
}

/// The next page of eligible assets of the transaction's household, in id order.
async fn page_in(
    tx: &mut HouseholdTx,
    cursor: Option<&str>,
    model: Option<&ModelKey>,
) -> Result<DocumentPage, Problem> {
    let after = cursor
        .map(|cursor| {
            Uuid::parse_str(cursor).map_err(|_| {
                Problem::validation([FieldError::new("/cursor", "must be a document cursor")])
            })
        })
        .transpose()?;
    let rows = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} \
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
    let documents = documents(tx, &rows, model).await?;
    Ok(DocumentPage::new(documents, next))
}

/// The model whose vectors take part in the search; `None` when photos are not to be read.
fn active_model(ctx: &ModuleCtx) -> Result<Option<ModelKey>, Problem> {
    let config: crate::PhotosConfig = ctx.config().map_err(|error| Problem::internal(&error))?;
    config.clip_key().map_err(|error| Problem::internal(&error))
}

/// The document of each of `rows`, with what `model` read in the photo while the household has
/// the search by content on. Every submission is built here: the index forgets the vector of a
/// document that comes without one.
async fn documents(
    tx: &mut HouseholdTx,
    rows: &[AssetRow],
    model: Option<&ModelKey>,
) -> Result<Vec<IndexDocument>, Problem> {
    let mut vectors: HashMap<Uuid, Vec<f32>> = HashMap::new();
    let space = model.map(crate::ml::space_name);
    if let Some(model) = model {
        let stored: Vec<(Uuid, Vec<f32>)> = sqlx::query_as(
            "SELECT e.asset_id, e.embedding FROM m_photos.ml_asset_embeddings e \
               JOIN m_photos.ml_household_state h \
                 ON h.household_id = e.household_id AND h.semantic_on \
              WHERE e.household_id = core.current_household() AND e.asset_id = ANY($1) \
                AND e.model_key = $2",
        )
        .bind(rows.iter().map(|row| row.id).collect::<Vec<_>>())
        .bind(model.to_string())
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        vectors.extend(stored);
    }
    rows.iter()
        .map(|row| {
            let document = document(row)?;
            Ok(match (&space, vectors.remove(&row.id)) {
                (Some(space), Some(vector)) => document.embedding(Embedding::new(space, vector)),
                _ => document,
            })
        })
        .collect()
}

/// The title and body each eligible asset among `ids` is found by.
pub(crate) async fn texts(
    tx: &mut HouseholdTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (String, String)>, Problem> {
    let rows = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM m_photos.assets \
          WHERE household_id = core.current_household() AND id = ANY($1) AND {ELIGIBLE}"
    )))
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows
        .iter()
        .map(|row| {
            let title = title_of(row.description.as_deref(), &row.file_name);
            (row.id, (title, body_of(row)))
        })
        .collect())
}

/// The index could not take the document; the caller rolls its transaction back and retries.
#[derive(Debug)]
pub(crate) struct SyncFailed;

/// Queues the document of `asset` in `tx` when it is eligible now; a pending, failed, trashed
/// or motion-part asset submits nothing. It reads the current row, so a later call never
/// submits a lower revision than an earlier one.
pub(crate) async fn sync(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asset: Uuid,
) -> Result<(), SyncFailed> {
    submit(ctx, tx, &[asset], false).await
}

/// Queues the documents of `assets` again at their unchanged revision, because what was read in
/// them is new. Raising the revision instead would make every phone load the photo again.
pub(crate) async fn refresh(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    assets: &[Uuid],
) -> Result<(), SyncFailed> {
    submit(ctx, tx, assets, true).await
}

/// Queues the documents of the eligible ones of `assets`.
async fn submit(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    assets: &[Uuid],
    refresh: bool,
) -> Result<(), SyncFailed> {
    let rows = sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM m_photos.assets \
          WHERE household_id = core.current_household() AND id = ANY($1) AND {ELIGIBLE} \
          ORDER BY id"
    )))
    .bind(assets)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| failed(&error))?;
    if rows.is_empty() {
        return Ok(());
    }
    let search = ctx.search().map_err(|error| failed(&error))?;
    let model = active_model(ctx).map_err(|error| failed(&error))?;
    let documents = documents(tx, &rows, model.as_ref())
        .await
        .map_err(|error| failed(&error))?;
    for document in documents {
        let queued = if refresh {
            search.refresh(tx, document).await
        } else {
            search.index(tx, document).await
        };
        queued.map_err(|error| failed(&error))?;
    }
    Ok(())
}

/// Settles the documents of `assets` to their current state in `tx`: an eligible asset is
/// queued and any other is removed at its current revision, so a later restore, which
/// raises the revision, beats the removal. Callers pass a bounded set.
pub(crate) async fn settle(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    assets: &[Uuid],
) -> Result<(), SyncFailed> {
    submit(ctx, tx, assets, false).await?;
    let gone: Vec<(Uuid, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT id, revision FROM m_photos.assets \
          WHERE household_id = core.current_household() AND id = ANY($1) AND NOT ({ELIGIBLE}) \
          ORDER BY id"
    )))
    .bind(assets)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| failed(&error))?;
    if gone.is_empty() {
        return Ok(());
    }
    let search = ctx.search().map_err(|error| failed(&error))?;
    for (id, revision) in gone {
        let id = GlobalId::from_parts("photos", "asset", id).map_err(|error| failed(&error))?;
        search
            .remove(tx, &id, revision)
            .await
            .map_err(|error| failed(&error))?;
    }
    Ok(())
}

/// Settles the asset of a Files trash or restore event. A trash settles the rows the event
/// changed. A restore settles its asset even when unchanged: a folder restore clears
/// `trashed_at` first and queues nothing, so the row is already live and its document may
/// have been removed. At most one asset has the file.
pub(crate) async fn settle_toggled(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file: Uuid,
    trashed: bool,
    changed: &[Uuid],
) -> Result<(), SyncFailed> {
    if trashed {
        return settle(ctx, tx, changed).await;
    }
    let asset: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_photos.assets \
          WHERE household_id = core.current_household() AND file_id = $1",
    )
    .bind(file)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| failed(&error))?;
    settle(ctx, tx, &asset).await
}

/// Raises the revision of the videos among `assets`, which just lost their still, without
/// touching `updated_at`, then settles them: the bump beats the removal made when they paired.
pub(crate) async fn free_clips(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    assets: &[Uuid],
) -> Result<(), SyncFailed> {
    let freed: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE m_photos.assets SET revision = revision + 1 \
          WHERE household_id = core.current_household() AND id = ANY($1) AND kind = 'video' \
          RETURNING id",
    )
    .bind(assets)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| failed(&error))?;
    settle(ctx, tx, &freed).await
}

/// The search consequences of one pair job: a clip that gained a still leaves the index, a
/// clip freed from its still comes back under a higher revision.
pub(crate) async fn after_pairing(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    outcome: &crate::pairing_apply::Outcome,
) -> Result<(), SyncFailed> {
    free_clips(ctx, tx, &outcome.cleared).await?;
    let paired: Vec<Uuid> = outcome.set.iter().map(|&(_, video)| video).collect();
    settle(ctx, tx, &paired).await
}

impl From<SyncFailed> for stube_sdk::jobs::ErrorCode {
    fn from(_: SyncFailed) -> Self {
        Self::new(INDEX_FAILED).unwrap_or(Self::PANICKED)
    }
}

fn failed(error: &dyn std::fmt::Debug) -> SyncFailed {
    tracing::warn!(?error, "Photos could not queue a search document");
    SyncFailed
}

/// The words of an asset's document: no language, no facets; [`documents`] adds the vector.
fn document(row: &AssetRow) -> Result<IndexDocument, Problem> {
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
        .map(|taken| format!("{} {}", month_words(taken.month()), taken.year()));
    let video = (row.kind == "video").then(|| "video".to_owned());
    let parts = [
        row.description.clone(),
        Some(row.file_name.clone()),
        Some(file_name_words(&row.file_name)),
        row.camera_make.clone(),
        row.camera_model.clone(),
        row.lens.clone(),
        month,
        place_words(row),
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

/// The place the asset detail shows, by its English and its German names: the city, region and
/// country that are stored, no more (a photo beside a border has a city and no country). The
/// names come from the shipped data by the stored `GeoNames` id; without it the stored English
/// names stand alone. Nothing is held for a photo without a place.
fn place_words(row: &AssetRow) -> Option<String> {
    let resolved = row
        .place_geoname
        .and_then(|geoname| u32::try_from(geoname).ok())
        .and_then(|geoname| stube_geo::shared()?.resolve(geoname));
    let city = row
        .place_city
        .as_deref()
        .map(|stored| both(resolved.and_then(|place| place.city), stored));
    let region = row
        .place_region
        .as_deref()
        .map(|stored| both(resolved.and_then(|place| place.region), stored));
    let country = row
        .place_country
        .as_ref()
        .and_then(|_| resolved.and_then(|place| place.country))
        .map(|country| both(Some(country.names), ""));
    let words = [city, region, country]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!words.is_empty()).then_some(words)
}

/// A name in English and in German, once where the two are the same; `stored` stands in when
/// the data has no names for the place.
fn both(names: Option<stube_geo::Names<'_>>, stored: &str) -> String {
    match names {
        Some(names) if names.en == names.de => names.en.to_owned(),
        Some(names) => format!("{} {}", names.en, names.de),
        None => stored.to_owned(),
    }
}

/// A month by its English and its German name, once when they are the same (`April`): a
/// household searches `July` or `Juli` for the same photos. The letter fold of search lets
/// `Maerz` and `Marz` find `März`.
fn month_words(month: time::Month) -> &'static str {
    use time::Month::{
        April, August, December, February, January, July, June, March, May, November, October,
        September,
    };
    match month {
        January => "January Januar",
        February => "February Februar",
        March => "March März",
        April => "April",
        May => "May Mai",
        June => "June Juni",
        July => "July Juli",
        August => "August",
        September => "September",
        October => "October Oktober",
        November => "November",
        December => "December Dezember",
    }
}

/// The file name without its extension, split into words at `_`, `-` and `.`: full-text
/// search reads `IMG_0001.jpg` as one token, so `IMG_0001` would find nothing.
fn file_name_words(file_name: &str) -> String {
    let stem = file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem);
    stem.replace(['_', '-', '.'], " ")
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
            place_city: None,
            place_region: None,
            place_country: None,
            place_geoname: None,
        }
    }

    #[test]
    fn the_sources_are_assets_by_library_and_albums_by_view_with_summaries() {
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

        assert_eq!(sources.len(), 2, "photos/asset and photos/album, no more");
        for (module, _) in &sources {
            assert_eq!(*module, "photos");
        }
        let source = |type_name: &str| {
            let found: Vec<_> = sources
                .iter()
                .filter(|(_, source)| source.type_name == type_name)
                .collect();
            assert_eq!(found.len(), 1, "one source for {type_name}");
            found[0].1
        };
        for (type_name, permission) in [("photos/asset", "library"), ("photos/album", "view")] {
            let source = source(type_name);
            assert_eq!(source.permission, permission, "{type_name}");
            let spaces: Vec<_> = source.spaces.iter().map(|s| s.name.as_str()).collect();
            let expected = ["photos-clip-xlmr-b32-v1"];
            let expected = &expected[..usize::from(type_name == "photos/asset")];
            assert_eq!(spaces, expected, "{type_name}");
            assert_eq!(
                source
                    .summaries
                    .as_ref()
                    .map(|summaries| summaries.object_type()),
                Some(type_name),
                "{type_name} renders its own hits"
            );
        }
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
            "Beach day\nsecond line\nIMG_0001.jpg\nIMG 0001\nCanon\nEOS R5\nRF 24-70mm\nJuly Juli 2026"
        );
        assert_eq!(document.created_at, asset.taken_at);
        assert_eq!(document.updated_at, asset.updated_at);
        assert_eq!(document.language, None);
        assert!(super::document(&video).unwrap().body.ends_with("\nvideo"));
    }

    #[test]
    fn file_name_words_split_the_stem_at_separators() {
        assert_eq!(file_name_words("IMG_0001.jpg"), "IMG 0001");
        assert_eq!(file_name_words("beach-day.2026.JPG"), "beach day 2026");
        assert_eq!(file_name_words("noext"), "noext");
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

        assert!(body.lines().any(|line| line == "July Juli 2026"), "{body}");
    }

    #[test]
    fn every_month_is_named_in_german_and_english() {
        let expected = [
            "January Januar",
            "February Februar",
            "March März",
            "April",
            "May Mai",
            "June Juni",
            "July Juli",
            "August",
            "September",
            "October Oktober",
            "November",
            "December Dezember",
        ];
        for (index, words) in expected.into_iter().enumerate() {
            let month = time::Month::try_from(u8::try_from(index + 1).unwrap()).unwrap();
            assert_eq!(month_words(month), words, "{month}");
        }
    }

    #[test]
    fn no_month_words_without_taken_local() {
        let asset = AssetRow {
            taken_local: None,
            ..row()
        };

        let body = document(&asset).unwrap().body;

        assert!(
            !body.contains("2026") && !body.contains("July") && !body.contains("Juli"),
            "{body}"
        );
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

    /// Every document a reindex would submit, paged as the core reindex pages them.
    pub(crate) async fn reindexed(tx: &mut HouseholdTx) -> Vec<IndexDocument> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = page_in(tx, cursor.as_deref(), None).await.unwrap();
            all.extend(page.documents);
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => return all,
            }
        }
    }

    async fn paged(tx: &mut HouseholdTx, cursor: Option<&str>) -> Vec<Uuid> {
        let page = page_in(tx, cursor, None).await.unwrap();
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
    async fn every_submission_carries_the_vector_while_the_search_by_content_is_on() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let queue = Arc::new(Queue::default());
        let ctx = crate::extract::tests::configured_context(
            crate::test_support::pairing_off(),
            db.db(),
            Vec::new(),
            Arc::new(crate::extract::tests::MemoryBlobs::default()),
            None,
            Arc::default(),
            Arc::clone(&queue),
        );
        let model = active_model(&ctx).unwrap();
        let (read, unread) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db.db(), home).await;
        insert(&mut tx, read, &READY).await;
        insert(&mut tx, unread, &READY).await;
        for (key, value) in [("clip-xlmr-b32@1", 1.0), ("older@1", 2.0)] {
            sqlx::query(
                "INSERT INTO m_photos.ml_asset_embeddings \
                   (household_id, asset_id, model_key, asset_revision, embedding) \
                 VALUES (core.current_household(), $1, $2, 1, $3)",
            )
            .bind(read)
            .bind(key)
            .bind(vec![value; 512])
            .execute(tx.conn())
            .await
            .unwrap();
        }
        let vector = Embedding::new("photos-clip-xlmr-b32-v1", vec![1.0; 512]);

        for (on, expected) in [(true, vec![vector]), (false, vec![])] {
            sqlx::query(
                "INSERT INTO m_photos.ml_household_state (household_id, semantic_on) \
                 VALUES (core.current_household(), $1) \
                 ON CONFLICT (household_id) DO UPDATE SET semantic_on = excluded.semantic_on",
            )
            .bind(on)
            .execute(tx.conn())
            .await
            .unwrap();

            sync(&ctx, &mut tx, read).await.unwrap();
            settle(&ctx, &mut tx, &[read, unread]).await.unwrap();
            let page = page_in(&mut tx, None, model.as_ref()).await.unwrap();

            let mut documents = std::mem::take(&mut *queue.documents.lock().unwrap());
            documents.extend(page.documents);
            assert_eq!(documents.len(), 5);
            for document in documents {
                let of_read = document.id.uuid() == read;
                let expected = if of_read { &expected[..] } else { &[] };
                assert_eq!(document.embeddings, expected, "on: {on}, read: {of_read}");
            }
        }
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
        let page = page_in(&mut tx, None, None).await.unwrap();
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
    async fn the_document_holds_the_place_words_the_detail_shows() {
        let (document, _) = seeded().await;

        // The seeded place has no data id, so its stored name stands alone; the coordinates
        // and the source never are words.
        assert!(document.body.lines().any(|line| line == "PlaceCanary"));
        assert_absent(&document, &["48.1", "11.5", "SourceCanary", "managed"]);
    }

    fn munich() -> AssetRow {
        AssetRow {
            place_city: Some("Munich".to_owned()),
            place_region: Some("Bavaria".to_owned()),
            place_country: Some("DE".to_owned()),
            place_geoname: Some(2_867_714),
            ..row()
        }
    }

    #[test]
    fn a_place_is_named_in_german_and_in_english() {
        let body = document(&munich()).unwrap().body;

        assert!(
            body.lines()
                .any(|line| line == "Munich München Bavaria Bayern Germany Deutschland"),
            "{body}"
        );
    }

    #[test]
    fn a_photo_beside_a_border_has_a_city_and_no_country_words() {
        let asset = AssetRow {
            place_region: None,
            place_country: None,
            ..munich()
        };

        let body = document(&asset).unwrap().body;

        assert!(body.lines().any(|line| line == "Munich München"), "{body}");
        assert!(
            !body.contains("Germany") && !body.contains("Bayern"),
            "{body}"
        );
    }

    #[test]
    fn a_photo_out_in_the_country_has_region_and_country_words_and_no_city() {
        // The lookup found the place of a town but named no city, since none lies near; the
        // data knows the town, the detail does not show it, so the words must not.
        let asset = AssetRow {
            place_city: None,
            ..munich()
        };

        let body = document(&asset).unwrap().body;

        assert!(
            body.lines()
                .any(|line| line == "Bavaria Bayern Germany Deutschland"),
            "{body}"
        );
        assert!(
            !body.contains("Munich") && !body.contains("München"),
            "{body}"
        );
    }

    #[test]
    fn a_photo_without_a_place_has_no_place_words() {
        let with = document(&munich()).unwrap().body;
        let without = document(&row()).unwrap().body;

        assert!(with.contains("München"));
        assert!(!without.contains("München") && !without.contains("Munich"));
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

        let error = page_in(&mut tx, Some("not-a-uuid"), None)
            .await
            .err()
            .unwrap();

        assert_eq!(error.type_uri(), "urn:stube:problem:validation");
    }

    #[tokio::test]
    async fn source_without_a_started_module_is_internal() {
        let scope = TxScope::for_job(HouseholdId::new(), "photos.test");

        let error = AssetDocuments(Arc::default())
            .page(&scope, None)
            .await
            .err()
            .unwrap();

        assert_eq!(error.type_uri(), CoreProblem::Internal.type_uri());
    }

    use std::collections::BTreeSet;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::household_modules::HouseholdModules;
    use stube_sdk::search::{Search, SearchError, SearchPage, SearchQuery};
    use stube_sdk::{Capability, HouseholdId, Manifest, Principal};

    /// The documents and removals the index was asked to queue, or a refusal when `fail` is set.
    #[derive(Default)]
    pub(crate) struct Queue {
        pub(crate) documents: Mutex<Vec<IndexDocument>>,
        pub(crate) removals: Mutex<Vec<(Uuid, i64)>>,
        pub(crate) fail: AtomicBool,
    }

    impl Search for Queue {
        fn index<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            doc: IndexDocument,
        ) -> BoxFuture<'a, Result<(), SearchError>> {
            let result = if self.fail.load(Ordering::SeqCst) {
                Err(SearchError::Storage("index down".to_owned()))
            } else {
                self.documents.lock().unwrap().push(doc);
                Ok(())
            };
            Box::pin(async move { result })
        }

        fn refresh<'a>(
            &'a self,
            tx: &'a mut HouseholdTx,
            doc: IndexDocument,
        ) -> BoxFuture<'a, Result<(), SearchError>> {
            self.index(tx, doc)
        }

        fn remove<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            id: &'a GlobalId,
            revision: i64,
        ) -> BoxFuture<'a, Result<(), SearchError>> {
            let result = if self.fail.load(Ordering::SeqCst) {
                Err(SearchError::Storage("index down".to_owned()))
            } else {
                self.removals.lock().unwrap().push((id.uuid(), revision));
                Ok(())
            };
            Box::pin(async move { result })
        }

        fn query<'a>(
            &'a self,
            _: &'a Principal,
            _: SearchQuery,
        ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) })
        }
    }

    struct AllEnabled;

    impl HouseholdModules for AllEnabled {
        fn is_enabled<'a>(
            &'a self,
            _: HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            Box::pin(async { Ok(true) })
        }

        fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(BTreeSet::new()) })
        }
    }

    pub(crate) fn ctx(queue: &Arc<Queue>) -> ModuleCtx {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[Capability::Search]);
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let search: Arc<dyn Search> = queue.clone();
        ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics)
            .search(search)
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(AllEnabled))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap()
    }

    /// Applies `set` to the asset the way a transition does, with the revision bump.
    async fn change(tx: &mut HouseholdTx, id: Uuid, set: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "UPDATE m_photos.assets SET {set}, revision = revision + 1 WHERE id = $1 \
             RETURNING revision"
        )))
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    fn revisions(queue: &Queue) -> Vec<i64> {
        let documents = queue.documents.lock().unwrap();
        documents.iter().map(|doc| doc.revision).collect()
    }

    #[tokio::test]
    async fn derive_ready_submits_document() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (queue, id) = (Arc::new(Queue::default()), Uuid::now_v7());
        let new = New {
            state: "pending",
            ..READY
        };
        insert(&mut tx, id, &new).await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();
        assert_eq!(revisions(&queue), Vec::<i64>::new());

        let revision = change(&mut tx, id, "state = 'ready'").await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();

        let documents = queue.documents.lock().unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id.uuid(), id);
        assert_eq!(documents[0].revision, revision);
        assert_eq!(documents[0].title, "Beach day");
    }

    #[tokio::test]
    async fn content_update_resubmits_at_a_higher_revision() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (queue, id) = (Arc::new(Queue::default()), Uuid::now_v7());
        insert(&mut tx, id, &READY).await;
        let first = change(&mut tx, id, "state = 'ready'").await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();

        change(&mut tx, id, "state = 'pending'").await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();
        let second = change(&mut tx, id, "state = 'ready'").await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();

        assert_eq!(revisions(&queue), [first, second]);
        assert!(second > first);
    }

    #[tokio::test]
    async fn rename_resubmits_document_with_new_file_name() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (queue, id) = (Arc::new(Queue::default()), Uuid::now_v7());
        insert(&mut tx, id, &READY).await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();

        let revision = change(&mut tx, id, "file_name = 'renamed.jpg'").await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();

        let documents = queue.documents.lock().unwrap();
        assert_eq!(documents.len(), 2);
        assert!(documents[0].body.contains("beach.jpg"));
        assert_eq!(documents[1].revision, revision);
        assert!(documents[1].body.contains("renamed.jpg"));
        assert!(!documents[1].body.contains("beach.jpg"));
    }

    #[tokio::test]
    async fn folder_move_submits_nothing() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (queue, id) = (Arc::new(Queue::default()), Uuid::now_v7());
        insert(&mut tx, id, &READY).await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();
        let before = document(&row_of(&mut tx, id).await).unwrap();

        change(&mut tx, id, "folder_path = 'Elsewhere/Moved'").await;

        let after = document(&row_of(&mut tx, id).await).unwrap();
        assert_eq!((&before.title, &before.body), (&after.title, &after.body));
        assert_eq!(revisions(&queue).len(), 1);
    }

    async fn row_of(tx: &mut HouseholdTx, id: Uuid) -> AssetRow {
        sqlx::query_as::<_, AssetRow>(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM m_photos.assets WHERE id = $1"
        )))
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn failed_submission_rolls_back_the_change_and_retries() {
        let db = migrated().await;
        let home = household(db.db(), "home").await;
        let (queue, id) = (Arc::new(Queue::default()), Uuid::now_v7());
        let mut tx = begin(db.db(), home).await;
        insert(&mut tx, id, &READY).await;
        tx.commit().await.unwrap();
        queue.fail.store(true, Ordering::SeqCst);

        let mut tx = begin(db.db(), home).await;
        change(&mut tx, id, "file_name = 'renamed.jpg'").await;
        let refused = sync(&ctx(&queue), &mut tx, id).await;
        drop(tx);

        let code = stube_sdk::jobs::ErrorCode::from(refused.unwrap_err());
        assert_eq!(
            code,
            stube_sdk::jobs::ErrorCode::new("search-index-failed").unwrap()
        );
        let mut tx = begin(db.db(), home).await;
        assert_eq!(row_of(&mut tx, id).await.file_name, "beach.jpg");
        queue.fail.store(false, Ordering::SeqCst);
        change(&mut tx, id, "file_name = 'renamed.jpg'").await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();
        assert_eq!(revisions(&queue).len(), 1);
    }

    #[tokio::test]
    async fn pending_asset_is_not_indexed() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (queue, ids) = (Arc::new(Queue::default()), [Uuid::now_v7(), Uuid::now_v7()]);
        insert(
            &mut tx,
            ids[0],
            &New {
                state: "pending",
                ..READY
            },
        )
        .await;
        insert(
            &mut tx,
            ids[1],
            &New {
                state: "failed",
                ..READY
            },
        )
        .await;

        for id in ids {
            sync(&ctx(&queue), &mut tx, id).await.unwrap();
        }

        assert_eq!(revisions(&queue), Vec::<i64>::new());
    }

    #[tokio::test]
    async fn lower_revision_never_replaces_higher() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let (queue, id) = (Arc::new(Queue::default()), Uuid::now_v7());
        insert(&mut tx, id, &READY).await;
        sync(&ctx(&queue), &mut tx, id).await.unwrap();
        change(&mut tx, id, "file_name = 'one.jpg'").await;
        let latest = change(&mut tx, id, "file_name = 'two.jpg'").await;

        sync(&ctx(&queue), &mut tx, id).await.unwrap();
        sync(&ctx(&queue), &mut tx, id).await.unwrap();

        let seen = revisions(&queue);
        assert!(seen.windows(2).all(|pair| pair[0] <= pair[1]), "{seen:?}");
        assert_eq!(seen.last(), Some(&latest));
    }

    async fn revision_of(tx: &mut HouseholdTx, id: Uuid) -> i64 {
        sqlx::query_scalar("SELECT revision FROM m_photos.assets WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn updated_at_of(tx: &mut HouseholdTx, id: Uuid) -> OffsetDateTime {
        sqlx::query_scalar("SELECT updated_at FROM m_photos.assets WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    /// Sets `updated_at` to a past instant, so a write that touched it shows.
    async fn age(tx: &mut HouseholdTx, id: Uuid) -> OffsetDateTime {
        sqlx::query("UPDATE m_photos.assets SET updated_at = '2020-01-01 00:00+00' WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        updated_at_of(tx, id).await
    }

    async fn pair(tx: &mut HouseholdTx, clip: Uuid, still: Option<Uuid>) {
        sqlx::query("UPDATE m_photos.assets SET motion_of = $2 WHERE id = $1")
            .bind(clip)
            .bind(still)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    async fn delete(tx: &mut HouseholdTx, id: Uuid) {
        sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    fn outcome(set: Vec<(Uuid, Uuid)>, cleared: Vec<Uuid>) -> crate::pairing_apply::Outcome {
        crate::pairing_apply::Outcome {
            set,
            cleared,
            skipped: Vec::new(),
            overflow: false,
        }
    }

    const CLIP: New = New {
        kind: "video",
        ..READY
    };

    #[tokio::test]
    async fn settle_queues_eligible_assets_and_removes_the_rest_at_their_revision() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let queue = Arc::new(Queue::default());
        let ids = [(); 5].map(|()| Uuid::now_v7());
        insert(&mut tx, ids[0], &READY).await;
        for (id, state) in ids[1..3].iter().zip(["pending", "failed"]) {
            insert(&mut tx, *id, &New { state, ..READY }).await;
        }
        let trashed = New {
            trashed: true,
            ..READY
        };
        insert(&mut tx, ids[3], &trashed).await;
        insert(&mut tx, ids[4], &CLIP).await;
        pair(&mut tx, ids[4], Some(ids[0])).await;

        settle(&ctx(&queue), &mut tx, &ids).await.unwrap();

        let queued: Vec<Uuid> = {
            let documents = queue.documents.lock().unwrap();
            documents.iter().map(|doc| doc.id.uuid()).collect()
        };
        assert_eq!(queued, [ids[0]]);
        let mut expected = Vec::new();
        for id in &ids[1..] {
            expected.push((*id, revision_of(&mut tx, *id).await));
        }
        let mut removed = queue.removals.lock().unwrap().clone();
        removed.sort();
        expected.sort();
        assert_eq!(removed, expected);
    }

    #[tokio::test]
    async fn pairing_hook_removes_set_clips_and_bumps_and_resubmits_cleared_clips() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let queue = Arc::new(Queue::default());
        let [still, paired, freed] = [(); 3].map(|()| Uuid::now_v7());
        insert(&mut tx, still, &READY).await;
        insert(&mut tx, paired, &CLIP).await;
        insert(&mut tx, freed, &CLIP).await;
        pair(&mut tx, paired, Some(still)).await;
        let paired_at = revision_of(&mut tx, paired).await;
        let freed_at = revision_of(&mut tx, freed).await;
        let stamp = age(&mut tx, freed).await;

        let hook = outcome(vec![(still, paired)], vec![freed]);
        after_pairing(&ctx(&queue), &mut tx, &hook).await.unwrap();

        assert_eq!(*queue.removals.lock().unwrap(), [(paired, paired_at)]);
        assert_eq!(revisions(&queue), [freed_at + 1]);
        assert_eq!(queue.documents.lock().unwrap()[0].id.uuid(), freed);
        assert_eq!(revision_of(&mut tx, freed).await, freed_at + 1);
        assert_eq!(revision_of(&mut tx, paired).await, paired_at);
        assert_eq!(updated_at_of(&mut tx, freed).await, stamp);
    }

    #[tokio::test]
    async fn pair_then_trash_still_then_unpair_makes_clip_searchable_again() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let queue = Arc::new(Queue::default());
        let (still, clip) = (Uuid::now_v7(), Uuid::now_v7());
        insert(&mut tx, still, &READY).await;
        insert(&mut tx, clip, &CLIP).await;
        let at = revision_of(&mut tx, clip).await;
        pair(&mut tx, clip, Some(still)).await;
        let hook = outcome(vec![(still, clip)], vec![]);
        after_pairing(&ctx(&queue), &mut tx, &hook).await.unwrap();
        change(&mut tx, still, "trashed_at = now()").await;
        pair(&mut tx, clip, None).await;

        let hook = outcome(vec![], vec![clip]);
        after_pairing(&ctx(&queue), &mut tx, &hook).await.unwrap();

        assert_eq!(*queue.removals.lock().unwrap(), [(clip, at)]);
        assert_eq!(revisions(&queue), [at + 1]);
    }

    #[tokio::test]
    async fn still_delete_frees_clip_searchable_again_without_touching_updated_at() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let queue = Arc::new(Queue::default());
        let (still, clip) = (Uuid::now_v7(), Uuid::now_v7());
        insert(&mut tx, still, &READY).await;
        let paired = New {
            motion_of: Some(still),
            ..CLIP
        };
        insert(&mut tx, clip, &paired).await;
        let at = revision_of(&mut tx, clip).await;
        let stamp = age(&mut tx, clip).await;
        let bystander = Uuid::now_v7();
        insert(&mut tx, bystander, &READY).await;
        let kept = revision_of(&mut tx, bystander).await;
        delete(&mut tx, still).await;

        free_clips(&ctx(&queue), &mut tx, &[clip, bystander])
            .await
            .unwrap();

        assert_eq!(revisions(&queue), [at + 1]);
        assert_eq!(revision_of(&mut tx, bystander).await, kept);
        assert_eq!(updated_at_of(&mut tx, clip).await, stamp);
    }

    #[tokio::test]
    async fn still_delete_does_not_submit_an_ineligible_freed_clip() {
        let db = migrated().await;
        let mut tx = begin(db.db(), household(db.db(), "home").await).await;
        let queue = Arc::new(Queue::default());
        let (still, clip) = (Uuid::now_v7(), Uuid::now_v7());
        insert(&mut tx, still, &READY).await;
        let trashed = New {
            motion_of: Some(still),
            trashed: true,
            ..CLIP
        };
        insert(&mut tx, clip, &trashed).await;
        delete(&mut tx, still).await;

        free_clips(&ctx(&queue), &mut tx, &[clip]).await.unwrap();

        assert_eq!(revisions(&queue), Vec::<i64>::new());
        let at = revision_of(&mut tx, clip).await;
        assert_eq!(*queue.removals.lock().unwrap(), [(clip, at)]);
    }
}
