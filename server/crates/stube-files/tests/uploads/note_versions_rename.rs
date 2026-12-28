//! Saves that put a new file where a note was.

use super::*;

impl World {
    /// Every page of one, newest first, then each restored in turn to its text.
    async fn texts(&self, id: Uuid) -> Vec<String> {
        let numbers = self.shown(&self.alice, id).await;
        assert!(numbers.windows(2).all(|w| w[0] > w[1]), "{numbers:?}");
        let (mut paged, mut query) = (Vec::new(), "?limit=1".to_owned());
        loop {
            let (_, page) = self.listed(&self.alice, id, &query).await;
            paged.extend(page["items"][0]["version"].as_i64());
            let Some(cursor) = page["next_cursor"].as_str() else {
                break;
            };
            query = format!("?limit=1&cursor={cursor}");
        }
        assert_eq!(paged, numbers);
        let mut texts = Vec::new();
        for version in numbers {
            assert_eq!(self.restore(&self.alice, id, version).await, StatusCode::OK);
            texts.push(String::from_utf8(self.text(id).await).unwrap());
        }
        texts
    }

    async fn copy_over(&self, from: &str, to: &str) -> Uuid {
        let destination = format!("http://files.test/dav/files/home/{to}");
        let (status, _, _) = send(
            self.app(&self.alice),
            Method::from_bytes(b"COPY").unwrap(),
            &format!("/dav/files/home/{from}"),
            TOKEN,
            &[
                ("host", "files.test"),
                ("destination", &destination),
                ("overwrite", "T"),
            ],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        self.named(to).await
    }

    /// Home `plan.md` saved as "one" and then "two".
    async fn twice_saved(&self) -> Uuid {
        let id = create_file(self, "plan.md", b"one").await;
        assert_eq!(
            self.overwrite(&self.alice, id, b"two").await,
            StatusCode::OK
        );
        id
    }
}

/// Many `WebDAV` clients create a file empty and then write it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_save_by_rename_never_repeats_a_number() {
    for (writes, older) in [
        (&["", "three"][..], &["two", "one"][..]),
        (&["", "par", "three"][..], &["par", "two", "one"][..]),
    ] {
        let world = World::home().await;
        let id = world.twice_saved().await;
        for text in writes {
            world
                .dav_put("/dav/files/home/incoming.tmp", text.as_bytes())
                .await;
        }
        let saved = world.move_over("incoming.tmp", "plan.md").await;
        assert_ne!(saved, id);
        assert_eq!(world.text(saved).await, b"three");
        // The note's history is not left behind for the trash to purge.
        assert_eq!(world.versions(id).await.len(), 0);
        assert_eq!(world.texts(saved).await, older);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_identical_save_by_rename_adds_no_version() {
    let world = World::home().await;
    world.twice_saved().await;
    let saved = world.save_by_rename("plan.md", b"two").await;
    assert_eq!(world.texts(saved).await, ["one"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restored_note_keeps_what_it_handed_over_apart() {
    let world = World::home().await;
    let id = create_file(&world, "plan.txt", b"one").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"two").await,
        StatusCode::OK
    );
    let rename = |id: Uuid, name: &str| {
        let body = serde_json::json!({ "name": name });
        (format!("/api/files/v1/nodes/{id}"), Some(body))
    };
    let (path, body) = rename(id, "plan.md");
    world.expect(Method::PATCH, &path, body).await;
    let saved = world.save_by_rename("plan.md", b"three").await;
    // The replaced note comes back from the trash as an ordinary file and is edited.
    let (path, body) = rename(saved, "kept.md");
    world.expect(Method::PATCH, &path, body).await;
    world
        .expect(
            Method::POST,
            &format!("/api/files/v1/trash/{id}/restore"),
            Some(serde_json::json!({})),
        )
        .await;
    let (path, body) = rename(id, "plan.txt");
    world.expect(Method::PATCH, &path, body).await;
    for text in [b"x1", b"x2"] {
        assert_eq!(
            world.overwrite(&world.alice, id, text).await,
            StatusCode::OK
        );
    }
    assert_eq!(world.versions(saved).await.len(), 2);
    assert_eq!(world.texts(saved).await, ["two", "one"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_over_a_note_keeps_its_versions() {
    let world = World::home().await;
    let id = world.twice_saved().await;
    world.editor(id).await;
    world
        .dav_put("/dav/files/home/incoming.tmp", b"three")
        .await;
    let saved = world.copy_over("incoming.tmp", "plan.md").await;
    assert_ne!(saved, id);
    assert_eq!(world.text(saved).await, b"three");
    assert_eq!(world.versions(id).await.len(), 0);
    assert_eq!(world.texts(saved).await, ["two", "one"]);
}
