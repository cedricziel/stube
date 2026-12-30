//! Every displaced save of a Markdown note is kept (`files-note-versions`).

use super::*;

#[path = "note_versions_access.rs"]
mod access;
#[path = "note_versions_rename.rs"]
mod rename;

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

    /// Ends the upload claims, as their expiry does, so usage is what is kept.
    async fn lapse_claims(&self) {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        sqlx::query("UPDATE core.blob_claims SET expires_at = now() - interval '1 hour'")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        self.storage.expire_claims().await;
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
async fn a_note_version_is_charged_to_whoever_displaced_it() {
    let world = World::shared().await;
    let id = create_file(&world, "Shared.MARKDOWN", b"by alice").await;
    world.editor(id).await;
    assert_eq!(
        world.overwrite(&world.bob, id, b"by bob").await,
        StatusCode::OK
    );
    assert_eq!(world.versions(id).await, [world.hash(b"by alice").await]);
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    let row: (Option<Uuid>, Option<Uuid>, i64, Uuid, bool) = sqlx::query_as(
        "SELECT v.owner_account, v.saved_by, v.size, r.account_id, r.holds
         FROM m_files.note_versions v JOIN core.blob_refs r ON r.owner_id = v.id
         WHERE v.file_id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    let account = |p: &Principal| p.account_id().unwrap().uuid();
    assert_eq!(
        row,
        (
            None,
            Some(account(&world.alice)),
            8,
            account(&world.bob),
            false
        )
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_editor_fills_only_their_own_storage() {
    for mut world in [World::home().await, World::shared().await] {
        let id = create_file(&world, "plan.md", b"a").await;
        world.editor(id).await;
        world.storage = Storage::with_account_quota(world.db.db(), 1000);
        for save in 0..10u8 {
            world.lapse_claims().await;
            let status = world.overwrite(&world.bob, id, &[save; 90]).await;
            assert_eq!(status, StatusCode::OK);
        }
        // Bob pays for every save he displaced, so his own limit stops him.
        world.lapse_claims().await;
        let more = world
            .storage
            .try_upload(&world.bob, &[b'b'; 100], None)
            .await;
        assert!(more.is_err(), "{more:?}");
        assert_eq!(
            world.overwrite(&world.alice, id, &[b'z'; 90]).await,
            StatusCode::OK
        );
    }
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
            Some(serde_json::json!({"name":"plan.txt"})),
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
    // Where nothing was saved yet, it is no note any more.
    world.move_into(id, shared).await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"fourth").await,
        StatusCode::OK
    );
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_quota_refuses_the_note_save() {
    let mut world = World::home().await;
    world.storage = Storage::with_account_quota(world.db.db(), 8);
    let id = create_file(&world, "plan.md", b"budget").await;
    world.editor(id).await;
    // Three bytes of his own and the six he would displace pass eight.
    assert_eq!(
        world.overwrite(&world.bob, id, b"BBB").await,
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(stored_version_and_refs(&world, id).await, (1, 1));
    world.lapse_claims().await;
    assert_eq!(world.overwrite(&world.bob, id, b"BB").await, StatusCode::OK);
    assert_eq!(world.versions(id).await.len(), 1);
    assert_eq!(stored_version_and_refs(&world, id).await, (2, 1));
}

/// The one save a note had before the update stays where it was through later saves,
/// and becomes one of its versions when it leaves Home.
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
    // Both are listed; nobody recorded when or by whom the earlier one was written.
    let (_, page) = world.listed(&world.alice, id, "").await;
    assert_eq!(page["items"][1]["version"], 1);
    assert!(page["items"][1]["saved_at"].is_null() && page["items"][0]["saved_at"].is_string());
    world
        .expect(
            Method::PATCH,
            &node,
            Some(serde_json::json!({"parent":format!("stube:files:folder:{shared}")})),
        )
        .await;
    assert_eq!(world.retained().await.len(), 0);
    assert_eq!(world.shown(&world.alice, id).await, [2, 1]);
    let kept = world.versions(id).await;
    assert_eq!(kept.len(), 2);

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
    assert_eq!(world.versions(id).await, kept);
}

impl World {
    /// The versions `p` is shown of `id`: status and body over REST.
    async fn listed(
        &self,
        p: &Principal,
        id: Uuid,
        query: &str,
    ) -> (StatusCode, serde_json::Value) {
        common::call(
            self.app(p),
            Method::GET,
            &format!("{FILES}/{id}/versions{query}"),
            TOKEN,
            None,
            None,
        )
        .await
    }

    /// The version numbers `p` is shown, newest first.
    async fn shown(&self, p: &Principal, id: Uuid) -> Vec<i64> {
        let (status, body) = self.listed(p, id, "").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let items = body["items"].as_array().unwrap();
        let shown: Vec<i64> = items
            .iter()
            .map(|v| v["version"].as_i64().unwrap())
            .collect();
        // Exactly the listed saves can be read.
        for version in 1..=i64::try_from(self.versions(id).await.len()).unwrap() + 1 {
            let (status, body) = self.told(p, id, version).await;
            let listed = shown.contains(&version);
            assert_eq!(status == StatusCode::OK, listed, "{version} {body}");
            assert!(listed || status == StatusCode::NOT_FOUND, "{status}");
        }
        shown
    }

    async fn restore(&self, p: &Principal, id: Uuid, version: i64) -> StatusCode {
        let (_, item) = common::call(
            self.app(&self.alice),
            Method::GET,
            &format!("/api/files/v1/nodes/{id}"),
            TOKEN,
            None,
            None,
        )
        .await;
        let tag = format!("\"{}\"", item["content_version"]);
        common::call_with(
            self.app(p),
            Method::POST,
            &format!("{FILES}/{id}/versions/{version}/restore"),
            TOKEN,
            Some(&format!("\"{}\"", Uuid::now_v7())),
            &[("if-match", &tag)],
            None,
        )
        .await
        .0
    }

    /// The text of an earlier save, by REST; MCP must say the same.
    async fn told(&self, p: &Principal, id: Uuid, version: i64) -> (StatusCode, serde_json::Value) {
        let (status, _, body) = request(
            self.app(p),
            Method::GET,
            &format!("{FILES}/{id}/versions/{version}/text"),
            TOKEN,
            &[],
        )
        .await;
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let args = serde_json::json!({"id": format!("stube:files:file:{id}"), "version": version});
        match self.tool(p, "version_text", args).await {
            Ok(answer) => assert_eq!((status, &body), (StatusCode::OK, &answer)),
            // REST turns away who has no session before it looks for the file.
            Err(_) if status == StatusCode::UNAUTHORIZED => {}
            Err(problem) => assert_eq!(status, problem.status()),
        }
        (status, body)
    }

    async fn text(&self, id: Uuid) -> Vec<u8> {
        let (status, _, body) = request(
            self.app(&self.alice),
            Method::GET,
            &format!("{FILES}/{id}/content"),
            TOKEN,
            &[],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        body.to_vec()
    }

    async fn grant_on(&self, object: ObjectRef, role: &str, p: &Principal) {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        grant(&mut tx, &self.alice, vec![(object, role, account_of(p))]).await;
        tx.commit().await.unwrap();
    }

    /// Neither surface tells `p` anything about `id`, and a restore changes nothing.
    async fn assert_denied(&self, p: &Principal, id: Uuid, version: i64) {
        let args = serde_json::json!({"id":format!("stube:files:file:{id}")});
        let before = (self.text(id).await, self.versions(id).await);
        let (status, body) = self.listed(p, id, "").await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert!(body.get("items").is_none());
        let (status, body) = self.told(p, id, version).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert!(body.get("text").is_none());
        assert_eq!(self.restore(p, id, version).await, StatusCode::NOT_FOUND);
        let restore = serde_json::json!({
            "id": args["id"], "version": version, "if_match": "\"1\""
        });
        for (action, args) in [("versions", args), ("restore_version", restore)] {
            let error = self.tool(p, action, args).await.unwrap_err();
            assert_eq!(error.status(), StatusCode::NOT_FOUND, "{action}");
        }
        assert_eq!((self.text(id).await, self.versions(id).await), before);
    }
}

#[tokio::test]
async fn an_earlier_text_is_read_without_a_change() {
    let world = World::home().await;
    let id = create_file(&world, "plan.md", "Größe 1".as_bytes()).await;
    for body in [&b"\xff\xfe"[..], b"", b"now"] {
        assert_eq!(
            world.overwrite(&world.alice, id, body).await,
            StatusCode::OK
        );
    }
    let before = world.versions(id).await;
    let (status, first) = world.told(&world.alice, id, 1).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first, serde_json::json!({"version": 1, "text": "Größe 1"}));
    // What is no text says so and stays a version that can come back.
    let (_, broken) = world.told(&world.alice, id, 2).await;
    assert_eq!(broken, serde_json::json!({"version": 2, "text": null}));
    let (_, empty) = world.told(&world.alice, id, 3).await;
    assert_eq!(empty["text"], "");
    // The present text is no earlier save, and neither is a number nobody has.
    for version in [0, 4, 99, -1] {
        let (status, _) = world.told(&world.alice, id, version).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{version}");
    }
    assert_eq!(world.text(id).await, b"now");
    assert_eq!(world.versions(id).await, before);
}

#[tokio::test]
async fn a_version_that_cannot_be_shown_can_come_back() {
    let world = World::home().await;
    let large = vec![b'a'; 1024 * 1024 + 1];
    let id = create_file(&world, "plan.md", &large).await;
    for body in [&large[1..], b"\x89PNG\xff", b"now"] {
        assert_eq!(
            world.overwrite(&world.alice, id, body).await,
            StatusCode::OK
        );
    }
    // One byte more than 1 MiB, exactly 1 MiB, and no text.
    let mut shown = Vec::new();
    for version in 1..=3 {
        let (status, body) = world.told(&world.alice, id, version).await;
        assert_eq!(status, StatusCode::OK);
        shown.push(body["text"].as_str().map(str::len));
    }
    assert_eq!(shown, [None, Some(1024 * 1024), None]);
    for (version, body) in [(1, &large[..]), (3, b"\x89PNG\xff")] {
        assert_eq!(
            world.restore(&world.alice, id, version).await,
            StatusCode::OK
        );
        assert_eq!(world.text(id).await, body);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn note_versions_page_and_restore() {
    let world = World::home().await;
    let id = create_file(&world, "plan.md", b"save 0").await;
    for n in 1..=30 {
        let body = format!("save {n}");
        assert_eq!(
            world.overwrite(&world.alice, id, body.as_bytes()).await,
            StatusCode::OK
        );
    }
    let mut versions = Vec::new();
    let mut query = "?limit=7".to_owned();
    loop {
        let (status, page) = world.listed(&world.alice, id, &query).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["keeps_all"], true);
        assert_eq!(page["content_etag"], "\"31\"");
        assert_eq!(page["previous"]["version"], 30);
        versions.extend(page["items"].as_array().unwrap().clone());
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        query = format!("?limit=7&cursor={cursor}");
    }
    let numbers: Vec<i64> = versions
        .iter()
        .map(|v| v["version"].as_i64().unwrap())
        .collect();
    assert_eq!(numbers, (1..=30).rev().collect::<Vec<_>>());
    let oldest = &versions[29];
    assert_eq!(oldest["size"], 6);
    assert_eq!(
        oldest["saved_by"],
        world.alice.account_id().unwrap().uuid().to_string()
    );
    assert!(oldest["saved_at"].is_string() && oldest["replaced_at"].is_string());
    for version in 1..=30 {
        assert_eq!(
            world.restore(&world.alice, id, version).await,
            StatusCode::OK
        );
        assert_eq!(
            world.text(id).await,
            format!("save {}", version - 1).into_bytes()
        );
    }
    assert_eq!(world.versions(id).await.len(), 60);
    let (status, _) = world.listed(&world.alice, id, "?cursor=nonsense").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn shared_note_versions_deny_viewers_and_outsiders() {
    let world = World::shared().await;
    let id = create_file(&world, "plan.md", b"by alice").await;
    let h = world.alice.household_id().unwrap();
    let viewer = member(world.db.db(), h, "member").await;
    let outsider = member(world.db.db(), h, "member").await;
    let foreign = household(world.db.db(), "B").await;
    let stranger = member(world.db.db(), foreign, "owner").await;
    // Bob may edit this one note and nothing else.
    world.editor(id).await;
    world.grant_on(file(id), "viewer", &viewer).await;
    assert_eq!(
        world.overwrite(&world.bob, id, b"by bob").await,
        StatusCode::OK
    );
    for editor in [&world.alice, &world.bob] {
        assert_eq!(world.shown(editor, id).await, [1]);
    }
    for denied in [&viewer, &outsider, &stranger] {
        world.assert_denied(denied, id, 1).await;
    }
    // Who saved the present contents is said like the earlier ones, on both surfaces.
    let (_, page) = world.listed(&world.alice, id, "").await;
    let by = |p: &Principal| p.account_id().unwrap().uuid().to_string();
    assert_eq!(page["current"]["saved_by"], by(&world.bob));
    assert_eq!(page["items"][0]["saved_by"], by(&world.alice));
    assert_eq!(page["current"]["size"], 6);
    assert!(page["current"]["saved_at"].is_string(), "{page}");
    let args = serde_json::json!({"id": format!("stube:files:file:{id}")});
    let told = world.tool(&world.alice, "versions", args).await.unwrap();
    assert_eq!(told["current"], page["current"]);
    assert_eq!(world.restore(&world.bob, id, 1).await, StatusCode::OK);
    assert_eq!(world.text(id).await, b"by alice");
    assert_eq!(world.shown(&world.alice, id).await, [2, 1]);
}

#[tokio::test]
async fn home_versions_stay_private_in_a_shared_folder() {
    let mut world = World::shared().await;
    let shared = world.root;
    world.root = common::home(&world.context(), &world.alice).await.1;
    let home = world.root;
    let id = create_file(&world, "plan.md", b"diary").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"agenda").await,
        StatusCode::OK
    );
    // Sharing a Home note does not share its history.
    world.editor(id).await;
    world.assert_denied(&world.bob, id, 1).await;

    let node = format!("/api/files/v1/nodes/{id}");
    let to =
        |folder: Uuid| Some(serde_json::json!({"parent":format!("stube:files:folder:{folder}")}));
    world.expect(Method::PATCH, &node, to(shared)).await;
    world.grant_on(folder(shared), "editor", &world.bob).await;
    assert_eq!(world.shown(&world.bob, id).await, Vec::<i64>::new());
    let (_, page) = world.listed(&world.bob, id, "").await;
    assert!(page["previous"].is_null() && page["next_cursor"].is_null());
    // A hidden version is as unknown as one that never existed.
    assert_eq!(
        world.restore(&world.bob, id, 1).await,
        StatusCode::PRECONDITION_FAILED
    );
    assert_eq!(world.shown(&world.alice, id).await, [1]);
    assert_eq!(
        world.overwrite(&world.bob, id, b"minutes").await,
        StatusCode::OK
    );
    assert_eq!(world.shown(&world.bob, id).await, [2]);
    assert_eq!(world.shown(&world.alice, id).await, [2, 1]);

    // The shared folder's version stays with it; the owner's own follow the owner.
    world.expect(Method::PATCH, &node, to(home)).await;
    world.assert_denied(&world.bob, id, 2).await;
    assert_eq!(world.shown(&world.alice, id).await, [1]);
    world.expect(Method::PATCH, &node, to(shared)).await;
    assert_eq!(world.shown(&world.alice, id).await, [2, 1]);
}

impl World {
    /// Writes `text` to a temporary file and moves it over `name` in Home, as some
    /// editors save. Returns the id now at `name`.
    async fn save_by_rename(&self, name: &str, text: &[u8]) -> Uuid {
        self.dav_put("/dav/files/home/incoming.tmp", text).await;
        self.move_over("incoming.tmp", name).await
    }

    async fn move_over(&self, from: &str, to: &str) -> Uuid {
        let destination = format!("http://files.test/dav/files/home/{to}");
        let (status, _, _) = send(
            self.app(&self.alice),
            Method::from_bytes(b"MOVE").unwrap(),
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

    /// The live file called `name`.
    async fn named(&self, name: &str) -> Uuid {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        sqlx::query_scalar("SELECT id FROM m_files.nodes WHERE name = $1 AND trashed_at IS NULL")
            .bind(name)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_overwriting_move_keeps_the_notes_versions() {
    let world = World::home().await;
    // The oldest save is the one the note had before the update.
    let id = create_file(&world, "plan.txt", b"one").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"two").await,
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
    assert_eq!(
        world.overwrite(&world.alice, id, b"three").await,
        StatusCode::OK
    );

    let saved = world.save_by_rename("plan.md", b"four").await;
    assert_ne!(saved, id);
    assert_eq!(world.text(saved).await, b"four");
    let shown = world.shown(&world.alice, saved).await;
    assert_eq!(shown.len(), 3, "{shown:?}");
    // What is left in the trash can be deleted for good without losing a save.
    world
        .expect(Method::DELETE, &format!("/api/files/v1/trash/{id}"), None)
        .await;
    for (version, text) in shown.into_iter().zip(["three", "two", "one"]) {
        assert_eq!(
            world.restore(&world.alice, saved, version).await,
            StatusCode::OK
        );
        assert_eq!(world.text(saved).await, text.as_bytes());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_overwriting_move_never_shows_the_versions_to_more_editors() {
    let world = World::home().await;
    let id = create_file(&world, "plan.md", b"private").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"public").await,
        StatusCode::OK
    );
    world
        .dav_put("/dav/files/home/bobs.tmp", b"bob may edit this")
        .await;
    let incoming = world.named("bobs.tmp").await;
    world.editor(incoming).await;
    let saved = world.move_over("bobs.tmp", "plan.md").await;
    assert_eq!(saved, incoming);
    assert_eq!(world.shown(&world.alice, saved).await, Vec::<i64>::new());
    // The saves stay with the trashed note.
    assert_eq!(world.versions(id).await.len(), 1);
}

/// A file whose first content came through an upload link stays the link's when that save
/// comes back, whichever way its earlier saves are kept.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_earlier_save_comes_back_with_its_writer() {
    let world = World::home().await;
    let link = format!("stube:core:link:{}", Uuid::now_v7());
    let account = format!(
        "stube:core:account:{}",
        world.alice.account_id().unwrap().uuid()
    );
    for name in ["photo.xmp", "note.md"] {
        let id = create_file(&world, name, b"first").await;
        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        let created: Option<String> = sqlx::query_scalar(
            "WITH before AS (SELECT written_by FROM m_files.nodes WHERE id = $1) \
             UPDATE m_files.nodes SET written_by = $2 WHERE id = $1 \
             RETURNING (SELECT written_by FROM before)",
        )
        .bind(id)
        .bind(&link)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(created.as_ref(), Some(&account), "{name}: created");

        assert_eq!(
            world.overwrite(&world.alice, id, b"second").await,
            StatusCode::OK
        );
        assert_eq!(world.writer(id).await.as_ref(), Some(&account), "{name}");
        let first = world.shown(&world.alice, id).await[0];
        assert_eq!(world.restore(&world.alice, id, first).await, StatusCode::OK);
        assert_eq!(world.writer(id).await.as_ref(), Some(&link), "{name}");
        let second = world.shown(&world.alice, id).await[0];
        assert_eq!(
            world.restore(&world.alice, id, second).await,
            StatusCode::OK
        );
        assert_eq!(world.writer(id).await.as_ref(), Some(&account), "{name}");
    }
}

impl World {
    async fn writer(&self, id: Uuid) -> Option<String> {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        sqlx::query_scalar("SELECT written_by FROM m_files.nodes WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}
