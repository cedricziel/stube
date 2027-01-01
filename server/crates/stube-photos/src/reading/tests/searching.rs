//! People in the search of the household.

use serde_json::{Value, json};
use stube_sdk::search::DocumentSource as _;

use super::seeing::link;
use super::*;
use crate::test_support::through_album;

/// Documents with their names and revisions, and removals with theirs.
type Indexed = (Vec<(Uuid, String, i64)>, Vec<(Uuid, i64)>);

impl World {
    /// The names that were put into the index since the last call, and who was taken out.
    fn indexed(&self) -> Indexed {
        let documents = std::mem::take(&mut *self.search.documents.lock().unwrap());
        let removals = std::mem::take(&mut *self.search.removals.lock().unwrap());
        let documents = documents.into_iter().map(|document| {
            assert_eq!(document.body, "");
            (document.id.uuid(), document.title, document.revision)
        });
        (documents.collect(), removals)
    }

    /// The names that `principal` gets when `people` are hits.
    async fn hits(&self, principal: &Principal, people: &[Uuid]) -> Vec<String> {
        let scope = TxScope::from_principal(principal).unwrap();
        let ids: Vec<_> = people
            .iter()
            .map(|id| GlobalId::from_parts("photos", "person", *id).unwrap())
            .collect();
        let hits = people_search::summaries(&self.reading.store, &scope, &ids).await;
        let mut names: Vec<_> = hits.unwrap().into_iter().map(|hit| hit.title).collect();
        names.sort_unstable();
        names
    }
}

#[tokio::test]
async fn named_person_is_searchable() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let oma = world.person(None, false).await;
    world.shows(oma, &alice).await;
    let change = async |change: Value| {
        let (status, body) = world.patch(&alice, oma, Some("*"), &change).await;
        assert_eq!(status, 200, "{body}");
        world.indexed()
    };
    let named = |name: &str, revision| (vec![(oma, name.to_owned(), revision)], vec![]);

    assert_eq!(change(json!({"name": "Oma"})).await, named("Oma", 2));
    let gisela = json!({"name": "Oma Gisela"});
    assert_eq!(change(gisela.clone()).await, named("Oma Gisela", 3));
    assert_eq!(change(gisela).await, (vec![], vec![]), "nothing changed");
    assert_eq!(
        change(json!({"hidden": true})).await,
        (vec![], vec![(oma, 4)])
    );
    let shown = json!({"hidden": false});
    assert_eq!(change(shown).await, named("Oma Gisela", 5));
    assert_eq!(
        change(json!({"name": null})).await,
        (vec![], vec![(oma, 6)])
    );
}

#[tokio::test]
async fn corrections_keep_the_index_in_line() {
    let world = World::with_faces_on().await;
    let alice = world.member("owner").await;
    let oma = world.person(Some("Oma"), false).await;
    let unnamed = world.person(None, false).await;
    let photo = world.shows(oma, &alice).await;
    world.shows(oma, &alice).await;
    world.shows(unnamed, &alice).await;
    let face = format!("stube:photos:face:{}", world.face_in(photo).await);

    let split = json!({"faces": [face], "name": "Ben"});
    let (status, ben) = world.split(&alice, oma, &split).await;
    assert_eq!(status, 201, "{ben}");
    let ben: GlobalId = ben["id"].as_str().unwrap().parse().unwrap();
    let ben = ben.uuid();
    assert_eq!(world.indexed(), (vec![(ben, "Ben".to_owned(), 1)], vec![]));

    let sources = json!({"sources": [format!("stube:photos:person:{ben}")]});
    let (status, merged) = world.merge(&alice, unnamed, &sources).await;
    assert_eq!(status, 200, "{merged}");
    let name = vec![(unnamed, "Ben".to_owned(), 2)];
    assert_eq!(world.indexed(), (name, vec![(ben, i64::MAX)]));

    assert_eq!(world.delete_person(&alice, unnamed).await, 204);
    assert_eq!(world.indexed(), (vec![], vec![(unnamed, i64::MAX)]));

    world.set(true, false);
    world.delete_all_faces(&alice).await;
    world.purge().await;
    assert_eq!(world.indexed(), (vec![], vec![(oma, i64::MAX)]));
}

#[tokio::test]
async fn a_hit_shows_only_to_who_sees_a_photo_of_them() {
    let world = World::with_faces_on().await;
    let (alice, bob) = (world.member("owner").await, world.member("member").await);
    let guest = world.member("guest").await;
    let oma = world.person(Some("Oma"), false).await;
    let hidden = world.person(Some("Opa"), true).await;
    let unnamed = world.person(None, false).await;
    let photo = world.shows(oma, &alice).await;
    world.shows(hidden, &alice).await;
    world.shows(unnamed, &alice).await;
    let everybody = [oma, hidden, unnamed, Uuid::now_v7()];

    assert_eq!(world.hits(&alice, &everybody).await, ["Oma"]);
    assert_eq!(world.hits(&bob, &everybody).await, Vec::<String>::new());
    world.allow(&alice, &through_album(photo, &bob)).await;
    assert_eq!(world.hits(&bob, &everybody).await, ["Oma"]);
    world.allow(&alice, &through_album(photo, &guest)).await;
    for who in [&guest, &link(&world)] {
        assert_eq!(world.hits(who, &everybody).await, Vec::<String>::new());
    }

    world.set(true, false);
    assert_eq!(world.hits(&alice, &everybody).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_rebuild_pages_everybody_with_a_name() {
    let world = World::with_faces_on().await;
    world.person(Some("Opa"), true).await;
    world.person(None, false).await;
    for _ in 0..201 {
        world.person(Some("Oma"), false).await;
    }
    let documents = people_search::Documents(world.reading.store.clone());

    let first = documents.page(&world.scope(), None).await.unwrap();
    assert_eq!(first.documents.len(), 200);
    let rest = documents
        .page(&world.scope(), first.next_cursor)
        .await
        .unwrap();
    assert_eq!((rest.documents.len(), rest.next_cursor), (1, None));
}

#[tokio::test]
async fn a_library_too_large_to_check_finds_nobody_and_fails_no_search() {
    let faces = json!({"face_recognition": true});
    let world = World::build(faces, true, 512, 1).await;
    world.kick().await;
    let alice = world.member("owner").await;
    let oma = world.person(Some("Oma"), false).await;
    world.shows(oma, &alice).await;
    assert_eq!(world.hits(&alice, &[oma]).await, ["Oma"]);
    world.shows(oma, &alice).await;
    assert_eq!(world.hits(&alice, &[oma]).await, Vec::<String>::new());
}

#[test]
fn names_from_before_the_search_are_indexed() {
    // A household with one new name and no record counts as holding version 1.
    assert_eq!(people_search::DOCUMENT_VERSION, 2);
}
