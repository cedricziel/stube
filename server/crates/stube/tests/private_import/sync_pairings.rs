use super::{Arc, Fixture, ModuleTxSource, SCOPES, TxScope, Uuid, json, setup};
use stube_sdk::{db::sqlx, scope::TxSource as _};

fn contact(root: &str, pairing: Uuid) -> String {
    let id = root.rsplit(':').next().unwrap();
    format!("/api/files/v1/folders/{id}/sync-pairings/{pairing}/contact")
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
