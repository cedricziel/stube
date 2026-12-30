//! Who is shown which versions, across moves and lost access.

use super::*;
use stube_sdk::GlobalId;
use stube_sdk::authz::{SubjectRef, TupleKey};
use stube_sdk::principal::{Jti, Role};

impl World {
    /// Another shared space beside the test root.
    async fn second_shared(&self) -> Uuid {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        let (_, root) = space(&mut tx).await;
        sqlx::query(
            "UPDATE m_files.spaces SET kind = 'shared', account_id = NULL,
               name = 'Kids', name_key = 'kids' WHERE root_id = $1",
        )
        .bind(root)
        .execute(tx.conn())
        .await
        .unwrap();
        grant(
            &mut tx,
            &self.alice,
            vec![(folder(root), "owner", account_of(&self.alice))],
        )
        .await;
        tx.commit().await.unwrap();
        root
    }

    pub(super) async fn move_into(&self, id: Uuid, parent: Uuid) {
        self.expect(
            Method::PATCH,
            &format!("/api/files/v1/nodes/{id}"),
            Some(serde_json::json!({"parent":format!("stube:files:folder:{parent}")})),
        )
        .await;
    }

    async fn membership(&self, p: &Principal, role: Option<&str>) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        let sql = match role {
            Some(_) => "UPDATE core.memberships SET role = $2 WHERE account_id = $1",
            None => "DELETE FROM core.memberships WHERE account_id = $1 AND $2::text IS NULL",
        };
        sqlx::query(sql)
            .bind(p.account_id().unwrap().uuid())
            .bind(role)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Neither surface lists or restores anything for `p`, whatever it answers.
    async fn assert_shut_out(&self, p: &Principal, id: Uuid) {
        let before = (self.text(id).await, self.versions(id).await);
        let (status, body) = self.listed(p, id, "").await;
        assert!(status.is_client_error(), "{status} {body}");
        assert!(body.get("items").is_none(), "{body}");
        assert!(self.told(p, id, 1).await.0.is_client_error());
        assert!(self.restore(p, id, 1).await.is_client_error());
        let args = serde_json::json!({"id":format!("stube:files:file:{id}")});
        let restore = serde_json::json!({
            "id": args["id"], "version": 1, "if_match": "\"2\""
        });
        for (name, args) in [("versions", args), ("restore_version", restore)] {
            assert!(self.tool(p, name, args).await.is_err(), "{name}");
        }
        assert_eq!((self.text(id).await, self.versions(id).await), before);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_version_stays_with_the_shared_folder_it_was_saved_in() {
    let world = World::shared().await;
    let h = world.alice.household_id().unwrap();
    let first = world.root;
    let second = world.second_shared().await;
    let carol = member(world.db.db(), h, "guest").await;
    world.grant_on(folder(second), "editor", &carol).await;
    let id = create_file(&world, "plan.md", b"for parents only").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"harmless").await,
        StatusCode::OK
    );

    // Somebody who may newly edit the note sees its earlier versions here.
    world.grant_on(file(id), "editor", &world.bob).await;
    assert_eq!(world.shown(&world.bob, id).await, [1]);
    // A folder inside the same shared folder changes nothing.
    world
        .expect(
            Method::POST,
            "/api/files/v1/folders",
            Some(serde_json::json!({"parent":format!("stube:files:folder:{first}"),"name":"sub"})),
        )
        .await;
    world.move_into(id, world.named("sub").await).await;
    assert_eq!(world.shown(&world.alice, id).await, [1]);

    world.move_into(id, second).await;
    for p in [&world.alice, &carol] {
        let (status, page) = world.listed(p, id, "").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(page["items"], serde_json::json!([]), "{page}");
        assert!(page["previous"].is_null() && page["next_cursor"].is_null());
        assert_eq!(
            world.restore(p, id, 1).await,
            StatusCode::PRECONDITION_FAILED
        );
    }
    assert_eq!(
        world.overwrite(&carol, id, b"for kids").await,
        StatusCode::OK
    );
    assert_eq!(world.shown(&carol, id).await, [2]);

    // Back where the older one was saved, it is shown again and the newer one is not.
    world.move_into(id, first).await;
    assert_eq!(world.shown(&world.alice, id).await, [1]);
    assert_eq!(world.versions(id).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hidden_versions_leave_no_trace_on_a_renamed_note() {
    let mut world = World::shared().await;
    let shared = world.root;
    let plain = create_file(&world, "plain.txt", b"x").await;
    let fresh = create_file(&world, "fresh.md", b"x").await;
    world.root = common::home(&world.context(), &world.alice).await.1;
    let renamed = create_file(&world, "plan.md", b"diary").await;
    let note = create_file(&world, "diary.md", b"diary").await;
    for id in [renamed, note] {
        assert_eq!(
            world.overwrite(&world.alice, id, b"agenda").await,
            StatusCode::OK
        );
        world.move_into(id, shared).await;
    }
    world
        .expect(
            Method::PATCH,
            &format!("/api/files/v1/nodes/{renamed}"),
            Some(serde_json::json!({"name":"plan.txt"})),
        )
        .await;
    world.grant_on(folder(shared), "editor", &world.bob).await;

    let (a, _) = world.listed(&world.bob, plain, "").await;
    let (b, body) = world.listed(&world.bob, renamed, "").await;
    assert_eq!((a, b), (StatusCode::NOT_FOUND, a), "{body}");
    // The present text is no hidden version: Bob reads it, and his next save lists it.
    let page = |mut body: serde_json::Value| {
        body["content_etag"] = serde_json::Value::Null;
        body["current"] = serde_json::Value::Null;
        body
    };
    let (_, a) = world.listed(&world.bob, fresh, "").await;
    let (_, b) = world.listed(&world.bob, note, "").await;
    let present = b["current"].clone();
    assert_eq!(page(a), page(b));
    assert_eq!(
        world.overwrite(&world.bob, note, b"minutes").await,
        StatusCode::OK
    );
    let (_, after) = world.listed(&world.bob, note, "").await;
    for told in ["size", "saved_at", "saved_by"] {
        assert_eq!(after["items"][0][told], present[told], "{after}");
    }
    assert_eq!(after["items"].as_array().unwrap().len(), 1);
    // It is saved like any other file of a shared folder, too: nothing is kept.
    assert_eq!(
        world.overwrite(&world.bob, renamed, b"minutes").await,
        StatusCode::OK
    );
    assert_eq!(world.versions(renamed).await.len(), 1);
    // The owner still has what was saved at home.
    assert_eq!(world.shown(&world.alice, renamed).await, [1]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn versions_are_shut_to_links_leavers_and_lost_access() {
    let world = World::shared().await;
    let h = world.alice.household_id().unwrap();
    let id = create_file(&world, "plan.md", b"by alice").await;
    let [leaver, revoked, demoted] = [
        member(world.db.db(), h, "member").await,
        member(world.db.db(), h, "member").await,
        member(world.db.db(), h, "member").await,
    ];
    for p in [&leaver, &revoked] {
        world.grant_on(file(id), "editor", p).await;
    }
    // Everyone in the household but guests may edit the folder.
    let mut tx = begin(world.db.db(), h).await;
    let everyone = SubjectRef::new("core/household", h.uuid()).with_relation("edit");
    grant(
        &mut tx,
        &world.alice,
        vec![(folder(world.root), "editor", everyone)],
    )
    .await;
    tx.commit().await.unwrap();
    assert_eq!(
        world.overwrite(&world.alice, id, b"second").await,
        StatusCode::OK
    );
    for p in [&leaver, &revoked, &demoted] {
        assert_eq!(world.shown(p, id).await, [1]);
    }

    let link = GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap();
    let visitor = Principal::mint_link(
        link,
        h,
        Jti::new("link"),
        ["files:read", "files:write"].into_iter().collect(),
    );
    world.assert_shut_out(&visitor, id).await;

    // Leaving takes the household away; direct grants alone reach nothing.
    world.membership(&leaver, None).await;
    world.assert_shut_out(&leaver, id).await;

    let mut tx = begin(world.db.db(), h).await;
    let gone = TupleKey::new(file(id), "editor", account_of(&revoked));
    let folder_share = TupleKey::new(
        folder(world.root),
        "editor",
        SubjectRef::new("core/household", h.uuid()).with_relation("edit"),
    );
    common::engine()
        .write(&mut tx, &world.alice, &[], &[gone])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Still a member of the household, which may edit the folder.
    assert_eq!(world.shown(&revoked, id).await, [1]);

    world.membership(&demoted, Some("guest")).await;
    let demoted = demoted.clone().with_membership_role(Role::Guest);
    world.assert_shut_out(&demoted, id).await;

    let mut tx = begin(world.db.db(), h).await;
    common::engine()
        .write(&mut tx, &world.alice, &[], &[folder_share])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    world.assert_shut_out(&revoked, id).await;
    assert_eq!(world.shown(&world.alice, id).await, [1]);
}
