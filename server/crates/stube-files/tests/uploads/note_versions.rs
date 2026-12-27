//! Every displaced save of a Markdown note is kept (`files-note-versions`).

use super::*;

impl World {
    /// The test root is someone's Home until it is made a shared space.
    pub(super) async fn shared() -> Self {
        let world = Self::new().await;
        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        sqlx::query(
            "UPDATE m_files.spaces SET kind = 'shared', account_id = NULL,
               name = 'Family', name_key = 'family' WHERE root_id = $1",
        )
        .bind(world.root)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        world
    }

    /// The hashes of `id`'s versions, oldest first, that still hold their blob.
    pub(super) async fn versions(&self, id: Uuid) -> Vec<Vec<u8>> {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        sqlx::query_scalar(
            "SELECT v.blob_hash FROM m_files.note_versions v
             JOIN core.blob_refs r ON r.owner_id = v.id AND r.owner_type = 'history'
               AND r.owner_module = 'files' AND r.hash = v.blob_hash
             JOIN core.blobs b ON b.hash = r.hash
             WHERE v.file_id = $1 AND b.unreferenced_since IS NULL
             ORDER BY v.content_version",
        )
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }

    async fn hash(&self, bytes: &[u8]) -> Vec<u8> {
        self.storage
            .upload(&self.alice, bytes, None)
            .await
            .as_bytes()
            .to_vec()
    }

    async fn dav_put(&self, path: &str, bytes: &[u8]) {
        let (status, _, _) = send(
            self.app(&self.alice),
            Method::PUT,
            path,
            TOKEN,
            &[("content-type", "text/markdown")],
            Some(bytes),
        )
        .await;
        assert!(status.is_success(), "{path} {status}");
    }

    async fn expect(&self, method: Method, path: &str, body: Option<serde_json::Value>) {
        let (status, _, response) = send(
            self.app(&self.alice),
            method,
            path,
            TOKEN,
            &[("content-type", "application/json")],
            body.map(|b| b.to_string()).as_deref().map(str::as_bytes),
        )
        .await;
        assert!(status.is_success(), "{path} {status} {response:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_note_save_is_kept() {
    let world = World::home().await;
    let id = create_file(&world, "plan.md", b"save 0").await;
    world.editor(id).await;
    for n in 1..=30 {
        let actor = if n % 2 == 0 { &world.alice } else { &world.bob };
        let body = format!("save {n}");
        assert_eq!(
            world.overwrite(actor, id, body.as_bytes()).await,
            StatusCode::OK
        );
    }
    world
        .dav_put("/dav/files/home/plan.md", b"from a disk")
        .await;
    // The same bytes are not a new save.
    world
        .dav_put("/dav/files/home/plan.md", b"from a disk")
        .await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"from a disk").await,
        StatusCode::OK
    );
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    sqlx::query("UPDATE core.blob_claims SET expires_at = now() - interval '1 hour'")
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("UPDATE core.blobs SET unreferenced_since = now() - interval '8 days' WHERE unreferenced_since IS NOT NULL")
        .execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    world.storage.collect().await;

    let versions = world.versions(id).await;
    assert_eq!(versions.len(), 31);
    for (n, hash) in versions.iter().enumerate() {
        assert_eq!(*hash, world.hash(format!("save {n}").as_bytes()).await);
    }
    assert_eq!(world.retained().await, Vec::new());
}

#[tokio::test]
async fn a_shared_note_version_is_the_households() {
    let world = World::shared().await;
    let id = create_file(&world, "Shared.MARKDOWN", b"by alice").await;
    world.editor(id).await;
    assert_eq!(
        world.overwrite(&world.bob, id, b"by bob").await,
        StatusCode::OK
    );
    assert_eq!(world.versions(id).await, [world.hash(b"by alice").await]);
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    let row: (Option<Uuid>, Option<Uuid>, i64) = sqlx::query_as(
        "SELECT v.owner_account, v.saved_by, v.size FROM m_files.note_versions v
         JOIN core.blob_refs r ON r.owner_id = v.id
         WHERE v.file_id = $1 AND r.account_id IS NULL",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(
        row,
        (None, Some(world.alice.account_id().unwrap().uuid()), 8)
    );
}

#[tokio::test]
async fn note_versions_survive_moves_and_go_with_the_file() {
    let mut world = World::shared().await;
    let shared = world.root;
    world.root = common::home(&world.context(), &world.alice).await.1;
    let id = create_file(&world, "plan.md", b"private").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"second").await,
        StatusCode::OK
    );
    let node = format!("/api/files/v1/nodes/{id}");
    world
        .expect(
            Method::POST,
            &format!("{node}/copy"),
            Some(serde_json::json!({"parent":format!("stube:files:folder:{shared}"),"name":"copy.md"})),
        )
        .await;
    world
        .expect(
            Method::PATCH,
            &node,
            Some(serde_json::json!({"parent":format!("stube:files:folder:{shared}"),"name":"plan.txt"})),
        )
        .await;
    assert_eq!(world.versions(id).await, [world.hash(b"private").await]);
    // A file with versions keeps them, whatever it is called now.
    assert_eq!(
        world.overwrite(&world.alice, id, b"third").await,
        StatusCode::OK
    );
    let all = [world.hash(b"private").await, world.hash(b"second").await];
    assert_eq!(world.versions(id).await, all);

    world.expect(Method::DELETE, &node, None).await;
    assert_eq!(world.versions(id).await, all);
    let h = world.alice.household_id().unwrap();
    let count = "SELECT count(*) FROM m_files.note_versions";
    let mut tx = begin(world.db.db(), h).await;
    let rows: i64 = sqlx::query_scalar(count)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows, 2, "the copy has no versions");
    world
        .expect(Method::DELETE, &format!("/api/files/v1/trash/{id}"), None)
        .await;
    let mut tx = begin(world.db.db(), h).await;
    let rows: i64 = sqlx::query_scalar(count)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows, 0);
    // Only the copy still holds a blob.
    assert_eq!(world.refs(h).await.len(), 1);
}

#[tokio::test]
async fn a_full_quota_refuses_the_note_save() {
    let mut world = World::home().await;
    world.storage = Storage::with_account_quota(world.db.db(), 7);
    let id = create_file(&world, "plan.md", b"budget").await;
    world.editor(id).await;
    assert_eq!(world.overwrite(&world.bob, id, b"BB").await, StatusCode::OK);
    // The owner holds a six-byte version; keeping BB too would pass seven bytes.
    assert_eq!(
        world.overwrite(&world.bob, id, b"C").await,
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(world.versions(id).await.len(), 1);
    assert_eq!(stored_version_and_refs(&world, id).await, (2, 1));
}

/// The one save a note had before the update stays where it was, through later saves,
/// a move out of Home and the owner leaving.
#[tokio::test]
async fn a_note_keeps_the_save_it_had_before_the_update() {
    let mut world = World::shared().await;
    let shared = world.root;
    world.root = common::home(&world.context(), &world.alice).await.1;
    // What the previous binary stored is what it still stores for other files.
    let id = create_file(&world, "plan.txt", b"old").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"current").await,
        StatusCode::OK
    );
    let node = format!("/api/files/v1/nodes/{id}");
    world
        .expect(
            Method::PATCH,
            &node,
            Some(serde_json::json!({"name":"plan.md"})),
        )
        .await;
    let before = world.retained().await;
    assert_eq!(before.len(), 1);
    assert_eq!(
        world.overwrite(&world.alice, id, b"new").await,
        StatusCode::OK
    );
    assert_eq!(world.retained().await, before);
    assert_eq!(world.versions(id).await, [world.hash(b"current").await]);
    world
        .expect(
            Method::PATCH,
            &node,
            Some(serde_json::json!({"parent":format!("stube:files:folder:{shared}")})),
        )
        .await;
    assert_eq!(world.retained().await, before);

    let h = world.alice.household_id().unwrap();
    let mut tx = world.db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
        .bind(h)
        .bind(world.alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    stube_files::purge::expire(
        &world.context(),
        &TxScope::for_job(h, "files.trash-retention"),
    )
    .await
    .unwrap();
    assert_eq!(world.retained().await, before);
    assert_eq!(world.versions(id).await.len(), 1);
}
