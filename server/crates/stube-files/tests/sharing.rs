//! Sharing and link principals on Files objects (files task 14.1 and 14.2).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;
#[path = "sharing/link_view.rs"]
mod link_view;
#[path = "sharing/streamed.rs"]
mod streamed;

use std::sync::{Arc, Mutex};

use common::{
    FakeBlobs, account_of, app, app_with_verifier, begin, call, context, context_with, engine,
    file_with_content, grant, home, household, linked_folder, member, migrated, request,
};
use http::{Method, StatusCode};
use stube_authz::http::Api;
use stube_authz::links::{LinkRequest, RedeemRequest, create, redeem};
use stube_authz::shares::ShareObjects;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_identity::clock::{Clock, SystemClock};
use stube_identity::tokens::keys::SigningKeys;
use stube_identity::tokens::verify::{Resource, TokenVerifiers};
use stube_sdk::principal::{Jti, Scopes};
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{
    BoxFuture, GlobalId, HouseholdId, IssuedToken, LinkLookup, LinkState, LinkTokenIssuer,
    ObjectRef, ObjectSummary, Principal, Problem,
};
use uuid::Uuid;

/// A link principal with `scopes` in `household`.
fn link_principal(household: HouseholdId, link: GlobalId, scopes: Scopes) -> Principal {
    Principal::mint_link(link, household, Jti::new("link"), scopes)
}

fn read_scopes() -> Scopes {
    ["files:read"].into_iter().collect()
}

fn gid(id: Uuid) -> GlobalId {
    GlobalId::from_parts("files", "folder", id).unwrap()
}

/// A live `core.share_links` row for `link`, so the engine's link expansion accepts it.
async fn live_link(db: &stube_db::Db, household: HouseholdId, link: Uuid, object: Uuid) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
           token_hash, expires_at, created_by) \
         VALUES ($1, $2, 'files/folder', $3, 'viewer', $4, now() + interval '1 day', $5)",
    )
    .bind(link)
    .bind(household)
    .bind(object)
    .bind([7u8; 32].to_vec())
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A home with a linked folder `F`, a child file, and a sibling folder.
async fn linked_home(db: &TestDb, alice: &Principal, link: Uuid) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
    let h = alice.household_id().unwrap();
    let ctx = context(db.db());
    let (space, root) = home(&ctx, alice).await;
    let mut tx = begin(db.db(), h).await;
    let folder = linked_folder(&mut tx, alice, space, root, "Shared").await;
    let sibling = linked_folder(&mut tx, alice, space, root, "Private").await;
    // The caller's blob store serves this hash.
    let hash = [9u8; 32];
    let file = file_with_content(
        &mut tx,
        space,
        folder,
        "note.txt",
        &hash,
        Some("text/plain"),
        14,
    )
    .await;
    let sibling_file = file_with_content(
        &mut tx,
        space,
        sibling,
        "private.mp4",
        &[8; 32],
        Some("video/mp4"),
        14,
    )
    .await;
    grant(
        &mut tx,
        alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(alice),
            ),
            (
                ObjectRef::new("files/folder", folder),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", root),
            ),
            (
                ObjectRef::new("files/folder", sibling),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", root),
            ),
            (
                ObjectRef::new("files/file", file),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", folder),
            ),
            (
                ObjectRef::new("files/file", sibling_file),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", sibling),
            ),
            (
                ObjectRef::new("files/folder", folder),
                "viewer",
                stube_sdk::authz::SubjectRef::new("core/link", link),
            ),
        ],
    )
    .await;
    tx.commit().await.unwrap();
    live_link(db.db(), h, link, folder).await;
    (folder, sibling, file, sibling_file, space)
}

#[tokio::test(flavor = "multi_thread")]
async fn link_lists_and_downloads_linked_folder() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let link = Uuid::now_v7();
    let (folder, _sibling, file, _, _space) = linked_home(&db, &alice, link).await;
    let blobs = FakeBlobs::default();
    blobs.store([9; 32], b"linked content", Some("text/plain"));
    let blobs = Arc::new(blobs);
    let visitor = link_principal(h, gid(link), read_scopes());
    let web = app(&db, context_with(db.db(), blobs), visitor, "link");

    let (status, body) = call(
        web.clone(),
        Method::GET,
        &format!("/api/files/v1/folders/{folder}/children"),
        "link",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, _headers, body) = request(
        web.clone(),
        Method::GET,
        &format!("/api/files/v1/files/{file}/content"),
        "link",
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let (status, body) = call(
        web,
        Method::GET,
        &format!("/api/files/v1/nodes/{file}/path"),
        "link",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let first = body["items"][0]["id"].as_str().unwrap();
    assert_eq!(
        first,
        format!("stube:files:folder:{folder}"),
        "path starts at the link"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn link_cannot_reach_sibling() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let link = Uuid::now_v7();
    let (_folder, sibling, _file, _, _space) = linked_home(&db, &alice, link).await;
    let visitor = link_principal(h, gid(link), read_scopes());
    let web = app(&db, context(db.db()), visitor, "link");

    let (status, body) = call(
        web,
        Method::GET,
        &format!("/api/files/v1/nodes/{sibling}"),
        "link",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn link_mode_range_read_stays_root_scoped() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let link = Uuid::now_v7();
    let (_, _, file, sibling_file, _) = linked_home(&db, &alice, link).await;
    let blobs = FakeBlobs::default();
    blobs.store([9; 32], b"linked content", Some("text/plain"));
    blobs.store([8; 32], b"private secret", Some("video/mp4"));
    let visitor = link_principal(h, gid(link), read_scopes());
    let web = app(&db, context_with(db.db(), Arc::new(blobs)), visitor, "link");

    let (status, headers, body) = request(
        web.clone(),
        Method::GET,
        &format!("/api/files/v1/files/{file}/content?disposition=inline"),
        "link",
        &[("range", "bytes=0-5")],
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(headers[http::header::CONTENT_RANGE], "bytes 0-5/14");
    assert_eq!(body.as_ref(), b"linked");

    let (status, headers, body) = request(
        web,
        Method::GET,
        &format!("/api/files/v1/files/{sibling_file}/content?disposition=inline"),
        "link",
        &[("range", "bytes=0-5")],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        headers[http::header::CONTENT_TYPE],
        "application/problem+json"
    );
    let private_prefix = b"privat";
    assert!(
        !body
            .windows(private_prefix.len())
            .any(|window| window == private_prefix)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn link_on_write_route_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let link = Uuid::now_v7();
    let (folder, _sibling, _file, _, _space) = linked_home(&db, &alice, link).await;
    let visitor = link_principal(h, gid(link), read_scopes());
    let web = app(&db, context(db.db()), visitor, "link");

    let (status, body) = call(
        web,
        Method::POST,
        "/api/files/v1/folders",
        "link",
        Some("\"create\""),
        Some(&format!(
            r#"{{"parent":"stube:files:folder:{folder}","name":"New"}}"#
        )),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn link_on_spaces_is_forbidden() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let link = Uuid::now_v7();
    live_link(db.db(), h, link, Uuid::now_v7()).await;
    let visitor = link_principal(h, gid(link), read_scopes());
    let web = app(&db, context(db.db()), visitor, "link");

    let (status, body) = call(web, Method::GET, "/api/files/v1/spaces", "link", None, None).await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_and_restore_keep_shares() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let bob = member(db.db(), h, "member").await;
    let ctx = context(db.db());
    let (space, root) = home(&ctx, &alice).await;
    let folder = {
        let mut tx = begin(db.db(), h).await;
        let folder = linked_folder(&mut tx, &alice, space, root, "Trips").await;
        grant(
            &mut tx,
            &alice,
            vec![
                (
                    ObjectRef::new("files/folder", root),
                    "owner",
                    account_of(&alice),
                ),
                (
                    ObjectRef::new("files/folder", folder),
                    "parent",
                    stube_sdk::authz::SubjectRef::new("files/folder", root),
                ),
                (
                    ObjectRef::new("files/folder", folder),
                    "viewer",
                    account_of(&bob),
                ),
            ],
        )
        .await;
        tx.commit().await.unwrap();
        folder
    };
    let alice_app = app(&db, context(db.db()), alice.clone(), "alice");
    let bob_app = app(&db, context(db.db()), bob.clone(), "bob");

    let (status, body) = call(
        alice_app.clone(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        "alice",
        Some("\"trash\""),
        None,
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::NO_CONTENT,
        "{body}"
    );
    let (status, _) = call(
        bob_app.clone(),
        Method::GET,
        &format!("/api/files/v1/nodes/{folder}"),
        "bob",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "trashed");

    let (status, body) = call(
        alice_app,
        Method::POST,
        &format!("/api/files/v1/trash/{folder}/restore"),
        "alice",
        Some("\"restore\""),
        Some("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        bob_app,
        Method::GET,
        &format!("/api/files/v1/nodes/{folder}"),
        "bob",
        None,
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the share survived the trash: {body}"
    );
}

/// A resolver that knows one folder.
struct Catalog(GlobalId);

impl ShareObjects for Catalog {
    fn resolve<'a>(
        &'a self,
        _: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            Ok(ids
                .iter()
                .filter(|id| *id == &self.0)
                .map(|id| {
                    ObjectSummary::new(
                        id.clone(),
                        "files/folder",
                        "Shared",
                        "folder",
                        OffsetDateTime::now_utc(),
                        format!("/files/folder/{}", id.uuid()),
                    )
                })
                .collect())
        })
    }
}

#[derive(Default)]
struct FakeIssuer(Mutex<Vec<Scopes>>);

impl LinkTokenIssuer for FakeIssuer {
    fn issue<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a GlobalId,
        scopes: &'a Scopes,
    ) -> BoxFuture<'a, Result<IssuedToken, Problem>> {
        Box::pin(async move {
            let mut recorded = self.0.lock().unwrap();
            recorded.push(scopes.clone());
            Ok(IssuedToken::new(
                format!("token-{}", recorded.len()),
                OffsetDateTime::now_utc() + Duration::minutes(10),
            ))
        })
    }
}

/// The authz routes' services over the Files engine and one folder.
fn link_api(db: &TestDb, folder: GlobalId, issuer: Arc<dyn LinkTokenIssuer>) -> Api {
    Api::new(Arc::new(engine()))
        .with_objects(Arc::new(Catalog(folder)))
        .with_public_url("https://stube.test".to_owned())
        .with_db(db.db().clone())
        .with_link_issuer(issuer)
}

/// A folder `alice` owns in her home.
async fn owned_folder(db: &TestDb, alice: &Principal, ctx: &stube_sdk::ModuleCtx) -> Uuid {
    let h = alice.household_id().unwrap();
    let (space, root) = home(ctx, alice).await;
    let mut tx = begin(db.db(), h).await;
    let folder = linked_folder(&mut tx, alice, space, root, "Shared").await;
    grant(
        &mut tx,
        alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(alice),
            ),
            (
                ObjectRef::new("files/folder", folder),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", root),
            ),
        ],
    )
    .await;
    tx.commit().await.unwrap();
    folder
}

#[tokio::test(flavor = "multi_thread")]
async fn editor_link_is_rejected() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "owner").await;
    let ctx = context(db.db());
    let folder = owned_folder(&db, &alice, &ctx).await;
    let api = link_api(&db, gid(folder), Arc::new(FakeIssuer::default()));

    let problem = create(
        &ctx,
        &api,
        &alice,
        &LinkRequest {
            object: format!("stube:files:folder:{folder}"),
            role: "editor".to_owned(),
            expires_at: None,
            password: None,
        },
    )
    .await
    .unwrap_err();

    assert_eq!(problem.status(), StatusCode::BAD_REQUEST);
    assert_eq!(problem.extensions()["errors"][0]["pointer"], "/role");
}

#[tokio::test(flavor = "multi_thread")]
async fn viewer_link_token_has_files_read_only() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "owner").await;
    let ctx = context(db.db());
    let folder = owned_folder(&db, &alice, &ctx).await;
    let issuer = Arc::new(FakeIssuer::default());
    let api = link_api(&db, gid(folder), issuer.clone());
    let created = create(
        &ctx,
        &api,
        &alice,
        &LinkRequest {
            object: format!("stube:files:folder:{folder}"),
            role: "viewer".to_owned(),
            expires_at: None,
            password: None,
        },
    )
    .await
    .unwrap();

    redeem(
        &ctx,
        &api,
        &RedeemRequest {
            token: created.token,
            password: None,
        },
    )
    .await
    .unwrap();

    let scopes = issuer.0.lock().unwrap()[0].clone();
    assert_eq!(scopes.iter().collect::<Vec<_>>(), ["files:read"]);
}

/// A link lookup over the fixture's rows.
struct Lookup(stube_db::Db);

impl LinkLookup for Lookup {
    fn lookup<'a>(
        &'a self,
        link_id: &'a GlobalId,
    ) -> BoxFuture<'a, Result<Option<LinkState>, Problem>> {
        let db = self.0.clone();
        Box::pin(async move {
            let mut tx = db.instance_tx().await.map_err(|e| Problem::internal(&e))?;
            let row: Option<(HouseholdId, OffsetDateTime, Option<OffsetDateTime>)> =
                sqlx::query_as(
                    "SELECT household_id, expires_at, revoked_at FROM core.share_links \
                      WHERE id = $1",
                )
                .bind(link_id.uuid())
                .fetch_optional(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            tx.commit().await.map_err(|e| Problem::internal(&e))?;
            Ok(row.map(|(household, expires, revoked)| {
                LinkState::new(household, revoked.is_some(), Some(expires), read_scopes())
            }))
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn revoked_link_with_valid_token_is_unauthenticated() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let link = Uuid::now_v7();
    let (folder, _sibling, _file, _, _space) = linked_home(&db, &alice, link).await;
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let signing = SigningKeys::new(db.db().clone(), sealer, Arc::clone(&clock));
    signing.rotate().await.unwrap();
    let verifiers = TokenVerifiers::new(
        db.db().clone(),
        signing,
        &"https://home.example".parse().unwrap(),
        clock,
    );
    verifiers.attach_link_lookup(Arc::new(Lookup(db.db().clone())));
    let link_id = GlobalId::from_parts("core", "link", link).unwrap();
    let token = verifiers.issue(h, &link_id, &read_scopes()).await.unwrap();
    verifiers
        .verifier(Resource::Api)
        .verify(&token.access_token)
        .await
        .expect("the issued link token verifies");
    let web = app_with_verifier(&db, context(db.db()), verifiers.verifier(Resource::Api));

    let (status, body) = call(
        web.clone(),
        Method::GET,
        &format!("/api/files/v1/folders/{folder}/children"),
        &token.access_token,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.share_links SET revoked_at = now() WHERE id = $1")
        .bind(link)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, body) = call(
        web,
        Method::GET,
        &format!("/api/files/v1/folders/{folder}/children"),
        &token.access_token,
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_guests_submit_without_reading() {
    let SubmissionFixture {
        db,
        h,
        folder,
        web,
        _storage,
        alice,
        ctx,
        api,
        id,
        tokens,
    } = submission_fixture().await;
    let path = format!("/api/files/v1/submissions/{folder}?name=form.pdf");
    let [first, second] = tokens;
    let owner = app(&db, ctx.clone(), alice.clone(), "owner");
    for (token, name) in [(&first, "guest1"), (&second, "guest2"), (&first, "guest1")] {
        let (status, _, body) = common::send(
            web.clone(),
            Method::POST,
            &path,
            token,
            &[("idempotency-key", &format!("\"{name}\""))],
            Some(name.as_bytes()),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body:?}");
        assert!(body.is_empty());
    }
    let mut tx = begin(db.db(), h).await;
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM m_files.nodes WHERE parent_id=$1 ORDER BY name")
            .bind(folder)
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(ids.len(), 2);
    let mut contents = Vec::new();
    let mut denied = vec![
        format!("folders/{folder}/children"),
        format!("folders/{folder}/archive"),
    ];
    for id in ids {
        let content = format!("files/{id}/content");
        let (status, _, body) = request(
            owner.clone(),
            Method::GET,
            &format!("/api/files/v1/{content}"),
            "owner",
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        contents.push(body.to_vec());
        denied.push(content);
    }
    contents.sort();
    assert_eq!(contents, [b"guest1".to_vec(), b"guest2".to_vec()]);
    for token in [&first, &second] {
        for resource in &denied {
            let (status, problem) = call(
                web.clone(),
                Method::GET,
                &format!("/api/files/v1/{resource}"),
                token,
                None,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(problem["type"], "urn:stube:problem:forbidden");
        }
    }
    stube_authz::links::revoke(&ctx, &api, &alice, &id)
        .await
        .unwrap();
    for token in [&first, &second] {
        let (status, _, _) =
            common::send(web.clone(), Method::POST, &path, token, &[], Some(b"late")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

struct SubmissionFixture {
    db: TestDb,
    h: HouseholdId,
    alice: Principal,
    ctx: stube_sdk::ModuleCtx,
    api: Api,
    id: String,
    folder: Uuid,
    web: axum::Router,
    tokens: [String; 2],
    _storage: common::Storage,
}

async fn submission_fixture() -> SubmissionFixture {
    let db = migrated().await;
    let h = household(db.db(), "Home").await;
    let alice = member(db.db(), h, "member").await;
    let storage = common::Storage::unlimited(db.db());
    let ctx = context_with(db.db(), storage.handle());
    let folder = owned_folder(&db, &alice, &ctx).await;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let signing = SigningKeys::new(db.db().clone(), common::sealer(), clock.clone());
    signing.rotate().await.unwrap();
    let issuer = Arc::new(TokenVerifiers::new(
        db.db().clone(),
        signing,
        &"https://home.example".parse().unwrap(),
        clock,
    ));
    issuer.attach_link_lookup(Arc::new(stube_authz::links::LinkStore::new(
        db.db().clone(),
        engine().schema_arc(),
    )));
    let api = link_api(&db, gid(folder), issuer.clone());
    let created = create(
        &ctx,
        &api,
        &alice,
        &LinkRequest {
            object: gid(folder).to_string(),
            role: "uploader".into(),
            expires_at: None,
            password: None,
        },
    )
    .await
    .unwrap();
    let mut tokens = [String::new(), String::new()];
    for token in &mut tokens {
        let response = redeem(
            &ctx,
            &api,
            &RedeemRequest {
                token: created.token.clone(),
                password: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            response.submission_url,
            Some(format!("/api/files/v1/submissions/{folder}"))
        );
        *token = response.access_token;
    }
    let web = app_with_verifier(&db, ctx.clone(), issuer.verifier(Resource::Api));
    SubmissionFixture {
        db,
        h,
        alice,
        ctx,
        api,
        id: created.id,
        folder,
        web,
        tokens,
        _storage: storage,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn revocation_during_submission() {
    let SubmissionFixture {
        db,
        h,
        alice,
        ctx,
        api,
        id,
        folder,
        web,
        _storage,
        tokens,
    } = submission_fixture().await;
    let mut blocker = begin(db.db(), h).await;
    sqlx::query("SELECT id FROM m_files.nodes WHERE id=$1 FOR UPDATE")
        .bind(folder)
        .execute(blocker.conn())
        .await
        .unwrap();
    let pending = tokio::spawn(async move {
        common::send(
            web,
            Method::POST,
            &format!("/api/files/v1/submissions/{folder}?name=late.pdf"),
            &tokens[0],
            &[],
            Some(b"late"),
        )
        .await
    });
    // The guest passed preflight and is waiting to publish into the locked folder.
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted \
                 AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(blocker.conn())
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    stube_authz::links::revoke(&ctx, &api, &alice, &id)
        .await
        .unwrap();
    blocker.commit().await.unwrap();
    assert_eq!(pending.await.unwrap().0, StatusCode::NOT_FOUND);
    let mut tx = begin(db.db(), h).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE parent_id=$1")
        .bind(folder)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn expired_submission_token_cannot_publish() {
    let fixture = submission_fixture().await;
    let mut tx = begin(fixture.db.db(), fixture.h).await;
    sqlx::query("UPDATE core.share_links SET expires_at = now() - interval '1 minute'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, problem) = call(
        fixture.web,
        Method::POST,
        &format!("/api/files/v1/submissions/{}?name=form.pdf", fixture.folder),
        &fixture.tokens[0],
        None,
        Some("late"),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(problem["type"], "urn:stube:problem:unauthenticated");
}

#[tokio::test(flavor = "multi_thread")]
async fn submission_only_accepts_the_exact_folder() {
    let f = submission_fixture().await;
    let (space, root) = home(&f.ctx, &f.alice).await;
    let mut tx = begin(f.db.db(), f.h).await;
    let sibling = linked_folder(&mut tx, &f.alice, space, root, "Sibling").await;
    let nested = linked_folder(&mut tx, &f.alice, space, f.folder, "Nested").await;
    tx.commit().await.unwrap();
    let other = household(f.db.db(), "Elsewhere").await;
    let bob = member(f.db.db(), other, "member").await;
    let foreign = owned_folder(&f.db, &bob, &f.ctx).await;
    for (house, destination) in [(f.h, sibling), (f.h, nested), (other, foreign)] {
        let path = format!("/api/files/v1/submissions/{destination}?name=form.pdf");
        let (status, problem) = call(
            f.web.clone(),
            Method::POST,
            &path,
            &f.tokens[0],
            None,
            Some("wrong"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem["type"], "urn:stube:problem:not-found");
        let mut tx = begin(f.db.db(), house).await;
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE parent_id=$1")
                .bind(destination)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(count, 0);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn expiry_during_submission_rolls_back_metadata() {
    let f = submission_fixture().await;
    let mut tx = begin(f.db.db(), f.h).await;
    // Simulate expiry as the file metadata settles, without a wall-clock sleep.
    sqlx::raw_sql(
        "CREATE FUNCTION m_files.expire_request() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            UPDATE core.share_links SET expires_at = clock_timestamp() - interval '1 second';
            RETURN NEW;
         END $$;
         CREATE TRIGGER expire_request AFTER UPDATE OF size ON m_files.nodes
         FOR EACH ROW EXECUTE FUNCTION m_files.expire_request();",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let path = format!("/api/files/v1/submissions/{}?name=form.pdf", f.folder);
    let (status, problem) =
        call(f.web, Method::POST, &path, &f.tokens[0], None, Some("late")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    let mut tx = begin(f.db.db(), f.h).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE parent_id=$1")
        .bind(f.folder)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(count, 0);
}

impl SubmissionFixture {
    async fn send(&self, token: &str, name: &str, body: &[u8]) -> (StatusCode, serde_json::Value) {
        let path = format!("/api/files/v1/submissions/{}?name={name}", self.folder);
        let key = format!("\"{}\"", Uuid::now_v7());
        let (status, _, body) = common::send(
            self.web.clone(),
            Method::POST,
            &path,
            token,
            &[("idempotency-key", &key)],
            Some(body),
        )
        .await;
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    /// Sets what the fixture's link has already received.
    async fn received(&self, files: i32, bytes: i64, in_this_minute: i32) {
        let mut tx = begin(self.db.db(), self.h).await;
        sqlx::query(
            "INSERT INTO m_files.link_budgets \
             (household_id, link_id, files, bytes, window_files) VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (household_id, link_id) DO UPDATE \
             SET files = $3, bytes = $4, window_files = $5, window_started_at = now()",
        )
        .bind(self.h.uuid())
        .bind(&self.id)
        .bind(files)
        .bind(bytes)
        .bind(in_this_minute)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// How many files the folder holds, and how many blobs the household.
    async fn stored(&self) -> (i64, i64) {
        let mut tx = begin(self.db.db(), self.h).await;
        let stored = sqlx::query_as(
            "SELECT (SELECT count(*) FROM m_files.nodes WHERE parent_id = $1), \
                    (SELECT count(*) FROM core.blobs)",
        )
        .bind(self.folder)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        stored
    }
}

const FULL: &str =
    "This request can't take any more files. Ask the person who sent it for a new link.";
const LINK_BYTES: i64 = 500 * 1024 * 1024;

#[tokio::test(flavor = "multi_thread")]
async fn parallel_submissions_cannot_pass_the_budget() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    f.received(499, 0, 0).await;

    let answers = tokio::join!(
        f.send(token, "a", b"first"),
        f.send(token, "b", b"second"),
        f.send(token, "c", b"third"),
        f.send(token, "d", b"fourth"),
    );

    let answers = [answers.0, answers.1, answers.2, answers.3];
    let accepted = answers
        .iter()
        .filter(|(status, _)| *status == StatusCode::NO_CONTENT)
        .count();
    assert_eq!(accepted, 1, "{answers:?}");
    for (status, problem) in &answers {
        if *status != StatusCode::NO_CONTENT {
            // Full, or full as long as the winner is still on the way.
            assert!(
                *status == StatusCode::INSUFFICIENT_STORAGE
                    || *status == StatusCode::TOO_MANY_REQUESTS,
                "{problem}"
            );
            if *status == StatusCode::INSUFFICIENT_STORAGE {
                assert_eq!(problem["detail"], FULL);
            }
        }
    }
    assert_eq!(f.stored().await.0, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_links_bytes_and_uploads_per_minute_are_bounded() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    f.received(0, LINK_BYTES - 4, 0).await;

    assert_eq!(
        f.send(token, "over", b"12345").await.0,
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(
        f.send(token, "fits", b"1234").await.0,
        StatusCode::NO_CONTENT
    );

    f.received(0, 0, 60).await;
    assert_eq!(
        f.send(token, "soon", b"x").await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(f.stored().await, (1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_submission_stores_no_blob() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    f.received(500, 0, 0).await;
    assert_eq!(
        f.send(token, "full", b"one").await.0,
        StatusCode::INSUFFICIENT_STORAGE
    );

    f.received(0, 0, 0).await;
    let mut tx = begin(f.db.db(), f.h).await;
    sqlx::query(
        "INSERT INTO m_files.dav_locks \
         (household_id, node_id, token, depth_infinity, account_id, expires_at) \
         VALUES ($1, $2, $3, false, $4, now() + interval '1 hour')",
    )
    .bind(f.h.uuid())
    .bind(f.folder)
    .bind(Uuid::now_v7())
    .bind(f.alice.account_id().unwrap().uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        f.send(token, "locked", b"two").await.0,
        StatusCode::CONFLICT
    );

    assert_eq!(f.stored().await, (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn each_link_has_its_own_budget_and_a_closed_one_stays_closed() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    f.received(500, 0, 0).await;
    let other = create(
        &f.ctx,
        &f.api,
        &f.alice,
        &LinkRequest {
            object: gid(f.folder).to_string(),
            role: "uploader".into(),
            expires_at: None,
            password: None,
        },
    )
    .await
    .unwrap();
    let other = redeem(
        &f.ctx,
        &f.api,
        &RedeemRequest {
            token: other.token,
            password: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        f.send(&other.access_token, "theirs", b"x").await.0,
        StatusCode::NO_CONTENT
    );

    stube_authz::links::revoke(&f.ctx, &f.api, &f.alice, &f.id)
        .await
        .unwrap();
    assert_eq!(
        f.send(token, "late", b"x").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_folder_refusal_is_not_replayed() {
    let f = submission_fixture().await;
    let path = format!("/api/files/v1/submissions/{}?name=form.pdf", f.folder);
    let send = || {
        common::send(
            f.web.clone(),
            Method::POST,
            &path,
            &f.tokens[0],
            &[("idempotency-key", "\"same\"")],
            Some(b"form"),
        )
    };
    let mut tx = begin(f.db.db(), f.h).await;
    sqlx::query(
        "INSERT INTO m_files.dav_locks \
         (household_id, node_id, token, depth_infinity, account_id, expires_at) \
         VALUES ($1, $2, $3, false, $4, now() + interval '1 hour')",
    )
    .bind(f.h.uuid())
    .bind(f.folder)
    .bind(Uuid::now_v7())
    .bind(f.alice.account_id().unwrap().uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(send().await.0, StatusCode::CONFLICT);

    let mut tx = begin(f.db.db(), f.h).await;
    sqlx::query("DELETE FROM m_files.dav_locks")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(send().await.0, StatusCode::NO_CONTENT);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_submission_is_named_when_the_numbered_names_are_taken() {
    let f = submission_fixture().await;
    let token = &f.tokens[0];
    assert_eq!(
        f.send(token, "form.pdf", b"first").await.0,
        StatusCode::NO_CONTENT
    );
    let mut tx = begin(f.db.db(), f.h).await;
    sqlx::query(
        "INSERT INTO m_files.nodes \
         SELECT (jsonb_populate_record(n, jsonb_build_object( \
             'id', gen_random_uuid(), 'name', 'form (' || i || ').pdf', \
             'name_key', 'form (' || i || ').pdf'))).* \
         FROM m_files.nodes n, generate_series(1, 1000) i \
         WHERE n.parent_id = $1 AND n.name = 'form.pdf'",
    )
    .bind(f.folder)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (status, problem) = f.send(token, "form.pdf", b"another").await;

    assert_eq!(status, StatusCode::NO_CONTENT, "{problem}");
    let mut tx = begin(f.db.db(), f.h).await;
    let random: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_files.nodes \
         WHERE parent_id = $1 AND name ~ '^form \\([0-9a-f]{8}\\)\\.pdf$'",
    )
    .bind(f.folder)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(random, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_counts_only_what_is_below_its_folder() {
    let db = migrated().await;
    let h = household(db.db(), "A").await;
    let alice = member(db.db(), h, "member").await;
    let link = Uuid::now_v7();
    let (folder, _sibling, _file, _, space) = linked_home(&db, &alice, link).await;
    {
        let mut tx = begin(db.db(), h).await;
        let inner = linked_folder(&mut tx, &alice, space, folder, "inner").await;
        linked_folder(&mut tx, &alice, space, inner, "deeper").await;
        tx.commit().await.unwrap();
    }
    let visitor = link_principal(h, gid(link), read_scopes());
    let web = app(&db, context(db.db()), visitor, "link");

    let (status, body) = call(
        web,
        Method::GET,
        &format!("/api/files/v1/folders/{folder}/children"),
        "link",
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    let inner = items.iter().find(|item| item["name"] == "inner").unwrap();
    assert_eq!(
        inner["child_count"],
        serde_json::json!({"shown": 1, "hidden": 0})
    );
    assert!(!body.to_string().contains("Private"));
}
