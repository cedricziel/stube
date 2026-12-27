use super::{Arc, Fixture, ModuleTxSource, SCOPES, TxScope, Uuid, json, setup};
use stube_sdk::{db::sqlx, scope::TxSource as _};

fn contact(root: &str, pairing: Uuid) -> String {
    format!("{}/{pairing}/contact", collection(root))
}

async fn observation(f: &Fixture) -> (String, String, String) {
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "contact.test"))
        .await
        .unwrap();
    let mut rows =
        sqlx::query_as("SELECT label,state,received_at::text FROM m_files.sync_pairings")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows.len(), 1);
    rows.pop().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairing_preset_only() {
    let (f, user, _, root) = setup().await;
    let path = contact(&root, Uuid::now_v7());
    let send = |body, key: &str| f.rest_with_idempotency(&user, "POST", &path, Some(body), key);
    for kind in ["check", "stopped"] {
        let reply = send(json!({"kind":kind}), kind);
        assert_eq!(reply.status, 404);
        assert_eq!(reply.body["type"], "urn:stube:problem:not-found");
    }
    let register = |label: &str| send(json!({"kind":"register","label":label}), label);
    assert_eq!(register("work").status, 204);
    let (label, state, _) = observation(&f).await;
    assert_eq!(label, "work");
    assert_eq!(state, "reported");
    assert_eq!(register("home").status, 204);
    assert_eq!(observation(&f).await.0, "work");
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn contact_replay_preserves_time() {
    let (f, user, _, root) = setup().await;
    let folder = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":"Travel"})),
        "create",
    );
    let gid = folder.body["id"].as_str().unwrap();
    let path = contact(gid, Uuid::now_v7());
    let send = |body, key: &str| f.rest_with_idempotency(&user, "POST", &path, Some(body), key);
    let register = || json!({"kind":"register","label":"travel"});
    assert_eq!(send(register(), "first").status, 204);

    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "contact.test"))
        .await
        .unwrap();
    sqlx::query("UPDATE m_files.sync_pairings SET state='stop_requested'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for state in ["stop_requested", "stopped"] {
        if state == "stopped" {
            assert_eq!(send(json!({"kind":"stopped"}), "ack").status, 204);
        }
        for body in [register(), json!({"kind":"check"})] {
            let before = observation(&f).await;
            assert_eq!(send(body, &Uuid::now_v7().to_string()).status, 204);
            let after = observation(&f).await;
            assert_eq!(after.1, state);
            assert_ne!(before.2, after.2);

            assert_eq!(send(register(), "first").status, 204);
            assert_eq!(observation(&f).await, after);
        }
    }
    let id = gid.rsplit(':').next().unwrap();
    assert_eq!(
        f.rest(&user, "DELETE", &format!("/api/files/v1/nodes/{id}"), None)
            .status,
        204
    );
    assert_eq!(send(register(), "first").status, 404);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn contact_rejects_local_details_and_agents() {
    let (f, user, _, root) = setup().await;
    let path = contact(&root, Uuid::now_v7());
    let send = |token: &str, body, key: &str| {
        f.rest_with_idempotency(token, "POST", &path, Some(body), key)
    };
    for body in [
        json!({"kind":"register","label":"other","path":"/private"}),
        json!({"kind":"register","label":"private.local"}),
        json!({"kind":"register"}),
        json!({"kind":"check","label":"home"}),
        json!({"kind":"stopped","label":null}),
        json!({"kind":"resume"}),
    ] {
        let reply = send(&user, body, &Uuid::now_v7().to_string());
        assert_eq!(reply.status, 400, "{}", reply.text);
        assert_eq!(reply.body["type"], "urn:stube:problem:validation");
    }
    let register = json!({"kind":"register","label":"shared"});
    let invalid = f.rest_with_idempotency(
        &user,
        "POST",
        &contact(&root, Uuid::nil()),
        Some(register.clone()),
        "invalid-id",
    );
    assert_eq!(invalid.status, 400);
    assert_eq!(invalid.body["type"], "urn:stube:problem:validation");
    let read_only = f.token("user", "files:read", "/api", f.home);
    assert_eq!(send(&read_only, register.clone(), "denied").status, 403);
    assert_eq!(send(&user, register.clone(), "first").status, 204);
    let before = observation(&f).await;
    f.join_other().await;
    for denied in [
        f.token("agent", SCOPES, "/api", f.home),
        f.other_member_token(SCOPES, "/api").await,
        f.token("user", SCOPES, "/api", f.other),
    ] {
        for (body, key) in [
            (register.clone(), "first"),
            (json!({"kind":"stopped"}), "ack"),
        ] {
            let reply = send(&denied, body, key);
            assert_eq!(reply.status, 404, "{}", reply.text);
            assert_eq!(reply.body["type"], "urn:stube:problem:not-found");
        }
    }
    assert_eq!(observation(&f).await, before);
    Arc::into_inner(f).unwrap().stop().await;
}

fn collection(folder: &str) -> String {
    let id = folder.rsplit(':').next().unwrap();
    format!("/api/files/v1/folders/{id}/sync-pairings")
}

fn register(f: &Fixture, user: &str, folder: &str, label: &str) -> Uuid {
    let pairing = Uuid::now_v7();
    let reply = f.rest_with_idempotency(
        user,
        "POST",
        &contact(folder, pairing),
        Some(json!({"kind":"register","label":label})),
        &pairing.to_string(),
    );
    assert_eq!(reply.status, 204, "{}", reply.text);
    pairing
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn single_pairing_is_scoped() {
    let (f, user, agent, root) = setup().await;
    let folder = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":"Travel"})),
        "create",
    );
    let gid = folder.body["id"].as_str().unwrap();
    let pairing = register(&f, &user, gid, "travel");
    register(&f, &user, gid, "home");
    let read = |folder: &str| {
        f.rest(
            &user,
            "GET",
            &format!("{}/{pairing}", collection(folder)),
            None,
        )
    };
    let global = format!("stube:files:pairing:{pairing}");
    let inspect = |folder: &str, target: &str| {
        f.mcp_call(
            &agent,
            "files_sync_pairings",
            &json!({"id":folder,"pairing":target}),
        )
    };
    let reply = read(gid);
    assert_eq!(reply.status, 200, "{}", reply.text);
    assert_eq!(reply.headers["cache-control"], "no-store");
    let mut row = reply.body;
    assert_eq!(row["pairing_id"], pairing.to_string());
    assert_eq!(row["label"], "travel");
    row["pairing_id"] = json!(global);
    assert_eq!(inspect(gid, &global).structured(), &json!({"items":[row]}));
    assert_eq!(read(&root).status, 404);
    for (folder, target) in [
        (root.as_str(), global.as_str()),
        (gid, gid),
        (global.as_str(), global.as_str()),
        (gid, &pairing.to_string()),
    ] {
        assert_eq!(inspect(folder, target).tool_problem()["status"], 404);
    }
    assert_eq!(
        f.rest_with_idempotency(
            &user,
            "POST",
            &contact(gid, pairing),
            Some(json!({"kind":"stopped"})),
            "detach"
        )
        .status,
        204
    );
    assert_eq!(read(gid).body["state"], "stopped");
    assert_eq!(
        inspect(gid, &global).structured()["items"][0]["state"],
        "stopped"
    );
    let id = gid.rsplit(':').next().unwrap();
    assert_eq!(
        f.rest(&user, "DELETE", &format!("/api/files/v1/nodes/{id}"), None)
            .status,
        204
    );
    assert_eq!(read(gid).status, 404);
    assert_eq!(inspect(gid, &global).tool_problem()["status"], 404);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairings_two_macs_one_home() {
    let (f, user, agent, root) = setup().await;
    let path = collection(&root);
    let read = || f.rest(&user, "GET", &path, None);
    let inspect = || f.mcp_call(&agent, "files_sync_pairings", &json!({"id":root}));
    assert_eq!(read().body, json!({"items":[]}));
    assert_eq!(inspect().structured(), &read().body);
    let home = register(&f, &user, &root, "home");
    let work = register(&f, &user, &root, "work");
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "pairings.test"))
        .await
        .unwrap();
    sqlx::query("UPDATE m_files.sync_pairings SET received_at=now()-interval '2 minutes' WHERE pairing_id=$1")
        .bind(home).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let reply = read();
    assert_eq!(reply.headers["cache-control"], "no-store");
    let mut expected = reply.body;
    assert_eq!(expected["items"].as_array().unwrap().len(), 2);
    for (index, id, label, stale) in [(0, home, "home", true), (1, work, "work", false)] {
        let row = &mut expected["items"][index];
        let time = row["received_at"].as_str().unwrap();
        time::OffsetDateTime::parse(time, &time::format_description::well_known::Rfc3339).unwrap();
        assert_eq!(
            *row,
            json!({"pairing_id":id,"label":label,"received_at":time,"state":"reported","stale":stale})
        );
        assert_eq!(
            f.rest(&user, "GET", &format!("{path}/{id}"), None).body,
            *row
        );
        row["pairing_id"] = json!(format!("stube:files:pairing:{id}"));
    }
    assert_eq!(inspect().structured(), &expected);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairings_hidden_from_shared_editor_and_other_home() {
    let (f, user, _, root) = setup().await;
    let folder = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":"Travel"})),
        "create",
    );
    let gid = folder.body["id"].as_str().unwrap();
    let pairing = register(&f, &user, gid, "travel");
    let other = f.new_member().await;
    f.approve_account(other).await;
    let share = f.rest_with_idempotency(&user,"POST","/api/v1/shares",
        Some(json!({"object":gid,"subject":format!("stube:core:account:{}",other.uuid()),"role":"editor"})),"share");
    assert_eq!(share.status, 201, "{}", share.text);
    f.join_other().await;
    f.approve_client_in(f.account, super::parity::CLIENT, f.other)
        .await;
    let path = collection(gid);
    let editor = f.token_for(other, "user", SCOPES, "/api");
    let id = gid.rsplit(':').next().unwrap();
    let children = format!("/api/files/v1/folders/{id}/children");
    assert_eq!(f.rest(&editor, "GET", &children, None).status, 200);
    for (token, agent) in [
        (editor, f.token_for(other, "agent", SCOPES, "/mcp")),
        (
            f.token("user", SCOPES, "/api", f.other),
            f.token("agent", SCOPES, "/mcp", f.other),
        ),
    ] {
        for target in [path.clone(), format!("{path}/{pairing}")] {
            let reply = f.rest(&token, "GET", &target, None);
            assert_eq!(reply.status, 404, "{}", reply.text);
            assert_eq!(reply.body["type"], "urn:stube:problem:not-found");
        }
        for args in [
            json!({"id":gid}),
            json!({"id":gid,"pairing":format!("stube:files:pairing:{pairing}")}),
        ] {
            assert_eq!(
                f.mcp_call(&agent, "files_sync_pairings", &args)
                    .tool_problem()["status"],
                404
            );
        }
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pairings_reject_former_member() {
    let (f, _, _, _) = setup().await;
    let member = f.new_member().await;
    f.approve_account(member).await;
    let user = f.token_for(member, "user", SCOPES, "/api");
    let agent = f.token_for(member, "agent", SCOPES, "/mcp");
    let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
    let home = spaces.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|space| space["kind"] == "home")
        .unwrap();
    let root = home["root"].as_str().unwrap();
    let pairing = register(&f, &user, root, "work");
    let list = collection(root);
    let one = format!("{list}/{pairing}");
    let global = format!("stube:files:pairing:{pairing}");
    for path in [&list, &one] {
        assert_eq!(f.rest(&user, "GET", path, None).status, 200);
    }
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(member)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for path in [&list, &one] {
        let reply = f.rest(&user, "GET", path, None);
        assert_eq!(reply.status, 401, "{}", reply.text);
    }
    for args in [json!({"id":root}), json!({"id":root,"pairing":global})] {
        assert_eq!(f.mcp_call(&agent, "files_sync_pairings", &args).status, 401);
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[path = "sync_pairings/stop.rs"]
mod stop;
