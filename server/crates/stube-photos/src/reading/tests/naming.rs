//! Changes that members make to people.

use axum::body::Body;
use http::{Request, StatusCode, header};
use serde_json::Value;
use stube_sdk::StoredResponse;

use super::listing::{ids, people as global_people};
use super::seeing::{global, link};
use super::*;
use crate::test_support::{through_album, wait_for_lock_waiter};

impl World {
    /// Asks for a change of `person` that was read at `revision`; the status and the answer.
    async fn patch(
        &self,
        principal: &Principal,
        person: Uuid,
        revision: Option<&str>,
        change: &Value,
    ) -> (u16, Value) {
        let mut request = Request::patch(format!("/persons/{person}"));
        if let Some(revision) = revision {
            request = request.header(header::IF_MATCH, revision);
        }
        let request = request.body(Body::from(change.to_string())).unwrap();
        let routes = people_edit::routes(&self.reading.store);
        let (status, headers, body) = self.send(routes, principal, request).await;
        let body: Value = serde_json::from_slice(&body).unwrap();
        if status == StatusCode::OK {
            let tag = format!("\"{}\"", body["revision"]);
            assert_eq!(headers[header::ETAG], tag.as_str());
        }
        (status.as_u16(), body)
    }

    async fn stored(&self, person: Uuid) -> (Option<String>, bool, i64) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as("SELECT name, hidden, revision FROM m_photos.ml_persons WHERE id = $1")
            .bind(person)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_member_names_a_person_for_everybody() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let oma = world.person(None, false).await;
    let photo = world.shows(oma, &alice).await;
    world.allow(&alice, &through_album(photo, &bob)).await;
    world.person_events();

    let (status, named) = world
        .patch(&bob, oma, Some("\"1\""), &json!({"name": " Oma "}))
        .await;
    assert_eq!((status, &named["name"]), (200, &json!("Oma")), "{named}");
    assert_eq!(named["revision"], 2);
    let read = world.read(&alice, &format!("/persons/{oma}")).await;
    assert_eq!(read, named);
    // The event says that something changed, and never the name.
    let events = world.person_events();
    let data = people::state(2, false).to_string();
    assert_eq!(events, [(people::UPDATED.to_owned(), oma, data)]);

    // The same again changes nothing.
    let (status, same) = world
        .patch(&alice, oma, Some("\"2\""), &json!({"name": "Oma"}))
        .await;
    assert_eq!((status, same), (200, named));
    assert_eq!(world.person_events(), []);

    let unnamed = json!({"name": null});
    let (_, unnamed) = world.patch(&alice, oma, Some("*"), &unnamed).await;
    assert_eq!(
        (&unnamed["name"], &unnamed["revision"]),
        (&Value::Null, &json!(3))
    );
}

#[tokio::test]
async fn an_answer_given_again_shows_a_photo_the_caller_still_sees() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(None, false).await;
    let first = world.shows(anna, &alice).await;
    world.shows(anna, &alice).await;
    let request = |stored: Option<StoredResponse>| {
        let mut request = Request::patch(format!("/persons/{anna}"));
        request = request.header(header::IF_MATCH, "\"1\"");
        let mut request = request.body(Body::from(r#"{"name":"Anna"}"#)).unwrap();
        // As the gateway hands on what it kept.
        request.extensions_mut().extend(
            stored
                .map(|stored| {
                    let mut extensions = http::Extensions::new();
                    extensions.insert(stored);
                    extensions
                })
                .unwrap_or_default(),
        );
        request
    };
    let send = async |request| {
        let routes = people_edit::routes(&world.reading.store);
        world.send(routes, &alice, request).await
    };
    let (status, _, named) = send(request(None)).await;
    let answer: Value = serde_json::from_slice(&named).unwrap();
    assert_eq!(
        (status.as_u16(), &answer["cover"]["asset"]),
        (200, &json!(global("asset", first)))
    );

    world.hide(first, &alice).await;
    let kept = StoredResponse {
        status: 200,
        headers: Vec::new(),
        body: named,
    };
    let (_, _, again) = send(request(Some(kept))).await;
    let mut again: Value = serde_json::from_slice(&again).unwrap();
    let now = world.read(&alice, &format!("/persons/{anna}")).await;
    assert_ne!(again["cover"]["asset"], global("asset", first));
    assert_eq!(again["cover"], now["cover"]);
    again["cover"] = answer["cover"].clone();
    assert_eq!(again, answer);
}

#[tokio::test]
async fn hidden_people_leave_the_list_and_keep_their_name() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;
    world.person_events();

    let hide = json!({"hidden": true});
    let (status, hidden) = world.patch(&alice, anna, Some("\"1\""), &hide).await;
    assert_eq!((status, &hidden["name"]), (200, &json!("Anna")));
    assert_eq!(hidden["hidden"], true);
    let listed = world.read(&alice, "/persons").await;
    assert_eq!(ids(&listed), Vec::<&str>::new());
    let listed = world.read(&alice, "/persons?include_hidden=true").await;
    assert_eq!(ids(&listed), global_people([anna]));
    let data = people::state(2, true).to_string();
    let hidden = (people::UPDATED.to_owned(), anna, data);
    assert_eq!(world.person_events(), [hidden]);

    let show = json!({"hidden": false});
    let (status, _) = world.patch(&alice, anna, Some("\"2\""), &show).await;
    assert_eq!(status, 200);
    let listed = world.read(&alice, "/persons").await;
    assert_eq!(ids(&listed), global_people([anna]));
}

#[tokio::test]
async fn a_change_of_an_older_revision_is_refused() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(None, false).await;
    world.shows(anna, &alice).await;
    let name = json!({"name": "Anna"});
    world.patch(&alice, anna, Some("\"1\""), &name).await;

    let other = json!({"name": "Hanna"});
    let (status, problem) = world.patch(&alice, anna, Some("\"1\""), &other).await;
    assert_eq!(status, 412);
    assert_eq!(problem["type"], "urn:stube:problem:precondition-failed");
    assert_eq!(world.patch(&alice, anna, None, &other).await.0, 428);
    assert_eq!(
        world.stored(anna).await,
        (Some("Anna".to_owned()), false, 2)
    );
}

#[tokio::test]
async fn a_name_that_does_not_fit_is_refused() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(None, false).await;
    world.shows(anna, &alice).await;

    for (change, pointer) in [
        (json!({"name": "a".repeat(101)}), "/name"),
        (json!({"name": "   "}), "/name"),
        (json!({"name": "An\u{0}na"}), "/name"),
        (json!({"name": "An\u{2028}na"}), "/name"),
        (json!({"name": "An\u{202e}na"}), "/name"),
        (json!({"name": "\u{200b}"}), "/name"),
        (json!({"name": 1}), "/name"),
        (json!({"hidden": null}), "/hidden"),
        (json!({"cover": "x"}), "/cover"),
        (json!({}), ""),
    ] {
        let (status, problem) = world.patch(&alice, anna, Some("*"), &change).await;
        assert_eq!(status, 400, "{change}");
        assert_eq!(problem["errors"][0]["pointer"], pointer, "{problem}");
    }
    // The second one is spelled with a joiner that nobody sees.
    for name in ["ä".repeat(100), "علی\u{200c}رضا".to_owned()] {
        let (status, named) = world
            .patch(&alice, anna, Some("*"), &json!({"name": name}))
            .await;
        assert_eq!((status, &named["name"]), (200, &json!(name)));
    }
}

#[tokio::test]
async fn nobody_changes_a_person_they_do_not_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    world.belongs(photo, &guest).await;
    world.person_events();

    let name = json!({"name": "Hanna"});
    for (principal, expected, kind) in [
        (&bob, 404, "not-found"),
        (&stranger, 404, "not-found"),
        (&link(&world), 404, "not-found"),
        (&guest, 403, "forbidden"),
    ] {
        // Whoever does not see the person does not learn whether the revision is right.
        for revision in [None, Some("\"1\""), Some("\"9\"")] {
            let (status, problem) = world.patch(principal, anna, revision, &name).await;
            assert_eq!(status, expected, "{problem}");
            assert_eq!(problem["type"], format!("urn:stube:problem:{kind}"));
        }
    }
    assert_eq!(
        world.stored(anna).await,
        (Some("Anna".to_owned()), false, 1)
    );
    assert_eq!(world.person_events(), []);
    let listed = world.read(&alice, "/persons").await;
    assert_eq!(ids(&listed), [global("person", anna)]);
}

#[tokio::test]
async fn nobody_is_changed_while_faces_are_off() {
    let world = World::with_faces_on().await;
    let (alice, guest) = (world.member("owner").await, world.member("guest").await);
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;
    world.switch_off();

    let name = json!({"name": "Hanna"});
    let (status, problem) = world.patch(&alice, anna, Some("*"), &name).await;
    assert_eq!(status, 409);
    assert_eq!(problem["type"], "urn:stube:problem:photos:faces-disabled");
    assert_eq!(world.patch(&guest, anna, Some("*"), &name).await.0, 403);
    assert_eq!(
        world.stored(anna).await,
        (Some("Anna".to_owned()), false, 1)
    );
}

#[tokio::test]
async fn of_two_changes_at_once_the_second_is_refused() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(None, false).await;
    world.shows(anna, &alice).await;
    let mut first = begin(world.test_db.db(), world.home).await;
    sqlx::query("UPDATE m_photos.ml_persons SET name = 'Anna', revision = 2 WHERE id = $1")
        .bind(anna)
        .execute(first.conn())
        .await
        .unwrap();

    let name = json!({"name": "Hanna"});
    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        first.commit().await.unwrap();
    };
    let (second, ()) = tokio::join!(world.patch(&alice, anna, Some("\"1\""), &name), commit);
    assert_eq!(second.0, 412);
    assert_eq!(
        world.stored(anna).await,
        (Some("Anna".to_owned()), false, 2)
    );
}

#[tokio::test]
async fn who_loses_the_name_while_the_last_photo_goes_is_deleted() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    let mut unnaming = begin(world.test_db.db(), world.home).await;
    sqlx::query("UPDATE m_photos.ml_persons SET name = NULL, revision = 2 WHERE id = $1")
        .bind(anna)
        .execute(unnaming.conn())
        .await
        .unwrap();

    let mut deletion = begin(world.test_db.db(), world.home).await;
    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        unnaming.commit().await.unwrap();
    };
    tokio::join!(delete(&world, &mut deletion, photo), commit);
    deletion.commit().await.unwrap();
    let left = "SELECT count(*) FROM m_photos.ml_persons";
    assert_eq!(world.count(left).await, 0);
}

#[tokio::test]
async fn nobody_takes_the_name_of_a_person_whose_last_photo_goes() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    delete(&world, &mut deletion, photo).await;

    let unnamed = json!({"name": null});
    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        deletion.commit().await.unwrap();
    };
    let (changed, ()) = tokio::join!(world.patch(&alice, anna, Some("*"), &unnamed), commit);
    assert_eq!(changed.0, 404);
    assert_eq!(
        world.stored(anna).await,
        (Some("Anna".to_owned()), false, 1)
    );
}
