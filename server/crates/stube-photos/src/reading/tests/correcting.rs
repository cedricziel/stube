//! Somebody says whose face one is.

use axum::body::Body;
use http::{Method, Request, header};
use serde_json::Value;

use super::grouping::{MODEL, like_anna};
use super::seeing::{global, link};
use super::*;
use crate::test_support::{through_album, wait_for_lock_waiter};

impl World {
    async fn correct(
        &self,
        principal: &Principal,
        method: Method,
        path: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = Request::builder().method(method).uri(path);
        let request = request.body(Body::from(body.to_string())).unwrap();
        let routes = people_correct::routes(&self.reading.store);
        let (status, headers, body) = self.send(routes, principal, request).await;
        let body: Value = serde_json::from_slice(&body).unwrap();
        if status.as_u16() == 201 {
            let id = body["id"].as_str().unwrap().rsplit(':').next().unwrap();
            let path = format!("/api/photos/v1/persons/{id}");
            assert_eq!(headers[header::LOCATION], path.as_str());
            assert_eq!(headers[header::ETAG], "\"1\"");
        }
        (status.as_u16(), body)
    }

    pub(super) async fn split(
        &self,
        principal: &Principal,
        person: Uuid,
        body: &Value,
    ) -> (u16, Value) {
        let path = format!("/persons/{person}/split");
        self.correct(principal, Method::POST, &path, body).await
    }

    async fn assign(
        &self,
        principal: &Principal,
        face: Uuid,
        person: Option<Uuid>,
    ) -> (u16, Value) {
        let body = json!({"person": person.map(|person| global("person", person))});
        let path = format!("/faces/{face}/person");
        self.correct(principal, Method::PUT, &path, &body).await
    }

    async fn call_new(&self, principal: &Principal, face: Uuid, name: &str) -> (u16, Value) {
        let body = json!({"person": null, "name": name});
        let path = format!("/faces/{face}/person");
        self.correct(principal, Method::PUT, &path, &body).await
    }

    /// A face of `person` in a photo of `owner`'s.
    async fn shown(&self, person: Uuid, owner: &Principal) -> Uuid {
        self.face_in(self.shows(person, owner).await).await
    }
}

fn of(faces: &[Uuid]) -> Value {
    let faces = faces.iter().map(|id| global("face", *id));
    json!({"faces": faces.collect::<Vec<_>>()})
}

fn event(kind: &str, person: Uuid, data: &Value) -> (String, Uuid, String) {
    (kind.to_owned(), person, data.to_string())
}

fn uuid(answer: &Value) -> Uuid {
    let id = answer["id"].as_str().unwrap();
    id.rsplit(':').next().unwrap().parse().unwrap()
}

#[tokio::test]
async fn some_faces_of_a_person_are_somebody_new() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let (first, second, stays) = (
        world.shown(anna, &alice).await,
        world.shown(anna, &alice).await,
        world.shown(anna, &alice).await,
    );
    world.person_events();

    let mut body = of(&[first, second, first]);
    body["name"] = json!(" Lena ");
    let (status, lena) = world.split(&alice, anna, &body).await;
    assert_eq!((status, &lena["name"]), (201, &json!("Lena")), "{lena}");
    let new = uuid(&lena);
    for face in [first, second] {
        assert_eq!(
            world.person_of(face).await,
            Some((new, "manual".to_owned()))
        );
    }
    assert_eq!(world.person_of(stays).await.unwrap().0, anna);
    let state = people::state(1, false);
    let expected = [
        event(people::CREATED, new, &state),
        event(people::UPDATED, anna, &state),
    ];
    assert_eq!(world.person_events(), expected);
}

#[tokio::test]
async fn a_person_without_a_name_goes_with_the_last_face() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (unnamed, anna) = (
        world.person(None, false).await,
        world.person(Some("Anna"), false).await,
    );
    let (one, other) = (
        world.shown(unnamed, &alice).await,
        world.shown(unnamed, &alice).await,
    );
    world.person_events();

    let (status, new) = world.split(&alice, unnamed, &of(&[one, other])).await;
    assert_eq!((status, &new["name"]), (201, &Value::Null));
    let new = uuid(&new);
    let state = people::state(1, false);
    let gone = event(people::DELETED, unnamed, &json!({}));
    assert_eq!(
        world.person_events(),
        [event(people::CREATED, new, &state), gone]
    );

    world.shown(anna, &alice).await;
    for face in [one, other] {
        assert_eq!(world.assign(&alice, face, Some(anna)).await.0, 200);
    }
    // One who has a name stays.
    let annas = world.shown(anna, &alice).await;
    assert_eq!(world.persons().await, 1);
    assert_eq!(world.assign(&alice, annas, None).await.0, 200);
    assert_eq!(world.persons().await, 1);
}

#[tokio::test]
async fn a_split_that_does_not_fit_is_refused() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    let (annas, bens) = (
        world.shown(anna, &alice).await,
        world.shown(ben, &alice).await,
    );
    let mut nameless = of(&[annas]);
    nameless["name"] = json!("  ");
    for (body, pointer) in [
        (of(&[annas, bens]), "/faces/1"),
        (of(&[annas, annas, bens]), "/faces/2"),
        (of(&[]), "/faces"),
        (of(&vec![annas; 501]), "/faces"),
        (json!({"faces": [global("person", anna)]}), "/faces/0"),
        (nameless, "/name"),
        (json!({}), ""),
    ] {
        let (status, problem) = world.split(&alice, anna, &body).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(problem["errors"][0]["pointer"], pointer, "{problem}");
    }
    for body in [
        json!({}),
        json!({"person": 1}),
        json!({"person": global("face", annas)}),
    ] {
        let path = format!("/faces/{annas}/person");
        let (status, _) = world.correct(&alice, Method::PUT, &path, &body).await;
        assert_eq!(status, 400, "{body}");
    }
    world.switch_off();
    assert_eq!(world.split(&alice, anna, &of(&[annas])).await.0, 409);
    let (status, problem) = world.assign(&alice, annas, None).await;
    assert_eq!(status, 409);
    assert_eq!(problem["type"], "urn:stube:problem:photos:faces-disabled");
    assert_eq!(world.persons().await, 2);
}

#[tokio::test]
async fn nobody_corrects_faces_they_do_not_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let (anna, secret) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Dr. X"), false).await,
    );
    let shared = world.shows(anna, &alice).await;
    world.allow(&alice, &through_album(shared, &bob)).await;
    let shared = world.face_in(shared).await;
    let private = world.shown(anna, &alice).await;
    let hidden = world.shown(secret, &alice).await;
    world.person_events();

    for (principal, person, faces, expected) in [
        (&bob, anna, vec![shared, private], 404),
        (&bob, secret, vec![shared], 404),
        (&bob, Uuid::now_v7(), vec![shared], 404),
        (&alice, anna, vec![shared, Uuid::now_v7()], 404),
        (&stranger, anna, vec![shared], 404),
        (&link(&world), anna, vec![shared], 404),
        (&guest, anna, vec![shared], 403),
    ] {
        let (status, problem) = world.split(principal, person, &of(&faces)).await;
        assert_eq!(status, expected, "{problem}");
    }
    for (principal, face, person, expected) in [
        (&bob, shared, Some(secret), 404),
        (&bob, shared, Some(Uuid::now_v7()), 404),
        (&bob, private, None, 404),
        (&bob, hidden, Some(anna), 404),
        (&stranger, shared, None, 404),
        (&link(&world), shared, None, 404),
        (&guest, shared, None, 403),
    ] {
        let (status, problem) = world.assign(principal, face, person).await;
        assert_eq!(status, expected, "{problem}");
        assert!(!problem.to_string().contains("Dr. X"), "{problem}");
    }
    for (face, person) in [(shared, anna), (private, anna), (hidden, secret)] {
        assert_eq!(world.person_of(face).await.unwrap().0, person);
    }
    assert_eq!(world.person_events(), []);
    assert_eq!(world.persons().await, 2);
}

#[tokio::test]
async fn a_face_is_given_to_somebody_else() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    let (face, _) = (
        world.shown(anna, &alice).await,
        world.shown(ben, &alice).await,
    );
    world.reject(face, ben).await;
    world.person_events();

    let (status, given) = world.assign(&alice, face, Some(ben)).await;
    assert_eq!((status, uuid(&given)), (200, face));
    let owner = json!({"id": global("person", ben), "name": "Ben"});
    assert_eq!(given["person"], owner);
    assert_eq!(
        world.person_of(face).await,
        Some((ben, "manual".to_owned()))
    );
    assert_eq!(world.rejected_by(face).await, Vec::<Uuid>::new());
    let state = people::state(1, false);
    let expected = [
        event(people::UPDATED, ben, &state),
        event(people::UPDATED, anna, &state),
    ];
    assert_eq!(world.person_events(), expected);

    let (status, again) = world.assign(&alice, face, Some(ben)).await;
    assert_eq!((status, again), (200, given));
    assert_eq!(world.person_events(), []);
}

#[tokio::test]
async fn a_face_is_somebody_new_with_a_name() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, unnamed) = (
        world.person(Some("Anna"), false).await,
        world.person(None, false).await,
    );
    let (annas, last) = (
        world.shown(anna, &alice).await,
        world.shown(unnamed, &alice).await,
    );
    let nobodys = world.face(like_anna(0.1, 1), None).await;
    let photo = world.photo_of_face(nobodys).await;
    world.belongs(photo, &alice).await;
    world.person_events();

    let state = people::state(1, false);
    for (face, lost) in [
        (nobodys, None),
        (annas, Some(event(people::UPDATED, anna, &state))),
        (last, Some(event(people::DELETED, unnamed, &json!({})))),
    ] {
        let (status, given) = world.call_new(&alice, face, " Lena ").await;
        assert_eq!((status, &given["person"]["name"]), (200, &json!("Lena")));
        let new = uuid(&given["person"]);
        assert_eq!(
            world.person_of(face).await,
            Some((new, "manual".to_owned()))
        );
        let created = event(people::CREATED, new, &state);
        let expected: Vec<_> = [created].into_iter().chain(lost).collect();
        assert_eq!(world.person_events(), expected);

        // Sent again without a key, as after an answer that got lost.
        assert_eq!(world.call_new(&alice, face, "Lena").await, (200, given));
        assert_eq!(world.person_events(), []);
    }
}

#[tokio::test]
async fn two_who_say_the_same_new_name_add_one_person() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let face = world.face(like_anna(0.1, 1), None).await;
    let photo = world.photo_of_face(face).await;
    world.belongs(photo, &alice).await;

    let (one, other) = tokio::join!(
        world.call_new(&alice, face, "Lena"),
        world.call_new(&alice, face, "Lena")
    );
    assert_eq!(one.0, 200, "{}", one.1);
    assert_eq!(one, other);
    assert_eq!(world.persons().await, 1);
}

#[tokio::test]
async fn a_new_persons_name_must_fit() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let face = world.shown(anna, &alice).await;
    let long = "a".repeat(101);
    for (person, name) in [
        (Value::Null, "  "),
        (Value::Null, long.as_str()),
        (json!(global("person", anna)), "Lena"),
    ] {
        let path = format!("/faces/{face}/person");
        let body = json!({"person": person, "name": name});
        let (status, problem) = world.correct(&alice, Method::PUT, &path, &body).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(problem["errors"][0]["pointer"], "/name", "{problem}");
    }
    assert_eq!(world.persons().await, 1);
}

#[tokio::test]
async fn nobody_names_somebody_new_in_a_photo_they_do_not_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let anna = world.person(Some("Anna"), false).await;
    let face = world.shown(anna, &alice).await;
    for (principal, expected) in [
        (&bob, 404),
        (&stranger, 404),
        (&link(&world), 404),
        (&guest, 403),
    ] {
        let (status, problem) = world.call_new(principal, face, "Lena").await;
        assert_eq!(status, expected, "{problem}");
    }
    world.switch_off();
    assert_eq!(world.call_new(&alice, face, "Lena").await.0, 409);
    assert_eq!(world.persons().await, 1);
    assert_eq!(world.person_of(face).await.unwrap().0, anna);
}

#[tokio::test]
async fn a_face_that_is_not_theirs_never_comes_back() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let mut faces = Vec::new();
    for side in 1..=4 {
        // So alike that Stube would put them together.
        let face = world.face(like_anna(0.95, side), Some(anna)).await;
        world.belongs(world.photo_of_face(face).await, &alice).await;
        faces.push(face);
    }
    world.group().await;

    let (status, taken) = world.assign(&alice, faces[0], None).await;
    assert_eq!((status, &taken["person"]), (200, &Value::Null));
    assert_eq!(world.rejected_by(faces[0]).await, [anna]);
    assert_eq!(world.unsettled().await, [faces[0]]);
    world.group().await;
    assert_eq!(world.person_of(faces[0]).await, None);
    // Nobody's already.
    assert_eq!(world.assign(&alice, faces[0], None).await, (200, taken));
}

#[tokio::test]
async fn a_grouping_that_runs_meanwhile_does_not_undo_what_somebody_says() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    world.face(like_anna(1.0, 1), Some(anna)).await;
    world.shown(ben, &alice).await;
    let face = world.face(like_anna(0.9, 1), None).await;
    world.belongs(world.photo_of_face(face).await, &alice).await;
    let ctx = world.reading.store.ctx().unwrap();
    let waiting = cluster::next(ctx, &world.scope(), MODEL).await.unwrap();
    let found = world.found(1000).await;

    assert_eq!(world.assign(&alice, face, Some(ben)).await.0, 200);
    let written = cluster::write(ctx, &world.scope(), &waiting, &found).await;
    assert!(written.unwrap());
    assert_eq!(
        world.person_of(face).await,
        Some((ben, "manual".to_owned()))
    );
}

#[tokio::test]
async fn a_face_that_is_nobodys_may_begin_somebody_new() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    let face = world.face_in(photo).await;
    let tried = "UPDATE m_photos.ml_faces SET seed_tried = true WHERE asset_id = $1";
    world.run(tried, photo).await;

    assert_eq!(world.assign(&alice, face, None).await.0, 200);
    let mut tx = begin(world.test_db.db(), world.home).await;
    let tried: bool = sqlx::query_scalar("SELECT seed_tried FROM m_photos.ml_faces WHERE id = $1")
        .bind(face)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert!(!tried);
}

#[tokio::test]
async fn a_face_is_not_given_to_somebody_who_goes_at_that_moment() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(None, false).await,
    );
    let face = world.shown(anna, &alice).await;
    let bens = world.shows(ben, &alice).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    delete(&world, &mut deletion, bens).await;

    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        deletion.commit().await.unwrap();
    };
    let (given, ()) = tokio::join!(world.assign(&alice, face, Some(ben)), commit);
    assert_eq!(given.0, 404, "{}", given.1);
    assert_eq!(world.person_of(face).await.unwrap().0, anna);
}
