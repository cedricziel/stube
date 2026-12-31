//! Giving faces to the people they belong to.

use super::*;

const MODEL: &str = "faces-yunet-sface@1";

/// A face that is `cosine` like the one of Anna. Those on the same `side` are like each other.
fn like_anna(cosine: f32, side: usize) -> Vec<f32> {
    let mut vector = vec![0.0; 128];
    vector[0] = cosine;
    vector[side] = (1.0 - cosine * cosine).sqrt();
    vector
}

/// A face that is like no other.
fn stranger(number: usize) -> Vec<f32> {
    like_anna(0.0, number)
}

impl World {
    async fn with_faces_on() -> Self {
        let world = Self::with(json!({"face_recognition": true}), true).await;
        world.kick().await;
        world
    }

    async fn person(&self, name: Option<&str>, hidden: bool) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(
            "INSERT INTO m_photos.ml_persons (household_id, id, name, hidden) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(self.home)
        .bind(id)
        .bind(name)
        .bind(hidden)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// A face in a photo of its own, given to `person` by hand.
    async fn face(&self, vector: Vec<f32>, person: Option<Uuid>) -> Uuid {
        self.face_of(MODEL, vector, person).await
    }

    async fn face_of(&self, model: &str, vector: Vec<f32>, person: Option<Uuid>) -> Uuid {
        let photo = self.library_photo("a face").await;
        let id = Uuid::now_v7();
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(
            "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
               model_key, box, landmarks, score, quality, embedding, person_id, assignment) \
             VALUES ($1, $2, $3, 1, $4, '{0,0,1,1}', array_fill(0.5::real, ARRAY[10]), 1, 1, \
               $5, $6, CASE WHEN $6 IS NULL THEN 'pending' ELSE 'manual' END)",
        )
        .bind(self.home)
        .bind(id)
        .bind(photo)
        .bind(model)
        .bind(vector)
        .bind(person)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn group(&self) {
        let handler = cluster::Handler(self.reading.clone());
        let outcome = handler.run(self.job(CLUSTER), "{}".to_owned()).await;
        assert_eq!(outcome, JobOutcome::Done);
    }

    async fn person_of(&self, face: Uuid) -> Option<(Uuid, String)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        let (person, how): (Option<Uuid>, String) =
            sqlx::query_as("SELECT person_id, assignment FROM m_photos.ml_faces WHERE id = $1")
                .bind(face)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        person.map(|person| (person, how))
    }

    async fn reject(&self, face: Uuid, person: Uuid) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(
            "INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
             VALUES ($1, $2, $3)",
        )
        .bind(self.home)
        .bind(face)
        .bind(person)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn unsettled(&self) -> Vec<Uuid> {
        let ctx = self.reading.store.ctx().unwrap();
        let faces = cluster::next(ctx, &self.scope(), MODEL).await.unwrap();
        faces.into_iter().map(|face| face.id).collect()
    }

    /// Runs `photos.ml-kick` and says whether it asked for faces to be grouped.
    async fn kick_to_group(&self) -> bool {
        self.kick().await;
        self.queued_job(CLUSTER, "cluster").is_some()
    }

    async fn found(&self, page: i64) -> cluster::Found {
        let ctx = self.reading.store.ctx().unwrap();
        let worker = self.reading.worker(Work::Faces).unwrap().unwrap();
        let limits = worker.model().thresholds.unwrap();
        let waiting = cluster::next(ctx, &self.scope(), MODEL).await.unwrap();
        cluster::compare(ctx, &self.scope(), MODEL, limits, &Arc::new(waiting), page)
            .await
            .unwrap()
    }
}

fn auto(person: Uuid) -> (Uuid, String) {
    (person, "auto".to_owned())
}

#[tokio::test]
async fn pages_find_the_same_neighbours_as_one_pass() {
    let world = World::with_faces_on().await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    for number in 1..=12_u8 {
        let person = if number % 3 == 0 { ben } else { anna };
        let vector = like_anna(0.5 + f32::from(number) / 40.0, usize::from(number));
        world.face(vector, Some(person)).await;
    }
    let near = world.face(like_anna(0.9, 20), None).await;
    world
        .run(
            "UPDATE m_photos.ml_faces SET settled = true WHERE id = $1",
            near,
        )
        .await;
    world.face(like_anna(1.0, 1), None).await;

    let one_pass = world.found(1000).await;

    assert_eq!(one_pass.near.iter().map(Vec::len).max(), Some(10));
    assert!(one_pass.woken.contains_key(&near));
    for page in [1, 5, 13] {
        assert_eq!(world.found(page).await, one_pass, "in pages of {page}");
    }
}

#[tokio::test]
async fn other_model_faces_ignored() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    let old = "faces-yunet-auraface@1";
    for _ in 0..3 {
        world.face_of(old, like_anna(1.0, 1), Some(anna)).await;
    }
    let new = world.face(like_anna(1.0, 1), None).await;
    let of_old = world.face_of(old, like_anna(1.0, 1), None).await;

    world.group().await;

    assert_eq!(world.person_of(new).await, None);
    assert_eq!(world.person_of(of_old).await, None);
    assert!(
        !world.kick_to_group().await,
        "the old model's faces do not wait"
    );
}

#[tokio::test]
async fn new_face_joins_known_person() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    let hidden = world.person(None, true).await;
    for side in 1..=3 {
        world.face(like_anna(0.9, side), Some(anna)).await;
    }
    world.face(stranger(50), Some(hidden)).await;
    world.group().await;
    world.events.0.lock().unwrap().clear();
    let new = world.face(like_anna(1.0, 1), None).await;
    let of_hidden = world.face(stranger(50), None).await;
    let other = world.face(stranger(60), None).await;
    assert!(world.kick_to_group().await);

    world.group().await;

    assert_eq!(world.person_of(new).await, Some(auto(anna)));
    assert_eq!(world.person_of(of_hidden).await, Some(auto(hidden)));
    assert_eq!(world.person_of(other).await, None);
    let events: Vec<_> = world.events.0.lock().unwrap().drain(..).collect();
    let events: Vec<_> = events
        .iter()
        .map(|event| {
            (
                event.type_.as_str(),
                event.subject.uuid(),
                event.data.as_str(),
            )
        })
        .collect();
    let updated = cluster::PERSON_UPDATED;
    assert_eq!(
        events,
        [
            (updated, anna, r#"{"hidden":false,"revision":1}"#),
            (updated, hidden, r#"{"hidden":true,"revision":1}"#),
        ]
    );
    assert!(!world.kick_to_group().await, "nothing waits any more");
}

#[tokio::test]
async fn one_face_like_it_is_not_enough_for_a_person_with_several() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    for vector in [like_anna(1.0, 1), stranger(2), stranger(3)] {
        world.face(vector, Some(anna)).await;
    }
    let new = world.face(like_anna(0.9, 9), None).await;

    world.group().await;

    assert_eq!(world.person_of(new).await, None);
}

#[tokio::test]
async fn rejected_person_never_assigned() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    for side in 1..=3 {
        world.face(like_anna(0.9, side), Some(anna)).await;
    }
    let face = world.face(like_anna(1.0, 1), None).await;
    world.reject(face, anna).await;

    world.group().await;
    world.face(like_anna(0.9, 4), Some(anna)).await;
    world.group().await;

    assert_eq!(world.person_of(face).await, None);
    assert_eq!(world.unsettled().await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn manual_assignment_untouched() {
    let world = World::with_faces_on().await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    for side in 1..=5 {
        world.face(like_anna(0.9, side), Some(anna)).await;
    }
    let face = world.face(like_anna(1.0, 1), Some(ben)).await;

    world.group().await;

    let manual = Some((ben, "manual".to_owned()));
    assert_eq!(world.person_of(face).await, manual);
    assert_eq!(world.unsettled().await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_stranger_is_not_compared_with_everybody_again() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    world.face(stranger(50), None).await;
    world.group().await;
    assert_eq!(world.unsettled().await, Vec::<Uuid>::new());
    assert!(!world.kick_to_group().await);

    let new = world.face(like_anna(1.0, 1), Some(anna)).await;

    assert_eq!(world.unsettled().await, [new]);
    let found = world.found(1000).await;
    assert!(found.woken.is_empty(), "a face far away does not wake it");
}

#[tokio::test]
async fn a_waiting_face_joins_when_a_second_neighbour_arrives() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    for vector in [like_anna(1.0, 1), stranger(2), stranger(3)] {
        world.face(vector, Some(anna)).await;
    }
    let waiting = world.face(like_anna(0.7, 9), None).await;
    world.group().await;
    assert_eq!(world.person_of(waiting).await, None);

    world.face(like_anna(0.9, 4), Some(anna)).await;
    world.group().await;

    assert_eq!(world.person_of(waiting).await, Some(auto(anna)));
}

#[tokio::test]
async fn a_face_that_joins_brings_the_ones_near_it() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    world.face(like_anna(1.0, 1), Some(anna)).await;
    // Not like the first face, but like the one that joins it.
    let far = world.face(like_anna(0.3, 9), None).await;
    let between = world.face(like_anna(0.8, 9), None).await;

    world.group().await;

    assert_eq!(world.person_of(between).await, Some(auto(anna)));
    assert_eq!(world.person_of(far).await, Some(auto(anna)));
}

#[tokio::test]
async fn nothing_is_grouped_after_faces_were_switched_off() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    world.face(like_anna(1.0, 1), Some(anna)).await;
    let new = world.face(like_anna(1.0, 1), None).await;
    *world.settings.0.lock().unwrap() = json!({"face_recognition": false});

    world.group().await;

    assert_eq!(world.person_of(new).await, None);
    assert!(!world.kick_to_group().await);
}

#[tokio::test]
async fn faces_of_another_household_are_never_compared() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    let new = world.face(like_anna(1.0, 1), None).await;
    world.face(like_anna(1.0, 1), Some(anna)).await;
    let mut other = world;
    let home = other.home;
    other.home = household(other.test_db.db(), "Neighbours").await;
    other.kick().await;
    let theirs = other.face(like_anna(1.0, 1), None).await;

    other.group().await;

    assert_eq!(other.person_of(theirs).await, None);
    other.home = home;
    assert_eq!(other.unsettled().await.len(), 2, "theirs still wait");
    assert_eq!(other.person_of(new).await, None);
}

#[tokio::test]
async fn what_somebody_changed_meanwhile_stays() {
    let world = World::with_faces_on().await;
    let (anna, ben, gone) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
        world.person(None, false).await,
    );
    world.face(like_anna(1.0, 1), Some(anna)).await;
    let of_gone = world.face(stranger(50), Some(gone)).await;
    let named = world.face(like_anna(0.9, 1), None).await;
    let left = world.face(stranger(50), None).await;
    let ctx = world.reading.store.ctx().unwrap();
    let waiting = cluster::next(ctx, &world.scope(), MODEL).await.unwrap();
    let found = world.found(1000).await;

    let mut tx = begin(world.test_db.db(), world.home).await;
    sqlx::query(
        "UPDATE m_photos.ml_faces \
         SET person_id = $2, assignment = 'manual', updated_at = now() WHERE id = $1",
    )
    .bind(named)
    .bind(ben)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let delete = "DELETE FROM m_photos.ml_faces WHERE id = $1";
    world.run(delete, of_gone).await;
    let delete = "DELETE FROM m_photos.ml_persons WHERE id = $1";
    world.run(delete, gone).await;
    let written = cluster::write(ctx, &world.scope(), &waiting, &found).await;

    assert!(written.unwrap());
    let manual = Some((ben, "manual".to_owned()));
    assert_eq!(world.person_of(named).await, manual);
    assert_eq!(world.person_of(left).await, None);
    assert_eq!(world.unsettled().await, [named, left], "they are next");
}

#[tokio::test]
async fn one_face_brings_only_as_many_as_make_a_person_of_several() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    world.face(like_anna(1.0, 1), Some(anna)).await;
    // Each is like the first face, and none like another.
    let mut alike = Vec::new();
    for side in 2..=6 {
        alike.push(world.face(like_anna(0.5, side), None).await);
    }

    world.group().await;

    let mut joined = Vec::new();
    for face in alike {
        joined.push(world.person_of(face).await.is_some());
    }
    assert_eq!(joined, [true, true, false, false, false]);
    assert_eq!(world.unsettled().await, Vec::<Uuid>::new());
}

#[tokio::test]
async fn a_rejected_person_does_not_hide_the_next_one() {
    let world = World::with_faces_on().await;
    let (anna, ben) = (
        world.person(Some("Anna"), false).await,
        world.person(Some("Ben"), false).await,
    );
    for side in 1..=10 {
        world.face(like_anna(0.9, side), Some(anna)).await;
    }
    for side in 11..=13 {
        world.face(like_anna(0.6, side), Some(ben)).await;
    }
    let face = world.face(like_anna(1.0, 20), None).await;
    world.reject(face, anna).await;

    world.group().await;

    assert_eq!(world.person_of(face).await, Some(auto(ben)));
}

#[tokio::test]
async fn a_face_found_in_a_new_picture_is_compared_again() {
    let world = World::with_faces_on().await;
    let at = [0.1, 0.2, 0.2, 0.3];
    let photo = world.photo_with(&[("Anna", at)]).await;
    world.kick().await;
    world.detect().await;
    world.group().await;
    assert_eq!(world.unsettled().await, Vec::<Uuid>::new());

    world.change(photo, &[("Ben", at)]).await;

    assert_eq!(world.unsettled().await.len(), 1);
}

#[tokio::test]
async fn nothing_is_stored_when_faces_were_switched_off_meanwhile() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    world.face(like_anna(1.0, 1), Some(anna)).await;
    let new = world.face(like_anna(1.0, 1), None).await;
    let ctx = world.reading.store.ctx().unwrap();
    let waiting = cluster::next(ctx, &world.scope(), MODEL).await.unwrap();
    let found = world.found(1000).await;

    *world.settings.0.lock().unwrap() = json!({"face_recognition": false});
    let by_setting = cluster::write(ctx, &world.scope(), &waiting, &found).await;
    *world.settings.0.lock().unwrap() = json!({"face_recognition": true});
    let off = "UPDATE m_photos.ml_face_household_state SET is_on = false WHERE household_id = $1";
    world.run(off, world.home.uuid()).await;
    let by_row = cluster::write(ctx, &world.scope(), &waiting, &found).await;

    assert!(!by_setting.unwrap());
    assert!(!by_row.unwrap());
    assert_eq!(world.person_of(new).await, None);
    assert_eq!(world.unsettled().await.len(), 2);
}

#[tokio::test]
async fn a_face_in_a_locked_photo_is_woken_later() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    for vector in [like_anna(1.0, 1), stranger(2), stranger(3)] {
        world.face(vector, Some(anna)).await;
    }
    let waiting = world.face(like_anna(0.7, 9), None).await;
    world.group().await;
    let second = world.face(like_anna(0.9, 4), Some(anna)).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    sqlx::query(
        "SELECT FROM m_photos.assets \
         WHERE id = (SELECT asset_id FROM m_photos.ml_faces WHERE id = $1) FOR UPDATE",
    )
    .bind(waiting)
    .execute(deletion.conn())
    .await
    .unwrap();

    world.group().await;
    assert_eq!(world.unsettled().await, [second], "it has not woken all");
    drop(deletion);
    world.group().await;

    assert_eq!(world.person_of(waiting).await, Some(auto(anna)));
}
