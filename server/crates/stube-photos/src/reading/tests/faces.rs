//! Finding faces, beside the search and without it.

use stube_ml_proto::testing::with_faces;

use super::*;

const FACES: &str = "/v1/faces";
const ANNA: (&str, [f32; 4]) = ("Anna", [0.1, 0.2, 0.2, 0.3]);
const BEN: (&str, [f32; 4]) = ("Ben", [0.6, 0.2, 0.2, 0.3]);

/// A household that lets faces be recognised, and nothing else.
async fn faces_only() -> World {
    World::with(settings(false, true), true).await
}

fn settings(search: bool, faces: bool) -> serde_json::Value {
    json!({"semantic_search": search, "face_recognition": faces})
}

fn face(name: &str) -> Vec<f32> {
    concept_vector(name, 128)
}

impl World {
    fn set(&self, search: bool, faces: bool) {
        *self.settings.0.lock().unwrap() = settings(search, faces);
    }

    async fn photo_with(&self, faces: &[(&str, [f32; 4])]) -> Uuid {
        self.photo_of(with_faces(PICTURE, faces)).await
    }

    /// Runs `photos.ml-kick` and says whether it asked for faces to be found.
    async fn kick_for_faces(&self) -> bool {
        self.kick().await;
        self.queued_job(DETECT, "process").is_some()
    }

    async fn detect(&self) -> JobOutcome {
        let mut handler = batch::Handler::new(self.reading.clone(), Work::Faces);
        handler.patience = Duration::ZERO;
        handler.run(self.job(DETECT), "{}".to_owned()).await
    }

    /// Runs `photos.faces-detect` and `meanwhile` while the worker computes.
    async fn detect_during<F: Future<Output = ()>>(&self, meanwhile: F) -> JobOutcome {
        let gate = self.worker.hold().await;
        let meanwhile = async {
            while self.worker.requests(FACES) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            meanwhile.await;
            drop(gate);
        };
        tokio::join!(self.detect(), meanwhile).0
    }

    /// The box and vector of each face of `asset`, from left to right.
    async fn faces(&self, asset: Uuid) -> Vec<(Vec<f32>, Vec<f32>)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as(
            "SELECT box, embedding FROM m_photos.ml_faces \
             WHERE asset_id = $1 AND model_key = 'faces-yunet-sface@1' \
               AND assignment = 'pending' ORDER BY box[1]",
        )
        .bind(asset)
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }

    /// Whether `asset` waits for its faces to be found, and why that failed last.
    async fn face_row(&self, asset: Uuid) -> Option<(bool, i16, Option<String>)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as(
            "SELECT needed, failures, last_error FROM m_photos.ml_face_asset_state \
             WHERE asset_id = $1",
        )
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn faces_off_by_default() {
    let world = World::new().await;
    let photo = world.photo_with(&[ANNA]).await;

    assert!(!world.kick_for_faces().await);
    assert_eq!(world.process().await, JobOutcome::Done);
    assert_eq!(world.detect().await, JobOutcome::Done);

    assert_eq!(world.worker.requests(FACES), 0);
    assert_eq!(world.face_row(photo).await, None);
    assert_eq!(world.faces(photo).await, []);
}

#[tokio::test]
async fn two_faces_stored_for_two_people() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA, BEN]).await;
    let landscape = world.photo("Strand").await;
    assert!(world.kick_for_faces().await);

    assert_eq!(world.detect().await, JobOutcome::Done);

    let expected = [ANNA, BEN].map(|(name, at)| (at.to_vec(), face(name)));
    assert_eq!(world.faces(photo).await, expected);
    assert_eq!(world.faces(landscape).await, []);
    assert_eq!(world.face_row(landscape).await, Some((false, 0, None)));
    assert!(!world.kick_for_faces().await, "each photo is read once");
}

#[tokio::test]
async fn faces_are_written_while_the_search_is_off() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA]).await;
    world.kick().await;

    world.detect().await;

    assert_eq!(world.faces(photo).await.len(), 1);
    assert_eq!(world.worker.requests(CALL), 0);
    assert_eq!(world.documents(), [], "the search has nothing new to learn");
    assert_eq!(world.left().await, 0, "the search keeps nothing");
}

#[tokio::test]
async fn suppressed_box_is_discarded() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA, BEN]).await;
    let removed = "INSERT INTO m_photos.ml_face_suppressions (household_id, asset_id, id, box) \
                   VALUES (core.current_household(), $1, $1, '{0.12,0.22,0.2,0.3}')";
    world.run(removed, photo).await;
    world.kick().await;

    world.detect().await;

    assert_eq!(
        world.faces(photo).await,
        [(BEN.1.to_vec(), face("Ben"))],
        "only the face at that place stays away"
    );
}

#[tokio::test]
async fn a_new_picture_replaces_the_faces() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA]).await;
    world.kick().await;
    world.detect().await;
    let changed = "UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1";
    world.run(changed, photo).await;

    world.ready(photo, AssetKind::Photo).await;
    assert!(world.kick_for_faces().await);
    world.detect().await;

    assert_eq!(world.faces(photo).await.len(), 1);
    assert_eq!(world.worker.requests(FACES), 2);
}

#[tokio::test]
async fn opt_in_queues_existing_photos_within_one_kick() {
    let world = World::new().await;
    let photo = world.photo_with(&[ANNA]).await;
    world.kick().await;
    world.process().await;

    world.set(true, true);
    assert!(world.kick_for_faces().await);
    world.detect().await;

    assert_eq!(world.faces(photo).await.len(), 1);
    assert_eq!(world.worker.requests(CALL), 1, "the search has read it");
}

#[tokio::test]
async fn opt_off_stops_detection_and_keeps_data() {
    let world = faces_only().await;
    let found = world.photo_with(&[ANNA]).await;
    world.kick().await;
    world.detect().await;
    let waiting = world.photo_with(&[BEN]).await;

    world.set(false, false);
    assert_eq!(world.detect().await, JobOutcome::Done);
    assert_eq!(world.worker.requests(FACES), 1, "it asks nothing at once");
    assert!(!world.kick_for_faces().await);
    let later = world.photo_with(&[BEN]).await;
    assert!(!world.kick_for_faces().await);
    world.detect().await;

    assert_eq!(world.worker.requests(FACES), 1);
    assert_eq!(world.faces(found).await.len(), 1);

    world.set(false, true);
    assert!(world.kick_for_faces().await);
    world.detect().await;
    assert_eq!(world.faces(waiting).await.len(), 1);
    assert_eq!(
        world.faces(later).await.len(),
        1,
        "it came while it was off"
    );
}

#[tokio::test]
async fn a_picture_that_changed_while_faces_were_off_is_read_when_they_are_on_again() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA]).await;
    world.kick().await;
    world.detect().await;
    world.kick().await;
    world.set(false, false);
    world.kick().await;
    let changed = "UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1";
    world.run(changed, photo).await;
    world.ready(photo, AssetKind::Photo).await;

    world.set(false, true);

    assert!(world.kick_for_faces().await);
    world.detect().await;
    assert_eq!(world.worker.requests(FACES), 2);
    assert_eq!(world.faces(photo).await.len(), 1);
}

#[tokio::test]
async fn results_after_opt_out_are_discarded() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA]).await;
    world.kick().await;

    let outcome = world.detect_during(async { world.set(false, false) }).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.worker.requests(FACES), 1);
    assert_eq!(world.faces(photo).await, []);
}

#[tokio::test]
async fn results_from_before_an_opt_out_are_discarded_though_faces_are_on_again() {
    let world = faces_only().await;
    let photo = world.photo_with(&[ANNA]).await;
    world.kick().await;

    let off_and_on = async {
        for on in [false, true] {
            world.set(false, on);
            world.kick().await;
        }
        let faces = world.faces(photo).await;
        assert_eq!(faces, []);
    };
    world.detect_during(off_and_on).await;

    assert_eq!(
        world.worker.requests(FACES),
        2,
        "it is asked again instead of using the first answer"
    );
    assert_eq!(world.faces(photo).await.len(), 1);
}

#[tokio::test]
async fn switching_the_search_off_keeps_faces_waiting() {
    let world = World::with(settings(true, true), true).await;
    let found = world.photo_with(&[ANNA]).await;
    world.kick().await;
    world.process().await;
    world.detect().await;
    let waiting = world.photo_with(&[BEN]).await;

    world.set(false, true);
    assert!(world.kick_to_forget().await.is_some());
    world.forget().await;

    assert_eq!(world.left().await, 0);
    assert_eq!(world.faces(found).await.len(), 1);
    assert!(world.kick_for_faces().await);
    world.detect().await;
    assert_eq!(world.faces(waiting).await.len(), 1);
}

#[tokio::test]
async fn a_photo_that_breaks_the_face_model_is_still_found_by_the_search() {
    let world = World::with(settings(true, true), true).await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    world.process().await;
    world.worker.break_at("Hund", &[]);

    assert_eq!(world.detect().await, JobOutcome::Done);

    let failed = Some("worker-failed".to_owned());
    assert_eq!(world.face_row(photo).await, Some((true, 1, failed)));
    assert_eq!(world.row(photo).await, Some((false, 0, None)));
    assert_eq!(world.vector(photo).await, Some(dog()));
}

/// `photos.ml-kick` looks at the settings once a minute, so it does not see this.
#[tokio::test]
async fn a_photo_that_comes_while_all_is_off_for_a_moment_is_read() {
    let world = World::with(settings(true, true), true).await;
    let changed = world.photo_with(&[ANNA]).await;
    world.kick().await;
    world.process().await;
    world.detect().await;
    world.kick().await;
    assert!(world.library_is_read().await);

    world.set(false, false);
    let new = world.photo_with(&[BEN]).await;
    let turned = "UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1";
    world.run(turned, changed).await;
    world.ready(changed, AssetKind::Photo).await;
    world.set(true, true);
    world.kick().await;
    world.process().await;
    world.detect().await;

    assert_eq!(world.faces(new).await.len(), 1);
    assert!(world.vector(new).await.is_some());
    let mut calls = world.worker.batches();
    calls.sort_unstable();
    assert_eq!(calls, [1, 1, 2, 2], "both photos were read again for both");
}

#[tokio::test]
async fn no_picture_is_sent_again_after_an_opt_out() {
    let world = faces_only().await;
    world.photo("Hund").await;
    world.photo("Strand").await;
    world.kick().await;
    world.worker.break_at("Hund", &[]);

    let outcome = world.detect_during(async { world.set(false, false) }).await;

    assert_eq!(outcome, JobOutcome::Done);
    let calls = world.worker.batches();
    assert_eq!(calls, [2, 1], "after the two photos only the test pixel");
}
