//! The routes that read people and faces (photo-intelligence design D12). Whoever asks learns
//! only of people in photos they see, and nothing here says how many others there are.

use std::collections::BTreeSet;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::Method;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::Required;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::principal::PrincipalKind;
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    CoreProblem, FieldError, GlobalId, ModuleCtx, Page, PageRequest, Principal, Problem,
    query_fingerprint,
};
use utoipa::ToSchema;
use uuid::Uuid;

use super::people::may;
use super::people_edit;
use crate::albums_rest::with_etag;
use crate::copies::Listed;
use crate::http::{json_response, problem_response, query_parameter, string_schema};
use crate::intelligence::PhotosStore;

const PEOPLE: &str = "photos.persons";
const FACES: &str = "photos.persons.faces";

/// Someone whose face is in photos.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosPerson {
    /// The global id, `stube:photos:person:<uuid>`.
    pub(super) id: String,
    /// `null` until somebody names them.
    name: Option<String>,
    /// Left out of the list unless it is asked for.
    hidden: bool,
    /// The clearest of their faces that the caller sees.
    pub(super) cover: PhotosFaceInPhoto,
    /// Rises when the name or `hidden` changes, and when others are merged into them.
    pub(super) revision: i64,
}

/// A face and where it is.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosFaceInPhoto {
    /// The global id of the face, `stube:photos:face:<uuid>`.
    face: String,
    /// The global id of the photo, `stube:photos:asset:<uuid>`.
    asset: String,
    #[serde(rename = "box")]
    #[schema(rename = "box")]
    place: PhotosFaceBox,
}

/// The place of a face as parts of the upright picture, from 0 to 1.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosFaceBox {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// One page of people.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosPersonPage {
    /// Those in the most photos first.
    items: Vec<PhotosPerson>,
    /// The cursor of the next page; `null` on the last page.
    next_cursor: Option<String>,
}

/// A face of a person.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosPersonFace {
    /// The global id, `stube:photos:face:<uuid>`.
    id: String,
    /// The global id of the photo, `stube:photos:asset:<uuid>`.
    asset: String,
    #[serde(rename = "box")]
    #[schema(rename = "box")]
    place: PhotosFaceBox,
    /// `auto` when Stube found whose face it is, `manual` when somebody said so.
    assignment: String,
}

/// One page of the faces of a person.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosPersonFacePage {
    /// The clearest first.
    items: Vec<PhotosPersonFace>,
    /// The cursor of the next page; `null` on the last page.
    next_cursor: Option<String>,
}

/// The faces in a photo.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosAssetFaces {
    /// From left to right.
    items: Vec<PhotosAssetFace>,
}

/// A face in a photo.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosAssetFace {
    /// The global id, `stube:photos:face:<uuid>`.
    id: String,
    #[serde(rename = "box")]
    #[schema(rename = "box")]
    place: PhotosFaceBox,
    /// `null` while nobody knows whose face it is.
    person: Option<PhotosFaceOwner>,
}

/// Whose face it is.
#[derive(Debug, Serialize, ToSchema)]
pub(super) struct PhotosFaceOwner {
    /// The global id, `stube:photos:person:<uuid>`.
    id: String,
    /// `null` until somebody names them.
    name: Option<String>,
}

impl From<Page<PhotosPerson>> for PhotosPersonPage {
    fn from(page: Page<PhotosPerson>) -> Self {
        Self {
            items: page.items,
            next_cursor: page.next_cursor,
        }
    }
}

impl From<Page<PhotosPersonFace>> for PhotosPersonFacePage {
    fn from(page: Page<PhotosPersonFace>) -> Self {
        Self {
            items: page.items,
            next_cursor: page.next_cursor,
        }
    }
}

/// Which people to list.
#[derive(Debug, Default, Deserialize)]
pub(super) struct PeopleQuery {
    /// What the name begins with, in any case.
    q: Option<String>,
    #[serde(default)]
    include_hidden: bool,
    cursor: Option<String>,
    limit: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
struct HiddenQuery {
    #[serde(default)]
    include_hidden: bool,
}

/// Where a page of people ended.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct AfterPerson {
    photos: i64,
    id: Uuid,
}

/// Where a page of faces ended.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct AfterFace {
    quality: f32,
    id: Uuid,
}

#[derive(sqlx::FromRow)]
pub(super) struct PersonRow {
    id: Uuid,
    pub(super) name: Option<String>,
    pub(super) hidden: bool,
    pub(super) revision: i64,
    photos: i64,
    face: Uuid,
    asset: Uuid,
    place: Vec<f32>,
}

#[derive(sqlx::FromRow)]
struct FaceRow {
    id: Uuid,
    asset: Uuid,
    place: Vec<f32>,
    assignment: String,
    quality: f32,
}

#[derive(sqlx::FromRow)]
struct OwnedFaceRow {
    id: Uuid,
    place: Vec<f32>,
    person: Option<Uuid>,
    name: Option<String>,
}

/// The local id of the `kind` that the global id `id` names.
pub(super) fn uuid_of(id: &str, kind: &str) -> Option<Uuid> {
    let id = id.parse::<GlobalId>().ok()?;
    (id.module() == crate::MODULE_ID && id.type_name() == kind).then(|| id.uuid())
}

/// The ids of `kind` in `field` of a body, 1 to `most`, each once, in the order they are named.
pub(super) fn distinct(
    ids: &[String],
    field: &str,
    kind: &str,
    most: usize,
) -> Result<Vec<Uuid>, Problem> {
    if ids.is_empty() || ids.len() > most {
        let what = format!("name 1 to {most} of them");
        return Err(Problem::validation([FieldError::new(
            format!("/{field}"),
            what,
        )]));
    }
    let mut known = BTreeSet::new();
    let mut found = Vec::new();
    let mut faults = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        match uuid_of(id, kind) {
            Some(id) if known.insert(id) => found.push(id),
            Some(_) => {}
            None => faults.push(FieldError::new(
                format!("/{field}/{index}"),
                format!("not `stube:photos:{kind}:<uuid>`"),
            )),
        }
    }
    if faults.is_empty() {
        Ok(found)
    } else {
        Err(Problem::validation(faults))
    }
}

/// A face with whose it is.
pub(super) fn face(
    id: Uuid,
    at: &[f32],
    owner: Option<(Uuid, Option<String>)>,
) -> Result<PhotosAssetFace, Problem> {
    let person = match owner {
        Some((person, name)) => Some(PhotosFaceOwner {
            id: global("person", person)?,
            name,
        }),
        None => None,
    };
    Ok(PhotosAssetFace {
        id: global("face", id)?,
        place: place(at)?,
        person,
    })
}

pub(super) fn global(kind: &str, id: Uuid) -> Result<String, Problem> {
    let id = GlobalId::from_parts(crate::MODULE_ID, kind, id);
    Ok(id.map_err(|error| Problem::internal(&error))?.to_string())
}

fn place(place: &[f32]) -> Result<PhotosFaceBox, Problem> {
    match *place {
        [x, y, width, height] => Ok(PhotosFaceBox {
            x,
            y,
            width,
            height,
        }),
        // The table takes no other.
        _ => Err(Problem::core(CoreProblem::Internal)),
    }
}

impl PersonRow {
    pub(super) fn into_person(self) -> Result<PhotosPerson, Problem> {
        Ok(PhotosPerson {
            id: global("person", self.id)?,
            name: self.name,
            hidden: self.hidden,
            cover: PhotosFaceInPhoto {
                face: global("face", self.face)?,
                asset: global("asset", self.asset)?,
                place: place(&self.place)?,
            },
            revision: self.revision,
        })
    }
}

/// Which people [`rows`] reads.
#[derive(Default)]
struct Wanted<'a> {
    only: Option<Uuid>,
    prefix: Option<&'a str>,
    include_hidden: bool,
    after: Option<AfterPerson>,
    limit: i64,
}

/// The people in the photos of `seen`, those in the most photos first. Only these photos are
/// counted: the order would else tell of others.
async fn rows(
    tx: &mut HouseholdTx,
    seen: &Listed,
    wanted: &Wanted<'_>,
) -> Result<Vec<PersonRow>, Problem> {
    let (assets, shown) = seen.seen();
    sqlx::query_as(
        "WITH seen AS (SELECT * FROM unnest($2::uuid[], $3::uuid[]) AS s(asset, shown)), \
           found AS (SELECT f.person_id, count(DISTINCT s.shown) AS photos, \
                       (array_agg(f.id ORDER BY f.quality DESC, f.id))[1] AS face \
                     FROM m_photos.ml_faces f JOIN seen s ON s.asset = f.asset_id \
                     WHERE f.household_id = $1 AND f.person_id IS NOT NULL \
                       AND ($4::uuid IS NULL OR f.person_id = $4) \
                     GROUP BY f.person_id) \
         SELECT p.id, p.name, p.hidden, p.revision, found.photos, found.face, \
           f.asset_id AS asset, f.box AS place \
         FROM found \
         JOIN m_photos.ml_persons p ON p.household_id = $1 AND p.id = found.person_id \
         JOIN m_photos.ml_faces f ON f.household_id = $1 AND f.id = found.face \
         WHERE ($5 OR NOT p.hidden) \
           AND ($6::text IS NULL OR starts_with(lower(p.name), lower($6))) \
           AND ($7::bigint IS NULL OR found.photos < $7 OR (found.photos = $7 AND p.id > $8)) \
         ORDER BY found.photos DESC, p.id LIMIT $9",
    )
    // A kept plan would expect a few photos, not a library.
    .persistent(false)
    .bind(tx.household())
    .bind(assets)
    .bind(shown)
    .bind(wanted.only)
    .bind(wanted.include_hidden)
    .bind(wanted.prefix)
    .bind(wanted.after.map(|after| after.photos))
    .bind(wanted.after.map(|after| after.id))
    .bind(wanted.limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Opens the cursor of `page`, sealed for the same `query` of `op`.
fn after<T: serde::de::DeserializeOwned>(
    ctx: &ModuleCtx,
    principal: &Principal,
    op: &str,
    query: [u8; 32],
    page: &PageRequest,
) -> Result<Option<T>, Problem> {
    let Some(cursor) = page.cursor.as_deref() else {
        return Ok(None);
    };
    let keyset = ctx.cursors().open(principal, op, query, cursor)?;
    serde_json::from_value(keyset)
        .map(Some)
        .map_err(|error| Problem::validation([FieldError::new("/cursor", error.to_string())]))
}

/// Cuts `rows`, which has one more than a page when there is a next one, and seals where the
/// page ends.
fn cut<R, K: Serialize>(
    ctx: &ModuleCtx,
    principal: &Principal,
    op: &str,
    query: [u8; 32],
    rows: &mut Vec<R>,
    limit: u32,
    end: impl Fn(&R) -> K,
) -> Result<Option<String>, Problem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if rows.len() <= limit {
        return Ok(None);
    }
    rows.truncate(limit);
    let Some(last) = rows.last() else {
        return Ok(None);
    };
    let keyset = serde_json::to_value(end(last)).map_err(|error| Problem::internal(&error))?;
    ctx.cursors().seal(principal, op, query, &keyset).map(Some)
}

pub(super) async fn faces_are_on(ctx: &ModuleCtx, scope: &TxScope) -> Result<bool, Problem> {
    Ok(crate::settings::wants(ctx, scope).await?.faces)
}

/// Refuses a link as if there were nothing, and a guest openly: both know what they are.
pub(super) async fn gate(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    permission: &str,
) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    if may(ctx, tx, principal, permission).await? {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

pub(super) async fn list(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    query: &PeopleQuery,
) -> Result<Page<PhotosPerson>, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    gate(ctx, &mut tx, principal, "view").await?;
    if !is_on {
        return Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        });
    }
    if query.q.as_deref().is_some_and(|name| name.contains('\0')) {
        let error = FieldError::new("/q", "must not contain a NUL character");
        return Err(Problem::validation([error]));
    }
    let page = PageRequest {
        cursor: query.cursor.clone(),
        limit: query.limit,
    };
    let filter = serde_json::json!({"q": query.q, "include_hidden": query.include_hidden});
    let filter = query_fingerprint(&filter)?;
    let wanted = Wanted {
        prefix: query.q.as_deref(),
        include_hidden: query.include_hidden,
        after: after(ctx, principal, PEOPLE, filter, &page)?,
        limit: i64::from(page.limit()) + 1,
        ..Wanted::default()
    };
    let (_, seen) = store.seen(&mut tx, principal).await?;
    let mut rows = rows(&mut tx, &seen, &wanted).await?;
    tx.commit().await?;
    let end = |last: &PersonRow| AfterPerson {
        photos: last.photos,
        id: last.id,
    };
    let limit = page.limit();
    let next_cursor = cut(ctx, principal, PEOPLE, filter, &mut rows, limit, end)?;
    let items = rows.into_iter().map(PersonRow::into_person);
    Ok(Page {
        items: items.collect::<Result<_, _>>()?,
        next_cursor,
    })
}

/// `person` as the caller sees them, hidden or not, and the photos the caller sees.
pub(super) async fn find(
    store: &PhotosStore,
    tx: &mut HouseholdTx,
    principal: &Principal,
    is_on: bool,
    person: Uuid,
) -> Result<(PersonRow, std::sync::Arc<Listed>), Problem> {
    if !is_on || !may(store.ctx()?, tx, principal, "view").await? {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let (_, seen) = store.seen(tx, principal).await?;
    Ok((row_of(tx, &seen, person).await?, seen))
}

/// `person` as somebody sees them who sees the photos of `seen`.
pub(super) async fn row_of(
    tx: &mut HouseholdTx,
    seen: &Listed,
    person: Uuid,
) -> Result<PersonRow, Problem> {
    let wanted = Wanted {
        only: Some(person),
        include_hidden: true,
        limit: 1,
        ..Wanted::default()
    };
    let row = rows(tx, seen, &wanted).await?.into_iter().next();
    row.ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

pub(super) async fn read(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
) -> Result<PhotosPerson, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    let (row, _) = find(store, &mut tx, principal, is_on, person).await?;
    tx.commit().await?;
    row.into_person()
}

pub(super) async fn list_faces(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    person: Uuid,
    page: &PageRequest,
) -> Result<Page<PhotosPersonFace>, Problem> {
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = ctx.begin(scope).await?;
    let (_, seen) = find(store, &mut tx, principal, is_on, person).await?;
    let filter = query_fingerprint(&serde_json::json!({"person": person}))?;
    let after: Option<AfterFace> = after(ctx, principal, FACES, filter, page)?;
    let mut rows: Vec<FaceRow> = sqlx::query_as(
        "SELECT id, asset_id AS asset, box AS place, assignment, quality FROM m_photos.ml_faces \
         WHERE household_id = $1 AND person_id = $2 AND asset_id = ANY($3) \
           AND ($4::real IS NULL OR quality < $4 OR (quality = $4 AND id > $5)) \
         ORDER BY quality DESC, id LIMIT $6",
    )
    .persistent(false)
    .bind(tx.household())
    .bind(person)
    .bind(seen.seen().0)
    .bind(after.map(|after| after.quality))
    .bind(after.map(|after| after.id))
    .bind(i64::from(page.limit()) + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let end = |last: &FaceRow| AfterFace {
        quality: last.quality,
        id: last.id,
    };
    let next_cursor = cut(ctx, principal, FACES, filter, &mut rows, page.limit(), end)?;
    let items = rows.into_iter().map(|row| {
        Ok(PhotosPersonFace {
            id: global("face", row.id)?,
            asset: global("asset", row.asset)?,
            place: place(&row.place)?,
            assignment: row.assignment,
        })
    });
    Ok(Page {
        items: items.collect::<Result<_, Problem>>()?,
        next_cursor,
    })
}

/// The faces in a photo that the caller sees, so they may see whose these are too.
pub(super) async fn faces_in(
    store: &PhotosStore,
    scope: &TxScope,
    principal: &Principal,
    asset: Uuid,
    include_hidden: bool,
) -> Result<PhotosAssetFaces, Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let ctx = store.ctx()?;
    let is_on = faces_are_on(ctx, scope).await?;
    let mut tx = crate::assets::open_visible(ctx, scope, principal, asset, include_hidden).await?;
    gate(ctx, &mut tx, principal, "view").await?;
    if !is_on {
        return Ok(PhotosAssetFaces { items: Vec::new() });
    }
    let rows: Vec<OwnedFaceRow> = sqlx::query_as(
        "SELECT f.id, f.box AS place, f.person_id AS person, p.name FROM m_photos.ml_faces f \
         LEFT JOIN m_photos.ml_persons p \
           ON p.household_id = f.household_id AND p.id = f.person_id \
         WHERE f.household_id = $1 AND f.asset_id = $2 ORDER BY f.box[1], f.id",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let items = rows.into_iter().map(|row| {
        face(
            row.id,
            &row.place,
            row.person.map(|person| (person, row.name)),
        )
    });
    Ok(PhotosAssetFaces {
        items: items.collect::<Result<_, Problem>>()?,
    })
}

pub(super) fn routes(store: &PhotosStore) -> Vec<RouteSpec> {
    let route = |path, handler, operation| {
        RouteSpec::new(1, Method::GET, path, handler, operation)
            .with_components(components())
            .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read))
    };
    let people = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        Query(query): Query<PeopleQuery>| {
        let store = people.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            let page = list(&store, &scope, &principal, &query).await?;
            Ok::<_, Problem>(Json(PhotosPersonPage::from(page)))
        }
    };
    let mut routes = vec![route("/persons", get(handler), list_operation())];
    let people = store.clone();
    let handler =
        move |State(_): State<ModuleCtx>, principal: HouseholdPrincipal, Path(id): Path<Uuid>| {
            let store = people.clone();
            async move {
                let scope = TxScope::from_principal(&principal)?;
                let person = read(&store, &scope, &principal, id).await?;
                Ok::<_, Problem>((people_edit::tag(person.revision)?, Json(person)))
            }
        };
    routes.push(route("/persons/{id}", get(handler), read_operation()));
    let people = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        Path(id): Path<Uuid>,
                        Query(page): Query<PageRequest>| {
        let store = people.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            let page = list_faces(&store, &scope, &principal, id, &page).await?;
            Ok::<_, Problem>(Json(PhotosPersonFacePage::from(page)))
        }
    };
    let operation = list_faces_operation();
    routes.push(route("/persons/{id}/faces", get(handler), operation));
    let people = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        Path(id): Path<Uuid>,
                        Query(query): Query<HiddenQuery>| {
        let store = people.clone();
        async move {
            let scope = TxScope::from_principal(&principal)?;
            faces_in(&store, &scope, &principal, id, query.include_hidden)
                .await
                .map(Json)
        }
    };
    let operation = asset_faces_operation();
    routes.push(route("/assets/{id}/faces", get(handler), operation));
    routes.push(super::crop::route(store));
    routes.extend(people_edit::routes(store));
    routes.push(super::people_merge::route(store));
    routes.extend(super::people_correct::routes(store));
    routes.push(super::people_take_off::route(store));
    routes.push(super::people_delete::route(store));
    routes.push(super::people_purge::route(store));
    routes
}

pub(super) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosPerson", PhotosPerson::schema()),
        ("PhotosPersonPage", PhotosPersonPage::schema()),
        ("PhotosPersonFace", PhotosPersonFace::schema()),
        ("PhotosPersonFacePage", PhotosPersonFacePage::schema()),
        ("PhotosFaceInPhoto", PhotosFaceInPhoto::schema()),
        ("PhotosFaceBox", PhotosFaceBox::schema()),
        ("PhotosAssetFaces", PhotosAssetFaces::schema()),
        ("PhotosAssetFace", PhotosAssetFace::schema()),
        ("PhotosFaceOwner", PhotosFaceOwner::schema()),
        (
            "PhotosTakenOffPerson",
            super::people_take_off::PhotosTakenOffPerson::schema(),
        ),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

const NOT_SEEN: &str = "`not-found`: the caller sees no such person, or faces are not recognised";

pub(super) const TOO_LARGE: &str =
    "`library-too-large`: the caller sees more photos than Stube can check";

pub(super) fn id_parameter(description: &str) -> Parameter {
    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.required = Required::True;
    id.description = Some(description.to_owned());
    id.schema = Some(string_schema());
    id
}

pub(super) fn typed_parameter(name: &str, description: &str, of: Type) -> Parameter {
    let mut parameter = query_parameter(name, description);
    parameter.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(of).build()).into());
    parameter
}

fn paged(operation: OperationBuilder) -> OperationBuilder {
    operation
        .parameter(query_parameter(
            "cursor",
            "`next_cursor` of the previous page",
        ))
        .parameter(typed_parameter(
            "limit",
            "The page size, 1 to 200 (default 50)",
            Type::Integer,
        ))
}

fn list_operation() -> Operation {
    let operation = OperationBuilder::new()
        .operation_id(Some("listPersons"))
        .tag("photos")
        .description(Some(
            "The people whose faces are in photos the caller sees, those in the most of these \
             photos first. Empty while the household does not let faces be recognised.",
        ))
        .parameter(query_parameter("q", "What the name begins with"))
        .parameter(typed_parameter(
            "include_hidden",
            "Lists hidden people too",
            Type::Boolean,
        ));
    paged(operation)
        .response(
            "200",
            json_response("One page of people", "PhotosPersonPage"),
        )
        .response(
            "400",
            problem_response(
                "`validation`: a cursor of another list, or a name that cannot be one",
            ),
        )
        .response("403", problem_response("`forbidden`: guests see no people"))
        .response("503", problem_response(TOO_LARGE))
        .build()
}

fn read_operation() -> Operation {
    OperationBuilder::new()
        .operation_id(Some("getPerson"))
        .tag("photos")
        .description(Some(
            "One person, hidden or not. The `ETag` is the revision.",
        ))
        .parameter(id_parameter("The local UUID of the person"))
        .response(
            "200",
            with_etag(json_response("The person", "PhotosPerson")),
        )
        .response("404", problem_response(NOT_SEEN))
        .response("503", problem_response(TOO_LARGE))
        .build()
}

fn list_faces_operation() -> Operation {
    let operation = OperationBuilder::new()
        .operation_id(Some("listPersonFaces"))
        .tag("photos")
        .description(Some(
            "The faces of a person in photos the caller sees, the clearest first.",
        ))
        .parameter(id_parameter("The local UUID of the person"));
    paged(operation)
        .response(
            "200",
            json_response("One page of faces", "PhotosPersonFacePage"),
        )
        .response(
            "400",
            problem_response("`validation`: a cursor of another list"),
        )
        .response("404", problem_response(NOT_SEEN))
        .response("503", problem_response(TOO_LARGE))
        .build()
}

fn asset_faces_operation() -> Operation {
    OperationBuilder::new()
        .operation_id(Some("listAssetFaces"))
        .tag("photos")
        .description(Some(
            "The faces in a photo and whose they are. Empty while the household does not let \
             faces be recognised.",
        ))
        .parameter(id_parameter("The local UUID of the photo"))
        .parameter(typed_parameter(
            "include_hidden",
            "Also for a photo the caller has hidden, after a recent sign-in",
            Type::Boolean,
        ))
        .response("200", json_response("The faces", "PhotosAssetFaces"))
        .response("401", problem_response("Recent authentication is required"))
        .response("403", problem_response("`forbidden`: guests see no faces"))
        .response(
            "404",
            problem_response("`not-found`: the caller sees no such photo, or came by a link"),
        )
        .build()
}
