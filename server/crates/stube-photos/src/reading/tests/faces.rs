//! Finding faces, beside the search and without it.

use stube_ml_proto::testing::with_faces;

use super::*;

const FACES: &str = "/v1/faces";
pub(super) const ANNA: (&str, [f32; 4]) = ("Anna", [0.1, 0.2, 0.2, 0.3]);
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
    pub(super) fn set(&self, search: bool, faces: bool) {
        *self.settings.0.lock().unwrap() = settings(search, faces);
    }

    pub(super) async fn photo_with(&self, faces: &[(&str, [f32; 4])]) -> Uuid {
        self.photo_of(with_faces(PICTURE, faces)).await
    }

    /// Runs `photos.ml-kick` and says whether it asked for faces to be found.
    pub(super) async fn kick_for_faces(&self) -> bool {
        self.kick().await;
        self.queued_job(DETECT, "process").is_some()
    }

    pub(super) async fn detect(&self) -> JobOutcome {
        let mut handler = batch::Handler::new(self.reading.clone(), Work::Faces);
        handler.patience = Duration::ZERO;
        handler.run(self.job(DETECT), "{}".to_owned()).await
    }

    /// Runs `photos.faces-detect` and `meanwhile` while the worker computes.
    pub(super) async fn detect_during<F: Future<Output = ()>>(&self, meanwhile: F) -> JobOutcome {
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

    /// Finds the faces of a new photo and gives each the person of its name.
    async fn photo_of_people(&self, faces: &[(&str, [f32; 4])]) -> Uuid {
        let photo = self.photo_with(faces).await;
        self.kick().await;
        self.detect().await;
        for (name, _) in faces {
            let mut tx = begin(self.test_db.db(), self.home).await;
            sqlx::query(
                "WITH person AS (INSERT INTO m_photos.ml_persons (household_id, id, name) \
                   VALUES ($1, $2, $3) RETURNING id) \
                 UPDATE m_photos.ml_faces SET person_id = person.id, assignment = 'manual' \
                 FROM person WHERE asset_id = $4 AND embedding = $5",
            )
            .bind(self.home)
            .bind(Uuid::now_v7())
            .bind(name)
            .bind(photo)
            .bind(face(name))
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
        photo
    }

    /// Gives `asset` a new picture with `faces` and finds them.
    pub(super) async fn change(&self, asset: Uuid, faces: &[(&str, [f32; 4])]) {
        let other = self.library_photo_of(with_faces(PICTURE, faces)).await;
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(
            "UPDATE m_photos.derivatives SET blob_hash = (SELECT blob_hash \
               FROM m_photos.derivatives WHERE asset_id = $2 AND variant = 'preview') \
             WHERE asset_id = $1 AND variant = 'preview'",
        )
        .bind(asset)
        .bind(other)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        self.run("DELETE FROM m_photos.assets WHERE id = $1", other)
            .await;
        let changed = "UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1";
        self.run(changed, asset).await;
        self.ready(asset, AssetKind::Photo).await;
        assert_eq!(self.detect().await, JobOutcome::Done);
        let mut tx = begin(self.test_db.db(), self.home).await;
        let old: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_photos.ml_faces f JOIN m_photos.assets a ON a.id = f.asset_id \
             WHERE a.id = $1 AND f.asset_revision <> a.revision",
        )
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(old, 0, "every face is from the new picture");
        assert_eq!(self.face_row(asset).await, Some((false, 0, None)));
    }

    /// The person of each face of `asset` and how they got it, by the face's own name.
    async fn people<const N: usize>(
        &self,
        asset: Uuid,
        names: [&str; N],
    ) -> [Option<(Option<String>, String)>; N] {
        let mut tx = begin(self.test_db.db(), self.home).await;
        let rows: Vec<(Vec<f32>, Option<String>, String)> = sqlx::query_as(
            "SELECT f.embedding, p.name, f.assignment FROM m_photos.ml_faces f \
             LEFT JOIN m_photos.ml_persons p ON p.id = f.person_id WHERE f.asset_id = $1",
        )
        .bind(asset)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        names.map(|name| {
            let row = rows.iter().find(|(vector, ..)| *vector == face(name))?;
            Some((row.1.clone(), row.2.clone()))
        })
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
    let removed = "INSERT INTO m_photos.ml_face_suppressions \
                     (household_id, asset_id, id, box, asset_revision) \
                   VALUES (core.current_household(), $1, $1, '{0.12,0.22,0.2,0.3}', 1)";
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

/// Where a face at `at` is after the photo was turned clockwise by a quarter.
fn quarter((name, [x, y, w, h]): (&str, [f32; 4])) -> (&str, [f32; 4]) {
    (name, [1.0 - y - h, x, h, w])
}

fn named(name: &str) -> (Option<String>, String) {
    (Some(name.to_owned()), "manual".to_owned())
}

fn pending() -> (Option<String>, String) {
    (None, "pending".to_owned())
}

/// What deleting a person leaves of their faces in a photo.
const REMOVE_ANNA: &str = "WITH gone AS (DELETE FROM m_photos.ml_faces \
       WHERE asset_id = $1 AND person_id = \
         (SELECT id FROM m_photos.ml_persons WHERE name = 'Anna') RETURNING *) \
     INSERT INTO m_photos.ml_face_suppressions \
       (household_id, asset_id, id, box, asset_revision) \
     SELECT household_id, asset_id, id, box, asset_revision FROM gone";

#[tokio::test]
async fn rotation_keeps_person() {
    let world = faces_only().await;
    let photo = world.photo_of_people(&[ANNA, BEN]).await;
    let grouped = "UPDATE m_photos.ml_faces SET assignment = 'auto' \
                   WHERE asset_id = $1 AND person_id = \
                     (SELECT id FROM m_photos.ml_persons WHERE name = 'Ben')";
    world.run(grouped, photo).await;
    let ben = Some((Some("Ben".to_owned()), "auto".to_owned()));

    let mut turned = [ANNA, BEN];
    for _ in 0..3 {
        turned = turned.map(quarter);
        world.change(photo, &turned).await;

        let people = world.people(photo, ["Anna", "Ben"]).await;
        assert_eq!(people, [Some(named("Anna")), ben.clone()]);
    }
}

/// Each stands where the other one was, so the places alone do not tell that it was turned.
#[tokio::test]
async fn a_photo_turned_upside_down_does_not_swap_two_people() {
    let world = faces_only().await;
    let anna = ("Anna", [0.1, 0.35, 0.2, 0.3]);
    let ben = ("Ben", [0.7, 0.35, 0.2, 0.3]);
    let photo = world.photo_of_people(&[anna, ben]).await;

    world
        .change(photo, &[("Anna", ben.1), ("Ben", anna.1)])
        .await;

    let people = world.people(photo, ["Anna", "Ben"]).await;
    assert_eq!(people, [Some(named("Anna")), Some(named("Ben"))]);
}

/// Anna's box moved too far to be found again, and both fit where the other one was.
#[tokio::test]
async fn a_face_that_moved_does_not_get_the_other_person() {
    let world = faces_only().await;
    let anna = ("Anna", [0.1, 0.35, 0.2, 0.3]);
    let ben = ("Ben", [0.66, 0.35, 0.2, 0.3]);
    let photo = world.photo_of_people(&[anna, ben]).await;

    let turned = [
        ("Anna", [0.62, 0.35, 0.2, 0.3]),
        ("Ben", [0.14, 0.35, 0.2, 0.3]),
    ];
    world.change(photo, &turned).await;

    let people = world.people(photo, ["Anna", "Ben"]).await;
    assert_eq!(people, [Some(pending()), Some(named("Ben"))]);
}

#[tokio::test]
async fn a_deleted_person_stays_away_after_a_turn() {
    let world = faces_only().await;
    let photo = world.photo_of_people(&[ANNA]).await;
    world.run(REMOVE_ANNA, photo).await;

    let mut turned = ANNA;
    for _ in 0..3 {
        turned = quarter(turned);
        world.change(photo, &[turned]).await;

        assert_eq!(world.people(photo, ["Anna"]).await, [None]);
        let mut tx = begin(world.test_db.db(), world.home).await;
        let is_of_this_picture: bool = sqlx::query_scalar(
            "SELECT s.asset_revision = a.revision FROM m_photos.ml_face_suppressions s \
             JOIN m_photos.assets a ON a.id = s.asset_id WHERE a.id = $1",
        )
        .bind(photo)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(is_of_this_picture);
    }
}

#[tokio::test]
async fn a_turn_does_not_suppress_another_persons_face() {
    let world = faces_only().await;
    let anna = ("Anna", [0.1, 0.35, 0.2, 0.3]);
    let ben = ("Ben", [0.7, 0.35, 0.2, 0.3]);
    let photo = world.photo_of_people(&[anna, ben]).await;
    world.run(REMOVE_ANNA, photo).await;

    world
        .change(photo, &[("Anna", ben.1), ("Ben", anna.1)])
        .await;

    let people = world.people(photo, ["Anna", "Ben"]).await;
    assert_eq!(people, [None, Some(named("Ben"))]);
}

/// Ben stands where Anna was, looks only a little like before, and she is not found again.
#[tokio::test]
async fn a_removed_face_that_is_not_found_again_does_not_take_another_one_away() {
    let world = faces_only().await;
    let anna = ("Anna", [0.1, 0.35, 0.2, 0.3]);
    let ben = ("Ben", [0.7, 0.35, 0.2, 0.3]);
    let photo = world.photo_of_people(&[anna, ben]).await;
    world.run(REMOVE_ANNA, photo).await;
    let less_like = "UPDATE m_photos.ml_faces SET embedding = \
                       ARRAY(SELECT 0.55 * v FROM unnest(embedding) WITH ORDINALITY AS e (v, n) \
                             ORDER BY n) WHERE asset_id = $1";
    world.run(less_like, photo).await;

    world.change(photo, &[("Ben", anna.1)]).await;

    assert_eq!(world.people(photo, ["Ben"]).await, [Some(named("Ben"))]);
}

#[tokio::test]
async fn a_face_in_another_place_is_nobody_yet() {
    let world = faces_only().await;
    let photo = world.photo_of_people(&[ANNA]).await;

    world.change(photo, &[ANNA, BEN]).await;
    let people = world.people(photo, ["Anna", "Ben"]).await;
    assert_eq!(people, [Some(named("Anna")), Some(pending())]);

    world.change(photo, &[BEN]).await;
    let people = world.people(photo, ["Anna", "Ben"]).await;
    assert_eq!(
        people,
        [None, Some(pending())],
        "a face that is gone leaves nothing"
    );
}

#[tokio::test]
async fn a_rejected_person_stays_rejected_after_a_turn() {
    let world = faces_only().await;
    let photo = world.photo_of_people(&[ANNA]).await;
    let reject = "WITH face AS (UPDATE m_photos.ml_faces f SET person_id = NULL, \
                    assignment = 'pending' FROM m_photos.ml_persons p \
                    WHERE f.asset_id = $1 RETURNING f.household_id, f.id, p.id AS person) \
                  INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
                  SELECT household_id, id, person FROM face";
    world.run(reject, photo).await;

    world.change(photo, &[quarter(ANNA)]).await;

    assert_eq!(world.people(photo, ["Anna"]).await, [Some(pending())]);
    let mut tx = begin(world.test_db.db(), world.home).await;
    let rejected: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_photos.ml_face_rejections r \
         JOIN m_photos.ml_faces f ON f.id = r.face_id WHERE f.asset_id = $1",
    )
    .bind(photo)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(rejected, 1);
}

#[tokio::test]
async fn face_model_switch_keeps_named_persons() {
    let world = faces_only().await;
    let photo = world.photo_of_people(&[ANNA, BEN]).await;
    let older = "UPDATE m_photos.ml_faces SET model_key = 'older@1', embedding = '{1,0}' \
                 WHERE asset_id = $1";
    world.run(older, photo).await;
    let again = "UPDATE m_photos.ml_face_asset_state SET needed = true WHERE asset_id = $1";
    world.run(again, photo).await;

    world.detect().await;

    let people = world.people(photo, ["Anna", "Ben"]).await;
    assert_eq!(people, [Some(named("Anna")), Some(named("Ben"))]);
    let mut tx = begin(world.test_db.db(), world.home).await;
    let models: Vec<String> = sqlx::query_scalar("SELECT model_key FROM m_photos.ml_faces")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(models, ["faces-yunet-sface@1"; 2]);
}
