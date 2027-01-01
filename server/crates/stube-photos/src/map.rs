//! Where the caller's photos were taken: `GET /map/clusters` and `photos_map_clusters`
//! (photos design D10).
//!
//! The photos in a box of the map are grouped by the cells of a grid, and each cell with a
//! photo answers one cluster. They are those of the caller's library that they have not hidden.
//! `GET /map/basemap` is the world to draw them on. It ships with the server and has no tool.

use std::fmt;
use std::sync::LazyLock;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, header};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use stube_sdk::conditional::{ETag, IfNoneMatch};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::language::VARY_BY_LANGUAGE;
use stube_sdk::mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::openapi::openapi::{Components, Content, Required, Response as ApiResponse};
use stube_sdk::principal::Principal;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{Language, ModuleCtx};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::assets::{PhotosAssetPlace, place_of, self_contained};
use crate::copies::{self, Listed};
use crate::http::{
    binary, config, global_asset_id, json_response, problem_response, query_parameter,
};
use crate::library::library_ids;
use crate::lookup::ensure_member;
use crate::place::Stored;

/// The closest zoom; one step doubles the scale, and at 0 the world is one tile wide.
const MAX_ZOOM: u8 = 20;
/// The most cells of the grid that a box may touch, and so the most clusters in an answer.
const MAX_CELLS: f64 = 2000.0;
/// The latitude where the square map of Web Mercator ends.
const MERCATOR_EDGE: f64 = 85.051_128_779_806_59;

/// A box of the map, as `GeoJSON` orders it (RFC 7946, section 5): west, south, east, north, in
/// degrees. One whose west is greater than its east crosses the 180th meridian.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Area {
    pub(crate) west: f64,
    pub(crate) south: f64,
    pub(crate) east: f64,
    pub(crate) north: f64,
}

impl Area {
    /// Reads `west,south,east,north`.
    pub(crate) fn parse(text: &str) -> Result<Self, &'static str> {
        let sides: Vec<f64> = text
            .split(',')
            .map(|side| side.trim().parse())
            .collect::<Result<_, _>>()
            .map_err(|_| "expected four numbers: west,south,east,north")?;
        let &[west, south, east, north] = sides.as_slice() else {
            return Err("expected four numbers: west,south,east,north");
        };
        let longitudes = -180.0..=180.0;
        let latitudes = -90.0..=90.0;
        if !longitudes.contains(&west) || !longitudes.contains(&east) {
            return Err("west and east must lie between -180 and 180");
        }
        if !latitudes.contains(&south) || !latitudes.contains(&north) {
            return Err("south and north must lie between -90 and 90");
        }
        if south > north {
            return Err("south must not be greater than north");
        }
        Ok(Self {
            west,
            south,
            east,
            north,
        })
    }

    /// The grid's cells along each side of the world: `2^(zoom + 2)`, or fewer when the box would
    /// touch more than [`MAX_CELLS`] of them.
    fn cells(&self, zoom: u8) -> f64 {
        let width = if self.west > self.east {
            self.east - self.west + 360.0
        } else {
            self.east - self.west
        } / 360.0;
        let height = mercator(self.south) - mercator(self.north);
        let touched = |cells: f64| ((width * cells).ceil() + 1.0) * ((height * cells).ceil() + 1.0);
        let mut cells = f64::from(1_u32 << (u32::from(zoom) + 2));
        while touched(cells) > MAX_CELLS {
            cells /= 2.0;
        }
        cells
    }
}

impl fmt::Display for Area {
    /// As [`Area::parse`] reads it, to the last digit.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            west,
            south,
            east,
            north,
        } = self;
        write!(f, "{west},{south},{east},{north}")
    }
}

/// How far down the square map a latitude lies, from 0 at the top to 1.
fn mercator(latitude: f64) -> f64 {
    let latitude = latitude.clamp(-MERCATOR_EDGE, MERCATOR_EDGE).to_radians();
    0.5 - (std::f64::consts::FRAC_PI_4 + latitude / 2.0).tan().ln() / std::f64::consts::TAU
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClustersQuery {
    bbox: String,
    zoom: u8,
}

/// The photos in a box of the map, grouped by where they were taken.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosMapClusters {
    /// The biggest first.
    clusters: Vec<PhotosMapCluster>,
}

/// Photos that were taken near each other.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosMapCluster {
    /// The mean position of the photos.
    latitude: f64,
    longitude: f64,
    #[schema(minimum = 1)]
    count: i64,
    /// The smallest box around the photos, `west,south,east,north`, as `bbox` takes it. No photo
    /// of another cluster lies in it.
    area: String,
    cover: PhotosMapCover,
    /// The place that all the photos share: a city, or else only a region or a country.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    place: Option<PhotosAssetPlace>,
}

/// The newest photo of a cluster.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct PhotosMapCover {
    /// The global asset id.
    id: String,
    /// The `v` of its thumbnail's address.
    thumb_v: String,
}

pub(crate) fn components() -> Components {
    let mut components = Components::new();
    for (name, schema) in [
        ("PhotosMapClusters", PhotosMapClusters::schema()),
        ("PhotosMapCluster", PhotosMapCluster::schema()),
        ("PhotosMapCover", PhotosMapCover::schema()),
        ("PhotosAssetPlace", PhotosAssetPlace::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let meta = RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read);
    [
        RouteSpec::new(
            1,
            Method::GET,
            "/map/clusters",
            get(clusters_route),
            clusters_operation(),
        )
        .with_components(components())
        .with_meta(meta.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/map/basemap",
            get(basemap_route),
            basemap_operation(),
        )
        .with_meta(meta),
    ]
}

/// The world map, which changes only with the server.
static BASEMAP: LazyLock<Option<(ETag, &'static [u8])>> = LazyLock::new(|| {
    let world = stube_geo::world()?;
    let hash = blake3::hash(world).to_hex();
    Some((ETag::new(&hash[..16])?, world))
});

fn basemap_operation() -> Operation {
    let mut map = ApiResponse::new(
        "A GeoJSON FeatureCollection with the features land, lakes, borders and places",
    );
    map.content.insert(
        "application/geo+json".to_owned(),
        Content::new(Some(binary())).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("getMapBasemap"))
        .tag("photos")
        .response("200", map)
        .response("304", ApiResponse::new("The map has not changed"))
        .build()
}

async fn basemap_route(
    _: HouseholdPrincipal,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    let (tag, world) = BASEMAP
        .as_ref()
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let kept = [(header::CACHE_CONTROL, "private, max-age=86400")];
    if let Err(failure) = if_none_match.check(tag) {
        return Ok((kept, failure).into_response());
    }
    let kind = [(header::CONTENT_TYPE, "application/geo+json")];
    Ok((tag.clone(), kept, kind, Bytes::from_static(world)).into_response())
}

fn clusters_operation() -> Operation {
    let mut bbox = query_parameter(
        "bbox",
        "The box of the map in degrees: west,south,east,north. West is greater than east when \
         it crosses the 180th meridian",
    );
    bbox.required = Required::True;
    let mut zoom = query_parameter(
        "zoom",
        "0 to 20. The world is 2^(zoom + 2) cells wide, and photos in one cell are one cluster. \
         The cells are larger when the box holds more than 2000 of them",
    );
    zoom.required = Required::True;
    zoom.schema = Some(u8::schema());
    OperationBuilder::new()
        .operation_id(Some("listMapClusters"))
        .tag("photos")
        .parameter(bbox)
        .parameter(zoom)
        .response(
            "200",
            json_response(
                "The photos of the caller's library in the box, by where they were taken",
                "PhotosMapClusters",
            ),
        )
        .response("400", problem_response("The box or the zoom is invalid"))
        .response(
            "403",
            problem_response("Share links cannot see where photos were taken"),
        )
        .response(
            "503",
            problem_response("The visible library exceeds the configured limit"),
        )
        .build()
}

/// `photos_map_clusters`: the same clusters as `GET /map/clusters`, over the same service.
pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "map_clusters",
        "Show where photos were taken",
        "Groups the photos and videos of the caller's library that lie in a box of the map by \
         where they were taken: how many, the city, region or country they share, and the newest \
         one. Photos without a location, and those the caller has hidden, are left out. For the \
         whole world use bbox `-180,-90,180,90` with zoom 2; for the photos of one cluster use \
         its `area` as the box with a greater zoom.",
    )
    .title_in("de", "Zeigen, wo Fotos aufgenommen wurden")
    .input_schema(serde_json::json!({
        "type": "object",
        "properties": {
            "bbox": {
                "type": "string",
                "description": "The box in degrees: `west,south,east,north`. West is greater than east when it crosses the 180th meridian.",
            },
            "zoom": {
                "type": "integer",
                "minimum": 0,
                "maximum": MAX_ZOOM,
                "description": "How finely to group: 2 by parts of continents, 8 by towns, 14 by streets.",
            },
        },
        "required": ["bbox", "zoom"],
        "additionalProperties": false,
    }))
    .output_schema(self_contained("PhotosMapClusters", components()))
    .annotations(ToolAnnotations::new(true, false, true, false))
    // Numbers, ids the server made and place names of the shipped data.
    .output_trust(OutputTrust::Trusted)
    .rest_counterpart("GET", "/map/clusters")
    .build()
}

pub(crate) async fn call_tool(
    ctx: &ModuleCtx,
    tool: &dyn ToolCallCtx,
    args: serde_json::Value,
) -> Result<serde_json::Value, Problem> {
    let query: ClustersQuery = serde_json::from_value(args)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    // A tool gets English, as it does in the details of a photo.
    let found = clusters(
        ctx,
        tool.scope(),
        tool.principal(),
        &query,
        Language::English,
    )
    .await?;
    serde_json::to_value(found).map_err(|error| Problem::internal(&error))
}

async fn clusters_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Query(query): Query<ClustersQuery>,
    asked: HeaderMap,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(&principal)?;
    let language = ctx.reader_language(&principal, &asked).await;
    let found = clusters(&ctx, &scope, &principal, &query, language).await?;
    Ok((VARY_BY_LANGUAGE, Json(found)).into_response())
}

#[derive(sqlx::FromRow)]
struct ClusterRow {
    count: i64,
    latitude: f64,
    longitude: f64,
    west: f64,
    south: f64,
    east: f64,
    north: f64,
    city: Option<String>,
    region: Option<String>,
    country: Option<String>,
    cover: Uuid,
    geoname: Option<i32>,
    thumb_v: String,
}

/// SQL: whether `a` was taken in the box of these four parameters.
macro_rules! in_area {
    ($west:literal, $south:literal, $east:literal, $north:literal) => {
        concat!(
            "a.latitude BETWEEN ",
            $south,
            " AND ",
            $north,
            " AND CASE WHEN ",
            $west,
            " <= ",
            $east,
            " THEN a.longitude BETWEEN ",
            $west,
            " AND ",
            $east,
            " ELSE a.longitude >= ",
            $west,
            " OR a.longitude <= ",
            $east,
            " END"
        )
    };
}

/// SQL: the value of a column that all rows of the group have, or null.
macro_rules! shared {
    ($column:literal) => {
        concat!(
            "CASE WHEN count(",
            $column,
            ") = count(*) AND min(",
            $column,
            ") = max(",
            $column,
            ") THEN min(",
            $column,
            ") END"
        )
    };
}

/// Those of `listed` that were taken in `area`.
pub(crate) async fn listed_in(
    tx: &mut HouseholdTx,
    listed: &Listed,
    area: Area,
) -> Result<Listed, Problem> {
    let ids: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT a.id FROM m_photos.assets a WHERE a.id = ANY($1::uuid[]) AND ",
        in_area!("$2", "$3", "$4", "$5")
    ))
    .bind(&listed.ids)
    .bind(area.west)
    .bind(area.south)
    .bind(area.east)
    .bind(area.north)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(listed.only(&ids))
}

async fn clusters(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    query: &ClustersQuery,
    language: Language,
) -> Result<PhotosMapClusters, Problem> {
    ensure_member(principal)?;
    let area = Area::parse(&query.bbox)
        .map_err(|detail| Problem::validation([FieldError::new("/bbox", detail)]))?;
    if query.zoom > MAX_ZOOM {
        return Err(Problem::validation([FieldError::new(
            "/zoom",
            "must lie between 0 and 20",
        )]));
    }
    let authz = ctx.authz()?;
    let mut tx = ctx.begin(scope).await?;
    let ids = library_ids(&mut tx, authz, principal, config(ctx)?.max_library_set).await?;
    let listed = copies::listed(&mut tx, authz, principal, &ids).await?;
    let rows: Vec<ClusterRow> = sqlx::query_as(concat!(
        "WITH located AS ( \
           SELECT a.id, a.household_id, a.taken_local, a.latitude, a.longitude, a.place_city, \
             a.place_region, a.place_country, \
             floor((a.longitude + 180) / 360 * $7) AS x, \
             floor((0.5 - ln(tan(pi() / 4 \
               + radians(greatest(-$8, least($8, a.latitude))) / 2)) / (2 * pi())) * $7) AS y \
           FROM unnest($1::uuid[], $2::bool[]) AS visible(id, hidden) \
           JOIN m_photos.assets a ON a.id = visible.id \
           WHERE NOT visible.hidden AND a.trashed_at IS NULL AND ",
        in_area!("$3", "$4", "$5", "$6"),
        " ), cells AS ( \
           SELECT household_id, count(*) AS count, \
             avg(latitude) AS latitude, avg(longitude) AS longitude, \
             min(longitude) AS west, min(latitude) AS south, \
             max(longitude) AS east, max(latitude) AS north, ",
        shared!("place_city"),
        " AS city, ",
        shared!("place_region"),
        " AS region, ",
        shared!("place_country"),
        " AS country, \
             (array_agg(id ORDER BY taken_local DESC, id DESC))[1] AS cover \
           FROM located GROUP BY household_id, x, y \
         ) \
         SELECT c.count, c.latitude, c.longitude, c.west, c.south, c.east, c.north, c.city, \
           c.region, c.country, c.cover, a.place_geoname AS geoname, \
           COALESCE((SELECT LEFT(d.blob_hash, 12) FROM m_photos.derivatives d \
                     WHERE d.household_id = a.household_id AND d.asset_id = a.id \
                       AND d.variant = 'thumb' ORDER BY d.format LIMIT 1), a.revision::text) \
             AS thumb_v \
         FROM cells c \
         JOIN m_photos.assets a ON a.household_id = c.household_id AND a.id = c.cover \
         ORDER BY c.count DESC, c.cover"
    ))
    .bind(&listed.ids)
    .bind(&listed.hidden)
    .bind(area.west)
    .bind(area.south)
    .bind(area.east)
    .bind(area.north)
    .bind(area.cells(query.zoom))
    .bind(MERCATOR_EDGE)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let clusters = rows
        .into_iter()
        .map(|row| cluster_of(row, language))
        .collect::<Result<_, _>>()?;
    Ok(PhotosMapClusters { clusters })
}

fn cluster_of(row: ClusterRow, language: Language) -> Result<PhotosMapCluster, Problem> {
    let cover = global_asset_id(row.cover)?;
    let area = Area {
        west: row.west,
        south: row.south,
        east: row.east,
        north: row.north,
    };
    // The cover's place has every part that all the photos share, so its id names those.
    let shared = Stored {
        city: row.city,
        region: row.region,
        country: row.country,
        geoname: row.geoname,
    };
    Ok(PhotosMapCluster {
        latitude: row.latitude,
        longitude: row.longitude,
        count: row.count,
        area: area.to_string(),
        cover: PhotosMapCover {
            id: cover.to_string(),
            thumb_v: row.thumb_v,
        },
        place: place_of(shared, language),
    })
}

#[cfg(test)]
mod tests {
    use http::StatusCode;
    use serde_json::{Value, json};
    use stube_db::Db;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::principal::Jti;
    use stube_sdk::{GlobalId, HouseholdId, Principal};
    use uuid::Uuid;

    use super::{Area, mercator};
    use crate::http::tests::{asset, gateway_app, get_with_auth};
    use crate::test_support::{begin, engine, household, member, migrated, through_album};

    const WORLD: &str = "-180,-90,180,90";
    const MUNICH: (f64, f64) = (48.1374, 11.5755);
    const ROME: (f64, f64) = (41.9028, 12.4964);
    const SYDNEY: (f64, f64) = (-33.8688, 151.2093);

    /// A photo of `owner` taken on `day` of July 2026 at `at`, with its place as it is stored.
    async fn taken(db: &Db, home: HouseholdId, owner: &Principal, day: u8, at: (f64, f64)) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = asset(
            &mut tx,
            owner,
            Uuid::now_v7(),
            &format!("2026-07-{day:02} 10:00:00"),
        )
        .await;
        let place = crate::place::find(at.0, at.1);
        sqlx::query(
            "UPDATE m_photos.assets SET latitude = $2, longitude = $3, place_city = $4, \
             place_region = $5, place_country = $6, place_geoname = $7 WHERE id = $1",
        )
        .bind(id)
        .bind(at.0)
        .bind(at.1)
        .bind(place.city)
        .bind(place.region)
        .bind(place.country)
        .bind(place.geoname)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn asked(db: &Db, who: &Principal, query: &str) -> (StatusCode, Value) {
        let app = gateway_app(db, who.clone());
        let uri = format!("/api/photos/v1/map/clusters?{query}");
        let (status, _, body) = get_with_auth(&app, &uri, None, Some("timeline-test")).await;
        (status, body)
    }

    async fn clusters(db: &Db, who: &Principal, bbox: &str, zoom: u8) -> Vec<Value> {
        let (status, body) = asked(db, who, &format!("bbox={bbox}&zoom={zoom}")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["clusters"].as_array().unwrap().clone()
    }

    fn counts(clusters: &[Value]) -> Vec<i64> {
        clusters
            .iter()
            .map(|cluster| cluster["count"].as_i64().unwrap())
            .collect()
    }

    #[test]
    fn a_box_reads_back_to_the_last_digit() {
        let text = "-0.1,48.137154,11.575382000000001,90";
        assert_eq!(Area::parse(text).unwrap().to_string(), text);
    }

    #[test]
    fn a_big_box_gets_a_coarser_grid_and_a_small_one_the_grid_asked_for() {
        let world = Area::parse(WORLD).unwrap();
        assert!((world.cells(2) - 16.0).abs() < f64::EPSILON);
        assert!((world.cells(20) - 32.0).abs() < f64::EPSILON);
        let street = Area::parse("11.57,48.13,11.58,48.14").unwrap();
        assert!((street.cells(16) - 262_144.0).abs() < f64::EPSILON);
        assert!(mercator(90.0).abs() < 1e-9 && (mercator(-90.0) - 1.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn world_counts_sum() {
        let db = migrated().await;
        let home = household(db.db(), "Travellers").await;
        let alice = member(db.db(), home, "owner").await;
        taken(db.db(), home, &alice, 1, MUNICH).await;
        let newest = taken(db.db(), home, &alice, 3, (48.15, 11.58)).await;
        taken(db.db(), home, &alice, 2, SYDNEY).await;
        // At the pole, past the edge of the square map, and one without a position.
        taken(db.db(), home, &alice, 4, (-90.0, 180.0)).await;
        let mut tx = begin(db.db(), home).await;
        asset(&mut tx, &alice, Uuid::now_v7(), "2026-07-05 10:00:00").await;
        tx.commit().await.unwrap();

        let found = clusters(db.db(), &alice, WORLD, 2).await;

        assert_eq!(counts(&found), [2, 1, 1]);
        let munich = &found[0];
        assert!((munich["latitude"].as_f64().unwrap() - 48.1437).abs() < 1e-6);
        assert_eq!(munich["area"], "11.5755,48.1374,11.58,48.15");
        assert_eq!(
            munich["cover"]["id"],
            format!("stube:photos:asset:{newest}")
        );
        assert_eq!(munich["cover"]["thumb_v"], "1");
        assert_eq!(
            munich["place"],
            json!({
                "city": "Munich", "region": "Bavaria", "country": "DE", "country_name": "Germany"
            })
        );
    }

    #[tokio::test]
    async fn a_cluster_is_named_by_what_its_photos_share() {
        let db = migrated().await;
        let home = household(db.db(), "Shared place").await;
        let alice = member(db.db(), home, "owner").await;
        taken(db.db(), home, &alice, 1, MUNICH).await;
        // Nuremberg: the same region, and with Rome not even the same country.
        taken(db.db(), home, &alice, 2, (49.4521, 11.0767)).await;

        let bavaria = clusters(db.db(), &alice, WORLD, 2).await;
        taken(db.db(), home, &alice, 3, ROME).await;
        let both = clusters(db.db(), &alice, WORLD, 0).await;

        assert_eq!(counts(&bavaria), [2]);
        assert_eq!(bavaria[0]["place"]["city"], Value::Null);
        assert_eq!(bavaria[0]["place"]["region"], "Bavaria");
        assert_eq!(counts(&both), [3]);
        assert_eq!(both[0].get("place"), None);
    }

    /// A closer look at a cluster's own area finds its photos and no others.
    #[tokio::test]
    async fn street_level_splits_a_cluster_and_keeps_its_photos() {
        let db = migrated().await;
        let home = household(db.db(), "Street").await;
        let alice = member(db.db(), home, "owner").await;
        for (day, at) in [(1, MUNICH), (2, (48.1390, 11.5802)), (3, SYDNEY)] {
            taken(db.db(), home, &alice, day, at).await;
        }

        let far = clusters(db.db(), &alice, WORLD, 4).await;
        let near = clusters(db.db(), &alice, far[0]["area"].as_str().unwrap(), 18).await;

        assert_eq!(counts(&far), [2, 1]);
        assert_eq!(counts(&near), [1, 1]);
        for cluster in &near {
            assert_ne!(cluster["latitude"].as_f64().unwrap(), SYDNEY.0);
        }
    }

    #[tokio::test]
    async fn antimeridian_box() {
        let db = migrated().await;
        let home = household(db.db(), "Fiji").await;
        let alice = member(db.db(), home, "owner").await;
        for (day, longitude) in [(1, 178.4), (2, -179.9), (3, 12.0)] {
            taken(db.db(), home, &alice, day, (-17.0, longitude)).await;
        }

        let found = clusters(db.db(), &alice, "170,-20,-170,0", 6).await;

        let mut longitudes: Vec<f64> = found
            .iter()
            .map(|cluster| cluster["longitude"].as_f64().unwrap())
            .collect();
        longitudes.sort_by(f64::total_cmp);
        assert_eq!(longitudes, [-179.9, 178.4]);
    }

    #[tokio::test]
    async fn private_location_excluded() {
        let db = migrated().await;
        let home = household(db.db(), "Private").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let elsewhere = household(db.db(), "Elsewhere").await;
        let stranger = member(db.db(), elsewhere, "owner").await;
        let in_album = taken(db.db(), home, &alice, 1, MUNICH).await;
        taken(db.db(), home, &alice, 2, ROME).await;
        taken(db.db(), elsewhere, &stranger, 3, MUNICH).await;
        taken(db.db(), home, &bob, 4, (52.52, 13.405)).await;
        // An album lets Bob look at the photo, but it is not in his library.
        let mut tx = begin(db.db(), home).await;
        engine()
            .write(&mut tx, &alice, &through_album(in_album, &bob), &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let found = clusters(db.db(), &bob, WORLD, 2).await;

        assert_eq!(counts(&found), [1]);
        assert_eq!(found[0]["place"]["city"], "Berlin");
    }

    #[tokio::test]
    async fn a_hidden_or_trashed_photo_is_in_no_cluster() {
        let db = migrated().await;
        let home = household(db.db(), "Hidden").await;
        let alice = member(db.db(), home, "owner").await;
        let hidden = taken(db.db(), home, &alice, 1, MUNICH).await;
        let trashed = taken(db.db(), home, &alice, 2, MUNICH).await;
        let archived = taken(db.db(), home, &alice, 3, ROME).await;
        let mut tx = begin(db.db(), home).await;
        for (id, flag) in [(hidden, true), (archived, false)] {
            sqlx::query(
                "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
                 hidden, archived) VALUES (core.current_household(), $1, $2, $3, NOT $3)",
            )
            .bind(id)
            .bind(alice.account_id().unwrap().uuid())
            .bind(flag)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let found = clusters(db.db(), &alice, WORLD, 2).await;

        assert_eq!(counts(&found), [1]);
        assert_eq!(found[0]["place"]["city"], "Rome");
    }

    #[tokio::test]
    async fn invalid_box_is_validation_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Invalid").await;
        let alice = member(db.db(), home, "owner").await;
        for query in [
            "bbox=0,10,1,-10&zoom=2",
            "bbox=0,0,1&zoom=2",
            "bbox=0,0,1,nan&zoom=2",
            "bbox=0,0,181,1&zoom=2",
            "bbox=0,0,1,1&zoom=21",
        ] {
            let (status, body) = asked(db.db(), &alice, query).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
            assert_eq!(body["type"], "urn:stube:problem:validation", "{query}");
        }
        let (status, _) = asked(db.db(), &alice, "zoom=2").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn link_principal_is_403_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Link").await;
        let owner = member(db.db(), home, "owner").await;
        let id = taken(db.db(), home, &owner, 1, MUNICH).await;
        let link = Uuid::now_v7();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(id)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db.db(), home).await;
        let seen = [TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/asset", id),
            "viewer",
            SubjectRef::new("core/link", link),
        ))];
        engine().write(&mut tx, &owner, &seen, &[]).await.unwrap();
        tx.commit().await.unwrap();
        let visitor = Principal::mint_link(
            GlobalId::from_parts("core", "link", link).unwrap(),
            home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );

        let (status, body) = asked(db.db(), &visitor, &format!("bbox={WORLD}&zoom=2")).await;

        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn basemap_is_served_and_revalidated() {
        let db = migrated().await;
        let home = household(db.db(), "World").await;
        let app = gateway_app(db.db(), member(db.db(), home, "owner").await);
        let uri = "/api/photos/v1/map/basemap";
        let bearer = Some("timeline-test");

        let request = http::Request::get(uri).header("authorization", "Bearer timeline-test");
        let request = request.body(axum::body::Body::empty()).unwrap();
        let response = tower::ServiceExt::oneshot(app.clone(), request)
            .await
            .unwrap();
        let tag = response.headers()["etag"].to_str().unwrap().to_owned();
        let (again, headers, _) = get_with_auth(&app, uri, Some(&tag), bearer).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "application/geo+json");
        let map = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(map.starts_with(b"{\"type\":\"FeatureCollection\""));
        assert_eq!(again, StatusCode::NOT_MODIFIED);
        assert_eq!(headers["etag"], tag);
    }

    #[tokio::test]
    async fn basemap_needs_a_sign_in() {
        let db = migrated().await;
        let home = household(db.db(), "Nobody's world").await;
        let app = gateway_app(db.db(), member(db.db(), home, "owner").await);

        let (status, _, body) = get_with_auth(&app, "/api/photos/v1/map/basemap", None, None).await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["type"], "urn:stube:problem:unauthenticated");
    }

    #[tokio::test]
    async fn unauthenticated_is_401_problem() {
        let db = migrated().await;
        let home = household(db.db(), "Nobody").await;
        let app = gateway_app(db.db(), member(db.db(), home, "owner").await);
        let uri = format!("/api/photos/v1/map/clusters?bbox={WORLD}&zoom=2");

        let (status, _, body) = get_with_auth(&app, &uri, None, None).await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["type"], "urn:stube:problem:unauthenticated");
    }

    /// The photos the timeline lists for `query`, over all its months.
    async fn timeline(db: &Db, who: &Principal, query: &str) -> Vec<String> {
        let app = gateway_app(db, who.clone());
        let base = "/api/photos/v1/timeline/buckets";
        let bearer = Some("timeline-test");
        let (status, _, list) = get_with_auth(&app, &format!("{base}?{query}"), None, bearer).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        let mut found = Vec::new();
        for bucket in list["buckets"].as_array().unwrap() {
            let uri = format!("{base}/{}?{query}", bucket["key"].as_str().unwrap());
            let (_, _, month) = get_with_auth(&app, &uri, None, bearer).await;
            let items = month["items"].as_array().unwrap();
            assert_eq!(bucket["count"], items.len());
            found.extend(
                items
                    .iter()
                    .map(|item| item["id"].as_str().unwrap().to_owned()),
            );
        }
        found
    }

    #[tokio::test]
    async fn a_cluster_area_lists_the_photos_taken_in_it() {
        let db = migrated().await;
        let home = household(db.db(), "Area").await;
        let alice = member(db.db(), home, "owner").await;
        let bob = member(db.db(), home, "member").await;
        let first = taken(db.db(), home, &alice, 1, MUNICH).await;
        let second = taken(db.db(), home, &alice, 2, (48.1390, 11.5802)).await;
        taken(db.db(), home, &alice, 3, SYDNEY).await;
        taken(db.db(), home, &bob, 4, (48.1380, 11.5780)).await;
        let found = clusters(db.db(), &alice, WORLD, 2).await;
        let area = found[0]["area"].as_str().unwrap();

        let photos = timeline(db.db(), &alice, &format!("bbox={area}")).await;

        assert_eq!(counts(&found), [2, 1]);
        assert_eq!(
            photos,
            [second, first].map(|id| format!("stube:photos:asset:{id}"))
        );
        // Across the 180th meridian too, and nothing of hers for Bob.
        let pacific = timeline(db.db(), &alice, "bbox=150,-40,-170,0").await;
        assert_eq!(pacific.len(), 1);
        assert_eq!(
            timeline(db.db(), &bob, "bbox=150,-40,-170,0").await.len(),
            0
        );
    }

    #[tokio::test]
    async fn an_area_takes_no_view_and_no_person() {
        let db = migrated().await;
        let home = household(db.db(), "Area and view").await;
        let app = gateway_app(db.db(), member(db.db(), home, "owner").await);
        for query in [
            "bbox=0,0,1,1&view=archive",
            "bbox=0,0,1,1&person=stube:photos:person:0190a0b0-0000-7000-8000-000000000000",
            "bbox=0,0,1",
        ] {
            let uri = format!("/api/photos/v1/timeline/buckets?{query}");
            let (status, _, body) = get_with_auth(&app, &uri, None, Some("timeline-test")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
            assert_eq!(body["errors"][0]["pointer"], "/bbox", "{query}: {body}");
        }
    }
}
