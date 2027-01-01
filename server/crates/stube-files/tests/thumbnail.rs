//! `GET /files/{id}/thumbnail` (change `shared-thumbnails`, design D7): the content route's
//! `view` check on every request, then the core's preview of the file's current content.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{
    FakeBlobs, FakeThumbnails, account_of, app, begin, context_with_thumbnails, file_with_content,
    grant, household, member, migrated, request, revoke, space,
};
use http::header;
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::thumbnails::{Thumbnail, ThumbnailSize};
use stube_sdk::{BlobHash, Blobs, GlobalId, HouseholdId, Jti, Principal, Scopes};
use uuid::Uuid;

const TOKEN: &str = "test-token";
const SOURCE: [u8; 32] = [7; 32];
const PREVIEW: &[u8] = b"a small webp";

struct World {
    db: TestDb,
    alice: Principal,
    bob: Principal,
    stranger: Principal,
    home: HouseholdId,
    picture: Uuid,
    mounted: Uuid,
    thumbnails: Arc<FakeThumbnails>,
}

impl World {
    /// Alice owns a folder with a picture and a mounted picture; Bob is in her household
    /// and the stranger in another; neither was given anything.
    async fn new() -> Self {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let elsewhere = household(db.db(), "B").await;
        let alice = member(db.db(), home, "member").await;
        let bob = member(db.db(), home, "member").await;
        let stranger = member(db.db(), elsewhere, "member").await;
        let mut tx = begin(db.db(), home).await;
        let (space, root) = space(&mut tx).await;
        let picture = file_with_content(
            &mut tx,
            space,
            root,
            "IMG_1.JPG",
            &SOURCE,
            Some("IMAGE/JPEG; x=1"),
            14,
        )
        .await;
        let mounted = common::external_file(&mut tx, space, root, "mounted.jpg").await;
        let mut tuples = vec![(
            ObjectRef::new("files/folder", root),
            "owner",
            account_of(&alice),
        )];
        for id in [picture, mounted] {
            tuples.push((
                ObjectRef::new("files/file", id),
                "parent",
                SubjectRef::new("files/folder", root),
            ));
        }
        grant(&mut tx, &alice, tuples).await;
        tx.commit().await.unwrap();
        Self {
            db,
            alice,
            bob,
            stranger,
            home,
            picture,
            mounted,
            thumbnails: Arc::default(),
        }
    }

    fn app_for(&self, principal: &Principal) -> axum::Router {
        let blobs: Arc<dyn Blobs> = Arc::new(FakeBlobs::default());
        let thumbnails = self.thumbnails.clone();
        let ctx = context_with_thumbnails(self.db.db(), blobs, thumbnails);
        app(&self.db, ctx, principal.clone(), TOKEN)
    }

    fn ready(&self) {
        self.thumbnails.answer(Thumbnail::Ready {
            hash: BlobHash::from_bytes([3; 32]),
            width: 8,
            height: 6,
            data: PREVIEW.into(),
        });
    }

    /// Asks for the preview of `id` as `principal` with `headers`.
    async fn ask(
        &self,
        principal: &Principal,
        id: Uuid,
        headers: &[(&str, &str)],
    ) -> (StatusCode, http::HeaderMap, bytes::Bytes) {
        self.ask_with(principal, id, "v=1", headers).await
    }

    /// Asks for the large preview of `id` as `principal` with `headers`.
    async fn ask_large(
        &self,
        principal: &Principal,
        id: Uuid,
        headers: &[(&str, &str)],
    ) -> (StatusCode, http::HeaderMap, bytes::Bytes) {
        self.ask_with(principal, id, "size=large&v=1", headers)
            .await
    }

    async fn ask_with(
        &self,
        principal: &Principal,
        id: Uuid,
        query: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, http::HeaderMap, bytes::Bytes) {
        let path = format!("/api/files/v1/files/{id}/thumbnail?{query}");
        request(self.app_for(principal), Method::GET, &path, TOKEN, headers).await
    }

    async fn share_with_bob(&self, give: bool) {
        let tuple = vec![(
            ObjectRef::new("files/file", self.picture),
            "viewer",
            account_of(&self.bob),
        )];
        let mut tx = begin(self.db.db(), self.home).await;
        if give {
            grant(&mut tx, &self.alice, tuple).await;
        } else {
            revoke(&mut tx, &self.alice, tuple).await;
        }
        tx.commit().await.unwrap();
    }
}

fn problem(body: &[u8]) -> String {
    let problem: serde_json::Value = serde_json::from_slice(body).unwrap();
    problem["type"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_viewer_gets_the_preview() {
    let world = World::new().await;
    world.thumbnails.answer(Thumbnail::Pending);
    let (status, headers, _) = world.ask(&world.alice, world.picture, &[]).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(headers[header::RETRY_AFTER], "3");

    world.ready();
    world.share_with_bob(true).await;
    let (status, headers, body) = world.ask(&world.bob, world.picture, &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), PREVIEW);
    assert_eq!(headers[header::CONTENT_TYPE], "image/webp");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let tag = headers[header::ETAG].to_str().unwrap().to_owned();
    let (status, _, body) = world
        .ask(&world.bob, world.picture, &[("if-none-match", &tag)])
        .await;
    assert_eq!((status, body.len()), (StatusCode::NOT_MODIFIED, 0));
    let owner = GlobalId::from_parts("files", "file", world.picture).unwrap();
    assert_eq!(
        world.thumbnails.asked()[0],
        (
            owner,
            BlobHash::from_bytes(SOURCE),
            "image/jpeg".to_owned(),
            ThumbnailSize::Small
        )
    );

    world.thumbnails.fill_the_disk();
    let (status, _, body) = world.ask(&world.alice, world.picture, &[]).await;
    assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(problem(&body), "urn:stube:problem:insufficient-storage");
}

#[tokio::test]
async fn without_view_the_preview_is_not_found() {
    let world = World::new().await;
    world.ready();

    for (who, id) in [
        (&world.bob, world.picture),
        (&world.stranger, world.picture),
        (&world.alice, Uuid::now_v7()),
    ] {
        let (status, _, body) = world.ask(who, id, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem(&body), "urn:stube:problem:not-found");
    }
    assert_eq!(world.thumbnails.asked(), []);
}

#[tokio::test]
async fn a_member_without_view_queues_nothing() {
    let world = World::new().await;
    let mut tx = begin(world.db.db(), world.home).await;
    let (space, root) = space(&mut tx).await;
    let mut files = Vec::new();
    for (name, hash, media_type) in [
        ("Letter.pdf", [8; 32], "application/pdf"),
        ("Harbour.mov", [9; 32], "video/quicktime"),
    ] {
        let file = file_with_content(&mut tx, space, root, name, &hash, Some(media_type), 14);
        files.push(file.await);
    }
    tx.commit().await.unwrap();

    for file in files {
        for who in [&world.bob, &world.stranger] {
            let (status, _, body) = world.ask(who, file, &[]).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(problem(&body), "urn:stube:problem:not-found");
        }
    }
    assert_eq!(world.thumbnails.asked(), []);
}

#[tokio::test]
async fn an_ended_share_ends_the_preview_even_with_an_etag() {
    let world = World::new().await;
    world.ready();
    world.share_with_bob(true).await;
    let (status, headers, _) = world.ask(&world.bob, world.picture, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let tag = headers[header::ETAG].to_str().unwrap().to_owned();

    world.share_with_bob(false).await;
    let (status, _, body) = world
        .ask(&world.bob, world.picture, &[("if-none-match", &tag)])
        .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(problem(&body), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn a_link_visitor_gets_only_the_small_picture_of_a_jpeg() {
    let world = World::new().await;
    world.ready();
    let link = Uuid::now_v7();
    common::link_to(world.db.db(), &world.alice, link, world.picture).await;
    let visitor = Principal::mint_link(
        GlobalId::from_parts("core", "link", link).unwrap(),
        world.home,
        Jti::new("link"),
        ["files:read"].into_iter().collect::<Scopes>(),
    );

    // No large picture: a JPEG shows in every browser as it is.
    for query in ["size=large", "size=huge"] {
        let (status, _, body) = world.ask_with(&visitor, world.picture, query, &[]).await;

        assert_eq!(status, StatusCode::NOT_FOUND, "{query}");
        assert_eq!(problem(&body), "urn:stube:problem:not-found", "{query}");
    }
    assert_eq!(world.thumbnails.asked(), []);
    let (status, ..) = world.ask_with(&visitor, world.picture, "v=1", &[]).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_file_without_a_preview_says_so() {
    let world = World::new().await;

    // What the core answers for a type without previews, and a file in a mounted folder.
    for id in [world.picture, world.mounted] {
        let (status, _, body) = world.ask(&world.alice, id, &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem(&body), "urn:stube:problem:files:no-preview");
    }
    assert_eq!(world.thumbnails.asked().len(), 1);
}

#[tokio::test]
async fn without_view_the_large_preview_is_not_found() {
    let world = World::new().await;
    world.ready();

    // An unknown size tells these no more than a known one.
    for query in ["size=large", "size=huge"] {
        for (who, id) in [
            (&world.bob, world.picture),
            (&world.stranger, world.picture),
            (&world.alice, Uuid::now_v7()),
        ] {
            let (status, _, body) = world.ask_with(who, id, query, &[]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{query}");
            assert_eq!(problem(&body), "urn:stube:problem:not-found", "{query}");
        }
    }
    assert_eq!(world.thumbnails.asked(), []);
}

#[tokio::test]
async fn an_ended_share_ends_the_large_preview() {
    let world = World::new().await;
    world.ready();
    world.share_with_bob(true).await;
    let (status, headers, _) = world.ask_large(&world.bob, world.picture, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(world.thumbnails.asked()[0].3, ThumbnailSize::Large);
    let tag = headers[header::ETAG].to_str().unwrap().to_owned();

    world.share_with_bob(false).await;

    for headers in [&[][..], &[("if-none-match", tag.as_str())]] {
        let (status, _, body) = world.ask_large(&world.bob, world.picture, headers).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem(&body), "urn:stube:problem:not-found");
    }
    assert_eq!(world.thumbnails.asked().len(), 1);
}

#[tokio::test]
async fn an_unknown_size_is_a_validation_problem() {
    let world = World::new().await;
    world.ready();

    for query in [
        "size=huge",
        "size=small",
        "size=",
        "size=LARGE",
        "size=2048",
    ] {
        let (status, _, body) = world
            .ask_with(&world.alice, world.picture, query, &[])
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert_eq!(problem(&body), "urn:stube:problem:validation", "{query}");
    }
    assert_eq!(world.thumbnails.asked(), []);
}

#[tokio::test]
async fn a_viewer_gets_the_large_preview() {
    let world = World::new().await;
    world.share_with_bob(true).await;
    world.thumbnails.answer(Thumbnail::Pending);
    let (status, headers, _) = world.ask_large(&world.bob, world.picture, &[]).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(headers[header::RETRY_AFTER], "3");

    world.ready();
    let (status, headers, body) = world.ask_large(&world.bob, world.picture, &[]).await;

    assert_eq!((status, body.as_ref()), (StatusCode::OK, PREVIEW));
    assert_eq!(headers[header::CONTENT_TYPE], "image/webp");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let tag = headers[header::ETAG].to_str().unwrap().to_owned();
    let (status, _, body) = world
        .ask_large(&world.bob, world.picture, &[("if-none-match", &tag)])
        .await;
    assert_eq!((status, body.len()), (StatusCode::NOT_MODIFIED, 0));
    let sizes: Vec<_> = world
        .thumbnails
        .asked()
        .iter()
        .map(|asked| asked.3)
        .collect();
    assert_eq!(sizes, [ThumbnailSize::Large; 3]);
}
