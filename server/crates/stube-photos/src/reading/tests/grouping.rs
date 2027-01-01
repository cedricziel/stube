//! Giving faces to the people they belong to.

use super::*;

pub(super) const MODEL: &str = "faces-yunet-sface@1";

/// A face that is `cosine` like the one of Anna. Those on the same `side` are like each other.
pub(super) fn like_anna(cosine: f32, side: usize) -> Vec<f32> {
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
    pub(super) async fn with_faces_on() -> Self {
        let world = Self::with(json!({"face_recognition": true}), true).await;
        world.kick().await;
        world
    }

    pub(super) async fn person(&self, name: Option<&str>, hidden: bool) -> Uuid {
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
    pub(super) async fn face(&self, vector: Vec<f32>, person: Option<Uuid>) -> Uuid {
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

    pub(super) async fn group(&self) {
        let handler = cluster::Handler(self.reading.clone());
        let outcome = handler.run(self.job(CLUSTER), "{}".to_owned()).await;
        assert_eq!(outcome, JobOutcome::Done);
    }

    pub(super) async fn person_of(&self, face: Uuid) -> Option<(Uuid, String)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        let (person, how): (Option<Uuid>, String) =
            sqlx::query_as("SELECT person_id, assignment FROM m_photos.ml_faces WHERE id = $1")
                .bind(face)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        person.map(|person| (person, how))
    }

    pub(super) async fn reject(&self, face: Uuid, person: Uuid) {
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

    pub(super) async fn unsettled(&self) -> Vec<Uuid> {
        let ctx = self.reading.store.ctx().unwrap();
        let faces = cluster::next(ctx, &self.scope(), MODEL).await.unwrap();
        faces.into_iter().map(|face| face.id).collect()
    }

    /// Runs `photos.ml-kick` and says whether it asked for faces to be grouped.
    async fn kick_to_group(&self) -> bool {
        self.kick().await;
        self.queued_job(CLUSTER, "cluster").is_some()
    }

    pub(super) async fn found(&self, page: i64) -> cluster::Found {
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
    let updated = people::UPDATED;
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
         WHERE id = (SELECT asset_id FROM m_photos.ml_faces WHERE id = $1) FOR NO KEY UPDATE",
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

impl World {
    /// Each person's faces, by their place in `faces`.
    async fn people_of(&self, faces: &[Uuid]) -> Vec<Vec<usize>> {
        let mut people: Vec<(Uuid, Vec<usize>)> = Vec::new();
        for (place, face) in faces.iter().enumerate() {
            let Some((person, _)) = self.person_of(*face).await else {
                continue;
            };
            match people.iter_mut().find(|(other, _)| *other == person) {
                Some((_, places)) => places.push(place),
                None => people.push((person, vec![place])),
            }
        }
        people.into_iter().map(|(_, places)| places).collect()
    }

    /// The events about people since the last call: which, about whom, and what they say.
    pub(super) fn person_events(&self) -> Vec<(String, Uuid, String)> {
        let events: Vec<_> = self.events.0.lock().unwrap().drain(..).collect();
        events
            .into_iter()
            .map(|event| (event.type_, event.subject.uuid(), event.data))
            .collect()
    }

    pub(super) async fn photo_of_face(&self, face: Uuid) -> Uuid {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_scalar("SELECT asset_id FROM m_photos.ml_faces WHERE id = $1")
            .bind(face)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    pub(super) async fn persons(&self) -> i64 {
        self.count("SELECT count(*) FROM m_photos.ml_persons").await
    }
}

#[tokio::test]
async fn five_faces_form_new_person() {
    let world = World::with_faces_on().await;
    let mut faces = Vec::new();
    for side in 1..=5 {
        faces.push(world.face(like_anna(0.9, side), None).await);
    }
    faces.push(world.face(stranger(50), None).await);
    assert!(world.kick_to_group().await);

    world.group().await;

    assert_eq!(world.people_of(&faces).await, [vec![0, 1, 2, 3, 4]]);
    let (person, how) = world.person_of(faces[0]).await.unwrap();
    assert_eq!(how, "auto");
    let created = r#"{"hidden":false,"revision":1}"#.to_owned();
    assert_eq!(
        world.person_events(),
        [(people::CREATED.to_owned(), person, created)]
    );
    assert!(!world.kick_to_group().await, "nothing is left to do");
}

#[tokio::test]
async fn single_face_stays_pending() {
    let world = World::with_faces_on().await;
    let pair = [
        world.face(like_anna(0.9, 1), None).await,
        world.face(like_anna(0.9, 2), None).await,
        world.face(stranger(50), None).await,
    ];

    world.group().await;

    assert_eq!(world.people_of(&pair).await, Vec::<Vec<usize>>::new());
    assert_eq!(world.persons().await, 0);
    assert!(!world.kick_to_group().await);
}

#[tokio::test]
async fn low_quality_faces_do_not_seed() {
    let world = World::with_faces_on().await;
    let mut faces = Vec::new();
    for side in 1..=4 {
        faces.push(world.face(like_anna(0.9, side), None).await);
    }
    let blurred = "UPDATE m_photos.ml_faces SET quality = 0.1 WHERE id = $1";
    world.run(blurred, faces[0]).await;
    world.run(blurred, faces[1]).await;

    world.group().await;

    assert_eq!(world.persons().await, 0, "two clear faces are too few");
    assert!(!world.kick_to_group().await);

    faces.push(world.face(like_anna(0.9, 5), None).await);
    world.group().await;
    let all = [vec![0, 1, 2, 3, 4]];
    assert_eq!(world.people_of(&faces).await, all, "the blurred ones join");
}

#[tokio::test]
async fn clustering_is_deterministic() {
    let mut runs = Vec::new();
    for _ in 0..2 {
        let world = World::with_faces_on().await;
        let mut faces = Vec::new();
        for side in 1..=4 {
            faces.push(world.face(like_anna(0.8, side), None).await);
        }
        for side in 1..=4 {
            let mut other = vec![0.0; 128];
            (other[100], other[20 + side]) = (0.8, 0.6);
            faces.push(world.face(other, None).await);
        }
        // Like only the first, so it joins without being the core of anything.
        faces.push(world.face(like_anna(0.3, 1), None).await);
        world.group().await;
        runs.push(world.people_of(&faces).await);
    }

    let people = vec![vec![0, 1, 2, 3, 8], vec![4, 5, 6, 7]];
    assert_eq!(runs, [people.clone(), people]);
}

#[tokio::test]
async fn a_new_face_makes_older_ones_a_person() {
    let world = World::with_faces_on().await;
    // The middle one is like both others, which are not like each other.
    let mut faces = vec![
        world.face(like_anna(1.0, 1), None).await,
        world.face(like_anna(0.6, 2), None).await,
    ];
    world.group().await;
    assert_eq!(world.persons().await, 0);

    faces.push(world.face(like_anna(0.6, 3), None).await);
    world.group().await;

    assert_eq!(world.people_of(&faces).await, [vec![0, 1, 2]]);
}

#[tokio::test]
async fn a_known_person_is_not_made_twice() {
    let world = World::with_faces_on().await;
    let anna = world.person(Some("Anna"), false).await;
    for side in 1..=3 {
        world.face(like_anna(0.9, side), Some(anna)).await;
    }
    for side in 4..=8 {
        world.face(like_anna(0.9, side), None).await;
    }

    world.group().await;

    assert_eq!(world.persons().await, 1);
}

#[tokio::test]
async fn unnamed_person_emptied_by_a_changed_photo_is_deleted() {
    let world = World::with_faces_on().await;
    let at = [0.1, 0.2, 0.2, 0.3];
    let (photo, other) = (
        world.photo_with(&[("Anna", at)]).await,
        world.photo_with(&[("Ben", at)]).await,
    );
    world.kick().await;
    world.detect().await;
    let (nobody, ben) = (
        world.person(None, false).await,
        world.person(Some("Ben"), false).await,
    );
    let mut tx = begin(world.test_db.db(), world.home).await;
    for (photo, person) in [(photo, nobody), (other, ben)] {
        sqlx::query(
            "UPDATE m_photos.ml_faces SET person_id = $2, assignment = 'auto' WHERE asset_id = $1",
        )
        .bind(photo)
        .bind(person)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    world.change(photo, &[]).await;
    world.change(other, &[]).await;

    assert_eq!(world.persons().await, 1, "a name stays");
    let deleted = (people::DELETED.to_owned(), nobody, "{}".to_owned());
    assert_eq!(world.person_events(), [deleted]);
}

#[tokio::test]
async fn unnamed_person_goes_with_the_last_photo() {
    let world = World::with_faces_on().await;
    let (nobody, ben) = (
        world.person(None, false).await,
        world.person(Some("Ben"), false).await,
    );
    let mut photos = Vec::new();
    for person in [nobody, nobody, ben] {
        photos.push(
            world
                .photo_of_face(world.face(stranger(1), Some(person)).await)
                .await,
        );
    }
    let remove = async |photo: Uuid, keep: bool| {
        let mut tx = begin(world.test_db.db(), world.home).await;
        delete(&world, &mut tx, photo).await;
        if !keep {
            tx.commit().await.unwrap();
        }
    };

    remove(photos[0], false).await;
    assert_eq!(world.persons().await, 2, "one photo is left");
    remove(photos[1], true).await;
    assert_eq!(world.persons().await, 2, "the deletion was taken back");
    world.person_events();
    remove(photos[1], false).await;
    remove(photos[2], false).await;

    assert_eq!(world.persons().await, 1, "a name stays");
    let deleted = (people::DELETED.to_owned(), nobody, "{}".to_owned());
    assert_eq!(world.person_events(), [deleted]);
}

#[tokio::test]
async fn no_person_is_made_while_somebody_holds_one_of_the_faces() {
    let world = World::with_faces_on().await;
    let mut faces = Vec::new();
    for side in 1..=3 {
        faces.push(world.face(like_anna(0.9, side), None).await);
    }
    let photo = world.photo_of_face(faces[1]).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    sqlx::query("SELECT FROM m_photos.assets WHERE id = $1 FOR NO KEY UPDATE")
        .bind(photo)
        .execute(deletion.conn())
        .await
        .unwrap();
    // The first step needs the photo too, so it was done before.
    for face in &faces {
        world
            .run(
                "UPDATE m_photos.ml_faces SET settled = true WHERE id = $1",
                *face,
            )
            .await;
    }

    world.group().await;
    assert_eq!(world.persons().await, 0);
    drop(deletion);
    assert!(world.kick_to_group().await);
    world.group().await;

    assert_eq!(world.people_of(&faces).await, [vec![0, 1, 2]]);
}

/// Runs one step that looks for new people, which looks at `most` faces.
async fn seed(world: &World, min_faces: u32, most: usize) -> bool {
    let ctx = world.reading.store.ctx().unwrap();
    let worker = world.reading.worker(Work::Faces).unwrap().unwrap();
    let mut limits = worker.model().thresholds.unwrap();
    limits.min_faces = min_faces;
    seed::seed(ctx, &world.job(CLUSTER), MODEL, limits, most)
        .await
        .unwrap()
}

/// A face at `degrees` on a circle. Two are like each other when they are up to 60 apart.
fn turned(degrees: f32) -> Vec<f32> {
    let mut vector = vec![0.0; 128];
    (vector[1], vector[0]) = degrees.to_radians().sin_cos();
    vector
}

#[tokio::test]
async fn a_search_that_is_cut_short_does_not_make_two_of_one_person() {
    let world = World::with_faces_on().await;
    let bridge = world.face(turned(50.0), None).await;
    let tried = "UPDATE m_photos.ml_faces SET seed_tried = true WHERE id = $1";
    world.run(tried, bridge).await;
    let mut faces = vec![bridge];
    for degrees in [0.0, 1.0, 2.0, 98.0, 99.0, 100.0] {
        faces.push(world.face(turned(degrees), None).await);
    }

    for degrees in [200.0, 201.0, 202.0] {
        faces.push(world.face(turned(degrees), None).await);
    }

    assert!(seed(&world, 3, 1).await);

    let first = vec![0, 1, 2, 3, 4, 5, 6];
    assert_eq!(world.people_of(&faces).await, vec![first.clone()]);
    world.group().await;
    assert_eq!(world.people_of(&faces).await, [first, vec![7, 8, 9]]);
}

#[tokio::test]
async fn a_face_between_two_people_goes_to_the_first() {
    let world = World::with_faces_on().await;
    let spread = |axis: usize, side: usize| {
        let mut vector = vec![0.0; 128];
        (vector[axis], vector[side]) = (0.75, (1.0_f32 - 0.75 * 0.75).sqrt());
        vector
    };
    let mut faces = Vec::new();
    for side in 11..=14 {
        faces.push(world.face(spread(1, side), None).await);
    }
    for side in 21..=24 {
        faces.push(world.face(spread(2, side), None).await);
    }
    // Like one face of each, and with them too few to be a core.
    let between = spread(1, 11)
        .into_iter()
        .zip(spread(2, 21))
        .map(|(a, b)| (a + b) / 2_f32.sqrt());
    faces.push(world.face(between.collect(), None).await);

    assert!(seed(&world, 4, seed::MOST).await);

    let people = [vec![0, 1, 2, 3, 8], vec![4, 5, 6, 7]];
    assert_eq!(world.people_of(&faces).await, people);
}

#[tokio::test]
async fn a_held_face_does_not_keep_other_people_from_being_made() {
    let world = World::with_faces_on().await;
    let mut faces = Vec::new();
    for degrees in [0.0, 1.0, 2.0, 180.0, 181.0, 182.0] {
        faces.push(world.face(turned(degrees), None).await);
    }
    let photo = world.photo_of_face(faces[1]).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    sqlx::query("SELECT FROM m_photos.assets WHERE id = $1 FOR NO KEY UPDATE")
        .bind(photo)
        .execute(deletion.conn())
        .await
        .unwrap();

    assert!(seed(&world, 3, seed::MOST).await);
    assert_eq!(world.people_of(&faces).await, [vec![3, 4, 5]]);
    assert!(
        !seed(&world, 3, seed::MOST).await,
        "it does not try on and on"
    );
    drop(deletion);
    assert!(seed(&world, 3, seed::MOST).await);

    assert_eq!(world.persons().await, 2);
}

#[tokio::test]
async fn no_person_is_made_after_faces_were_switched_off() {
    let world = World::with_faces_on().await;
    for side in 1..=3 {
        world.face(like_anna(0.9, side), None).await;
    }

    *world.settings.0.lock().unwrap() = json!({"face_recognition": false});
    assert!(!seed(&world, 3, seed::MOST).await);
    *world.settings.0.lock().unwrap() = json!({"face_recognition": true});
    let off = "UPDATE m_photos.ml_face_household_state SET is_on = false WHERE household_id = $1";
    world.run(off, world.home.uuid()).await;
    assert!(!seed(&world, 3, seed::MOST).await);

    assert_eq!(world.persons().await, 0);
}

#[tokio::test]
async fn deleting_a_photo_and_grouping_do_not_block_each_other() {
    let world = World::with_faces_on().await;
    let mut faces = Vec::new();
    for side in 1..=4 {
        faces.push(world.face(like_anna(0.9, side), None).await);
    }
    let photo = world.photo_of_face(faces[0]).await;
    let mut deletion = begin(world.test_db.db(), world.home).await;
    // As `ingest::delete_file` does.
    sqlx::query("SELECT FROM m_photos.assets WHERE id = $1 FOR NO KEY UPDATE")
        .bind(photo)
        .execute(deletion.conn())
        .await
        .unwrap();
    let people = world.reading.people_in(&mut deletion, photo).await.unwrap();
    world
        .reading
        .asset_deleted(&mut deletion, photo)
        .await
        .unwrap();

    let grouping = async { tokio::time::timeout(Duration::from_secs(20), world.group()).await };
    let deleting = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
            .bind(photo)
            .execute(deletion.conn())
            .await
            .unwrap();
        world
            .reading
            .people_left(&mut deletion, &people)
            .await
            .unwrap();
        deletion.commit().await.unwrap();
    };
    let (grouped, ()) = tokio::join!(grouping, deleting);
    grouped.unwrap();
    world.group().await;

    assert_eq!(world.persons().await, 1);
}
