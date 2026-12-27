use super::super::parity::Reply;
use super::{
    Arc, Fixture, ModuleTxSource, SCOPES, TxScope, Uuid, collection, contact, json, register,
    setup, sqlx,
};
use serde_json::Value;
use stube_sdk::scope::TxSource as _;

const TOOL: &str = "files_stop_sync_pairing";

fn args(folder: &str, pairing: Uuid) -> Value {
    json!({"id":folder,"pairing":format!("stube:files:pairing:{pairing}"),"idempotency_key":format!("stop-{pairing}")})
}

fn ask(f: &Fixture, agent: &str, args: &Value) -> Reply {
    let reply = f.mcp_call_as(agent, TOOL, args, &json!({"elicitation":{"form":{}}}));
    assert_eq!(
        reply.body["result"]["resultType"], "input_required",
        "{}",
        reply.text
    );
    let message = reply.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap();
    for field in ["id", "pairing"] {
        assert!(message.contains(args[field].as_str().unwrap()), "{message}");
    }
    assert!(message.contains("keeps"), "{message}");
    reply
}

fn answer(f: &Fixture, agent: &str, args: &Value, asked: &Reply, accept: bool) -> Reply {
    let response = if accept {
        json!({"action":"accept","content":{"confirm":true}})
    } else {
        json!({"action":"decline"})
    };
    f.mcp_call_params(
        agent,
        TOOL,
        json!({"arguments":args,"requestState":asked.body["result"]["requestState"],
        "inputResponses":{"confirm":response}}),
        &json!({"elicitation":{"form":{}}}),
    )
}

fn row(f: &Fixture, user: &str, folder: &str, id: Uuid) -> Value {
    f.rest(user, "GET", &format!("{}/{id}", collection(folder)), None)
        .body
}

fn stop(f: &Fixture, user: &str, folder: &str, id: Uuid, key: &str) -> Reply {
    f.rest_with_idempotency(
        user,
        "POST",
        &format!("{}/{id}/stop", collection(folder)),
        None,
        key,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_confirmation_declined_or_unavailable() {
    let (f, user, agent, root) = setup().await;
    let id = register(&f, &user, &root, "work");
    let args = args(&root, id);
    let refused = f.mcp_call(&agent, TOOL, &args);
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required",
        "{}",
        refused.text
    );
    let declined = answer(&f, &agent, &args, &ask(&f, &agent, &args), false);
    assert_eq!(
        declined.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-declined"
    );
    assert_eq!(row(&f, &user, &root, id)["state"], "reported");
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn changed_pairing_invalidates_confirmation() {
    let (f, user, agent, root) = setup().await;
    let first = register(&f, &user, &root, "home");
    let second = register(&f, &user, &root, "home");
    let mut args = args(&root, first);
    let asked = ask(&f, &agent, &args);
    args["pairing"] = json!(format!("stube:files:pairing:{second}"));
    let again = answer(&f, &agent, &args, &asked, true);
    assert_eq!(
        again.body["result"]["resultType"], "input_required",
        "{}",
        again.text
    );
    assert!(
        again.body["result"]["inputRequests"]["confirm"]["params"]["message"]
            .as_str()
            .unwrap()
            .contains(&second.to_string())
    );
    for id in [first, second] {
        assert_eq!(row(&f, &user, &root, id)["state"], "reported");
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_rest_stop_denied() {
    let (f, user, _, root) = setup().await;
    let id = register(&f, &user, &root, "work");
    let agent = f.token("agent", SCOPES, "/api", f.home);
    f.join_other().await;
    for token in [
        &agent,
        &f.other_member_token(SCOPES, "/api").await,
        &f.token("user", SCOPES, "/api", f.other),
    ] {
        let reply = stop(&f, token, &root, id, "denied");
        assert_eq!(reply.status, 404);
        assert_eq!(reply.problem(), "urn:stube:problem:not-found");
    }
    assert_eq!(row(&f, &user, &root, id)["state"], "reported");
    let path = format!("{}/{id}/stop", collection(&root));
    assert_eq!(f.rest(&user, "POST", &path, None).status, 400);
    let body = f.rest_with_idempotency(&user, "POST", &path, Some(json!({"pairing":id})), "body");
    assert_eq!(body.problem(), "urn:stube:problem:validation");
    assert_eq!(row(&f, &user, &root, id)["state"], "reported");
    assert_eq!(stop(&f, &user, &root, id, "owner").status, 200);
    assert_eq!(stop(&f, &agent, &root, id, "owner").status, 404);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_rest_mcp_same_target() {
    let (f, user, agent, root) = setup().await;
    let id = register(&f, &user, &root, "work");
    let other = register(&f, &user, &root, "home");
    let untouched = row(&f, &user, &root, other);
    let mut expected = row(&f, &user, &root, id);
    expected["state"] = json!("stop_requested");
    let missing = args(&root, Uuid::now_v7());
    let refused = answer(&f, &agent, &missing, &ask(&f, &agent, &missing), true);
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:not-found"
    );
    let args = args(&root, id);
    let accepted = answer(&f, &agent, &args, &ask(&f, &agent, &args), true);
    assert_eq!(
        accepted.structured(),
        &json!({"state":"stop_requested"}),
        "{}",
        accepted.text
    );
    assert_eq!(row(&f, &user, &root, id), expected);
    let list = f.rest(&user, "GET", &collection(&root), None);
    assert_eq!(list.body["items"][0], expected);
    let reports = f.mcp_call(&agent, "files_sync_pairings", &json!({"id":root}));
    assert_eq!(
        reports.structured()["items"][0]["pairing_id"],
        args["pairing"]
    );
    assert_eq!(reports.structured()["items"][0]["state"], "stop_requested");
    let rest = stop(&f, &user, &root, id, "rest");
    assert_eq!(rest.status, 200);
    assert_eq!(&rest.body, accepted.structured());
    assert_eq!(row(&f, &user, &root, id), expected);
    assert_eq!(
        f.rest_with_idempotency(
            &user,
            "POST",
            &contact(&root, id),
            Some(json!({"kind":"stopped"})),
            "ack"
        )
        .status,
        204
    );
    let retry = stop(&f, &user, &root, id, "rest");
    assert_eq!(retry.headers["idempotency-replayed"], "true");
    assert_eq!(retry.body, rest.body);
    assert_eq!(
        f.mcp_call(&agent, TOOL, &args).structured(),
        accepted.structured()
    );
    assert_eq!(stop(&f, &user, &root, id, "fresh").body["state"], "stopped");
    assert_eq!(row(&f, &user, &root, id)["state"], "stopped");
    assert_eq!(row(&f, &user, &root, other), untouched);
    assert_eq!(
        stop(&f, &user, &root, Uuid::now_v7(), "missing").status,
        404
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unapproved_stop_denied() {
    let (f, user, agent, root) = setup().await;
    let id = register(&f, &user, &root, "work");
    let previous = args(&root, register(&f, &user, &root, "home"));
    let approved = answer(&f, &agent, &previous, &ask(&f, &agent, &previous), true);
    assert_eq!(approved.structured()["state"], "stop_requested");
    let args = args(&root, id);
    let asked = ask(&f, &agent, &args);
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "stop.test"))
        .await
        .unwrap();
    sqlx::query("UPDATE core.mcp_approvals SET scopes=ARRAY['files:read'] WHERE account_id=$1")
        .bind(f.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let denied = answer(&f, &agent, &args, &asked, true);
    let replay = f.mcp_call(&agent, TOOL, &previous);
    assert_eq!(
        row(&f, &user, &root, id)["state"],
        "reported",
        "confirmation {} replay {}",
        denied.text,
        replay.text
    );
    for reply in [denied, replay] {
        assert!(reply.structured().is_null(), "{}", reply.text);
        assert!(
            reply.body["error"]["code"] == -32602 || reply.tool_problem()["status"] == 403,
            "{}",
            reply.text
        );
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_replay_rechecks_membership_and_edit() {
    let (f, _, _, _) = setup().await;
    let member = f.new_member().await;
    f.approve_account(member).await;
    let user = f.token_for(member, "user", SCOPES, "/api");
    let agent = f.token_for(member, "agent", SCOPES, "/mcp");
    let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
    let root = spaces.body["items"][0]["root"].as_str().unwrap();
    let id = register(&f, &user, root, "home");
    let args = args(root, id);
    let retry = || stop(&f, &user, root, id, "rest");
    assert_eq!(retry().status, 200);
    assert_eq!(
        answer(&f, &agent, &args, &ask(&f, &agent, &args), true).structured()["state"],
        "stop_requested"
    );
    let mut tx = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "stop.test"))
        .await
        .unwrap();
    let lost = sqlx::query(
        "UPDATE core.authz_tuples SET relation='viewer'
         WHERE object_type='files/folder' AND object_id=$1 AND relation='owner'",
    )
    .bind(Uuid::parse_str(root.rsplit(':').next().unwrap()).unwrap())
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(lost.rows_affected(), 1);
    tx.commit().await.unwrap();
    assert_eq!(retry().status, 404);
    assert_eq!(
        f.mcp_call(&agent, TOOL, &args).tool_problem()["status"],
        404
    );
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id=$1 AND account_id=$2")
        .bind(f.home)
        .bind(member)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(retry().status, 401);
    assert_eq!(f.mcp_call(&agent, TOOL, &args).status, 401);
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn late_register_cannot_undo_stop() {
    let (f, user, _, root) = setup().await;
    let id = register(&f, &user, &root, "home");
    let path = contact(&root, id);
    let late = |key| {
        f.rest_with_idempotency(
            &user,
            "POST",
            &path,
            Some(json!({"kind":"register","label":"work"})),
            key,
        )
    };
    std::thread::scope(|scope| {
        let contact = scope.spawn(|| late("race"));
        assert_eq!(stop(&f, &user, &root, id, "stop").status, 200);
        assert_eq!(contact.join().unwrap().status, 204);
    });
    for state in ["stop_requested", "stopped"] {
        if state == "stopped" {
            assert_eq!(
                f.rest_with_idempotency(
                    &user,
                    "POST",
                    &path,
                    Some(json!({"kind":"stopped"})),
                    "ack"
                )
                .status,
                204
            );
        }
        assert_eq!(late(state).status, 204);
        let current = row(&f, &user, &root, id);
        assert_eq!(current["state"], state);
        assert_eq!(current["label"], "home");
    }
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_reaches_only_the_owners_exact_folder_pairing() {
    let (f, _, _, _) = setup().await;
    let owner = f.new_member().await;
    let editor = f.new_member().await;
    for account in [owner, editor] {
        f.approve_account(account).await;
    }
    let tokens = |account| {
        (
            f.token_for(account, "user", SCOPES, "/api"),
            f.token_for(account, "agent", SCOPES, "/mcp"),
        )
    };
    let (user, agent) = tokens(owner);
    let spaces = f.rest(&user, "GET", "/api/files/v1/spaces", None);
    let root = spaces.body["items"][0]["root"].as_str().unwrap();
    let folder = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/files/v1/folders",
        Some(json!({"parent":root,"name":"Travel"})),
        "create",
    );
    let gid = folder.body["id"].as_str().unwrap();
    let share = f.rest_with_idempotency(
        &user,
        "POST",
        "/api/v1/shares",
        Some(json!({"object":gid,"subject":format!("stube:core:account:{}",editor.uuid()),"role":"editor"})),
        "share",
    );
    assert_eq!(share.status, 201, "{}", share.text);
    let id = register(&f, &user, gid, "travel");
    let before = row(&f, &user, gid, id);

    let mut tx = f.db().instance_tx().await.unwrap();
    let promoted = sqlx::query(
        "UPDATE core.memberships SET role='admin' WHERE household_id=$1 AND account_id=$2",
    )
    .bind(f.home)
    .bind(f.account)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(promoted.rows_affected(), 1);
    tx.commit().await.unwrap();

    let (editor_user, editor_agent) = tokens(editor);
    let (admin_user, admin_agent) = tokens(f.account);
    let children = format!(
        "/api/files/v1/folders/{}/children",
        gid.rsplit(':').next().unwrap()
    );
    assert_eq!(f.rest(&editor_user, "GET", &children, None).status, 200);
    for (user, agent, folder) in [
        (&user, &agent, root),
        (&editor_user, &editor_agent, gid),
        (&admin_user, &admin_agent, gid),
    ] {
        let reply = stop(&f, user, folder, id, "denied");
        assert_eq!(reply.status, 404, "{}", reply.text);
        assert_eq!(reply.problem(), "urn:stube:problem:not-found");
        let args = args(folder, id);
        let reply = answer(&f, agent, &args, &ask(&f, agent, &args), true);
        assert_eq!(reply.tool_problem()["status"], 404, "{}", reply.text);
    }
    assert_eq!(row(&f, &user, gid, id), before);

    let mut args = args(root, id);
    args["idempotency_key"] = json!("moved");
    let asked = ask(&f, &agent, &args);
    args["id"] = json!(gid);
    let again = answer(&f, &agent, &args, &asked, true);
    assert_eq!(
        again.body["result"]["resultType"], "input_required",
        "{}",
        again.text
    );
    assert_eq!(row(&f, &user, gid, id), before);

    assert_eq!(
        answer(&f, &agent, &args, &again, true).structured()["state"],
        "stop_requested"
    );
    assert_eq!(stop(&f, &user, gid, id, "rest").status, 200);
    let node = format!("/api/files/v1/nodes/{}", gid.rsplit(':').next().unwrap());
    assert_eq!(f.rest(&user, "DELETE", &node, None).status, 204);
    assert_eq!(stop(&f, &user, gid, id, "rest").status, 404);
    assert_eq!(
        f.mcp_call(&agent, TOOL, &args).tool_problem()["status"],
        404
    );
    Arc::into_inner(f).unwrap().stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_keeps_a_concurrent_acknowledgement() {
    let (f, user, _, root) = setup().await;
    let id = register(&f, &user, &root, "home");
    let mut mac = ModuleTxSource::core(f.db().clone())
        .begin(&TxScope::for_job(f.home, "stop.test"))
        .await
        .unwrap();
    sqlx::query("UPDATE m_files.sync_pairings SET state='stopped' WHERE pairing_id=$1")
        .bind(id)
        .execute(mac.conn())
        .await
        .unwrap();
    let request = {
        let (f, user, root) = (f.clone(), user.clone(), root.clone());
        tokio::task::spawn_blocking(move || stop(&f, &user, &root, id, "stop"))
    };
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_locks
                 WHERE NOT granted AND pg_backend_pid()=ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(mac.conn())
            .await
            .unwrap();
            if blocked {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the stop waits for the acknowledgement");
    mac.commit().await.unwrap();
    assert_eq!(request.await.unwrap().body["state"], "stopped");
    assert_eq!(row(&f, &user, &root, id)["state"], "stopped");
    Arc::into_inner(f).unwrap().stop().await;
}
