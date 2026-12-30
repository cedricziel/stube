//! Adding many tasks at once through the authenticated server and MCP host.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use parity::{Fixture, Reply};
use serde_json::{Value, json};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write tasks:read tasks:write";
const BATCH: &str = "/api/tasks/v1/shopping/batch";
const SHOPPING: &str = "/api/tasks/v1/shopping";
const LISTS: &str = "/api/tasks/v1/lists";
const VALIDATION: &str = "urn:stube:problem:validation";
const NOT_FOUND: &str = "urn:stube:problem:not-found";

struct Setup {
    f: Fixture,
    user: String,
    agent: String,
}

async fn setup() -> Setup {
    let f = Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await;
    let user = f.token("user", SCOPES, "/api", f.home);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    Setup { f, user, agent }
}

impl Setup {
    fn rest(&self, body: &Value) -> Reply {
        self.f.rest(&self.user, "POST", BATCH, Some(body.clone()))
    }

    fn tool(&self, body: &Value) -> Reply {
        self.keyed(body, &Uuid::now_v7().to_string())
    }

    fn keyed(&self, body: &Value, key: &str) -> Reply {
        let mut args = body.clone();
        args["idempotency_key"] = json!(key);
        self.f.mcp_call(&self.agent, "tasks_add_items", &args)
    }

    fn labels(&self, list: &str) -> Vec<Value> {
        let page = self
            .f
            .rest(&self.user, "GET", &format!("{SHOPPING}{list}"), None);
        let items = page.body["items"].as_array().unwrap();
        items.iter().map(|item| item["label"].clone()).collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn add_items_parity() {
    let s = setup().await;
    let first = s.rest(&json!({"labels": [" Milk ", "Bread", "Milk"]}));
    assert_eq!(first.status, 201, "{}", first.text);
    let shown = |reply: &Value| -> Vec<Value> {
        let items = reply["items"].as_array().unwrap();
        items.iter().map(|item| item["label"].clone()).collect()
    };
    assert_eq!(shown(&first.body), ["Milk", "Bread", "Milk"]);
    let second = s.tool(&json!({"labels": ["Eggs", "Salt"]}));
    assert_eq!(shown(second.structured()), ["Eggs", "Salt"]);
    assert_eq!(s.labels(""), ["Milk", "Bread", "Milk", "Eggs", "Salt"]);
    let trip =
        s.f.rest(&s.user, "POST", LISTS, Some(json!({"name": "Trip"})));
    let id = trip.body["id"].as_str().unwrap();
    s.rest(&json!({"labels": ["Tent"], "list_id": id}));
    assert_eq!(s.labels(&format!("?list_id={id}")), ["Tent"]);
    s.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn items_are_added_all_or_none() {
    let s = setup().await;
    let body = json!({"labels": ["Milk", "x".repeat(201), "Bread", "  "]});
    let refused = s.rest(&body);
    assert_eq!((refused.status, refused.problem()), (400, VALIDATION));
    for problem in [&refused.body, s.tool(&body).tool_problem()] {
        let named: Vec<_> = problem["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["pointer"].clone())
            .collect();
        assert_eq!(named, ["/labels/1", "/labels/3"], "{problem}");
    }
    assert_eq!(s.labels(""), Vec::<Value>::new());
    s.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hundred_and_first_item_is_refused() {
    let s = setup().await;
    let many = |count: usize| json!({"labels": vec!["Milk"; count]});
    for count in [0, 101] {
        assert_eq!(s.rest(&many(count)).problem(), VALIDATION);
        assert_eq!(s.tool(&many(count)).tool_problem()["status"], 400);
    }
    assert_eq!(s.labels(""), Vec::<Value>::new());
    assert_eq!(s.rest(&many(100)).status, 201);
    s.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn retried_items_are_added_once() {
    let s = setup().await;
    let body = json!({"labels": ["Milk", "Bread"]});
    let rest = || {
        s.f.rest_with_idempotency(&s.user, "POST", BATCH, Some(body.clone()), "paste")
    };
    let first = rest();
    let again = rest();
    assert_eq!((again.status, &again.body), (201, &first.body));
    assert!(again.idempotency_replayed());
    let tool = || s.keyed(&body, "paste-tool");
    assert_eq!(tool().structured(), tool().structured());
    assert_eq!(s.labels(""), ["Milk", "Bread", "Milk", "Bread"]);
    s.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn foreign_list_takes_no_items() {
    let s = setup().await;
    let other = s.f.new_member().await;
    let token = s.f.token_for(other, "user", SCOPES, "/api");
    let lists = s.f.rest(&token, "GET", LISTS, None);
    let private = lists.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|list| list["kind"] == "private")
        .unwrap();
    for list in [private["id"].clone(), json!(Uuid::now_v7())] {
        let body = json!({"labels": ["Milk"], "list_id": list});
        let denied = s.rest(&body);
        assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
        assert_eq!(s.tool(&body).tool_problem()["type"], NOT_FOUND);
    }
    let path = format!("{SHOPPING}?list_id={}", private["id"].as_str().unwrap());
    let left = s.f.rest(&token, "GET", &path, None);
    assert_eq!(left.body["items"], json!([]));
    s.f.stop().await;
}
