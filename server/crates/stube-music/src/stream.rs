//! `GET` and `HEAD /tracks/{id}/stream` (music design D8): a track's original bytes, with a
//! strong `ETag`, under the headers that keep a stored file from running in the shell's
//! origin.
//!
//! MCP parity exemption: audio bytes say nothing to an agent, which gets the track's
//! metadata and web deep link instead. `ParityExemption` names a tool without a route, so it
//! cannot record this.

use axum::body::Body;
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG};
use http::{HeaderMap, HeaderName, HeaderValue, Method};
use stube_sdk::blobs::ByteRange;
use stube_sdk::conditional::ETag;
use stube_sdk::content::ContentRead;
use stube_sdk::db::sqlx;
use stube_sdk::http::{HouseholdPrincipal, IdPath};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use stube_sdk::openapi::openapi::{Content, Response as ApiResponse, ResponseBuilder};
use stube_sdk::route::RouteMeta;
use stube_sdk::{CoreProblem, GlobalId, ModuleCtx, Principal, Problem, RouteSpec, TxScope};
use uuid::Uuid;

stube_sdk::id_kind!(Track, "music", "track");

/// The columns of a track that a stream needs.
struct Source {
    file: GlobalId,
    mime: String,
}

/// Answers a `GET` or `HEAD` for the bytes of track `id`.
///
/// # Errors
///
/// `not-found` for a missing, trashed or invisible track, and
/// [`crate::content::SOURCE_UNAVAILABLE`] for an offline mount.
pub async fn respond(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    method: &Method,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let source = source(ctx, principal, &scope, id).await?;
    let read = crate::content::read(ctx, &scope, &source.file, ByteRange::Full).await?;
    content_response(method, &source, read)
}

/// The track's source file, once the caller may view the track.
async fn source(
    ctx: &ModuleCtx,
    principal: &Principal,
    scope: &TxScope,
    id: Uuid,
) -> Result<Source, Problem> {
    let mut tx = ctx.begin(scope).await?;
    crate::http::require_track_view(ctx, &mut tx, principal, id).await?;
    let (file, mime) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT file_id,mime FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id=$1 AND trashed_at IS NULL",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    tx.commit().await?;
    Ok(Source {
        file: GlobalId::from_parts("files", "file", file)
            .map_err(|error| Problem::internal(&error))?,
        mime,
    })
}

/// The entity tag of an original, `"c-<content etag>"` (design D8).
fn strong_tag(etag: &str) -> Result<ETag, Problem> {
    ETag::new(format!("c-{}", etag.trim_matches('"')))
        .ok_or_else(|| Problem::core(CoreProblem::Internal))
}

fn content_response(
    method: &Method,
    source: &Source,
    read: ContentRead,
) -> Result<Response, Problem> {
    let tag = strong_tag(&read.meta.etag)?;
    let length = read.range.end - read.range.start;
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from_stream(read.body)
    };
    let mut answer = Response::new(body);
    let headers = answer.headers_mut();
    headers.insert(ETAG, tag.header_value());
    headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&source.mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    safety(headers);
    Ok(answer)
}

/// The headers that keep a stored file out of the shell's origin, as Files sends them, and
/// revalidation on every use so that a revoked caller's cache asks again.
fn safety(headers: &mut HeaderMap) {
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; media-src 'self'"),
    );
    headers.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
}

async fn stream_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Track>,
    method: Method,
) -> Result<Response, Problem> {
    respond(&ctx, &principal, id.uuid(), &method).await
}

/// The stream routes of `/api/music/v1`; the gateway's `music:read` scope applies.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    [
        (Method::GET, "streamTrack"),
        (Method::HEAD, "headTrackStream"),
    ]
    .into_iter()
    .map(|(method, operation_id)| {
        let meta = RouteMeta::rest(&method).streaming();
        RouteSpec::new(
            1,
            method,
            "/tracks/{id}/stream",
            get(stream_route),
            operation(operation_id),
        )
        .with_meta(meta)
    })
    .collect()
}

fn operation(operation_id: &str) -> stube_sdk::openapi::openapi::path::Operation {
    let audio = |description: &str| {
        ResponseBuilder::new()
            .description(description)
            .content("application/octet-stream", Content::new(Some(binary())))
            .build()
    };
    OperationBuilder::new()
        .operation_id(Some(operation_id))
        .tag("music")
        .description(Some("The track's original bytes, with a strong ETag."))
        .parameter(crate::http::id_parameter("track"))
        .response("200", audio("The whole track"))
        .response(
            "404",
            ApiResponse::new("The track is missing or not visible"),
        )
        .response("503", ApiResponse::new("The source is unavailable"))
        .build()
}

fn binary() -> Schema {
    Schema::Object(
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::response::Response;
    use http::header::{
        CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, RETRY_AFTER,
    };
    use http::{HeaderName, HeaderValue, Method, StatusCode};
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::route::ScopeLevel;
    use stube_sdk::{GlobalId, HouseholdId, Principal};
    use uuid::Uuid;

    use super::{respond, routes};
    use crate::music_test_common as common;

    const AUDIO: &[u8] = b"0123456789abcdef";

    struct Fixture {
        db: TestDb,
        household: HouseholdId,
        owner: Principal,
        caller: Principal,
        files: common::Files,
        world: common::World,
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Streaming").await;
        let owner = common::member(db.db(), household, "owner").await;
        let caller = common::member(db.db(), household, "member").await;
        let files = common::Files::default();
        let world = common::world(db.db(), &files);
        Fixture {
            db,
            household,
            owner,
            caller,
            files,
            world,
        }
    }

    /// A track over `file`, which `caller` may view when `visible`.
    async fn seed(fixture: &Fixture, file: &GlobalId, name: &str, visible: bool) -> Uuid {
        let track = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,\
              file_name,state,title,sort_title,title_key) \
             VALUES (core.current_household(),$1,$2,1,$3,$4,16,'audio/flac','Music',$5,\
                     'indexed','Moss','moss','moss')",
        )
        .bind(track)
        .bind(file.uuid())
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
        let mut tuples = vec![TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", track),
            "source",
            SubjectRef::new("files/file", file.uuid()),
        ))];
        if visible {
            tuples.push(TupleWrite::permanent(viewer(fixture, file)));
        }
        common::engine()
            .write(&mut tx, &fixture.owner, &tuples, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        track
    }

    fn viewer(fixture: &Fixture, file: &GlobalId) -> TupleKey {
        TupleKey::new(
            ObjectRef::new("files/file", file.uuid()),
            "viewer",
            SubjectRef::new("core/account", fixture.caller.account_id().unwrap().uuid()),
        )
    }

    async fn track(fixture: &Fixture) -> Uuid {
        let file = fixture.files.managed(fixture.household, AUDIO);
        seed(fixture, &file, "Moss.flac", true).await
    }

    /// What the route answers, a problem included.
    async fn ask(fixture: &Fixture, principal: &Principal, id: Uuid, method: Method) -> Response {
        respond(&fixture.world.music, principal, id, &method)
            .await
            .unwrap_or_else(axum::response::IntoResponse::into_response)
    }

    async fn get(fixture: &Fixture, id: Uuid) -> Response {
        ask(fixture, &fixture.caller, id, Method::GET).await
    }

    fn header(response: &Response, name: HeaderName) -> &str {
        response.headers()[name].to_str().unwrap()
    }

    async fn body(response: Response) -> Vec<u8> {
        to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec()
    }

    async fn problem_type(response: Response) -> String {
        let value: serde_json::Value = serde_json::from_slice(&body(response).await).unwrap();
        value["type"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn full_request_has_length_and_safe_headers() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let response = get(&fixture, id).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, CONTENT_LENGTH), "16");
        assert_eq!(header(&response, CONTENT_TYPE), "audio/flac");
        assert_eq!(header(&response, CACHE_CONTROL), "private, no-cache");
        assert_eq!(header(&response, ETAG), "\"c-v1\"");
        assert_eq!(
            response.headers()["x-content-type-options"],
            HeaderValue::from_static("nosniff")
        );
        assert!(header(&response, CONTENT_SECURITY_POLICY).starts_with("sandbox"));
        assert_eq!(
            response.headers()["cross-origin-resource-policy"],
            HeaderValue::from_static("same-origin")
        );
        assert_eq!(body(response).await, AUDIO);
    }

    #[tokio::test]
    async fn head_answers_the_headers_without_a_body() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let response = ask(&fixture, &fixture.caller, id, Method::HEAD).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, CONTENT_LENGTH), "16");
        assert_eq!(body(response).await, b"");
    }

    #[tokio::test]
    async fn invisible_track_reads_no_bytes() {
        let fixture = fixture().await;
        let file = fixture.files.managed(fixture.household, AUDIO);
        let hidden = seed(&fixture, &file, "Hidden.flac", false).await;

        let response = get(&fixture, hidden).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(problem_type(response).await, "urn:stube:problem:not-found");
        assert_eq!(fixture.files.served(), 0);
    }

    #[tokio::test]
    async fn another_household_cannot_stream_the_track() {
        let fixture = fixture().await;
        let id = track(&fixture).await;
        let other = common::household(fixture.db.db(), "Elsewhere").await;
        let stranger = common::member(fixture.db.db(), other, "owner").await;

        let response = ask(&fixture, &stranger, id, Method::GET).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(fixture.files.served(), 0);
    }

    #[tokio::test]
    async fn revoked_access_stops_the_next_request() {
        let fixture = fixture().await;
        let file = fixture.files.managed(fixture.household, AUDIO);
        let id = seed(&fixture, &file, "Moss.flac", true).await;
        assert_eq!(get(&fixture, id).await.status(), StatusCode::OK);

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        common::engine()
            .write(&mut tx, &fixture.owner, &[], &[viewer(&fixture, &file)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let served = fixture.files.served();

        let response = get(&fixture, id).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(fixture.files.served(), served);
    }

    #[tokio::test]
    async fn trashed_track_is_not_found() {
        let fixture = fixture().await;
        let id = track(&fixture).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.tracks SET trashed_at=now() WHERE id=$1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let response = get(&fixture, id).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn offline_source_is_503_with_retry_after() {
        let fixture = fixture().await;
        let file = fixture.files.offline(fixture.household);
        let id = seed(&fixture, &file, "Moss.flac", true).await;

        let response = get(&fixture, id).await;

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(header(&response, RETRY_AFTER), "30");
        assert_eq!(
            problem_type(response).await,
            "urn:stube:problem:music:source-unavailable"
        );
    }

    #[tokio::test]
    async fn streaming_records_no_play() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let response = get(&fixture, id).await;
        assert_eq!(body(response).await, AUDIO);

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let plays: i64 = sqlx::query_scalar("SELECT count(*) FROM m_music.plays")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(plays, 0);
    }

    #[test]
    fn stream_is_registered_for_get_and_head_with_the_read_scope() {
        let routes = routes();
        for method in [Method::GET, Method::HEAD] {
            let route = routes
                .iter()
                .find(|route| route.method == method && route.path == "/tracks/{id}/stream")
                .unwrap_or_else(|| panic!("{method} stream route"));
            assert!(route.meta.streaming);
            assert_eq!(route.meta.scope, ScopeLevel::Read);
        }
    }
}
