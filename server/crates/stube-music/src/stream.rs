//! `GET` and `HEAD /tracks/{id}/stream` (music design D8): a track's original bytes, with a
//! single byte range, `If-Range`, `If-None-Match` and a strong `ETag`, under the headers
//! that keep a stored file from running in the shell's origin.
//!
//! MCP parity exemption: audio bytes say nothing to an agent, which gets the track's
//! metadata and web deep link instead. `ParityExemption` names a tool without a route, so it
//! cannot record this.

use axum::body::Body;
use axum::extract::{Query, State};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE,
    CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_NONE_MATCH, IF_RANGE, RANGE,
};
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_encode};
use serde::Deserialize;
use stube_sdk::blobs::{ByteRange, RANGE_NOT_SATISFIABLE};
use stube_sdk::conditional::{ETag, IfNoneMatch, IfNoneMatchFailed};
use stube_sdk::content::ContentRead;
use stube_sdk::db::sqlx;
use stube_sdk::http::{HouseholdPrincipal, IdPath};
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use stube_sdk::openapi::openapi::{Content, Required, Response as ApiResponse, ResponseBuilder};
use stube_sdk::route::RouteMeta;
use stube_sdk::{CoreProblem, GlobalId, ModuleCtx, Principal, Problem, RouteSpec, TxScope};
use uuid::Uuid;

stube_sdk::id_kind!(Track, "music", "track");

/// RFC 5987 `attr-char`: alphanumerics and `-._~` stay as they are.
const ATTR_CHAR: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// What `GET /tracks/{id}/stream` accepts besides its conditional and range headers.
#[derive(Debug, Default, Deserialize)]
pub struct StreamQuery {
    /// Asks the browser to save the file instead of playing it.
    #[serde(default)]
    pub download: bool,
}

/// The columns of a track that a stream needs.
struct Source {
    file: GlobalId,
    file_name: String,
    mime: String,
}

/// Answers a `GET` or `HEAD` for the bytes of track `id`.
///
/// # Errors
///
/// `not-found` for a missing, trashed or invisible track, `blobs:range-not-satisfiable` for
/// a range outside the content, and [`crate::content::SOURCE_UNAVAILABLE`] for an offline
/// mount.
pub async fn respond(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    method: &Method,
    headers: &HeaderMap,
    if_none_match: &IfNoneMatch,
    download: bool,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let source = source(ctx, principal, &scope, id).await?;
    let read = |range| crate::content::read(ctx, &scope, &source.file, range);

    // Range is defined for GET alone (RFC 9110 §14.2).
    let range = if method == Method::GET {
        requested_range(headers)
    } else {
        ByteRange::Full
    };
    let conditional = headers.contains_key(IF_NONE_MATCH) || headers.contains_key(IF_RANGE);
    let (found, unsatisfiable) = match read(range).await {
        Ok(found) => (found, None),
        // Preconditions come before the range, so they need the tag even now.
        Err(problem) if conditional && problem.type_uri() == RANGE_NOT_SATISFIABLE => {
            (read(ByteRange::Full).await?, Some(problem))
        }
        Err(problem) => return Err(problem),
    };
    let tag = strong_tag(&found.meta.etag)?;
    if let Err(failed) = if_none_match.check(&tag) {
        return match failed {
            IfNoneMatchFailed::NotModified(not_modified) => {
                let mut answer = not_modified.into_response();
                safety(answer.headers_mut());
                Ok(answer)
            }
            IfNoneMatchFailed::PreconditionFailed(problem) => Err(problem),
        };
    }
    // `If-Range` naming another representation selects the whole one (RFC 9110 §13.1.5).
    let outdated = headers
        .get(IF_RANGE)
        .is_some_and(|value| value.as_bytes() != tag.header_value().as_bytes());
    let (read, partial) = match unsatisfiable {
        Some(problem) if !outdated => return Err(problem),
        Some(_) => (found, false),
        None if outdated && range != ByteRange::Full => (read(ByteRange::Full).await?, false),
        None => (found, range != ByteRange::Full),
    };
    content_response(method, &source, read, partial, download)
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
    let (file, file_name, mime) = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT file_id,file_name,mime FROM m_music.tracks \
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
        file_name,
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
    partial: bool,
    download: bool,
) -> Result<Response, Problem> {
    let tag = strong_tag(&read.meta.etag)?;
    let (size, range) = (read.meta.size, read.range);
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        Body::from_stream(read.body)
    };
    let mut answer = Response::new(body);
    if partial {
        *answer.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    let headers = answer.headers_mut();
    headers.insert(ETAG, tag.header_value());
    headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(CONTENT_LENGTH, HeaderValue::from(range.end - range.start));
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&source.mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    if partial {
        let value = format!("bytes {}-{}/{size}", range.start, range.end - 1);
        headers.insert(
            CONTENT_RANGE,
            HeaderValue::from_str(&value).map_err(|error| Problem::internal(&error))?,
        );
    }
    if download {
        headers.insert(CONTENT_DISPOSITION, attachment(&source.file_name)?);
    }
    safety(headers);
    Ok(answer)
}

/// The RFC 6266 `Content-Disposition` of a download: an ASCII fallback and the UTF-8 name.
fn attachment(name: &str) -> Result<HeaderValue, Problem> {
    let fallback: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            c if c.is_ascii() && !c.is_ascii_control() => c,
            _ => '_',
        })
        .collect();
    let extended = percent_encode(name.as_bytes(), ATTR_CHAR);
    HeaderValue::from_str(&format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{extended}"
    ))
    .map_err(|error| Problem::internal(&error))
}

/// The headers that keep a stored file out of the shell's origin, as Files sends them, and
/// revalidation on every use so that a revoked caller's cache asks again.
pub(crate) fn safety(headers: &mut HeaderMap) {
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

/// What `Range` asks for: one byte range of RFC 9110. Several ranges, or anything
/// malformed, select the whole track.
fn requested_range(headers: &HeaderMap) -> ByteRange {
    let spec = headers
        .get(RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("bytes="))
        .filter(|spec| !spec.contains(','))
        .and_then(|spec| spec.trim().split_once('-'));
    let number = |text: &str| text.trim().parse::<u64>().ok();
    let range = match spec {
        Some(("", suffix)) => number(suffix).map(ByteRange::Suffix),
        Some((first, "")) => number(first).map(ByteRange::StartingAt),
        Some((first, last)) => number(first)
            .zip(number(last))
            .filter(|(first, last)| first <= last)
            .map(|(first, last)| ByteRange::Bounded { first, last }),
        None => None,
    };
    range.unwrap_or(ByteRange::Full)
}

async fn stream_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    IdPath(id): IdPath<Track>,
    Query(query): Query<StreamQuery>,
    method: Method,
    headers: HeaderMap,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    respond(
        &ctx,
        &principal,
        id.uuid(),
        &method,
        &headers,
        &if_none_match,
        query.download,
    )
    .await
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
    let mut download = Parameter::new("download");
    download.parameter_in = ParameterIn::Query;
    download.required = Required::False;
    download.schema = Some(
        ObjectBuilder::new()
            .schema_type(Type::Boolean)
            .build()
            .into(),
    );
    let audio = |description: &str| {
        ResponseBuilder::new()
            .description(description)
            .content("application/octet-stream", Content::new(Some(binary())))
            .build()
    };
    OperationBuilder::new()
        .operation_id(Some(operation_id))
        .tag("music")
        .description(Some(
            "The track's original bytes, with a strong ETag. Honours one byte `Range`, \
             `If-Range` and `If-None-Match`.",
        ))
        .parameter(crate::http::id_parameter("track"))
        .parameter(download)
        .response("200", audio("The whole track"))
        .response("206", audio("The requested byte range"))
        .response("304", ApiResponse::new("The track is unchanged"))
        .response(
            "404",
            ApiResponse::new("The track is missing or not visible"),
        )
        .response("416", ApiResponse::new("The range lies outside the track"))
        .response("503", ApiResponse::new("The source is unavailable"))
        .build()
}

pub(crate) fn binary() -> Schema {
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
    use axum::extract::FromRequestParts as _;
    use axum::response::Response;
    use http::header::{
        ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE,
        CONTENT_SECURITY_POLICY, CONTENT_TYPE, ETAG, IF_NONE_MATCH, IF_RANGE, RANGE, RETRY_AFTER,
    };
    use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::conditional::IfNoneMatch;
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

    fn headers(pairs: &[(HeaderName, &str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| (name.clone(), HeaderValue::from_str(value).unwrap()))
            .collect()
    }

    /// What the route answers, a problem included.
    async fn ask(
        fixture: &Fixture,
        principal: &Principal,
        id: Uuid,
        method: Method,
        request: &[(HeaderName, &str)],
        download: bool,
    ) -> Response {
        let map = headers(request);
        let mut builder = http::Request::builder().method(method.clone());
        for (name, value) in &map {
            builder = builder.header(name, value);
        }
        let (mut parts, ()) = builder.body(()).unwrap().into_parts();
        let if_none_match = IfNoneMatch::from_request_parts(&mut parts, &())
            .await
            .unwrap();
        respond(
            &fixture.world.music,
            principal,
            id,
            &method,
            &map,
            &if_none_match,
            download,
        )
        .await
        .unwrap_or_else(axum::response::IntoResponse::into_response)
    }

    async fn get(fixture: &Fixture, id: Uuid, request: &[(HeaderName, &str)]) -> Response {
        ask(fixture, &fixture.caller, id, Method::GET, request, false).await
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
    async fn full_request_has_length_and_accept_ranges() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let response = get(&fixture, id, &[]).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, CONTENT_LENGTH), "16");
        assert_eq!(header(&response, CONTENT_TYPE), "audio/flac");
        assert_eq!(header(&response, ACCEPT_RANGES), "bytes");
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
        assert!(!response.headers().contains_key(CONTENT_DISPOSITION));
        assert_eq!(body(response).await, AUDIO);
    }

    #[tokio::test]
    async fn open_range_is_206() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        for (range, content_range, bytes) in [
            ("bytes=10-", "bytes 10-15/16", &b"abcdef"[..]),
            ("bytes=2-4", "bytes 2-4/16", &b"234"[..]),
            ("bytes=-3", "bytes 13-15/16", &b"def"[..]),
        ] {
            let response = get(&fixture, id, &[(RANGE, range)]).await;
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT, "{range}");
            assert_eq!(header(&response, CONTENT_RANGE), content_range);
            assert_eq!(header(&response, CONTENT_LENGTH), bytes.len().to_string());
            assert_eq!(body(response).await, bytes);
        }
    }

    #[tokio::test]
    async fn multi_range_gets_full_200() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        for range in ["bytes=0-1,4-5", "items=0-1", "bytes=9-4"] {
            let response = get(&fixture, id, &[(RANGE, range)]).await;
            assert_eq!(response.status(), StatusCode::OK, "{range}");
            assert_eq!(body(response).await, AUDIO);
        }
    }

    #[tokio::test]
    async fn unsatisfiable_range_is_416_with_content_range() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let response = get(&fixture, id, &[(RANGE, "bytes=99-")]).await;

        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(header(&response, CONTENT_RANGE), "bytes */16");
        assert_eq!(
            problem_type(response).await,
            "urn:stube:problem:blobs:range-not-satisfiable"
        );
    }

    #[tokio::test]
    async fn if_none_match_is_304() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        // An unsatisfiable range never gets as far as the range (RFC 9110 §13.2.2).
        for request in [
            &[(IF_NONE_MATCH, "\"c-v1\"")][..],
            &[(IF_NONE_MATCH, "\"c-v1\""), (RANGE, "bytes=99-")][..],
        ] {
            let response = get(&fixture, id, request).await;
            assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
            assert_eq!(header(&response, ETAG), "\"c-v1\"");
            assert_eq!(header(&response, CACHE_CONTROL), "private, no-cache");
            assert_eq!(body(response).await, b"");
        }
    }

    #[tokio::test]
    async fn if_range_keeps_the_range_only_for_the_current_tag() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let current = get(
            &fixture,
            id,
            &[(RANGE, "bytes=10-"), (IF_RANGE, "\"c-v1\"")],
        )
        .await;
        assert_eq!(current.status(), StatusCode::PARTIAL_CONTENT);
        for request in [
            &[(RANGE, "bytes=10-"), (IF_RANGE, "\"old\"")][..],
            &[(RANGE, "bytes=99-"), (IF_RANGE, "\"old\"")][..],
        ] {
            let response = get(&fixture, id, request).await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(body(response).await, AUDIO);
        }
    }

    #[tokio::test]
    async fn head_answers_the_headers_and_ignores_the_range() {
        let fixture = fixture().await;
        let id = track(&fixture).await;

        let response = ask(
            &fixture,
            &fixture.caller,
            id,
            Method::HEAD,
            &[(RANGE, "bytes=10-")],
            false,
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header(&response, CONTENT_LENGTH), "16");
        assert_eq!(body(response).await, b"");
    }

    #[tokio::test]
    async fn download_sets_rfc6266_disposition() {
        let fixture = fixture().await;
        let file = fixture.files.managed(fixture.household, AUDIO);
        let id = seed(&fixture, &file, "Über \"1\".flac", true).await;

        let response = ask(&fixture, &fixture.caller, id, Method::GET, &[], true).await;

        assert_eq!(
            header(&response, CONTENT_DISPOSITION),
            "attachment; filename=\"_ber _1_.flac\"; filename*=UTF-8''%C3%9Cber%20%221%22.flac"
        );
    }

    #[tokio::test]
    async fn invisible_track_reads_no_bytes() {
        let fixture = fixture().await;
        let file = fixture.files.managed(fixture.household, AUDIO);
        let hidden = seed(&fixture, &file, "Hidden.flac", false).await;

        let response = get(&fixture, hidden, &[]).await;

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

        let response = ask(&fixture, &stranger, id, Method::GET, &[], false).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(fixture.files.served(), 0);
    }

    #[tokio::test]
    async fn revoked_access_stops_the_next_request() {
        let fixture = fixture().await;
        let file = fixture.files.managed(fixture.household, AUDIO);
        let id = seed(&fixture, &file, "Moss.flac", true).await;
        let first = get(&fixture, id, &[(RANGE, "bytes=0-3")]).await;
        assert_eq!(first.status(), StatusCode::PARTIAL_CONTENT);

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        common::engine()
            .write(&mut tx, &fixture.owner, &[], &[viewer(&fixture, &file)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let served = fixture.files.served();

        for request in [
            &[(RANGE, "bytes=4-")][..],
            &[(IF_NONE_MATCH, "\"c-v1\"")][..],
        ] {
            let response = get(&fixture, id, request).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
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

        let response = get(&fixture, id, &[]).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn offline_source_is_503_with_retry_after() {
        let fixture = fixture().await;
        let file = fixture.files.offline(fixture.household);
        let id = seed(&fixture, &file, "Moss.flac", true).await;

        let response = get(&fixture, id, &[]).await;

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

        let response = get(&fixture, id, &[]).await;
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
