//! Part of the Workflows rule API tests.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manifest_offers_workflows_with_bundle_only_when_on() {
    let w = World::new().await;
    let manifest = w.f.rest(&w.user, "GET", "/api/v1/ui/manifest", None);
    assert_status(&manifest, 200);
    let modules = manifest.body["modules"].as_array().unwrap();
    let offered = modules
        .iter()
        .find(|module| module["id"] == "workflows")
        .expect("Workflows is offered while on");
    assert_eq!(
        offered["surface"]["nav"]["name"], "Workflows",
        "{}",
        manifest.text
    );
    assert_eq!(offered["surface"]["nav"]["icon"], "play");
    assert_eq!(offered["surface"]["nav"]["names"]["de"], "Abläufe");
    assert_eq!(
        offered["surface"]["routes"],
        json!([
            "/workflows",
            "/workflows/new",
            "/workflows/rule/{id}/edit",
            "/workflows/rule/{id}/history"
        ])
    );
    if offered["bundle"].is_null() {
        assert_eq!(offered["reason"], "not-built");
    } else {
        assert!(
            offered["bundle"]["entry"]
                .as_str()
                .is_some_and(|entry| entry.starts_with("/ui/modules/workflows/")),
            "{}",
            offered["bundle"]
        );
    }

    let admin =
        w.f.token("user", "core:read core:write core:admin", "/api", w.f.home);
    toggle_as(&w.f, &admin, "workflows", false).await;
    let off = w.f.rest(&w.user, "GET", "/api/v1/ui/manifest", None);
    assert_status(&off, 200);
    assert!(
        !off.body["modules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|module| module["id"] == "workflows"),
        "{}",
        off.text
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "REST and MCP page the same list and check cursor ownership"
)]
async fn rule_list_pages_only_own_rules() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_principal = member_principal(member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_principal, rev, true).await;

    let mut own = Vec::new();
    let mut theirs = Vec::new();
    for index in 0..5 {
        if index % 2 == 0 {
            let label = format!("Own rule {index}");
            let reply = w.f.rest(&w.user, "POST", ROOT, Some(w.input(&label)));
            assert_status(&reply, 201);
            own.push(reply.body["id"].as_str().unwrap().to_owned());
        } else {
            let label = format!("Their rule {index}");
            let input = new_rule_input(&w.table, w.row.id, &w.list, &label);
            let reply = w.f.rest(&member_user, "POST", ROOT, Some(input));
            assert_status(&reply, 201);
            theirs.push(reply.body["id"].as_str().unwrap().to_owned());
        }
    }
    assert_eq!(own.len(), 3);
    assert_eq!(theirs.len(), 2);

    let first_rest = w.f.rest(&w.user, "GET", &format!("{ROOT}?limit=2"), None);
    assert_status(&first_rest, 200);
    assert_eq!(first_rest.body["items"].as_array().unwrap().len(), 2);
    let first_mcp =
        w.f.mcp_call(&w.agent, "workflows_list", &json!({"limit": 2}));
    assert!(is_success(&first_mcp), "{}", first_mcp.text);
    assert_eq!(
        first_rest.body["items"],
        first_mcp.structured()["items"],
        "{}",
        first_mcp.text
    );
    assert!(!first_mcp.structured()["next_cursor"].is_null());

    let mut rest_pages = Vec::new();
    let mut cursor = first_rest.body["next_cursor"].as_str().map(str::to_owned);
    let mut page = first_rest.body.clone();
    loop {
        rest_pages.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap().to_owned()),
        );
        let Some(next) = cursor.take() else {
            break;
        };
        let reply = w.f.rest(
            &w.user,
            "GET",
            &format!("{ROOT}?limit=2&cursor={next}"),
            None,
        );
        assert_status(&reply, 200);
        page = reply.body;
        cursor = page["next_cursor"].as_str().map(str::to_owned);
    }
    assert_eq!(rest_pages, own, "only own rules, in stable order");
    assert_eq!(
        rest_pages
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );

    let mut mcp_pages = Vec::new();
    let mut cursor = first_mcp.structured()["next_cursor"]
        .as_str()
        .map(str::to_owned);
    let mut page = first_mcp.structured().clone();
    loop {
        mcp_pages.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap().to_owned()),
        );
        let Some(next) = cursor.take() else {
            break;
        };
        let reply = w.f.mcp_call(
            &w.agent,
            "workflows_list",
            &json!({"limit": 2, "cursor": next}),
        );
        assert!(is_success(&reply), "{}", reply.text);
        page = reply.structured().clone();
        cursor = page["next_cursor"].as_str().map(str::to_owned);
    }
    assert_eq!(mcp_pages, own, "MCP pages match REST");

    // Another member cannot open this cursor and sees only their own rules.
    let next = first_rest.body["next_cursor"].as_str().unwrap();
    let stolen = w.f.rest(
        &member_user,
        "GET",
        &format!("{ROOT}?limit=2&cursor={next}"),
        None,
    );
    assert_problem(&stolen, 400, "urn:stube:problem:validation");
    let member_list = w.f.rest(&member_user, "GET", ROOT, None);
    let member_ids: Vec<String> = member_list.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(member_ids, theirs);
}
