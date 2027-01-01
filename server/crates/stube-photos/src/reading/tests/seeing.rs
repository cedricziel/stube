//! Who sees which people, and in which photos.

use axum::Extension;
use axum::Router;
use axum::body::Body;
use http::{HeaderMap, Request, StatusCode};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::route::RouteSpec;
use tower::ServiceExt as _;

use super::*;
use crate::pairing_plan::tests::{clip, insert, photo};
use crate::test_support::{engine, member, through_album};

const ON: Wants = Wants {
    embedding: true,
    faces: true,
};
const NOT_FOUND: &str = "urn:stube:problem:not-found";

impl World {
    /// A new photo in the library of `owner` that shows `person`.
    pub(super) async fn shows(&self, person: Uuid, owner: &Principal) -> Uuid {
        let photo = self.library_photo("a photo").await;
        self.belongs(photo, owner).await;
        self.add_face(photo, person).await;
        photo
    }

    async fn add_face(&self, photo: Uuid, person: Uuid) {
        self.add_face_like(photo, Some(person), 1.0).await;
    }

    pub(super) async fn add_face_like(
        &self,
        photo: Uuid,
        person: Option<Uuid>,
        quality: f32,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(
            "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
               model_key, box, landmarks, score, quality, embedding, person_id, assignment) \
             VALUES ($1, $2, $3, 1, 'faces-yunet-sface@1', '{0,0,1,0.5}', \
               array_fill(0.5::real, ARRAY[10]), 1, $5, array_fill(0::real, ARRAY[128]), $4, \
               CASE WHEN $4 IS NULL THEN 'pending' ELSE 'manual' END)",
        )
        .bind(self.home)
        .bind(id)
        .bind(photo)
        .bind(person)
        .bind(quality)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    pub(super) async fn belongs(&self, photo: Uuid, owner: &Principal) {
        let file = Uuid::now_v7();
        let account = owner.account_id().unwrap().uuid();
        let add = [
            TupleKey::new(
                ObjectRef::new("photos/asset", photo),
                "source",
                SubjectRef::new("files/file", file),
            ),
            TupleKey::new(
                ObjectRef::new("files/file", file),
                "viewer",
                SubjectRef::new("core/account", account),
            ),
        ];
        self.allow(owner, &add.map(TupleWrite::permanent)).await;
    }

    pub(super) async fn allow(&self, actor: &Principal, add: &[TupleWrite]) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        engine().write(&mut tx, actor, add, &[]).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// `account` hides `photo` for themselves.
    pub(super) async fn hide(&self, photo: Uuid, account: &Principal) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, hidden) \
             VALUES ($1, $2, $3, true)",
        )
        .bind(self.home)
        .bind(photo)
        .bind(account.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    pub(super) async fn member(&self, role: &str) -> Principal {
        member(self.test_db.db(), self.home, role).await
    }

    /// The photos in which `principal` sees `person`, or the type of the problem.
    pub(super) async fn seen(
        &self,
        principal: &Principal,
        person: Uuid,
    ) -> Result<Vec<Uuid>, String> {
        self.seen_with(principal, person, ON).await
    }

    async fn seen_with(
        &self,
        principal: &Principal,
        person: Uuid,
        wants: Wants,
    ) -> Result<Vec<Uuid>, String> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        let photos = self
            .reading
            .person_assets(&mut tx, principal, person, wants)
            .await;
        photos
            .map(|photos| photos.listed.ids)
            .map_err(|problem| problem.type_uri().to_owned())
    }

    /// Asks for a timeline as `principal`, on a server that knows people or does not.
    async fn timeline(
        &self,
        principal: &Principal,
        path: &str,
        knows_people: bool,
    ) -> (StatusCode, serde_json::Value) {
        let hook: crate::intelligence::Hook = if knows_people {
            Some(Arc::new(self.reading.clone()))
        } else {
            None
        };
        let (status, _, body) = self.get(crate::http::routes(&hook), principal, path).await;
        (status, body)
    }

    /// Reads `path` of `routes` as `principal`.
    pub(super) async fn get(
        &self,
        routes: Vec<RouteSpec>,
        principal: &Principal,
        path: &str,
    ) -> (StatusCode, HeaderMap, serde_json::Value) {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let (status, headers, body) = self.send(routes, principal, request).await;
        (status, headers, serde_json::from_slice(&body).unwrap())
    }

    pub(super) async fn send(
        &self,
        routes: Vec<RouteSpec>,
        principal: &Principal,
        request: Request<Body>,
    ) -> (StatusCode, HeaderMap, Bytes) {
        let app = routes
            .into_iter()
            .fold(Router::new(), |app, route| {
                app.route(route.path, route.handler)
            })
            .layer(Extension(principal.clone()))
            .with_state(self.reading.store.ctx().unwrap().clone());
        let response = app.oneshot(request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let body = axum::body::to_bytes(response.into_body(), 1 << 20).await;
        (status, headers, body.unwrap())
    }
}

pub(super) fn link(world: &World) -> Principal {
    Principal::mint_link(
        GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
        world.home,
        stube_sdk::principal::Jti::new("link"),
        ["photos:read"].into_iter().collect(),
    )
}

fn not_found() -> Result<Vec<Uuid>, String> {
    Err(NOT_FOUND.to_owned())
}

pub(super) fn global(kind: &str, id: Uuid) -> String {
    GlobalId::from_parts("photos", kind, id)
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn person_assets_lists_only_visible_assets() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(None, false).await,
    );
    let private = world.shows(anna, &alice).await;
    let in_album = world.shows(anna, &alice).await;
    let own = world.shows(anna, &bob).await;
    world.add_face(own, anna).await;
    world.shows(ben, &alice).await;
    world.allow(&alice, &through_album(in_album, &bob)).await;

    assert_eq!(world.seen(&bob, anna).await, Ok(vec![in_album, own]));
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![private, in_album]));
    // One who is only in photos that Bob may not see is like one who does not exist.
    assert_eq!(world.seen(&bob, ben).await, not_found());
    assert_eq!(world.seen(&bob, Uuid::now_v7()).await, not_found());
}

#[tokio::test]
async fn person_assets_not_found_for_guest() {
    let world = World::with_faces_on().await;
    let guest = world.member("guest").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &guest).await;

    assert_eq!(world.seen(&guest, anna).await, not_found());
}

#[tokio::test]
async fn person_assets_not_found_for_another_household() {
    let world = World::with_faces_on().await;
    let other = household(world.test_db.db(), "Other").await;
    let stranger = member(world.test_db.db(), other, "owner").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &world.member("owner").await).await;

    let mut tx = begin(world.test_db.db(), other).await;
    let answer = world.reading.person_assets(&mut tx, &stranger, anna, ON);

    assert_eq!(answer.await.unwrap_err().type_uri(), NOT_FOUND);
}

#[tokio::test]
async fn nobody_is_found_while_faces_are_off() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;

    let off = Wants { faces: false, ..ON };
    assert_eq!(world.seen_with(&alice, anna, off).await, not_found());
}

#[tokio::test]
async fn photos_in_the_trash_or_hidden_by_the_caller_do_not_show_a_person() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    let trashed = world.shows(anna, &alice).await;
    let hidden = world.shows(anna, &alice).await;
    world.allow(&alice, &through_album(hidden, &bob)).await;
    world
        .run(
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
            trashed,
        )
        .await;
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![hidden]));

    world.hide(hidden, &alice).await;

    assert_eq!(world.seen(&alice, anna).await, not_found());
    // Hiding is the caller's own matter.
    assert_eq!(world.seen(&bob, anna).await, Ok(vec![hidden]));
}

#[tokio::test]
async fn copies_are_one_photo_and_a_live_photos_clip_is_none() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let first = world.shows(anna, &alice).await;
    // The face was found in one copy only, and the other is the one that is listed.
    let copy = world.library_photo("a photo").await;
    world.belongs(copy, &alice).await;
    for photo in [first, copy] {
        let same = "UPDATE m_photos.assets SET content_blake3 = decode(repeat('ab', 32), 'hex') \
                    WHERE id = $1";
        world.run(same, photo).await;
    }
    world
        .run(
            "UPDATE m_photos.assets SET state = 'failed' WHERE id = $1",
            first,
        )
        .await;
    let space = Uuid::now_v7();
    let mut tx = begin(world.test_db.db(), world.home).await;
    let still = insert(&mut tx, &photo("a.heic", space)).await;
    let motion = insert(&mut tx, &clip("a.mov", space)).await;
    sqlx::query("UPDATE m_photos.assets SET motion_of = $1 WHERE id = $2")
        .bind(still)
        .bind(motion)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for id in [still, motion] {
        world.belongs(id, &alice).await;
    }
    world.add_face(motion, anna).await;

    assert_eq!(world.seen(&alice, anna).await, Ok(vec![copy]));
}

#[tokio::test]
async fn the_callers_own_copy_is_shown_before_a_shared_one() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    // The shared one is older, which would else decide.
    let shared = world.shows(anna, &alice).await;
    let own = world.shows(anna, &bob).await;
    world.allow(&alice, &through_album(shared, &bob)).await;
    for photo in [shared, own] {
        let same = "UPDATE m_photos.assets SET content_blake3 = decode(repeat('ab', 32), 'hex') \
                    WHERE id = $1";
        world.run(same, photo).await;
    }

    assert_eq!(world.seen(&bob, anna).await, Ok(vec![own]));
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![shared]));
}

#[tokio::test]
async fn person_filter_returns_visible_assets_only() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;
    let in_album = world.shows(anna, &alice).await;
    let archived = world.shows(anna, &bob).await;
    let without = world.library_photo("a photo").await;
    world.belongs(without, &bob).await;
    world.allow(&alice, &through_album(in_album, &bob)).await;
    let mut tx = begin(world.test_db.db(), world.home).await;
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, archived) \
         VALUES ($1, $2, $3, true)",
    )
    .bind(world.home)
    .bind(archived)
    .bind(bob.account_id().unwrap().uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let person = global("person", anna);

    let path = format!("/timeline/buckets?person={person}");
    let (status, months) = world.timeline(&bob, &path, true).await;
    assert_eq!(status, StatusCode::OK, "{months}");
    let months = months["buckets"].as_array().unwrap();
    assert_eq!(months.len(), 1);
    assert_eq!(
        (&months[0]["key"], &months[0]["count"]),
        (&json!("2026-01"), &json!(2))
    );

    let path = format!("/timeline/buckets/2026-01?person={person}");
    let (_, month) = world.timeline(&bob, &path, true).await;
    let mut ids: Vec<&str> = month["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [global("asset", in_album), global("asset", archived)]);

    // Only the filter leaves something out, and only the timeline leaves out the archive.
    let (_, all) = world
        .timeline(&bob, "/timeline/buckets/2026-01", true)
        .await;
    assert_eq!(all["items"].as_array().unwrap().len(), 1);
    assert_eq!(all["items"][0]["id"], global("asset", without));
}

#[tokio::test]
async fn person_filter_refuses_whom_the_caller_does_not_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let guest = world.member("guest").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    world.belongs(photo, &guest).await;
    let other = household(world.test_db.db(), "Other").await;
    let stranger = member(world.test_db.db(), other, "owner").await;
    let link = link(&world);
    let person = global("person", anna);

    for path in ["/timeline/buckets", "/timeline/buckets/2026-01"] {
        let of_anna = format!("{path}?person={person}");
        assert_eq!(
            world.timeline(&alice, &of_anna, true).await.0,
            StatusCode::OK
        );
        let by_link = world.timeline(&link, &of_anna, true).await;
        assert_eq!(by_link.0, StatusCode::FORBIDDEN);
        for (principal, knows_people) in [
            (&bob, true),
            (&guest, true),
            (&stranger, true),
            (&alice, false),
        ] {
            let (status, problem) = world.timeline(principal, &of_anna, knows_people).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(problem["type"], NOT_FOUND);
        }
        for wrong in [
            format!("{path}?person={anna}"),
            format!("{path}?person={}", global("asset", photo)),
            format!("{of_anna}&view=archive"),
        ] {
            let (status, _) = world.timeline(&alice, &wrong, true).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{wrong}");
        }
    }

    *world.settings.0.lock().unwrap() = json!({"face_recognition": false});
    let path = format!("/timeline/buckets?person={person}");
    let (status, _) = world.timeline(&alice, &path, true).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn clients_get_no_events_about_people() {
    let mut registry = stube_sdk::Registry::default();
    for capability in crate::manifest::manifest().capabilities {
        registry.provide(*capability);
    }
    let photos = crate::Photos::with_intelligence(Reading::build);
    registry.register(Box::new(photos)).unwrap();
    let order = registry
        .resolve(&stube_sdk::ModulesConfig::default())
        .unwrap();
    let validators = crate::test_support::unchecked_validators();
    let collected = stube_sdk::contributions::collect(&order, &validators).unwrap();

    let events = collected
        .contributions
        .get::<stube_sdk::events::EventType>();
    let of_people: Vec<bool> = events
        .filter(|(_, event)| event.type_.contains(".person."))
        .map(|(_, event)| event.client_visible)
        .collect();
    assert_eq!(of_people, [false; 4]);
}
