//! Streaming a download (photo-downloads, design D2 to D5): `GET /downloads/{token}` opens an
//! address made by `POST /downloads` and streams the originals as one ZIP64, with every photo
//! checked as its bytes are read.

use std::collections::HashSet;
use std::io;
use std::time::Instant;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use stube_sdk::blobs::ByteRange;
use stube_sdk::content::ContentRead;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::{
    Content, ObjectBuilder, RefOr, Required, Response as ApiResponse, Schema, SchemaFormat, Type,
};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::{GlobalId, ModuleCtx, Principal};
use stube_zip_stream::Names;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::download_address::{Addresses, Selection};
use crate::downloads::{Item, Plan, holder_of, plan_album, plan_assets};
use crate::http::{
    SANDBOX, content_disposition, global_asset_id, paired_clip, problem_response,
    source_unavailable, string_schema,
};
use crate::{assets, state};

pub(crate) fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/downloads/{token}",
            get(open_route),
            open_operation(),
        )
        .with_meta(
            RouteMeta::rest(&Method::GET)
                .with_scope(ScopeLevel::Read)
                .streaming(),
        ),
    ]
}

fn open_operation() -> stube_sdk::openapi::openapi::path::Operation {
    let mut token = Parameter::new("token");
    token.parameter_in = ParameterIn::Path;
    token.required = Required::True;
    token.description = Some("The address `POST /downloads` made, valid for a minute".to_owned());
    token.schema = Some(string_schema());
    let binary: RefOr<Schema> = Schema::Object(
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::Custom("binary".to_owned())))
            .build(),
    )
    .into();
    OperationBuilder::new()
        .operation_id(Some("openDownload"))
        .tag("photos")
        .parameter(token)
        .response(
            "200",
            ApiResponse::builder()
                .description("The originals as one ZIP64, streamed")
                .content("application/zip", Content::new(Some(binary)))
                .build(),
        )
        .response("403", problem_response("Share links cannot download"))
        .response(
            "404",
            problem_response(
                "The address is unknown, older than a minute, another session's or lost in a restart",
            ),
        )
        .build()
}

/// `GET /downloads/{token}`. Every refusal that could tell a stranger something is the same
/// `404`; links are `403` as for originals.
async fn open_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(token): Path<String>,
) -> Result<Response, Problem> {
    state::ensure_member(&principal)?;
    let not_found = || Problem::core(CoreProblem::NotFound);
    let holder = holder_of(&principal)?;
    let scope = TxScope::from_principal(&principal)?;
    let grant = Addresses::shared()
        .open(&token, holder, Instant::now())
        .filter(|grant| grant.household == principal.household_id())
        .ok_or_else(not_found)?;
    let plan = {
        let mut tx = ctx.begin(&scope).await?;
        let plan = match &grant.selection {
            Selection::Assets(ids) => plan_assets(&ctx, &mut tx, &principal, ids).await,
            Selection::Album(album) => plan_album(&ctx, &mut tx, &principal, *album).await,
        };
        tx.rollback().await?;
        plan?
    };
    let planned_now: HashSet<Uuid> = plan.items.iter().map(|item| item.asset).collect();
    let gone = grant
        .planned
        .iter()
        .filter(|id| !planned_now.contains(id))
        .count();
    let principal: Principal = (*principal).clone();
    let body = stube_zip_stream::stream(move |zip| async move {
        write_zip(&ctx, &scope, &principal, plan, gone, zip)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "photo download stream failed");
                io::Error::other("download failed")
            })
    });
    let mut response = Response::new(Body::from_stream(body));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        content_disposition(false, &grant.name)?,
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(SANDBOX),
    );
    headers.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    Ok(response)
}

/// Whether `problem` says the photo is not there for this person: the refusals of
/// `original_source` and of a read. Anything else, a database or mount failure, ends the stream.
fn is_gone(problem: &Problem) -> bool {
    matches!(
        problem.status(),
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
    )
}

/// Opens the bytes of `file` as the asset `via`, which must still carry `etag`.
async fn open(
    ctx: &ModuleCtx,
    scope: &TxScope,
    via: Uuid,
    file: Uuid,
    etag: &str,
) -> Result<Option<ContentRead>, Problem> {
    let file =
        GlobalId::from_parts("files", "file", file).map_err(|error| Problem::internal(&error))?;
    let via = global_asset_id(via)?;
    let read = match ctx
        .content()
        .map_err(|error| Problem::internal(&error))?
        .read_for(scope, &file, &via, ByteRange::Full)
        .await
    {
        Ok(read) => read,
        Err(problem) if is_gone(&problem) => return Ok(None),
        Err(problem) => return Err(source_unavailable(problem)),
    };
    Ok((read.meta.etag == etag).then_some(read))
}

/// The extension for a clip's name, for everyone: only a plain one, in lower case, as
/// `download_name` keeps it. The suffix of a clip's file name is the clip's own, which a person
/// who holds the still may not hold, so nothing of it gets through but a plain extension.
fn clip_extension(file_name: &str) -> String {
    assets::plain_extension(file_name).map_or_else(String::new, str::to_ascii_lowercase)
}

/// Writes the ZIP: each item of `plan` in order, then the report of what was left out.
/// `unavailable` counts the photos that were in the request and are not in `plan` any more.
async fn write_zip(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    plan: Plan,
    mut unavailable: usize,
    mut zip: stube_zip_stream::Writer,
) -> io::Result<()> {
    let mut names = Names::new();
    for item in plan.items {
        if !write_item(ctx, scope, principal, item, &mut names, &mut zip)
            .await
            .map_err(|problem| io::Error::other(problem.title().to_owned()))?
        {
            unavailable += 1;
        }
    }
    if unavailable > 0
        && let Some(path) = names.report_path()
    {
        stube_zip_stream::write_text(
            &mut zip,
            &path,
            OffsetDateTime::now_utc(),
            &report(unavailable),
        )
        .await?;
    }
    stube_zip_stream::finish(zip).await
}

/// What the report says: a count of photos, and that they were removed or are not available
/// to the person, with no name, id or reason that could tell what they may not see.
fn report(unavailable: usize) -> String {
    if unavailable == 1 {
        "1 photo could not be added. It was removed or is no longer available to you.\n".to_owned()
    } else {
        format!(
            "{unavailable} photos could not be added. They were removed or are no longer available to you.\n"
        )
    }
}

/// Adds one photo and, for a Live Photo, its clip. `false` when something the plan promised
/// could not be added, which the report counts as one photo: the photo itself, or a clip that
/// was in the plan and cannot be read now, with no word about a clip.
async fn write_item(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    item: Item,
    names: &mut Names,
    zip: &mut stube_zip_stream::Writer,
) -> Result<bool, Problem> {
    let source = match assets::original_source(ctx, scope, principal, item.asset, false).await {
        Ok(source) => source,
        Err(problem) if is_gone(&problem) => return Ok(false),
        Err(problem) => return Err(problem),
    };
    let Some(etag) = source.etag.as_deref() else {
        return Ok(false);
    };
    let Some(read) = open(ctx, scope, item.asset, source.file, etag).await? else {
        return Ok(false);
    };
    let clip = match item.clip {
        // Only the clip the plan named, and counted, goes in; another one is as good as gone.
        Some(planned) => match paired_clip(ctx, scope, principal, item.asset, false).await {
            Ok(clip) if clip.id == planned => Some(clip),
            Ok(_) => None,
            Err(problem) if is_gone(&problem) => None,
            Err(problem) => return Err(problem),
        },
        None => None,
    };
    let (still_name, clip_name) = match &clip {
        Some(clip) => {
            let (still, clip) = names.claim_pair(&source.name, &clip_extension(&clip.file_name));
            (still, Some(clip))
        }
        None => (names.claim(&source.name), None),
    };
    let length = read.range.end - read.range.start;
    stube_zip_stream::write_body(zip, &still_name, source.taken_at, length, read.body)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let mut complete = item.clip.is_none() || clip.is_some();
    if let (Some(clip), Some(name)) = (clip, clip_name) {
        let read = match &clip.file_etag {
            Some(etag) => open(ctx, scope, clip.id, clip.file_id, etag).await?,
            None => None,
        };
        match read {
            Some(read) => {
                let length = read.range.end - read.range.start;
                stube_zip_stream::write_body(zip, &name, source.taken_at, length, read.body)
                    .await
                    .map_err(|error| Problem::internal(&error))?;
            }
            None => complete = false,
        }
    }
    if !complete {
        // The still is in; the clip that was promised is not, and counts as a photo.
        return Ok(false);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use async_zip::base::read::seek::ZipFileReader;
    use axum::Router;
    use bytes::Bytes;
    use futures_lite::io::{AsyncReadExt, Cursor};
    use stube_db::Db;
    use stube_sdk::authz::{ObjectRef, TupleKey, TupleWrite};
    use stube_sdk::blobs::{ByteRange, ByteStream};
    use stube_sdk::content::{Content as FilesContent, ContentMeta, ContentRead};
    use stube_sdk::ids::SessionId;
    use stube_sdk::principal::Jti;
    use stube_sdk::scope::{Actor, HouseholdTx, TxSource as _};
    use stube_sdk::{BoxFuture, HouseholdId};
    use tower::ServiceExt as _;

    use super::*;
    use crate::albums::tests::{album_of, harness_content, held, item, share_album};
    use crate::http::tests::{account, asset, gateway_app_in, live_photo};
    use crate::test_support::{begin, engine, household, member, migrated};

    /// What a file's bytes are in these tests.
    fn bytes_of(file: Uuid) -> Vec<u8> {
        format!("bytes of stube:files:file:{file}").into_bytes()
    }

    /// Files' view of the bytes: what `Content::read_for` guarantees a module (the principal
    /// views `via`, which holds a direct relation to the file), with files that vanish and
    /// files that break half-way on demand.
    struct Files {
        db: Db,
        gone: Mutex<HashSet<Uuid>>,
        broken: Mutex<HashSet<Uuid>>,
    }

    impl FilesContent for Files {
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }

        fn read_for<'a>(
            &'a self,
            scope: &'a TxScope,
            object: &'a GlobalId,
            via: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async move {
                let Actor::Principal(principal) = scope.actor() else {
                    return Err(Problem::core(CoreProblem::Forbidden));
                };
                let file = object.uuid();
                if self.gone.lock().unwrap().contains(&file) {
                    return Err(Problem::core(CoreProblem::NotFound));
                }
                let via = ObjectRef::from(via);
                let mut tx = stube_db::ModuleTxSource::new(self.db.clone(), "photos")
                    .unwrap()
                    .begin(scope)
                    .await?;
                let engine = engine();
                let related = engine.check(&mut tx, principal, "view", &via).await?
                    && engine
                        .has_direct_subject(&mut tx, &via, &ObjectRef::from(object))
                        .await?;
                tx.rollback().await?;
                if !related {
                    return Err(Problem::core(CoreProblem::NotFound));
                }
                let bytes = bytes_of(file);
                let size = u64::try_from(bytes.len()).unwrap();
                let body: ByteStream = if self.broken.lock().unwrap().contains(&file) {
                    let half = Bytes::copy_from_slice(&bytes[..bytes.len() / 2]);
                    Box::pin(futures_util::stream::iter([
                        Ok(half),
                        Err(io::Error::other("the mount went away")),
                    ]))
                } else {
                    Box::pin(futures_util::stream::iter([Ok(Bytes::from(bytes))]))
                };
                let meta = ContentMeta::new(
                    size,
                    Some("application/octet-stream".to_owned()),
                    "\"v1\"".to_owned(),
                    OffsetDateTime::UNIX_EPOCH,
                );
                Ok(ContentRead::new(meta, 0..size, body))
            })
        }
    }

    struct World {
        _db: stube_db::testing::TestDb,
        db: Db,
        home: HouseholdId,
        files: Arc<Files>,
        ctx: ModuleCtx,
        h: crate::albums::tests::Harness,
    }

    async fn world(name: &str) -> World {
        let test_db = migrated().await;
        let db = test_db.db().clone();
        let home = household(&db, name).await;
        let files = Arc::new(Files {
            db: db.clone(),
            gone: Mutex::default(),
            broken: Mutex::default(),
        });
        let h = harness_content(&db, files.clone());
        World {
            ctx: h.ctx.clone(),
            _db: test_db,
            db,
            home,
            files,
            h,
        }
    }

    impl World {
        fn app(&self, who: &Principal) -> Router {
            let sealer = Arc::new(stube_testkit::fakes::NoSealer);
            let idempotency: Arc<dyn stube_sdk::Idempotency> =
                Arc::new(stube_gateway::PgIdempotency::new(self.db.clone(), sealer).unwrap());
            gateway_app_in(&self.db, who.clone(), &idempotency, &|_| self.ctx.clone())
        }

        async fn tx(&self) -> HouseholdTx {
            begin(&self.db, self.home).await
        }

        async fn member(&self) -> Principal {
            member(&self.db, self.home, "member").await
        }
    }

    type Reply = (StatusCode, http::HeaderMap, Bytes);

    async fn send(
        app: &Router,
        method: Method,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> Reply {
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, "Bearer timeline-test");
        let body = match body {
            Some(body) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        let response = app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 22)
            .await
            .unwrap();
        (status, headers, bytes)
    }

    /// Asks for `body` and returns the address and the answer.
    async fn ask(app: &Router, body: serde_json::Value) -> (String, serde_json::Value) {
        let (status, _, answer) =
            send(app, Method::POST, "/api/photos/v1/downloads", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{answer:?}");
        let answer: serde_json::Value = serde_json::from_slice(&answer).unwrap();
        (answer["download"].as_str().unwrap().to_owned(), answer)
    }

    async fn entries(zip: Vec<u8>) -> Vec<(String, Vec<u8>)> {
        let mut archive = ZipFileReader::new(Cursor::new(zip)).await.unwrap();
        let names: Vec<String> = archive
            .file()
            .entries()
            .iter()
            .map(|entry| String::from_utf8(entry.filename().as_bytes().to_vec()).unwrap())
            .collect();
        let mut all = Vec::new();
        for (index, name) in names.into_iter().enumerate() {
            let mut reader = archive.reader_with_entry(index).await.unwrap();
            let mut content = Vec::new();
            reader.read_to_end(&mut content).await.unwrap();
            all.push((name, content));
        }
        all
    }

    /// Asks and opens the address as the same caller, and reads the ZIP.
    async fn download(app: &Router, body: serde_json::Value) -> Vec<(String, Vec<u8>)> {
        let (address, _) = ask(app, body).await;
        let (status, _, zip) = send(app, Method::GET, &address, None).await;
        assert_eq!(status, StatusCode::OK);
        entries(zip.to_vec()).await
    }

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    fn album_global(id: Uuid) -> String {
        format!("stube:photos:album:{id}")
    }

    /// Names, and gives every asset the version the fake files serve.
    async fn prepare(tx: &mut HouseholdTx, names: &[(Uuid, &str)]) {
        for (id, name) in names {
            sqlx::query("UPDATE m_photos.assets SET file_name = $2 WHERE id = $1")
                .bind(id)
                .bind(name)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        sqlx::query("UPDATE m_photos.assets SET file_etag = '\"v1\"'")
            .execute(tx.conn())
            .await
            .unwrap();
    }

    async fn file_of(tx: &mut HouseholdTx, asset: Uuid) -> Uuid {
        sqlx::query_scalar("SELECT file_id FROM m_photos.assets WHERE id = $1")
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    fn names(entries: &[(String, Vec<u8>)]) -> Vec<&str> {
        entries.iter().map(|(name, _)| name.as_str()).collect()
    }

    #[tokio::test]
    async fn a_member_gets_their_originals_in_one_zip() {
        let w = world("Stream own").await;
        let owner = w.member().await;
        let mut tx = w.tx().await;
        let files = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
        let mut photos = Vec::new();
        for (at, file) in files.iter().enumerate() {
            photos.push(asset(&mut tx, &owner, *file, &format!("2026-07-12 1{at}:00:00")).await);
        }
        prepare(
            &mut tx,
            &[
                (photos[0], "one.jpg"),
                (photos[1], "two.jpg"),
                (photos[2], "three.jpg"),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        let app = w.app(&owner);

        let (address, answer) = ask(
            &app,
            serde_json::json!({"assets": [global(photos[2]), global(photos[0])]}),
        )
        .await;
        let (status, headers, zip) = send(&app, Method::GET, &address, None).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "application/zip");
        let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
        assert!(
            disposition.starts_with("attachment; filename=\"Photos 20"),
            "{disposition}"
        );
        assert!(
            disposition.contains(answer["name"].as_str().unwrap()),
            "{disposition}"
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        let all = entries(zip.to_vec()).await;
        // In the order asked, byte for byte, and no report when nothing is missing.
        assert_eq!(
            all,
            [
                ("three.jpg".to_owned(), bytes_of(files[2])),
                ("one.jpg".to_owned(), bytes_of(files[0])),
            ]
        );
    }

    #[tokio::test]
    async fn an_album_viewer_gets_date_time_names() {
        let w = world("Stream viewer").await;
        let (owner, friend) = (w.member().await, w.member().await);
        let mut tx = w.tx().await;
        let album = album_of(&w.h, &mut tx, &owner, "Shared").await;
        let first = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let burst = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let later = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        share_album(&mut tx, &owner, album, &friend, &[first, burst, later]).await;
        prepare(
            &mut tx,
            &[
                (first, "Holiday-1.JPG"),
                (burst, "Holiday-2.jpg"),
                (later, "Secret name.jpg"),
            ],
        )
        .await;
        tx.commit().await.unwrap();

        let all = download(
            &w.app(&friend),
            serde_json::json!({"album": album_global(album)}),
        )
        .await;

        // Newest first, the burst numbered, nothing of the owner's file names.
        assert_eq!(
            names(&all),
            [
                "2026-07-12_110000.jpg",
                "2026-07-12_100000.jpg",
                "2026-07-12_100000 (2).jpg"
            ]
        );
    }

    #[tokio::test]
    async fn equal_names_are_numbered() {
        let w = world("Stream numbers").await;
        let owner = w.member().await;
        let mut tx = w.tx().await;
        let mut photos = Vec::new();
        for at in 0..3 {
            photos.push(
                asset(
                    &mut tx,
                    &owner,
                    Uuid::now_v7(),
                    &format!("2026-07-12 1{at}:00:00"),
                )
                .await,
            );
        }
        prepare(
            &mut tx,
            &[
                (photos[0], "IMG_1.JPG"),
                (photos[1], "img_1.jpg"),
                (photos[2], "IMG_1.jpg"),
            ],
        )
        .await;
        tx.commit().await.unwrap();

        let ids: Vec<String> = photos.iter().map(|id| global(*id)).collect();
        let all = download(&w.app(&owner), serde_json::json!({"assets": ids})).await;

        assert_eq!(names(&all), ["IMG_1.JPG", "img_1 (2).jpg", "IMG_1 (3).jpg"]);
    }

    #[tokio::test]
    async fn another_session_cannot_use_the_address() {
        let w = world("Stream session").await;
        let owner = w.member().await.with_session_id(SessionId::new());
        let mut tx = w.tx().await;
        let photo = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        prepare(&mut tx, &[]).await;
        tx.commit().await.unwrap();
        let (address, _) = ask(
            &w.app(&owner),
            serde_json::json!({"assets": [global(photo)]}),
        )
        .await;

        let same_account = owner.clone().with_session_id(SessionId::new());
        let stranger = w.member().await;
        for (who, why) in [
            (&same_account, "another session"),
            (&stranger, "another account"),
        ] {
            let (status, _, body) = send(&w.app(who), Method::GET, &address, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{why}");
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["type"], "urn:stube:problem:not-found", "{why}");
        }
        let (unknown, _, _) = send(
            &w.app(&owner),
            Method::GET,
            "/api/photos/v1/downloads/nope",
            None,
        )
        .await;
        assert_eq!(unknown, StatusCode::NOT_FOUND);
        // The address stays good for the person it belongs to, as often as they open it.
        for _ in 0..2 {
            let (status, ..) = send(&w.app(&owner), Method::GET, &address, None).await;
            assert_eq!(status, StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn a_link_is_refused_the_stream() {
        let w = world("Stream link").await;
        let link = Principal::mint_link(
            GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
            w.home,
            Jti::new("link"),
            ["core:read", "photos:read"].into_iter().collect(),
        );

        let (status, _, body) = send(
            &w.app(&link),
            Method::GET,
            "/api/photos/v1/downloads/anything",
            None,
        )
        .await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["type"], "urn:stube:problem:forbidden");
    }

    /// A Live Photo of `owner` with the names given, and the file of its clip.
    async fn live(
        w: &World,
        owner: &Principal,
        still_name: &str,
        clip_name: &str,
    ) -> (Uuid, Uuid, Uuid, Uuid) {
        let (still, clip, still_file) = live_photo(&w.db, w.home, owner).await;
        let mut tx = w.tx().await;
        prepare(&mut tx, &[(still, still_name), (clip, clip_name)]).await;
        let clip_file = file_of(&mut tx, clip).await;
        tx.commit().await.unwrap();
        (still, clip, still_file, clip_file)
    }

    #[tokio::test]
    async fn a_live_photo_brings_both_parts() {
        let w = world("Stream live").await;
        let owner = w.member().await;
        let (still, _, still_file, clip_file) = live(&w, &owner, "IMG_7.heic", "IMG_7.mov").await;

        let all = download(
            &w.app(&owner),
            serde_json::json!({"assets": [global(still)]}),
        )
        .await;

        assert_eq!(
            all,
            [
                ("IMG_7.heic".to_owned(), bytes_of(still_file)),
                ("IMG_7.mov".to_owned(), bytes_of(clip_file)),
            ]
        );
    }

    #[tokio::test]
    async fn two_live_photos_with_one_stem_share_numbers() {
        let w = world("Stream stems").await;
        let owner = w.member().await;
        let (first, ..) = live(&w, &owner, "IMG_1.heic", "IMG_1.mov").await;
        let (second, ..) = live(&w, &owner, "IMG_1.jpg", "IMG_1.mov").await;

        let all = download(
            &w.app(&owner),
            serde_json::json!({"assets": [global(first), global(second)]}),
        )
        .await;

        assert_eq!(
            names(&all),
            ["IMG_1.heic", "IMG_1.mov", "IMG_1 (2).jpg", "IMG_1 (2).mov"]
        );
    }

    /// A friend who may see `still` and nothing of its clip.
    async fn friend_of_the_still(
        w: &World,
        owner: &Principal,
        still: Uuid,
        still_file: Uuid,
    ) -> Principal {
        let friend = w.member().await;
        let mut tx = w.tx().await;
        let view = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", still_file),
            "viewer",
            account(&friend),
        ));
        engine().write(&mut tx, owner, &[view], &[]).await.unwrap();
        let _ = still;
        tx.commit().await.unwrap();
        friend
    }

    #[tokio::test]
    async fn an_unreadable_clip_leaves_no_trace() {
        let w = world("Stream private clip").await;
        let owner = w.member().await;
        let (still, _, still_file, _) = live(&w, &owner, "IMG_9.jpg", "IMG_9.mov").await;
        // One friend holds the still's file, another sees it only through an album; neither
        // may read the clip.
        let holder = friend_of_the_still(&w, &owner, still, still_file).await;
        let viewer = w.member().await;
        // A video taken in the same second, named like the clip would have been, and a photo
        // of the holder's own. Neither may be numbered because of a clip nobody may read.
        let mut tx = w.tx().await;
        let video_file = Uuid::now_v7();
        let video = asset(&mut tx, &owner, video_file, "2026-07-12 10:00:00").await;
        sqlx::query(
            "UPDATE m_photos.assets SET kind = 'video', file_name = 'IMG_9.mov' WHERE id = $1",
        )
        .bind(video)
        .execute(tx.conn())
        .await
        .unwrap();
        let view = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", video_file),
            "viewer",
            account(&holder),
        ));
        engine().write(&mut tx, &owner, &[view], &[]).await.unwrap();
        let other = asset(&mut tx, &holder, Uuid::now_v7(), "2026-07-12 09:00:00").await;
        let album = album_of(&w.h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        item(&mut tx, album, video, &owner).await;
        share_album(&mut tx, &owner, album, &viewer, &[still, video]).await;
        prepare(&mut tx, &[(other, "mine.jpg")]).await;
        tx.commit().await.unwrap();

        let app = w.app(&holder);
        let one = download(&app, serde_json::json!({"assets": [global(still)]})).await;
        let several = download(
            &app,
            serde_json::json!({"assets": [global(other), global(still), global(video)]}),
        )
        .await;
        let whole = download(
            &w.app(&viewer),
            serde_json::json!({"album": album_global(album)}),
        )
        .await;

        // The still is an ordinary photo: no `.mov` of its own, no report, and the video keeps
        // the name the clip would have had, without a number.
        assert_eq!(names(&one), ["IMG_9.jpg"]);
        assert_eq!(names(&several), ["mine.jpg", "IMG_9.jpg", "IMG_9.mov"]);
        let mut by_album = names(&whole);
        by_album.sort_unstable();
        assert_eq!(by_album, ["2026-07-12_100000.jpg", "2026-07-12_100000.mov"]);
    }

    #[tokio::test]
    async fn an_entry_name_is_one_safe_component() {
        let w = world("Stream unsafe names").await;
        let owner = w.member().await;
        let mut tx = w.tx().await;
        let given = [
            "..\\..\\x.jpg",
            "a/b.jpg",
            "a%2Fb.jpg",
            "..",
            "bell\u{7}.jpg",
            "../../etc/passwd",
        ];
        let mut photos = Vec::new();
        for at in 0..given.len() {
            photos.push(
                asset(
                    &mut tx,
                    &owner,
                    Uuid::now_v7(),
                    &format!("2026-07-12 1{at}:00:00"),
                )
                .await,
            );
        }
        let named: Vec<(Uuid, &str)> = photos.iter().copied().zip(given).collect();
        prepare(&mut tx, &named).await;
        tx.commit().await.unwrap();

        let ids: Vec<String> = photos.iter().map(|id| global(*id)).collect();
        let all = download(&w.app(&owner), serde_json::json!({"assets": ids})).await;

        assert_eq!(
            names(&all),
            [
                "..%5C..%5Cx.jpg",
                "a%2Fb.jpg",
                // Equal to the one before once made safe, so numbered.
                "a%2Fb (2).jpg",
                "%2E%2E",
                "bell%07.jpg",
                "..%2F..%2Fetc%2Fpasswd",
            ]
        );
        for (name, _) in &all {
            assert!(!name.contains(['/', '\\']) && !name.chars().any(char::is_control));
        }
    }

    #[tokio::test]
    async fn a_clip_gives_a_viewer_nothing_of_the_owners_file_name() {
        let w = world("Stream clip name").await;
        let owner = w.member().await;
        let viewer = w.member().await;
        let (still, clip, ..) = live(&w, &owner, "IMG_1.heic", "IMG_1.private note").await;
        let mut tx = w.tx().await;
        let album = album_of(&w.h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        item(&mut tx, album, clip, &owner).await;
        share_album(&mut tx, &owner, album, &viewer, &[still, clip]).await;
        tx.commit().await.unwrap();

        let seen = download(
            &w.app(&viewer),
            serde_json::json!({"album": album_global(album)}),
        )
        .await;
        let own = download(
            &w.app(&owner),
            serde_json::json!({"assets": [global(still)]}),
        )
        .await;

        // The clip is there, named like the still, without an extension: ".private note" is
        // not plainly one.
        assert_eq!(seen.len(), 2, "{:?}", names(&seen));
        let (still_name, clip_name) = (&seen[0].0, &seen[1].0);
        assert_eq!(still_name.rsplit_once('.').map(|(_, e)| e), Some("heic"));
        assert_eq!(clip_name, still_name.strip_suffix(".heic").unwrap());
        assert!(seen.iter().all(|(name, _)| !name.contains("private")));
        // The owner's clip goes by the same rule: it is a .mov or .mp4 anyway.
        assert_eq!(names(&own), ["IMG_1.heic", "IMG_1"]);
    }

    #[tokio::test]
    async fn a_clip_keeps_no_suffix_for_someone_who_holds_only_the_still() {
        let w = world("Stream clip holder").await;
        let owner = w.member().await;
        let friend = w.member().await;
        let (still, clip, still_file, _) =
            live(&w, &owner, "IMG_2.heic", "IMG_2.private note").await;
        let mut tx = w.tx().await;
        let album = album_of(&w.h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        item(&mut tx, album, clip, &owner).await;
        share_album(&mut tx, &owner, album, &friend, &[still, clip]).await;
        // The friend holds the still's file, and so the still, but not the clip's file.
        engine()
            .write(
                &mut tx,
                &owner,
                &[TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", still_file),
                    "viewer",
                    account(&friend),
                ))],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let got = download(
            &w.app(&friend),
            serde_json::json!({"album": album_global(album)}),
        )
        .await;

        // The still goes by its own name, as the friend holds it; the clip's raw suffix is not
        // the friend's to read.
        assert_eq!(names(&got), ["IMG_2.heic", "IMG_2"]);
    }

    #[tokio::test]
    async fn only_the_clip_the_plan_named_is_written() {
        let w = world("Stream other clip").await;
        let owner = w.member().await;
        let (still, _, still_file, _) = live(&w, &owner, "IMG_3.heic", "IMG_3.mov").await;
        // The plan named a clip that is not the one the still is paired with now.
        let plan = Plan {
            items: vec![Item {
                asset: still,
                clip: Some(Uuid::now_v7()),
            }],
            bytes: 0,
        };
        let (ctx, principal) = (w.ctx.clone(), owner.clone());
        let scope = TxScope::from_principal(&principal).unwrap();
        let body = stube_zip_stream::stream(move |zip| async move {
            write_zip(&ctx, &scope, &principal, plan, 0, zip).await
        });
        let zip = axum::body::to_bytes(Body::from_stream(body), 1 << 22)
            .await
            .unwrap();

        let all = entries(zip.to_vec()).await;

        // The clip that was not promised is not written; the one that was cannot be, and counts
        // as one photo that could not be added.
        assert_eq!(names(&all), ["IMG_3.heic", "_stube-skipped.txt"]);
        assert_eq!(all[0].1, bytes_of(still_file));
        assert_eq!(
            String::from_utf8(all[1].1.clone()).unwrap(),
            "1 photo could not be added. It was removed or is no longer available to you.\n"
        );
    }

    #[tokio::test]
    async fn a_clip_that_goes_away_is_counted_as_a_photo() {
        let w = world("Stream clip gone").await;
        let owner = w.member().await;
        let (still, _, still_file, clip_file) = live(&w, &owner, "IMG_5.heic", "IMG_5.mov").await;
        let app = w.app(&owner);
        let (address, _) = ask(&app, serde_json::json!({"assets": [global(still)]})).await;
        w.files.gone.lock().unwrap().insert(clip_file);

        let (status, _, zip) = send(&app, Method::GET, &address, None).await;
        let all = entries(zip.to_vec()).await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(names(&all), ["IMG_5.heic", "_stube-skipped.txt"]);
        assert_eq!(all[0].1, bytes_of(still_file));
        let report = String::from_utf8(all[1].1.clone()).unwrap();
        assert_eq!(
            report,
            "1 photo could not be added. It was removed or is no longer available to you.\n"
        );
        assert!(
            !report.to_lowercase().contains("clip") && !report.to_lowercase().contains("motion")
        );
    }

    #[tokio::test]
    async fn a_photo_removed_meanwhile_is_left_out_and_counted() {
        let w = world("Stream removed").await;
        let owner = w.member().await;
        let mut tx = w.tx().await;
        let files = [
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        ];
        let mut photos = Vec::new();
        for (at, file) in files.iter().enumerate() {
            photos.push(asset(&mut tx, &owner, *file, &format!("2026-07-12 1{at}:00:00")).await);
        }
        prepare(
            &mut tx,
            &[
                (photos[0], "keep.jpg"),
                (photos[1], "secret-name.jpg"),
                (photos[2], "_stube-skipped.txt"),
                (photos[3], "other-secret.jpg"),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        let app = w.app(&owner);
        let ids: Vec<String> = photos.iter().map(|id| global(*id)).collect();
        let (address, _) = ask(&app, serde_json::json!({"assets": ids})).await;
        // One is trashed before the stream starts, one disappears from Files before its turn.
        let mut tx = w.tx().await;
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(photos[1])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        w.files.gone.lock().unwrap().insert(files[3]);

        let (status, _, zip) = send(&app, Method::GET, &address, None).await;
        let all = entries(zip.to_vec()).await;

        assert_eq!(status, StatusCode::OK);
        // The report takes a free name, since a photo is called `_stube-skipped.txt`.
        assert_eq!(
            names(&all),
            ["keep.jpg", "_stube-skipped.txt", "_stube-skipped-1.txt"]
        );
        let report = String::from_utf8(all[2].1.clone()).unwrap();
        assert_eq!(
            report,
            "2 photos could not be added. They were removed or are no longer available to you.\n"
        );
        for secret in [
            "secret",
            "keep",
            "jpg",
            "stube:",
            &photos[1].to_string(),
            &files[3].to_string(),
        ] {
            assert!(!report.contains(secret), "{secret}");
        }
    }

    #[tokio::test]
    async fn the_report_is_absent_when_nothing_is_missing() {
        let w = world("Stream complete").await;
        let owner = w.member().await;
        let (still, ..) = live(&w, &owner, "IMG_2.heic", "IMG_2.mov").await;

        let all = download(
            &w.app(&owner),
            serde_json::json!({"assets": [global(still)]}),
        )
        .await;

        assert!(
            names(&all)
                .iter()
                .all(|name| !name.starts_with("_stube-skipped"))
        );
    }

    #[tokio::test]
    async fn a_read_that_fails_half_way_ends_the_stream_with_an_error() {
        let w = world("Stream breaks").await;
        let owner = w.member().await;
        let mut tx = w.tx().await;
        let file = Uuid::now_v7();
        let photo = asset(&mut tx, &owner, file, "2026-07-12 10:00:00").await;
        prepare(&mut tx, &[]).await;
        tx.commit().await.unwrap();
        w.files.broken.lock().unwrap().insert(file);
        let app = w.app(&owner);
        let (address, _) = ask(&app, serde_json::json!({"assets": [global(photo)]})).await;

        let response = app
            .clone()
            .oneshot(
                http::Request::builder()
                    .method(Method::GET)
                    .uri(address)
                    .header(header::AUTHORIZATION, "Bearer timeline-test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(
            response.status(),
            StatusCode::OK,
            "the headers are out before the bytes"
        );
        assert!(
            axum::body::to_bytes(response.into_body(), 1 << 22)
                .await
                .is_err(),
            "a truncated ZIP never ends like a complete one"
        );
    }
}
