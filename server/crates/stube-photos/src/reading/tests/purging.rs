//! All face data of a household is deleted after it has switched face recognition off.

use axum::body::Body;
use http::Request;

use super::faces::ANNA;
use super::seeing::link;
use super::*;
use crate::test_support::wait_for_lock_waiter;

const LEFT: &str = "SELECT (SELECT count(*) FROM m_photos.ml_faces) \
                         + (SELECT count(*) FROM m_photos.ml_persons) \
                         + (SELECT count(*) FROM m_photos.ml_face_rejections) \
                         + (SELECT count(*) FROM m_photos.ml_face_asset_state) \
                         + (SELECT count(*) FROM m_photos.ml_face_household_state)";

const PLACE: &str = "INSERT INTO m_photos.ml_face_suppressions \
                       (household_id, asset_id, id, box, asset_revision) \
                     VALUES (core.current_household(), $1, gen_random_uuid(), '{0,0,1,1}', 1)";
const PLACES: &str = "SELECT count(*) FROM m_photos.ml_face_suppressions";

impl World {
    pub(super) async fn delete_all_faces(&self, principal: &Principal) -> (u16, serde_json::Value) {
        let request = Request::delete("/faces").body(Body::empty()).unwrap();
        let routes = vec![people_purge::route(&self.reading.store)];
        let (status, _, body) = self.send(routes, principal, request).await;
        (status.as_u16(), serde_json::from_slice(&body).unwrap())
    }

    fn purge_is_queued(&self) -> bool {
        self.queued_job(people_purge::PURGE, "faces-purge")
            .is_some()
    }

    pub(super) async fn purge(&self) {
        let purge = people_purge::Handler(self.reading.clone());
        let job = self.job(people_purge::PURGE);
        assert_eq!(purge.run(job, "{}".to_owned()).await, JobOutcome::Done);
    }
}

#[tokio::test]
async fn all_faces_and_people_go_and_only_places_stay() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let anna = world.person(Some("Anna"), false).await;
    // Nobody sees this one, who has only a name left.
    let gone = world.person(Some("Ben"), true).await;
    let own = world.shows(anna, &alice).await;
    let private = world.shows(anna, &bob).await;
    world.reject(world.face_in(own).await, gone).await;
    world.photo_with(&[ANNA]).await;
    world.run(PLACE, private).await;
    world.person_events();

    world.set(true, false);
    let (status, answer) = world.delete_all_faces(&alice).await;
    assert_eq!(status, 202, "{answer}");
    assert!(answer["job"].is_string(), "{answer}");
    assert!(world.purge_is_queued());
    world.purge().await;

    assert_eq!(world.count(LEFT).await, 0);
    assert_eq!(world.count(PLACES).await, 1);
    let mut people = [anna, gone];
    people.sort_unstable();
    let deleted = people.map(|person| (people::DELETED.to_owned(), person, "{}".to_owned()));
    assert_eq!(world.person_events(), deleted);
    world.kick().await;
    assert!(!world.purge_is_queued(), "nothing is left");
}

#[tokio::test]
async fn more_faces_than_one_step_deletes_are_all_deleted() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let face = world.face(vec![1.0; 128], None).await;
    let copies = "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
                    model_key, box, landmarks, score, quality, embedding, assignment) \
                  SELECT household_id, gen_random_uuid(), asset_id, 1, model_key, box, landmarks, \
                    score, quality, '{1}', 'pending' \
                  FROM m_photos.ml_faces, generate_series(1, 2100) WHERE id = $1";
    world.run(copies, face).await;

    world.set(true, false);
    world.delete_all_faces(&alice).await;
    world.purge().await;

    assert_eq!(world.count(LEFT).await, 0);
}

#[tokio::test]
async fn only_who_manages_the_household_deletes_all_and_only_while_faces_are_off() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;
    let before = world.count(LEFT).await;

    let (status, problem) = world.delete_all_faces(&alice).await;
    assert_eq!(status, 409);
    assert_eq!(problem["type"], "urn:stube:problem:photos:faces-enabled");
    for is_on in [true, false] {
        world.set(true, is_on);
        for principal in [
            world.member("member").await,
            world.member("guest").await,
            link(&world),
        ] {
            let (status, problem) = world.delete_all_faces(&principal).await;
            assert_eq!(status, 403);
            assert_eq!(problem["type"], "urn:stube:problem:forbidden");
        }
    }

    // Nothing was begun either: the job deletes nothing.
    assert!(!world.purge_is_queued());
    world.purge().await;
    assert_eq!(world.count(LEFT).await, before);
}

#[tokio::test]
async fn faces_wait_for_the_end_of_the_deletion_when_they_are_on_again() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;
    let photo = world.photo_with(&[ANNA]).await;
    world.set(true, false);
    world.delete_all_faces(&alice).await;

    // The job was cancelled, say. The kick asks for it again, and for nothing else.
    world.set(true, true);
    assert!(!world.kick_for_faces().await);
    assert!(world.purge_is_queued());
    world.purge().await;
    assert_eq!(world.count(LEFT).await, 0);

    assert!(world.kick_for_faces().await);
    assert!(!world.purge_is_queued());
    assert_eq!(world.detect().await, JobOutcome::Done);
    let in_photo = world.face_in(photo).await;
    assert_eq!(world.person_of(in_photo).await, None, "nobody is known");
    // A job that comes late leaves what was found since.
    world.purge().await;
    assert_eq!(world.face_in(photo).await, in_photo);
}

#[tokio::test]
async fn a_second_job_waits_and_leaves_what_was_found_since() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    world.set(true, false);
    world.delete_all_faces(&alice).await;
    let anna = world.person(Some("Anna"), false).await;
    world.shows(anna, &alice).await;

    // The first job ends, and faces are on again before the second one goes on.
    let mut first = begin(world.test_db.db(), world.home).await;
    sqlx::query("UPDATE m_photos.ml_face_household_state SET is_on = true, purging = false")
        .execute(first.conn())
        .await
        .unwrap();
    let ends = async {
        wait_for_lock_waiter(world.test_db.db(), "SELECT purging").await;
        first.commit().await.unwrap();
    };
    tokio::join!(world.purge(), ends);

    assert_eq!(world.persons().await, 1);
}

#[tokio::test]
async fn a_batch_that_runs_during_the_deletion_stores_nothing() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    world.photo_with(&[ANNA]).await;
    world.kick().await;

    // On again at once, so that only the deletion stops the batch.
    let meanwhile = async {
        world.set(true, false);
        assert_eq!(world.delete_all_faces(&alice).await.0, 202);
        world.set(true, true);
    };
    world.detect_during(meanwhile).await;

    let faces = "SELECT count(*) FROM m_photos.ml_faces";
    assert_eq!(world.count(faces).await, 0);
}

#[tokio::test]
async fn another_household_keeps_its_faces() {
    let mut world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let home = world.home;
    world.home = household(world.test_db.db(), "Others").await;
    world.person(Some("Theirs"), false).await;
    world.kick().await;
    let theirs = world.count(LEFT).await;
    let others = std::mem::replace(&mut world.home, home);

    world.set(true, false);
    world.delete_all_faces(&alice).await;
    world.purge().await;

    assert_eq!(world.count(LEFT).await, 0);
    world.home = others;
    assert_eq!(world.count(LEFT).await, theirs);
}

#[tokio::test]
async fn without_photos_nothing_about_faces_is_left() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let anna = world.person(Some("Anna"), false).await;
    let photo = world.shows(anna, &alice).await;
    world.reject(world.face_in(photo).await, anna).await;
    world.run(PLACE, photo).await;
    world.photo("Hund").await;
    world.process().await;

    // What the core runs for a module without a hook of its own. It fails when a row is left.
    let mut tx = begin(world.test_db.db(), world.home).await;
    stube_sdk::default_purge(&mut tx, "photos").await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(world.count(LEFT).await + world.left().await, 0);
    assert_eq!(world.count(PLACES).await, 0);
}

#[test]
fn no_tool_deletes_all_faces() {
    let correct = people_correct_mcp::tools().unwrap();
    for tool in people_mcp::tools().unwrap().into_iter().chain(correct) {
        let route = tool.rest_counterpart.unwrap();
        assert_ne!(route.path, "/faces", "{}", tool.action);
    }
}
