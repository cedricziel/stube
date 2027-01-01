//! A person is deleted with all their faces.

use axum::body::Body;
use http::Request;

use super::seeing::link;
use super::*;
use crate::test_support::{through_album, wait_for_lock_waiter};

impl World {
    pub(super) async fn delete_person(&self, principal: &Principal, person: Uuid) -> u16 {
        let request = Request::delete(format!("/persons/{person}"));
        let request = request.body(Body::empty()).unwrap();
        let routes = vec![people_delete::route(&self.reading.store)];
        self.send(routes, principal, request).await.0.as_u16()
    }

    /// The photos with the place of a removed face, and the picture that it was in.
    async fn removed(&self) -> Vec<(Uuid, Vec<f32>, i64)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as(
            "SELECT asset_id, box, asset_revision FROM m_photos.ml_face_suppressions \
             ORDER BY asset_id",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_person_goes_with_all_faces_and_only_the_places_stay() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (ex, anna) = (
        world.person(Some("Ex"), false).await,
        world.person(Some("Anna"), false).await,
    );
    let own = world.shows(ex, &alice).await;
    // Alice does not see this one, and it is about the same person.
    let private = world.shows(ex, &bob).await;
    let annas = world.shows(anna, &alice).await;
    let turned = "UPDATE m_photos.ml_faces SET asset_revision = 7, box = '{0.5,0.25,0.125,0.5}' \
                  WHERE asset_id = $1";
    world.run(turned, own).await;
    world.reject(world.face_in(annas).await, ex).await;
    world.person_events();

    assert_eq!(world.delete_person(&alice, ex).await, 204);
    assert_eq!(world.persons().await, 1);
    let mut tx = begin(world.test_db.db(), world.home).await;
    let left: Vec<Uuid> = sqlx::query_scalar("SELECT asset_id FROM m_photos.ml_faces")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(left, [annas]);
    let removed = world.removed().await;
    let photos: Vec<Uuid> = removed.iter().map(|(photo, ..)| *photo).collect();
    assert_eq!(photos, [own, private]);
    assert_eq!(removed[0], (own, vec![0.5, 0.25, 0.125, 0.5], 7));
    let gone = (people::DELETED.to_owned(), ex, "{}".to_owned());
    assert_eq!(world.person_events(), [gone]);
    assert_eq!(world.delete_person(&alice, ex).await, 404);
}

#[tokio::test]
async fn only_who_manages_the_household_deletes_whom_they_see() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let (guest, stranger) = (world.member("guest").await, world.another_member().await);
    let (anna, secret) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Dr. X"), false).await,
    );
    let shared = world.shows(anna, &alice).await;
    world.allow(&alice, &through_album(shared, &bob)).await;
    world.shows(secret, &bob).await;
    world.person_events();

    for (principal, person, expected) in [
        (&bob, anna, 403),
        (&bob, secret, 403),
        (&bob, Uuid::now_v7(), 403),
        (&guest, anna, 403),
        (&link(&world), anna, 404),
        (&stranger, anna, 404),
        (&alice, secret, 404),
        (&alice, Uuid::now_v7(), 404),
    ] {
        assert_eq!(world.delete_person(principal, person).await, expected);
    }
    world.switch_off();
    assert_eq!(world.delete_person(&alice, anna).await, 409);
    assert_eq!(world.persons().await, 2);
    assert_eq!(world.removed().await, []);
    assert_eq!(world.person_events(), []);
}

#[tokio::test]
async fn a_face_that_joins_during_the_deletion_goes_too() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let ex = world.person(Some("Ex"), false).await;
    world.shows(ex, &alice).await;
    let late = world.face(vec![0.0; 128], None).await;
    let mut joining = begin(world.test_db.db(), world.home).await;
    let give = "UPDATE m_photos.ml_faces SET person_id = $2, assignment = 'auto' WHERE id = $1";
    sqlx::query(give)
        .bind(late)
        .bind(ex)
        .execute(joining.conn())
        .await
        .unwrap();

    let commit = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_persons").await;
        joining.commit().await.unwrap();
    };
    let (status, ()) = tokio::join!(world.delete_person(&alice, ex), commit);
    assert_eq!(status, 204);
    assert_eq!(world.persons().await, 0);
    assert_eq!(world.removed().await.len(), 2);
}

#[tokio::test]
async fn a_deletion_waits_for_a_photo_that_is_being_deleted() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let ex = world.person(Some("Ex"), false).await;
    let stays = world.shows(ex, &alice).await;
    let goes = world.shows(ex, &alice).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    let people = world.reading.people_in(&mut deletion, goes).await.unwrap();
    sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
        .bind(goes)
        .execute(deletion.conn())
        .await
        .unwrap();

    let finish = async {
        wait_for_lock_waiter(world.test_db.db(), "m_photos.assets").await;
        let left = world.reading.people_left(&mut deletion, &people);
        left.await.unwrap();
        deletion.commit().await.unwrap();
    };
    let (status, ()) = tokio::join!(world.delete_person(&alice, ex), finish);
    assert_eq!(status, 204);
    let photos: Vec<Uuid> = world.removed().await.into_iter().map(|r| r.0).collect();
    assert_eq!(photos, [stays]);
}

/// The deletion needs the photo for the place that it keeps, so it takes no face before it.
#[tokio::test]
async fn a_deletion_that_waits_for_a_photo_holds_no_face() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let ex = world.person(Some("Ex"), false).await;
    let changed = world.shows(ex, &alice).await;
    let other = world.shows(ex, &alice).await;
    let other = world.face_in(other).await;
    let mut change = begin(world.test_db.db(), world.home).await;
    sqlx::query("SELECT FROM m_photos.assets WHERE id = $1 FOR UPDATE")
        .bind(changed)
        .execute(change.conn())
        .await
        .unwrap();

    let finish = async {
        wait_for_lock_waiter(world.test_db.db(), "m_photos.assets").await;
        let free = "SELECT FROM m_photos.ml_faces WHERE id = $1 FOR UPDATE NOWAIT";
        let free = sqlx::query(free).bind(other).execute(change.conn()).await;
        free.unwrap();
        change.commit().await.unwrap();
    };
    let (status, ()) = tokio::join!(world.delete_person(&alice, ex), finish);
    assert_eq!(status, 204);
    assert_eq!(world.removed().await.len(), 2);
}

#[tokio::test]
async fn whoever_loses_sight_of_a_person_during_the_deletion_does_not_delete_them() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let ex = world.person(Some("Ex"), false).await;
    let photo = world.shows(ex, &alice).await;
    let face = world.face_in(photo).await;
    let mut held = begin(world.test_db.db(), world.home).await;
    sqlx::query("SELECT FROM m_photos.ml_faces WHERE id = $1 FOR UPDATE")
        .bind(face)
        .execute(held.conn())
        .await
        .unwrap();

    let hide = async {
        wait_for_lock_waiter(world.test_db.db(), "ml_faces").await;
        world.hide(photo, &alice).await;
        held.commit().await.unwrap();
    };
    let (status, ()) = tokio::join!(world.delete_person(&alice, ex), hide);
    assert_eq!(status, 404);
    assert_eq!(world.persons().await, 1);
}
