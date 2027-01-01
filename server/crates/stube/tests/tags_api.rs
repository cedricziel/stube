//! Making, listing, changing and deleting tags over REST and MCP (object-tags group 1).

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/log.rs"]
mod log;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use log::Log;
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;
use uuid::Uuid;

const PATH: &str = "/api/v1/tags";
const SCOPES: &str = "core:read core:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const CONFLICT: &str = "urn:stube:problem:conflict";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const VALIDATION: &str = "urn:stube:problem:validation";

fn user(f: &Fixture) -> String {
    f.token("user", SCOPES, "/api", f.home)
}

fn agent(f: &Fixture) -> String {
    f.token("agent", SCOPES, "/mcp", f.home)
}

async fn member(f: &Fixture) -> (AccountId, String) {
    let account = f.new_member().await;
    (account, f.web_token_in(f.home, account, SCOPES))
}

async fn role(f: &Fixture, account: AccountId, role: &'static str) {
    sqlx::query("UPDATE core.memberships SET role = $2 WHERE account_id = $1")
        .bind(account)
        .bind(role)
        .execute(&f.admin_pool().await)
        .await
        .unwrap();
}

fn make(f: &Fixture, token: &str, tag: Value) -> Reply {
    f.rest(token, "POST", PATH, Some(tag))
}

fn made(f: &Fixture, token: &str, tag: Value) -> Value {
    let reply = make(f, token, tag);
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body
}

fn names(f: &Fixture, token: &str) -> Vec<String> {
    let reply = f.rest(token, "GET", PATH, None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let items = reply.body["items"].as_array().unwrap();
    let name = |tag: &Value| tag["name"].as_str().unwrap().to_owned();
    items.iter().map(name).collect()
}

fn at(tag: &Value) -> String {
    format!("{PATH}/{}", tag["id"].as_str().unwrap())
}

fn keyed(mut args: Value) -> Value {
    args["idempotency_key"] = json!(Uuid::now_v7().to_string());
    args
}

/// The question that an app with a person in front of it gets, or its answer without one.
fn asked(f: &Fixture, token: &str, tool: &str, call: &Value) -> String {
    let reply = f.mcp_call_as(token, tool, call, &json!({"elicitation": {}}));
    let question = &reply.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    question.as_str().unwrap_or(&reply.text).to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn tags_rest_mcp_parity() {
    let f = Fixture::new().await;
    let (user, agent) = (user(&f), agent(&f));

    let flat = made(&f, &user, json!({"name": " Flat ", "colour": "blue"}));
    let call = keyed(json!({"name": "Holiday", "household": true}));
    let holiday = f.mcp_agreed(&agent, "core_create_tag", &call);

    assert_eq!(flat["name"], "Flat");
    assert_eq!(flat["colour"], "blue");
    assert_eq!(flat["household"], false);
    assert_eq!(flat["can_change"], true);
    assert_eq!(holiday.structured()["colour"], Value::Null);
    let rest = f.rest(&user, "GET", PATH, None);
    assert_eq!(rest.body["items"], json!([flat, holiday.structured()]));
    let listed = f.mcp_call(&agent, "core_list_tags", &json!({}));
    assert_eq!(listed.structured(), &rest.body);

    let change = keyed(json!({"id": flat["id"], "name": "Home", "colour": null}));
    let changed = f.mcp_agreed(&agent, "core_update_tag", &change);
    assert_eq!(changed.structured()["id"], flat["id"]);
    assert_eq!(changed.structured()["name"], "Home");
    assert_eq!(changed.structured()["colour"], Value::Null);
    let recoloured = f.rest(&user, "PATCH", &at(&flat), Some(json!({"colour": "red"})));
    assert_eq!(recoloured.body["name"], "Home", "{}", recoloured.text);
    assert_eq!(recoloured.body["colour"], "red");

    let gone = keyed(json!({"id": flat["id"]}));
    let deleted = f.mcp_agreed(&agent, "core_delete_tag", &gone);
    assert_eq!(deleted.structured(), &json!({"deleted": true}));
    let again = f.mcp_agreed(&agent, "core_delete_tag", &gone);
    assert_eq!(again.structured(), &json!({"deleted": true}));
    let holiday = holiday.structured().clone();
    let deleted = f.rest(&user, "DELETE", &at(&holiday), None);
    assert_eq!(deleted.status, 204, "{}", deleted.text);
    assert_eq!(names(&f, &user), Vec::<String>::new());
    let unknown = f.rest(&user, "DELETE", &at(&holiday), None);
    assert_eq!(unknown.problem(), NOT_FOUND);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_tag_is_unknown_to_owner_admin_and_member() {
    let f = Fixture::new().await;
    let (_, anna) = member(&f).await;
    let tag = made(&f, &anna, json!({"name": "Secret"}));
    let unknown = format!("{PATH}/stube:core:tag:{}", Uuid::now_v7());
    let (agent, rename) = (agent(&f), json!({"name": "Found"}));

    for other in ["owner", "admin", "member"] {
        role(&f, f.account, other).await;
        let other = user(&f);
        assert_eq!(names(&f, &other), Vec::<String>::new());
        for (method, body) in [("PATCH", Some(rename.clone())), ("DELETE", None)] {
            let reply = f.rest(&other, method, &at(&tag), body.clone());
            let nothing = f.rest(&other, method, &unknown, body);
            assert_eq!(reply.status, 404, "{}", reply.text);
            assert_eq!(reply.body["type"], nothing.body["type"]);
            assert_eq!(reply.body["detail"], nothing.body["detail"]);
        }
        let call = keyed(json!({"id": tag["id"], "name": "Found"}));
        let reply = f.mcp_agreed(&agent, "core_update_tag", &call);
        assert_eq!(reply.tool_problem()["type"], NOT_FOUND);
        let call = keyed(json!({"id": tag["id"]}));
        let question = asked(&f, &agent, "core_delete_tag", &call);
        assert!(!question.contains("Secret"), "{question}");
        let reply = f.mcp_agreed(&agent, "core_delete_tag", &call);
        assert_eq!(reply.tool_problem()["type"], NOT_FOUND);
    }
    assert_eq!(names(&f, &anna), ["Secret"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_household_finds_no_tag() {
    let f = Fixture::new().await;
    f.join_other().await;
    let home = user(&f);
    let elsewhere = f.token("user", SCOPES, "/api", f.other);
    let tags = [
        made(&f, &home, json!({"name": "Mine"})),
        made(&f, &home, json!({"name": "Ours", "household": true})),
    ];

    assert_eq!(names(&f, &elsewhere), Vec::<String>::new());
    for tag in &tags {
        let reply = f.rest(&elsewhere, "DELETE", &at(tag), None);
        assert_eq!(reply.problem(), NOT_FOUND);
    }
    assert_eq!(names(&f, &home), ["Mine", "Ours"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_someone_has_privately_is_free() {
    let f = Fixture::new().await;
    let (_, anna) = member(&f).await;
    made(&f, &anna, json!({"name": "Flat"}));
    let user = user(&f);

    made(&f, &user, json!({"name": "Flat"}));
    made(&f, &user, json!({"name": "Flat", "household": true}));

    for household in [false, true] {
        let twice = make(
            &f,
            &user,
            json!({"name": "ＦＬＡＴ", "household": household}),
        );
        assert_eq!(twice.status, 409, "{}", twice.text);
        assert_eq!(twice.problem(), CONFLICT);
    }
    let other = made(&f, &user, json!({"name": "Garden"}));
    let taken = f.rest(&user, "PATCH", &at(&other), Some(json!({"name": "flat"})));
    assert_eq!(taken.status, 409, "{}", taken.text);
    let same = f.rest(&user, "PATCH", &at(&other), Some(json!({"name": "garden"})));
    assert_eq!(same.status, 200, "{}", same.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retried_creation_makes_one_tag() {
    let f = Fixture::new().await;
    let (user, agent) = (user(&f), agent(&f));
    let key = Uuid::now_v7().to_string();
    let send = || {
        let body = Some(json!({"name": "Flat"}));
        f.rest_with_idempotency(&user, "POST", PATH, body, &key)
    };

    let (first, second) = (send(), send());
    assert_eq!(first.status, 201, "{}", first.text);
    assert_eq!(second.status, 201, "{}", second.text);
    assert_eq!(first.body, second.body);

    let call = keyed(json!({"name": "Garden"}));
    let first = f.mcp_agreed(&agent, "core_create_tag", &call);
    let second = f.mcp_agreed(&agent, "core_create_tag", &call);
    assert_eq!(first.structured(), second.structured());
    assert_eq!(names(&f, &user), ["Flat", "Garden"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_makes_private_tags_only() {
    let f = Fixture::new().await;
    let ours = made(&f, &user(&f), json!({"name": "Ours", "household": true}));
    let (account, guest) = member(&f).await;
    let own = made(&f, &guest, json!({"name": "Was mine", "household": true}));
    role(&f, account, "guest").await;

    made(&f, &guest, json!({"name": "Mine"}));
    let refused = make(&f, &guest, json!({"name": "Shared", "household": true}));
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(refused.problem(), FORBIDDEN);
    for tag in [&ours, &own] {
        let refused = f.rest(&guest, "DELETE", &at(tag), None);
        assert_eq!(refused.problem(), FORBIDDEN);
    }

    let listed = f.rest(&guest, "GET", PATH, None);
    let can_change = |tag: &Value| (tag["name"].clone(), tag["can_change"].clone());
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(
        items.iter().map(can_change).collect::<Vec<_>>(),
        [
            (json!("Mine"), json!(true)),
            (json!("Ours"), json!(false)),
            (json!("Was mine"), json!(false)),
        ]
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_need_the_write_scope_and_reads_the_read_scope() {
    let f = Fixture::new().await;
    let reader = f.token("user", "core:read", "/api", f.home);
    let stranger = f.token("user", "demo:read", "/api", f.home);

    let refused = make(&f, &reader, json!({"name": "Flat"}));
    assert_eq!(refused.problem(), FORBIDDEN);
    assert_eq!(names(&f, &reader), Vec::<String>::new());
    let refused = f.rest(&stranger, "GET", PATH, None);
    assert_eq!(refused.problem(), FORBIDDEN);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn misleading_names_are_refused() {
    let f = Fixture::new().await;
    let user = user(&f);
    let tag = made(&f, &user, json!({"name": "é".repeat(50)}));

    for name in ["", "  ", "a\u{202e}b", "a\nb", "\u{200b}", &"a".repeat(51)] {
        let change = Some(json!({"name": name}));
        for reply in [
            make(&f, &user, json!({"name": name})),
            f.rest(&user, "PATCH", &at(&tag), change),
        ] {
            assert_eq!(reply.status, 400, "{name:?}: {}", reply.text);
            assert_eq!(reply.problem(), VALIDATION);
            assert_eq!(reply.body["errors"][0]["pointer"], "/name");
        }
    }
    let reply = make(&f, &user, json!({"name": "Flat", "colour": "pink"}));
    assert_eq!(reply.problem(), VALIDATION);
    assert_eq!(reply.body["errors"][0]["pointer"], "/colour");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tag_201_is_refused() {
    let f = Fixture::new().await;
    let pool = f.admin_pool().await;
    for owner in [Some(f.account), None] {
        sqlx::query(
            "INSERT INTO core.tags (household_id, id, owner_id, name, name_key, created_by) \
             SELECT $1, gen_random_uuid(), $2, 'tag ' || n, 'tag ' || n, $3 \
             FROM generate_series(1, 200) n",
        )
        .bind(f.home)
        .bind(owner)
        .bind(f.account)
        .execute(&pool)
        .await
        .unwrap();
    }

    for household in [false, true] {
        let full = make(
            &f,
            &user(&f),
            json!({"name": "More", "household": household}),
        );
        assert_eq!(full.status, 507, "{}", full.text);
        assert_eq!(full.problem(), "urn:stube:problem:insufficient-storage");
    }
    let (_, anna) = member(&f).await;
    made(&f, &anna, json!({"name": "More"}));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_maker_and_managers_change_a_household_tag() {
    let f = Fixture::new().await;
    let (_, anna) = member(&f).await;
    let (_, ben) = member(&f).await;
    let tag = made(&f, &anna, json!({"name": "Ours", "household": true}));
    let rename =
        |token: &str, name: &str| f.rest(token, "PATCH", &at(&tag), Some(json!({"name": name})));

    assert_eq!(rename(&anna, "Taxes").status, 200);
    let refused = rename(&ben, "Mine");
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(refused.problem(), FORBIDDEN);
    let refused = f.rest(&ben, "DELETE", &at(&tag), None);
    assert_eq!(refused.problem(), FORBIDDEN);
    assert_eq!(names(&f, &ben), ["Taxes"]);

    f.own_home().await;
    assert_eq!(rename(&user(&f), "Papers").status, 200);
    assert_eq!(f.rest(&user(&f), "DELETE", &at(&tag), None).status, 204);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_standing_approval_cannot_delete_a_tag() {
    let f = Fixture::new().await;
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = true"])
        .await;
    let tag = made(&f, &user(&f), json!({"name": "Flat"}));
    let agent = agent(&f);
    let call = keyed(json!({"id": tag["id"]}));

    let cannot_ask = f.mcp_call(&agent, "core_delete_tag", &call);
    assert_eq!(
        cannot_ask.tool_problem()["type"],
        "urn:stube:problem:mcp:confirmation-required"
    );
    let asked = asked(&f, &agent, "core_delete_tag", &call);
    assert!(asked.contains("Flat"), "{asked}");
    let declined = f.mcp_answered(
        &agent,
        "core_delete_tag",
        &call,
        &json!({"action": "decline"}),
    );
    assert_eq!(declined.body["result"]["isError"], true);
    assert_eq!(names(&f, &user(&f)), ["Flat"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_question_says_what_changes_and_for_whom() {
    let f = Fixture::new().await;
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let flat = made(&f, &user(&f), json!({"name": "Flat"}));
    let ours = made(&f, &user(&f), json!({"name": "Ours", "household": true}));
    let agent = agent(&f);

    for (tool, call, said) in [
        (
            "core_update_tag",
            json!({"id": ours["id"], "name": "Taxes", "colour": "red"}),
            "\"Ours, for everyone in the household: new name Taxes, colour red\"",
        ),
        (
            "core_update_tag",
            json!({"id": flat["id"], "colour": null}),
            "\"Flat, only for you: no colour\"",
        ),
        (
            "core_delete_tag",
            json!({"id": flat["id"]}),
            "\"Flat, only for you\"",
        ),
    ] {
        let question = asked(&f, &agent, tool, &keyed(call));
        assert!(question.contains(said), "{tool}: {question}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn private_tags_leave_no_trace() {
    let log = Log::start();
    let f = Fixture::new().await;
    let user = user(&f);
    let tag = made(&f, &user, json!({"name": "Zanzibarplan"}));
    let renamed = f.rest(
        &user,
        "PATCH",
        &at(&tag),
        Some(json!({"name": "Zanzibarreise"})),
    );
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    let twice = keyed(json!({"name": "Zanzibarreise"}));
    let twice = f.mcp_agreed(&agent(&f), "core_create_tag", &twice);
    assert_eq!(twice.tool_problem()["type"], CONFLICT);
    let gone = f.rest(&user, "DELETE", &at(&tag), None);
    assert_eq!(gone.status, 204, "{}", gone.text);

    let id = tag["id"].as_str().unwrap().rsplit(':').next().unwrap();
    // Before the queries below, which are in the log themselves.
    log.holds_none_of(&["zanzibar", id]);
    let pool = f.admin_pool().await;
    for table in [
        "core.authz_audit",
        "core.mcp_audit",
        "core.activities",
        "core.events",
        "core.search_documents",
        "core.search_pending",
        "core.tags",
    ] {
        let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} t WHERE t::text ILIKE '%zanzibar%' OR t::text LIKE $1"
        )))
        .bind(format!("%{id}%"))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(found, 0, "{table}");
    }
    f.stop().await;
}
