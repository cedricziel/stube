//! Somebody says that photos show somebody else.

use axum::body::Body;
use http::Request;
use serde_json::Value;

use super::seeing::{global, link};
use super::*;
use crate::test_support::{through_album, wait_for_lock_waiter};

const SAME: &str = "UPDATE m_photos.assets SET content_blake3 = decode(repeat('ab', 32), 'hex') \
                    WHERE id = $1";

const GIVE: &str = "UPDATE m_photos.ml_faces SET person_id = $2, settled = true WHERE id = $1";

impl World {
    async fn post_off(&self, principal: &Principal, person: Uuid, body: &Value) -> (u16, Value) {
        let request = Request::post(format!("/persons/{person}/assets/remove"));
        let request = request.body(Body::from(body.to_string())).unwrap();
        let routes = vec![people_take_off::route(&self.reading.store)];
        let (status, _, body) = self.send(routes, principal, request).await;
        (status.as_u16(), serde_json::from_slice(&body).unwrap())
    }

    /// The status, and the photos that the answer says are changed.
    async fn take_off(&self, principal: &Principal, person: Uuid, photos: &[Uuid]) -> (u16, Value) {
        let (status, answer) = self.post_off(principal, person, &named(photos)).await;
        (status, answer["assets"].clone())
    }
}

fn named(photos: &[Uuid]) -> Value {
    json!({"assets": list(photos)})
}

fn list(photos: &[Uuid]) -> Value {
    photos.iter().map(|id| global("asset", *id)).collect()
}

#[tokio::test]
async fn photos_of_somebody_else_are_no_longer_theirs() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    let (collage, stays) = (
        world.shows(anna, &alice).await,
        world.shows(anna, &alice).await,
    );
    // Twice in one photo, beside somebody else.
    let annas = [
        world.face_in(collage).await,
        world.add_face_like(collage, Some(anna), 1.0).await,
    ];
    let bens = world.add_face_like(collage, Some(ben), 1.0).await;
    let other = world.shows(ben, &alice).await;
    world.person_events();

    let photos = [other, collage, Uuid::now_v7(), collage];
    let answer = world.take_off(&alice, anna, &photos).await;
    assert_eq!(answer, (200, list(&[collage])));
    assert_eq!(world.person_of(bens).await.unwrap().0, ben);
    for face in annas {
        assert_eq!(world.person_of(face).await, None);
        assert_eq!(world.rejected_by(face).await, [anna]);
    }
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![stays]));
    let state = people::state(1, false).to_string();
    let updated = (people::UPDATED.to_owned(), anna, state);
    assert_eq!(world.person_events(), [updated]);

    let again = world.take_off(&alice, anna, &photos).await;
    assert_eq!(again, (200, list(&[])));
    assert_eq!(world.person_events(), []);
}

#[tokio::test]
async fn every_copy_that_the_caller_sees_is_changed() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    let (listed, copy) = (
        world.shows(anna, &alice).await,
        world.shows(anna, &alice).await,
    );
    let bobs = world.shows(anna, &bob).await;
    for photo in [listed, copy, bobs] {
        world.run(SAME, photo).await;
    }
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![listed]));

    let answer = world.take_off(&alice, anna, &[listed]).await;
    assert_eq!(answer, (200, list(&[listed])));
    for photo in [listed, copy] {
        let face = world.face_in(photo).await;
        assert_eq!(world.person_of(face).await, None);
    }
    // Nothing tells her that there is another one.
    assert_eq!(world.seen(&bob, anna).await, Ok(vec![bobs]));
}

#[tokio::test]
async fn a_face_in_a_copy_that_is_not_listed_is_changed() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(None, false).await;
    let listed = world.library_photo("a photo").await;
    world.belongs(listed, &alice).await;
    let copy = world.shows(anna, &alice).await;
    for photo in [listed, copy] {
        world.run(SAME, photo).await;
    }
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![listed]));

    let answer = world.take_off(&alice, anna, &[listed]).await;
    assert_eq!(answer, (200, list(&[listed])));
    // Without a name or a face, nobody is left.
    assert_eq!(world.persons().await, 0);
}

#[tokio::test]
async fn nobody_takes_off_photos_they_do_not_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let (anna, secret) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Dr. X"), false).await,
    );
    let shared = world.shows(anna, &alice).await;
    world.allow(&alice, &through_album(shared, &bob)).await;
    let private = world.shows(anna, &alice).await;
    let hidden = world.shows(secret, &alice).await;

    for (principal, person, photo, expected) in [
        (&bob, secret, hidden, 404),
        (&bob, Uuid::now_v7(), shared, 404),
        (&stranger, anna, shared, 404),
        (&link(&world), anna, shared, 404),
        (&guest, anna, shared, 403),
    ] {
        let (status, _) = world.take_off(principal, person, &[photo]).await;
        assert_eq!(status, expected);
    }
    // The same answer as for a photo that does not exist.
    let answer = world.take_off(&bob, anna, &[private]).await;
    assert_eq!(answer, (200, list(&[])));
    assert_eq!(world.seen(&alice, anna).await.unwrap().len(), 2);
    assert_eq!(world.seen(&alice, secret).await, Ok(vec![hidden]));
}

#[tokio::test]
async fn what_cannot_be_taken_off_is_refused() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    for (body, pointer) in [
        (json!({}), ""),
        (named(&[]), "/assets"),
        (named(&vec![photo; 501]), "/assets"),
        (json!({"assets": [global("person", anna)]}), "/assets/0"),
    ] {
        let (status, problem) = world.post_off(&alice, anna, &body).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(problem["errors"][0]["pointer"], pointer, "{problem}");
    }
    world.switch_off();
    let (status, problem) = world.post_off(&alice, anna, &named(&[photo])).await;
    assert_eq!(status, 409);
    assert_eq!(problem["type"], "urn:stube:problem:photos:faces-disabled");
}

#[tokio::test]
async fn a_face_that_joins_meanwhile_is_taken_too() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    let photo = world.shows(anna, &alice).await;
    let first = world.face_in(photo).await;
    let late = world.add_face_like(photo, Some(ben), 1.0).await;
    let mut joining = begin(world.test_db.db(), world.home).await;
    let give = sqlx::query(GIVE).bind(late).bind(anna);
    give.execute(joining.conn()).await.unwrap();

    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        joining.commit().await.unwrap();
    };
    let photos = [photo];
    let (answer, ()) = tokio::join!(world.take_off(&alice, anna, &photos), commit);
    assert_eq!(answer, (200, list(&photos)));
    for face in [first, late] {
        assert_eq!(world.person_of(face).await, None);
        assert_eq!(world.rejected_by(face).await, [anna]);
    }
}

#[tokio::test]
async fn a_face_that_somebody_else_gets_meanwhile_stays_theirs() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    world.shows(anna, &alice).await;
    let photo = world.shows(anna, &alice).await;
    let face = world.face_in(photo).await;
    let mut moving = begin(world.test_db.db(), world.home).await;
    let give = sqlx::query(GIVE).bind(face).bind(ben);
    give.execute(moving.conn()).await.unwrap();

    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_faces").await;
        moving.commit().await.unwrap();
    };
    let photos = [photo];
    let (answer, ()) = tokio::join!(world.take_off(&alice, anna, &photos), commit);
    assert_eq!(answer, (200, list(&[])));
    assert_eq!(world.person_of(face).await.unwrap().0, ben);
    assert_eq!(world.rejected_by(face).await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_photo_that_is_no_copy_any_more_is_left_alone() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let (listed, copy) = (
        world.shows(anna, &alice).await,
        world.shows(anna, &alice).await,
    );
    for photo in [listed, copy] {
        world.run(SAME, photo).await;
    }
    let mut replacing = begin(world.test_db.db(), world.home).await;
    for (statement, id) in [
        (
            "SELECT FROM m_photos.ml_persons WHERE id = $1 FOR UPDATE",
            anna,
        ),
        (
            "UPDATE m_photos.assets SET content_blake3 = decode(repeat('cd', 32), 'hex') \
             WHERE id = $1",
            copy,
        ),
    ] {
        let change = sqlx::query(statement).bind(id);
        change.execute(replacing.conn()).await.unwrap();
    }

    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        replacing.commit().await.unwrap();
    };
    let photos = [listed];
    let (answer, ()) = tokio::join!(world.take_off(&alice, anna, &photos), commit);
    assert_eq!(answer, (200, list(&photos)));
    assert_eq!(world.seen(&alice, anna).await, Ok(vec![copy]));
}
