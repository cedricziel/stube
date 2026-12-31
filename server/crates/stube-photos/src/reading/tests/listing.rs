//! The routes that read people and faces.

use http::{HeaderMap, StatusCode, header};
use serde_json::Value;

use super::seeing::{global, link};
use super::*;
use crate::test_support::{member, through_album};

const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";

impl World {
    async fn answer(&self, principal: &Principal, path: &str) -> (StatusCode, HeaderMap, Value) {
        let routes = people_api::routes(&self.reading.store);
        self.get(routes, principal, path).await
    }

    async fn read(&self, principal: &Principal, path: &str) -> Value {
        let (status, _, body) = self.answer(principal, path).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    }

    async fn refused(&self, principal: &Principal, path: &str) -> (u16, String) {
        let (status, _, body) = self.answer(principal, path).await;
        (status.as_u16(), body["type"].as_str().unwrap().to_owned())
    }

    fn switch_off(&self) {
        *self.settings.0.lock().unwrap() = json!({"face_recognition": false});
    }

    async fn another_member(&self) -> Principal {
        let other = household(self.test_db.db(), "Other").await;
        member(self.test_db.db(), other, "owner").await
    }
}

fn ids(page: &Value) -> Vec<&str> {
    let items = page["items"].as_array().unwrap().iter();
    items.map(|item| item["id"].as_str().unwrap()).collect()
}

fn people<const N: usize>(ids: [Uuid; N]) -> [String; N] {
    ids.map(|id| global("person", id))
}

#[tokio::test]
async fn list_orders_by_visible_photo_count_then_id() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let ben = world.person(None, false).await;
    let carl = world.person(Some("Carl"), false).await;
    let away = world.person(Some("Dora"), true).await;
    let photo = world.shows(anna, &alice).await;
    let clear = world.add_face_like(photo, Some(carl), 0.9).await;
    world.add_face_like(photo, Some(carl), 0.5).await;
    for _ in 0..2 {
        world.shows(ben, &alice).await;
        world.shows(away, &alice).await;
    }

    let all = world.read(&alice, "/persons").await;
    // Two faces in one photo are one photo.
    assert_eq!(ids(&all), people([ben, anna, carl]));
    assert_eq!(all["next_cursor"], Value::Null);
    let place = json!({"x": 0.0, "y": 0.0, "width": 1.0, "height": 0.5});
    let cover =
        json!({"face": global("face", clear), "asset": global("asset", photo), "box": place});
    let expected = json!({"id": global("person", carl), "name": "Carl", "hidden": false,
                          "cover": cover, "revision": 1});
    assert_eq!(all["items"][2], expected);
    assert_eq!(all["items"][0]["name"], Value::Null);

    let with_hidden = world.read(&alice, "/persons?include_hidden=true").await;
    assert_eq!(ids(&with_hidden), people([ben, away, anna, carl]));
    let begins = world.read(&alice, "/persons?q=aN").await;
    assert_eq!(ids(&begins), people([anna]));
    let wildcard = world.read(&alice, "/persons?q=%25").await;
    assert_eq!(ids(&wildcard), Vec::<&str>::new());
    assert_eq!(world.refused(&alice, "/persons?q=%00").await.0, 400);

    let (_, headers, one) = world.answer(&alice, &format!("/persons/{carl}")).await;
    assert_eq!(one, expected);
    assert_eq!(headers[header::ETAG], "\"1\"");
    let hidden = world.read(&alice, &format!("/persons/{away}")).await;
    assert_eq!(hidden["hidden"], true);
}

#[tokio::test]
async fn pages_of_people_follow_each_other() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let mut expected = Vec::new();
    for photos in [2, 1, 1] {
        let person = world.person(None, false).await;
        for _ in 0..photos {
            world.shows(person, &alice).await;
        }
        expected.push(global("person", person));
    }

    let mut path = "/persons?limit=1".to_owned();
    let mut found = Vec::new();
    let mut cursors = Vec::new();
    loop {
        let page = world.read(&alice, &path).await;
        found.extend(ids(&page).into_iter().map(str::to_owned));
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        cursors.push(cursor.to_owned());
        path = format!("/persons?limit=1&cursor={cursor}");
    }
    assert_eq!(found, expected);

    // It belongs to one caller and one list.
    let cursor = &cursors[0];
    let as_bob = format!("/persons?limit=1&cursor={cursor}");
    assert_eq!(world.refused(&bob, &as_bob).await.0, 400);
    let other_list = format!("/persons?include_hidden=true&cursor={cursor}");
    assert_eq!(world.refused(&alice, &other_list).await.0, 400);
}

#[tokio::test]
async fn order_ignores_faces_on_hidden_assets() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    let ben = world.person(Some("Ben"), false).await;
    for _ in 0..3 {
        world.shows(anna, &alice).await;
    }
    let shared = world.library_photo("a photo").await;
    world.belongs(shared, &alice).await;
    let dim = world.add_face_like(shared, Some(anna), 0.3).await;
    world.allow(&alice, &through_album(shared, &bob)).await;
    for _ in 0..2 {
        world.shows(ben, &bob).await;
    }

    assert_eq!(ids(&world.read(&alice, "/persons").await), people([anna]));
    let of_bob = world.read(&bob, "/persons").await;
    assert_eq!(ids(&of_bob), people([ben, anna]));
    // Nor does the cover come from a photo he does not see.
    assert_eq!(of_bob["items"][1]["cover"]["face"], global("face", dim));
}

#[tokio::test]
async fn only_photos_that_are_listed_count_and_copies_are_one() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let ben = world.person(Some("Ben"), false).await;
    let carl = world.person(Some("Carl"), false).await;
    let dora = world.person(Some("Dora"), false).await;
    let photo = world.library_photo("a photo").await;
    world.belongs(photo, &alice).await;
    let dim = world.add_face_like(photo, Some(anna), 0.3).await;
    let copies = [
        world.shows(ben, &alice).await,
        world.shows(ben, &alice).await,
    ];
    // Found in one copy each, and only one of the two is listed.
    world.add_face_like(copies[0], Some(dora), 0.2).await;
    world.add_face_like(copies[1], Some(carl), 0.2).await;
    for copy in copies {
        let same = "UPDATE m_photos.assets SET content_blake3 = decode(repeat('ab', 32), 'hex') \
                    WHERE id = $1";
        world.run(same, copy).await;
    }
    let trashed = world.shows(ben, &alice).await;
    let trash = "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1";
    world.run(trash, trashed).await;
    let hidden = world.shows(anna, &alice).await;
    world.hide(hidden, &alice).await;

    let all = world.read(&alice, "/persons").await;
    assert_eq!(ids(&all), people([anna, ben, carl, dora]));
    // The clearest face is in the hidden photo.
    assert_eq!(all["items"][0]["cover"]["face"], global("face", dim));
    let faces = world.read(&alice, &format!("/persons/{anna}/faces")).await;
    assert_eq!(ids(&faces), [global("face", dim)]);
    // Each copy has faces of its own.
    let faces = world.read(&alice, &format!("/persons/{ben}/faces")).await;
    assert_eq!(faces["items"].as_array().unwrap().len(), 2);

    world.hide(photo, &alice).await;
    for copy in copies {
        world.hide(copy, &alice).await;
    }
    let none = world.read(&alice, "/persons").await;
    assert_eq!(ids(&none), Vec::<&str>::new());
}

#[tokio::test]
async fn invisible_person_is_404() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let secret = world.person(Some("Dr. X"), false).await;
    let photo = world.shows(secret, &alice).await;
    world.belongs(photo, &guest).await;

    assert_eq!(ids(&world.read(&bob, "/persons").await), Vec::<&str>::new());
    assert_eq!(
        ids(&world.read(&stranger, "/persons").await),
        Vec::<&str>::new()
    );
    let not_found = (404, NOT_FOUND.to_owned());
    for path in [
        format!("/persons/{secret}"),
        format!("/persons/{secret}/faces"),
    ] {
        for principal in [&bob, &guest, &stranger, &link(&world)] {
            assert_eq!(world.refused(principal, &path).await, not_found, "{path}");
        }
    }
    let nobody = format!("/persons/{}", Uuid::now_v7());
    assert_eq!(world.refused(&alice, &nobody).await, not_found);
}

#[tokio::test]
async fn guest_list_is_403() {
    let world = World::with_faces_on().await;
    let guest = world.member("guest").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &guest).await;

    let refused = world.refused(&guest, "/persons").await;
    assert_eq!(refused, (403, FORBIDDEN.to_owned()));
}

#[tokio::test]
async fn persons_404_for_link_principal() {
    let world = World::with_faces_on().await;

    let refused = world.refused(&link(&world), "/persons").await;
    assert_eq!(refused, (404, NOT_FOUND.to_owned()));
}

#[tokio::test]
async fn faces_off_lists_nothing() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    world.switch_off();

    let nothing = json!({"items": [], "next_cursor": null});
    assert_eq!(world.read(&alice, "/persons").await, nothing);
    let faces = world.read(&alice, &format!("/assets/{photo}/faces")).await;
    assert_eq!(faces, json!({"items": []}));
    for path in [format!("/persons/{anna}"), format!("/persons/{anna}/faces")] {
        assert_eq!(world.refused(&alice, &path).await.0, 404);
    }
}

#[tokio::test]
async fn faces_limited_to_viewable_assets() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;
    let mut expected = Vec::new();
    for quality in [0.4, 0.9, 0.4] {
        let photo = world.library_photo("a photo").await;
        world.belongs(photo, &bob).await;
        let face = world.add_face_like(photo, Some(anna), quality).await;
        expected.push((global("face", face), global("asset", photo)));
    }
    expected.swap(0, 1);

    let mut path = format!("/persons/{anna}/faces?limit=1");
    let mut found = Vec::new();
    loop {
        let page = world.read(&bob, &path).await;
        let face = &page["items"][0];
        assert_eq!(face["assignment"], "manual");
        assert_eq!(face["box"]["height"], 0.5);
        let text = |key: &str| face[key].as_str().unwrap().to_owned();
        found.push((text("id"), text("asset")));
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        path = format!("/persons/{anna}/faces?limit=1&cursor={cursor}");
    }
    assert_eq!(found, expected);
}

#[tokio::test]
async fn asset_faces_name_their_people() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    let unknown = world.add_face_like(photo, None, 0.8).await;
    world.allow(&alice, &through_album(photo, &bob)).await;

    let faces = world.read(&bob, &format!("/assets/{photo}/faces")).await;

    let of_anna = json!({"id": global("person", anna), "name": "Anna"});
    assert_eq!(faces["items"].as_array().unwrap().len(), 2);
    assert_eq!(faces["items"][0]["person"], of_anna);
    assert_eq!(faces["items"][1]["id"], global("face", unknown));
    assert_eq!(faces["items"][1]["person"], Value::Null);
}

#[tokio::test]
async fn asset_faces_are_refused_to_those_who_may_not_see_them() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    world.belongs(photo, &guest).await;

    let path = format!("/assets/{photo}/faces");
    for principal in [&bob, &stranger, &link(&world)] {
        let refused = world.refused(principal, &path).await;
        assert_eq!(refused, (404, NOT_FOUND.to_owned()));
    }
    let refused = world.refused(&guest, &path).await;
    assert_eq!(refused, (403, FORBIDDEN.to_owned()));
}
