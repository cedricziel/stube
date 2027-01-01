//! What a view link's bearer is shown: the linked folder or file and what lies in it,
//! and nothing that tells about the household around it. The denied cases come first.

use super::*;

use common::{FakeThumbnails, context_with_thumbnails};
use stube_sdk::{Thumbnail, ThumbnailSize};

/// The objects `alice` can link to: any folder or file.
struct Anything;

impl ShareObjects for Anything {
    fn resolve<'a>(
        &'a self,
        _: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            Ok(ids
                .iter()
                .map(|id| {
                    ObjectSummary::new(
                        id.clone(),
                        format!("{}/{}", id.module(), id.type_name()),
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

/// `Secret/Shared/inside.txt` beside `Secret/Sibling/other.txt`, and links into it.
struct View {
    db: TestDb,
    home: HouseholdId,
    alice: Principal,
    ctx: stube_sdk::ModuleCtx,
    thumbnails: Arc<FakeThumbnails>,
    api: Api,
    web: axum::Router,
    space: Uuid,
    secret: Uuid,
    shared: Uuid,
    sibling: Uuid,
    inside: Uuid,
    other: Uuid,
    /// A file of another household.
    foreign: Uuid,
    _storage: common::Storage,
}

async fn view() -> View {
    let db = migrated().await;
    let h = household(db.db(), "Home").await;
    let alice = member(db.db(), h, "member").await;
    let storage = common::Storage::unlimited(db.db());
    let blobs = FakeBlobs::default();
    blobs.store([9; 32], b"shared words", Some("text/plain"));
    let thumbnails = Arc::new(FakeThumbnails::default());
    let ctx = context_with_thumbnails(db.db(), Arc::new(blobs), thumbnails.clone());
    let (space, root) = home(&ctx, &alice).await;
    let mut tx = begin(db.db(), h).await;
    let secret = linked_folder(&mut tx, &alice, space, root, "Secret").await;
    let shared = linked_folder(&mut tx, &alice, space, secret, "Shared").await;
    let sibling = linked_folder(&mut tx, &alice, space, secret, "Sibling").await;
    let text = Some("text/plain");
    let inside = file_with_content(&mut tx, space, shared, "inside.txt", &[9; 32], text, 12).await;
    let other = file_with_content(&mut tx, space, sibling, "other.txt", &[9; 32], text, 12).await;
    let parent = |kind: &str, id, above| {
        (
            ObjectRef::new(format!("files/{kind}"), id),
            "parent",
            stube_sdk::authz::SubjectRef::new("files/folder", above),
        )
    };
    grant(
        &mut tx,
        &alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(&alice),
            ),
            parent("file", inside, shared),
            parent("file", other, sibling),
        ],
    )
    .await;
    sqlx::query("UPDATE m_files.nodes SET modified_by = $1")
        .bind(alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let elsewhere = household(db.db(), "Elsewhere").await;
    let bob = member(db.db(), elsewhere, "member").await;
    let (their_space, their_root) = home(&ctx, &bob).await;
    let mut tx = begin(db.db(), elsewhere).await;
    let foreign = file_with_content(
        &mut tx,
        their_space,
        their_root,
        "b.txt",
        &[9; 32],
        text,
        12,
    )
    .await;
    tx.commit().await.unwrap();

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
    let api = Api::new(Arc::new(engine()))
        .with_objects(Arc::new(Anything))
        .with_public_url("https://stube.test".to_owned())
        .with_db(db.db().clone())
        .with_link_issuer(issuer.clone());
    let web = app_with_verifier(&db, ctx.clone(), issuer.verifier(Resource::Api));
    View {
        db,
        home: h,
        alice,
        ctx,
        thumbnails,
        api,
        web,
        space,
        secret,
        shared,
        sibling,
        inside,
        other,
        foreign,
        _storage: storage,
    }
}

impl View {
    /// A viewer link to `object`, redeemed.
    async fn open(&self, object: &str, id: Uuid) -> (String, String) {
        self.open_as("viewer", object, id).await
    }

    /// A link to `object` with `role`, redeemed.
    async fn open_as(&self, role: &str, object: &str, id: Uuid) -> (String, String) {
        let created = create(
            &self.ctx,
            &self.api,
            &self.alice,
            &LinkRequest {
                object: format!("stube:files:{object}:{id}"),
                role: role.into(),
                expires_at: None,
                password: None,
            },
        )
        .await
        .unwrap();
        let redeemed = redeem(
            &self.ctx,
            &self.api,
            &RedeemRequest {
                token: created.token,
                password: None,
            },
        )
        .await
        .unwrap();
        (created.id, redeemed.access_token)
    }

    async fn get(&self, token: &str, path: &str) -> (StatusCode, serde_json::Value) {
        let path = format!("/api/files/v1/{path}");
        let (status, _, body) =
            common::send(self.web.clone(), Method::GET, &path, token, &[], None).await;
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    /// A file `name` of `media_type` in `folder`.
    async fn file(&self, folder: Uuid, name: &str, media_type: &str) -> Uuid {
        let mut tx = begin(self.db.db(), self.home).await;
        let media_type = Some(media_type);
        let id =
            file_with_content(&mut tx, self.space, folder, name, &[9; 32], media_type, 12).await;
        let parent = stube_sdk::authz::SubjectRef::new("files/folder", folder);
        let file = ObjectRef::new("files/file", id);
        grant(&mut tx, &self.alice, vec![(file, "parent", parent)]).await;
        tx.commit().await.unwrap();
        id
    }

    /// The large picture of the file `id`.
    async fn picture(&self, token: &str, id: Uuid) -> (StatusCode, serde_json::Value) {
        self.get(token, &format!("files/{id}/thumbnail?size=large"))
            .await
    }

    /// The small picture of the file `id`.
    async fn small(&self, token: &str, id: Uuid) -> (StatusCode, serde_json::Value) {
        self.get(token, &format!("files/{id}/thumbnail")).await
    }

    /// Every read a link has of the node `id`, whichever kind it is.
    async fn denied(&self, token: &str, id: Uuid, case: &str) {
        for path in [
            format!("nodes/{id}"),
            format!("nodes/{id}/path"),
            format!("folders/{id}/children"),
            format!("folders/{id}/archive"),
            format!("files/{id}/content"),
            format!("files/{id}/thumbnail"),
        ] {
            let (status, problem) = self.get(token, &path).await;
            assert!(
                // A file asked for as a folder is the one other answer.
                status == StatusCode::NOT_FOUND || status == StatusCode::CONFLICT,
                "{case}: {path} answered {status} {problem}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_link_reaches_nothing_above_or_beside_the_folder() {
    let v = view().await;
    let (_, token) = v.open("folder", v.shared).await;

    for (case, id) in [
        ("parent", v.secret),
        ("sibling", v.sibling),
        ("sibling's file", v.other),
        ("another household", v.foreign),
    ] {
        v.denied(&token, id, case).await;
    }
    let inside = v.inside;
    let shared = v.shared;
    for path in [
        format!("files/{inside}/versions"),
        format!("files/{inside}/thumbnail"),
        "search?q=other".into(),
        "spaces".into(),
        "mounts".into(),
        format!("folders/{shared}/sync-report"),
        format!("folders/{shared}/sync-pairings"),
    ] {
        let (status, problem) = v.get(&token, &path).await;
        assert!(status.is_client_error(), "{path}: {status} {problem}");
    }
    let (status, _, body) = common::send(
        v.web.clone(),
        Method::POST,
        "/api/files/v1/nodes/stat",
        &token,
        &[("content-type", "application/json")],
        Some(format!("{{\"ids\":[\"stube:files:folder:{}\"]}}", v.secret).as_bytes()),
    )
    .await;
    assert!(
        status.is_client_error() || !String::from_utf8_lossy(&body).contains("Secret"),
        "{status} {body:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_says_whether_a_whole_space_was_shared_and_not_whose() {
    let v = view().await;
    let mut tx = begin(v.db.db(), v.home).await;
    let root: Uuid = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes WHERE space_id = $1 AND parent_id IS NULL",
    )
    .bind(v.space)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (_, whole) = v.open("folder", root).await;
    let (_, part) = v.open("folder", v.shared).await;

    // A folder below the top is told apart for neither link, nor is anything in a listing.
    for (token, id) in [(&whole, v.secret), (&part, v.shared)] {
        let (_, item) = v.get(token, &format!("nodes/{id}")).await;
        assert_eq!(item.get("whole_space"), None, "{item}");
    }
    let (_, path) = v.get(&part, &format!("nodes/{}/path", v.inside)).await;
    let flags = |path: &serde_json::Value| -> Vec<bool> {
        let items = path["items"].as_array().unwrap();
        items.iter().map(|i| i["whole_space"] == true).collect()
    };
    assert_eq!(flags(&path), [false, false], "{path}");
    let (_, listing) = v.get(&whole, &format!("folders/{root}/children")).await;
    assert!(!listing.to_string().contains("whole_space"), "{listing}");

    let (_, item) = v.get(&whole, &format!("nodes/{root}")).await;
    assert_eq!(item["whole_space"], true, "{item}");
    assert_eq!(item["space"], Uuid::nil().to_string(), "{item}");
    assert_eq!(item["modified_by"], serde_json::Value::Null, "{item}");
    let (_, path) = v.get(&whole, &format!("nodes/{}/path", v.secret)).await;
    assert_eq!(flags(&path), [true, false], "{path}");

    // Its owner is not told: to them it is their own.
    let owner = app(&v.db, v.ctx.clone(), v.alice.clone(), "owner");
    for at in ["", "/path"] {
        let at = format!("/api/files/v1/nodes/{root}{at}");
        let (status, body) = call(owner.clone(), Method::GET, &at, "owner", None, None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!body.to_string().contains("whole_space"), "{body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_zip_of_a_whole_space_is_not_called_home() {
    let v = view().await;
    let mut tx = begin(v.db.db(), v.home).await;
    let root: Uuid = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes WHERE space_id = $1 AND parent_id IS NULL",
    )
    .bind(v.space)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (_, whole) = v.open("folder", root).await;
    let (_, part) = v.open("folder", v.shared).await;

    for (token, id, language, name) in [
        (
            &whole,
            root,
            "de-DE,de;q=0.9,en;q=0.5",
            "Geteilte Dateien.zip",
        ),
        (&whole, root, "fr", "Shared files.zip"),
        (&part, v.shared, "de", "Shared.zip"),
    ] {
        let (status, headers, _) = common::send(
            v.web.clone(),
            Method::GET,
            &format!("/api/files/v1/folders/{id}/archive"),
            token,
            &[("accept-language", language)],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let said = headers["content-disposition"].to_str().unwrap();
        assert!(said.contains(name), "{language}: {said}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_link_reaches_only_its_file() {
    let v = view().await;
    let (_, token) = v.open("file", v.inside).await;

    for (case, id) in [
        ("folder", v.shared),
        ("parent", v.secret),
        ("sibling's file", v.other),
    ] {
        v.denied(&token, id, case).await;
    }
    let (status, _) = v.get(&token, &format!("files/{}/content", v.inside)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, path) = v.get(&token, &format!("nodes/{}/path", v.inside)).await;
    assert_eq!(path["items"].as_array().unwrap().len(), 1, "{path}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_left_the_folder_is_gone_from_the_link() {
    let v = view().await;
    let (_, token) = v.open("folder", v.shared).await;
    let owner = app(&v.db, v.ctx.clone(), v.alice.clone(), "owner");

    let (status, body) = call(
        owner.clone(),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{}", v.inside),
        "owner",
        None,
        Some(&format!(
            r#"{{"parent":"stube:files:folder:{}"}}"#,
            v.sibling
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    v.denied(&token, v.inside, "moved out").await;

    let (status, body) = call(
        owner,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{}", v.shared),
        "owner",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    v.denied(&token, v.shared, "trashed").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_withdrawn_or_expired_link_reads_nothing() {
    for case in ["withdrawn", "expired"] {
        let v = view().await;
        let (link, token) = v.open("folder", v.shared).await;
        if case == "withdrawn" {
            stube_authz::links::revoke(&v.ctx, &v.api, &v.alice, &link)
                .await
                .unwrap();
        } else {
            let mut tx = v.db.db().instance_tx().await.unwrap();
            sqlx::query("UPDATE core.share_links SET expires_at = now()")
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        for path in [
            format!("nodes/{}", v.shared),
            format!("files/{}/thumbnail", v.inside),
        ] {
            let (status, problem) = v.get(&token, &path).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{case}: {problem}");
        }
    }
}

fn drawn() -> Thumbnail {
    Thumbnail::Ready {
        hash: stube_sdk::BlobHash::from_bytes([5; 32]),
        width: 2048,
        height: 1536,
        data: "a picture".into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_sees_a_photo_below_the_link() {
    let v = view().await;
    let heic = v.file(v.shared, "one.heic", "image/heic").await;
    let second = v.file(v.shared, "two.heif", "image/heif").await;
    let (_, folder) = v.open("folder", v.shared).await;
    let (_, alone) = v.open("file", heic).await;

    v.thumbnails.answer(Thumbnail::Pending);
    assert_eq!(v.picture(&folder, heic).await.0, StatusCode::ACCEPTED);
    v.thumbnails.answer(drawn());
    for (token, id) in [(&folder, heic), (&folder, second), (&alone, heic)] {
        let at = format!("/api/files/v1/files/{id}/thumbnail?size=large");
        let (status, headers, body) =
            common::send(v.web.clone(), Method::GET, &at, token, &[], None).await;
        assert_eq!(
            (status, &body[..], &headers["content-type"]),
            (
                StatusCode::OK,
                &b"a picture"[..],
                &http::HeaderValue::from_static("image/webp")
            )
        );
    }
    let asked = v.thumbnails.asked();
    assert_eq!(asked.len(), 4);
    assert!(asked.iter().all(|(.., size)| *size == ThumbnailSize::Large));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_sees_small_pictures_of_the_photos_below_the_link() {
    let v = view().await;
    v.thumbnails.answer(drawn());
    let (_, folder) = v.open("folder", v.shared).await;
    for kind in ["jpeg", "png", "webp", "gif", "avif", "heic", "heif"] {
        let photo = v.file(v.shared, kind, &format!("image/{kind}")).await;
        let (_, alone) = v.open("file", photo).await;
        for token in [&folder, &alone] {
            assert_eq!(v.small(token, photo).await.0, StatusCode::OK, "{kind}");
        }
    }
    let asked = v.thumbnails.asked();
    assert_eq!(asked.len(), 14);
    assert!(asked.iter().all(|(.., size)| *size == ThumbnailSize::Small));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_gets_no_other_picture() {
    let v = view().await;
    v.thumbnails.answer(drawn());
    let heic = v.file(v.shared, "one.heic", "image/heic").await;
    let (_, token) = v.open("folder", v.shared).await;

    let at = format!("files/{heic}/thumbnail?size=huge");
    assert_eq!(v.get(&token, &at).await.0, StatusCode::NOT_FOUND);
    for media_type in [
        "application/pdf",
        "video/mp4",
        "text/plain",
        "image/svg+xml",
    ] {
        let name = format!("small {media_type}");
        let id = v.file(v.shared, &name, media_type).await;
        let (status, problem) = v.small(&token, id).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{media_type}: {problem}");
    }
    for media_type in ["image/jpeg", "application/pdf", "video/mp4", "text/plain"] {
        let id = v.file(v.shared, media_type, media_type).await;
        let (status, problem) = v.picture(&token, id).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{media_type}: {problem}");
    }
    assert_eq!(v.thumbnails.asked().len(), 0);
}

/// The core looks into the file (`stube-thumbnails`); its answer says no more than the one
/// for a type without pictures.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_only_called_a_photo_looks_like_any_other_file() {
    let v = view().await;
    v.thumbnails.refuse();
    let called = v.file(v.shared, "film.heic", "image/heic").await;
    let film = v.file(v.shared, "film.mp4", "video/mp4").await;
    let (_, token) = v.open("folder", v.shared).await;

    let answer = v.picture(&token, called).await;

    assert_eq!(answer, v.picture(&token, film).await);
    assert_eq!(answer.0, StatusCode::NOT_FOUND);
    assert_eq!(answer.1["type"], "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_gets_no_picture_outside_the_link() {
    let v = view().await;
    v.thumbnails.answer(drawn());
    let beside = v.file(v.sibling, "beside.heic", "image/heic").await;
    let above = v.file(v.secret, "above.heic", "image/heic").await;
    let (_, token) = v.open("folder", v.shared).await;

    // A file that is there and one that is nowhere look the same.
    for id in [beside, above, Uuid::now_v7()] {
        for (status, problem) in [v.picture(&token, id).await, v.small(&token, id).await] {
            assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
            assert_eq!(problem["type"], "urn:stube:problem:not-found");
        }
    }
    let nowhere = v.small(&token, Uuid::now_v7()).await;
    assert_eq!(v.small(&token, beside).await, nowhere);
    // Nor does the time tell: checking the access to a file that is there takes longer.
    for id in [beside, above, Uuid::now_v7()] {
        let asked = std::time::Instant::now();
        v.small(&token, id).await;
        assert!(asked.elapsed() >= std::time::Duration::from_millis(50));
    }
    assert_eq!(v.thumbnails.asked().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_link_gets_no_picture() {
    let v = view().await;
    v.thumbnails.answer(drawn());
    let heic = v.file(v.shared, "one.heic", "image/heic").await;
    let (_, token) = v.open_as("uploader", "folder", v.shared).await;

    let (status, problem) = v.picture(&token, heic).await;
    assert_eq!(v.small(&token, heic).await, (status, problem.clone()));

    // Its token reads nothing at all, so this says nothing about the file.
    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(
        problem,
        v.picture(&token, Uuid::now_v7()).await.1,
        "a file that is nowhere"
    );
    assert_eq!(v.thumbnails.asked().len(), 0);
}

/// A link with a password hands out nothing to ask with until somebody knows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_waiting_for_its_password_gets_no_picture() {
    let v = view().await;
    v.thumbnails.answer(drawn());
    let photo = v.file(v.shared, "one.jpg", "image/jpeg").await;
    let created = create(
        &v.ctx,
        &v.api,
        &v.alice,
        &LinkRequest {
            object: format!("stube:files:folder:{}", v.shared),
            role: "viewer".into(),
            expires_at: None,
            password: Some("a long password".into()),
        },
    )
    .await
    .unwrap();

    let opened = redeem(
        &v.ctx,
        &v.api,
        &RedeemRequest {
            token: created.token.clone(),
            password: None,
        },
    )
    .await;
    assert!(opened.is_err());
    // Nor is the secret of the link itself taken.
    let (status, problem) = v.small(&created.token, photo).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{problem}");
    assert_eq!(v.thumbnails.asked().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ended_link_gets_no_picture() {
    let v = view().await;
    let heic = v.file(v.shared, "one.heic", "image/heic").await;
    let (link, token) = v.open("folder", v.shared).await;
    v.thumbnails.answer(Thumbnail::Pending);
    assert_eq!(v.picture(&token, heic).await.0, StatusCode::ACCEPTED);

    // The link ends while the picture is being made.
    stube_authz::links::revoke(&v.ctx, &v.api, &v.alice, &link)
        .await
        .unwrap();
    v.thumbnails.answer(drawn());
    let (status, problem) = v.picture(&token, heic).await;
    assert_eq!(v.small(&token, heic).await.0, StatusCode::UNAUTHORIZED);

    assert_eq!(status, StatusCode::UNAUTHORIZED, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:unauthenticated");
    assert_eq!(v.thumbnails.asked().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_link_shows_names_no_space_and_no_account() {
    let v = view().await;
    let (_, token) = v.open("folder", v.shared).await;
    let (status, content) = v.get(&token, &format!("files/{}/content", v.inside)).await;
    assert_eq!(status, StatusCode::OK, "{content}");
    // A file on a mounted folder cannot be delivered to a link yet, so the link is told.
    let mut tx = begin(v.db.db(), v.home).await;
    let changed = sqlx::query(
        "UPDATE m_files.nodes SET origin = 'external', mount_id = id, ext_path = 'x' WHERE id = $1",
    )
    .bind(v.inside)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    tx.commit().await.unwrap();

    let (_, folder) = v.get(&token, &format!("nodes/{}", v.shared)).await;
    let (_, file) = v.get(&token, &format!("nodes/{}", v.inside)).await;
    let (_, listing) = v
        .get(&token, &format!("folders/{}/children", v.shared))
        .await;

    for item in [&folder, &file, &listing["items"][0]] {
        assert_eq!(item["space"], Uuid::nil().to_string(), "{item}");
        assert_eq!(item["modified_by"], serde_json::Value::Null, "{item}");
    }
    assert_eq!(folder["parent"], serde_json::Value::Null);
    assert_eq!(file["origin"], "external");
    assert_eq!(listing["items"][0]["origin"], "external");
    // The owner still sees both.
    let owner = app(&v.db, v.ctx.clone(), v.alice.clone(), "owner");
    let (_, seen) = call(
        owner,
        Method::GET,
        &format!("/api/files/v1/nodes/{}", v.inside),
        "owner",
        None,
        None,
    )
    .await;
    assert_ne!(seen["space"], Uuid::nil().to_string());
    assert_eq!(
        seen["modified_by"],
        v.alice.account_id().unwrap().uuid().to_string()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_password_gives_no_token() {
    let v = view().await;
    let created = create(
        &v.ctx,
        &v.api,
        &v.alice,
        &LinkRequest {
            object: format!("stube:files:folder:{}", v.shared),
            role: "viewer".into(),
            expires_at: None,
            password: Some("sunflower garden".into()),
        },
    )
    .await
    .unwrap();

    for password in [None, Some("sunflower".to_owned())] {
        let request = RedeemRequest {
            token: created.token.clone(),
            password,
        };
        let problem = redeem(&v.ctx, &v.api, &request).await.unwrap_err();
        assert_eq!(problem.status(), StatusCode::UNAUTHORIZED);
    }
}

/// Nothing a link serves runs on Stube's origin, however the address asks for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_serves_active_content_only_as_a_download() {
    let v = view().await;
    let (_, token) = v.open("folder", v.shared).await;
    for media_type in ["text/html", "image/svg+xml", "text/javascript"] {
        let mut tx = begin(v.db.db(), v.home).await;
        sqlx::query("UPDATE m_files.nodes SET media_type = $2 WHERE id = $1")
            .bind(v.inside)
            .bind(media_type)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let path = format!(
            "/api/files/v1/files/{}/content?disposition=inline",
            v.inside
        );
        let (status, headers, _) =
            common::send(v.web.clone(), Method::GET, &path, &token, &[], None).await;

        assert_eq!(status, StatusCode::OK, "{media_type}");
        let header = |name: &str| headers[name].to_str().unwrap().to_owned();
        assert!(
            header("content-disposition").starts_with("attachment;"),
            "{media_type}"
        );
        assert_eq!(header("x-content-type-options"), "nosniff", "{media_type}");
        assert!(
            header("content-security-policy").contains("sandbox"),
            "{media_type}"
        );
    }
}
