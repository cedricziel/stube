//! Several people who are the same become one.

use axum::body::Body;
use http::Request;
use serde_json::Value;

use super::grouping::MODEL;
use super::seeing::{global, link};
use super::*;
use crate::test_support::{through_album, wait_for_lock_waiter};

impl World {
    pub(super) async fn merge(
        &self,
        principal: &Principal,
        target: Uuid,
        body: &Value,
    ) -> (u16, Value) {
        let request = Request::post(format!("/persons/{target}/merge"));
        let request = request.body(Body::from(body.to_string())).unwrap();
        let routes = vec![people_merge::route(&self.reading.store)];
        let (status, _, body) = self.send(routes, principal, request).await;
        (status.as_u16(), serde_json::from_slice(&body).unwrap())
    }

    /// How many faces are `person`'s by a guess of Stube's, and how many by hand.
    async fn faces_of(&self, person: Uuid) -> (i64, i64) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as(
            "SELECT count(*) FILTER (WHERE assignment = 'auto'), \
               count(*) FILTER (WHERE assignment = 'manual') \
             FROM m_photos.ml_faces WHERE person_id = $1",
        )
        .bind(person)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    async fn sql(&self, statement: &'static str, face: Uuid, person: Uuid) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(statement)
            .bind(face)
            .bind(person)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    pub(super) async fn face_in(&self, photo: Uuid) -> Uuid {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_scalar("SELECT id FROM m_photos.ml_faces WHERE asset_id = $1")
            .bind(photo)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    pub(super) async fn rejected_by(&self, face: Uuid) -> Vec<Uuid> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_scalar("SELECT person_id FROM m_photos.ml_face_rejections WHERE face_id = $1")
            .bind(face)
            .fetch_all(tx.conn())
            .await
            .unwrap()
    }
}

fn into(people: &[Uuid]) -> Value {
    let people = people.iter().map(|id| global("person", *id));
    json!({"sources": people.collect::<Vec<_>>()})
}

const REJECT: &str = "INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
                      SELECT household_id, id, $2 FROM m_photos.ml_faces WHERE id = $1";
const GIVE: &str = "UPDATE m_photos.ml_faces SET person_id = $2, assignment = 'auto', settled = true WHERE id = $1";

#[tokio::test]
async fn a_person_gets_the_faces_of_the_others() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let target = world.person(None, false).await;
    let (unnamed, anna) = (
        world.person(None, false).await,
        world.person(Some("Anna"), true).await,
    );
    let hanna = world.person(Some("Hanna"), false).await;
    let mut photos = Vec::new();
    for person in [target, unnamed, anna, hanna] {
        let photo = world.shows(person, &alice).await;
        world.allow(&alice, &through_album(photo, &bob)).await;
        photos.push(photo);
    }
    // Bob does not see this one. It is hers all the same.
    let private = world.face_in(world.shows(unnamed, &alice).await).await;
    world.sql(GIVE, private, unnamed).await;
    world.person_events();

    let (status, merged) = world
        .merge(&bob, target, &into(&[unnamed, anna, hanna, anna]))
        .await;
    assert_eq!(status, 200, "{merged}");
    assert_eq!(merged["id"], global("person", target));
    assert_eq!(
        (&merged["name"], &merged["hidden"], &merged["revision"]),
        (&json!("Anna"), &json!(false), &json!(2))
    );
    assert_eq!(world.faces_of(target).await, (1, 4));
    for gone in [unnamed, anna, hanna] {
        let path = format!("/persons/{gone}");
        assert_eq!(world.refused(&alice, &path).await.0, 404);
    }
    // The faces near those that moved are compared again.
    assert_eq!(world.unsettled().await.len(), 5);

    let into = json!({"into": global("person", target)}).to_string();
    let mut gone = [unnamed, anna, hanna];
    gone.sort_unstable();
    let mut expected: Vec<_> = gone
        .into_iter()
        .map(|person| (people::MERGED.to_owned(), person, into.clone()))
        .collect();
    let state = people::state(2, false).to_string();
    expected.push((people::UPDATED.to_owned(), target, state));
    assert_eq!(world.person_events(), expected);
}

#[tokio::test]
async fn what_somebody_said_a_face_is_not_goes_along() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, other) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Oma"), false).await,
    );
    let annas = world.face_in(world.shows(anna, &alice).await).await;
    let others = world.face_in(world.shows(other, &alice).await).await;
    let stranger = world.face(vec![0.0; 128], None).await;
    // One of the other's was not Anna, and a stranger is not the other.
    world.sql(REJECT, others, anna).await;
    world.sql(REJECT, stranger, other).await;
    // Anna's own cannot be said not to be her.
    world.sql(REJECT, annas, other).await;

    let (status, merged) = world.merge(&alice, anna, &into(&[other])).await;
    assert_eq!((status, &merged["name"]), (200, &json!("Anna")));
    assert_eq!(world.rejected_by(others).await, Vec::<Uuid>::new());
    assert_eq!(world.rejected_by(annas).await, Vec::<Uuid>::new());
    assert_eq!(world.rejected_by(stranger).await, [anna]);
}

#[tokio::test]
async fn who_cannot_be_merged_is_refused() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    world.shows(anna, &alice).await;
    world.shows(ben, &alice).await;

    for (body, pointer) in [
        (into(&[ben, anna]), "/sources/1"),
        (json!({"sources": []}), "/sources"),
        (into(&vec![ben; 51]), "/sources"),
        (json!({"sources": [global("face", ben)]}), "/sources/0"),
        (json!({"sources": [ben]}), "/sources/0"),
        (json!({}), ""),
        (json!({"sources": [global("person", ben)], "name": "x"}), ""),
    ] {
        let (status, problem) = world.merge(&alice, anna, &body).await;
        assert_eq!(status, 400, "{body}");
        assert_eq!(problem["errors"][0]["pointer"], pointer, "{problem}");
    }
    world.switch_off();
    let (status, problem) = world.merge(&alice, anna, &into(&[ben])).await;
    assert_eq!(status, 409);
    assert_eq!(problem["type"], "urn:stube:problem:photos:faces-disabled");
    assert_eq!(world.persons().await, 2);
}

#[tokio::test]
async fn nobody_merges_people_they_do_not_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    let shared = world.shows(anna, &alice).await;
    world.allow(&alice, &through_album(shared, &bob)).await;
    world.shows(ben, &alice).await;
    world.person_events();

    let unknown = Uuid::now_v7();
    for (principal, target, sources, expected) in [
        (&bob, anna, vec![ben], 404),
        (&bob, ben, vec![anna], 404),
        (&alice, anna, vec![ben, unknown], 404),
        (&alice, unknown, vec![anna], 404),
        (&stranger, anna, vec![ben], 404),
        (&link(&world), anna, vec![ben], 404),
        (&guest, anna, vec![ben], 403),
    ] {
        let (status, problem) = world.merge(principal, target, &into(&sources)).await;
        assert_eq!(status, expected, "{problem}");
    }
    assert_eq!(world.persons().await, 2);
    assert_eq!(world.faces_of(anna).await, (0, 1));
    assert_eq!(world.person_events(), []);
}

#[tokio::test]
async fn a_face_that_joins_meanwhile_goes_along() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    world.shows(anna, &alice).await;
    world.shows(ben, &alice).await;
    let late = world.face(vec![0.0; 128], None).await;
    let mut joining = begin(world.test_db.db(), world.home).await;
    sqlx::query(GIVE)
        .bind(late)
        .bind(ben)
        .execute(joining.conn())
        .await
        .unwrap();

    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        joining.commit().await.unwrap();
    };
    let sources = into(&[ben]);
    let (merged, ()) = tokio::join!(world.merge(&alice, anna, &sources), commit);
    assert_eq!(merged.0, 200, "{}", merged.1);
    assert_eq!(world.faces_of(anna).await, (1, 2));
}

#[tokio::test]
async fn a_merge_locks_a_face_that_is_rejected_meanwhile() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    world.shows(anna, &alice).await;
    world.shows(ben, &alice).await;
    let stranger = world.face(vec![0.0; 128], None).await;
    let mut rejecting = begin(world.test_db.db(), world.home).await;
    sqlx::query(REJECT)
        .bind(stranger)
        .bind(ben)
        .execute(rejecting.conn())
        .await
        .unwrap();

    let sources = into(&[ben]);
    let others = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        // As a grouping that found Anna for the stranger: it has the face, and then wants her.
        let mut grouping = begin(world.test_db.db(), world.home).await;
        sqlx::query("SELECT FROM m_photos.ml_faces WHERE id = $1 FOR NO KEY UPDATE")
            .bind(stranger)
            .execute(grouping.conn())
            .await
            .unwrap();
        rejecting.commit().await.unwrap();
        wait_for_lock_waiter(world.test_db.db(), "ml_faces").await;
        let wanted = "SELECT FROM m_photos.ml_persons WHERE id = $1 FOR KEY SHARE";
        let person = sqlx::query(wanted)
            .bind(anna)
            .execute(grouping.conn())
            .await;
        person.unwrap();
        grouping.commit().await.unwrap();
    };
    let (merged, ()) = tokio::join!(world.merge(&alice, anna, &sources), others);
    assert_eq!(merged.0, 200, "{}", merged.1);
    assert_eq!(world.rejected_by(stranger).await, [anna]);
}

#[tokio::test]
async fn no_empty_person_is_left_when_the_last_photo_goes_during_a_merge() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    let bens = world.shows(ben, &alice).await;
    let face = world.face_in(bens).await;
    // As a merge into Anna, who has no other face, does it.
    let mut merging = begin(world.test_db.db(), world.home).await;
    sqlx::query("UPDATE m_photos.ml_faces SET person_id = $2 WHERE id = $1")
        .bind(face)
        .bind(anna)
        .execute(merging.conn())
        .await
        .unwrap();
    sqlx::query("DELETE FROM m_photos.ml_persons WHERE id = $1")
        .bind(ben)
        .execute(merging.conn())
        .await
        .unwrap();

    let mut deletion = begin(world.test_db.db(), world.home).await;
    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_faces").await;
        merging.commit().await.unwrap();
    };
    tokio::join!(delete(&world, &mut deletion, bens), commit);
    deletion.commit().await.unwrap();
    assert_eq!(world.persons().await, 0);
}

#[tokio::test]
async fn a_merge_waits_for_a_photo_that_is_being_deleted() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    world.shows(anna, &alice).await;
    let bens = world.shows(ben, &alice).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    let people = world.reading.people_in(&mut deletion, bens).await.unwrap();
    sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
        .bind(bens)
        .execute(deletion.conn())
        .await
        .unwrap();

    let finish = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_faces").await;
        let left = world.reading.people_left(&mut deletion, &people);
        left.await.unwrap();
        deletion.commit().await.unwrap();
    };
    let sources = into(&[ben]);
    let (merged, ()) = tokio::join!(world.merge(&alice, anna, &sources), finish);
    // Ben went with his last photo.
    assert_eq!(merged.0, 404, "{}", merged.1);
    assert_eq!(world.persons().await, 1);
    assert_eq!(world.faces_of(anna).await, (0, 1));
}

#[tokio::test]
async fn a_grouping_that_runs_during_a_merge_respects_what_goes_along() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let (anna, ben) = (
        world.person(None, false).await,
        world.person(None, false).await,
    );
    world.shows(anna, &alice).await;
    world.shows(ben, &alice).await;
    let near = |side: usize| {
        let mut vector = vec![0.0_f32; 128];
        vector[0] = 1.0;
        vector[side] = 0.1;
        vector
    };
    for side in 1..=3 {
        world.face(near(side), Some(anna)).await;
    }
    let stranger = world.face(near(4), None).await;
    world.sql(REJECT, stranger, ben).await;
    let ctx = world.reading.store.ctx().unwrap();
    let scope = world.scope();
    let waiting = Arc::new(cluster::next(ctx, &scope, MODEL).await.unwrap());
    let found = world.found(cluster::PAGE).await;

    let merged = world.merge(&alice, anna, &into(&[ben])).await;
    assert_eq!(merged.0, 200, "{}", merged.1);
    cluster::write(ctx, &scope, &waiting, &found).await.unwrap();
    assert_eq!(world.person_of(stranger).await, None);
    world.group().await;
    assert_eq!(world.person_of(stranger).await, None);
}
