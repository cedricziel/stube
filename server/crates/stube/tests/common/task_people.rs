//! One person of a household with Tasks, on REST and through an assistant.
use super::parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::AccountId;

pub(crate) const API: &str = "/api/tasks/v1";
const SCOPES: &str = "core:read core:write tasks:read tasks:write";

pub(crate) async fn setup() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_tasks::Tasks::default())]).await
}

pub(crate) struct Person {
    pub(crate) account: AccountId,
    pub(crate) user: String,
    pub(crate) agent: String,
    /// Shopping, Chores and Private.
    pub(crate) lists: [Value; 3],
}

impl Person {
    pub(crate) async fn new(f: &Fixture, account: AccountId) -> Self {
        if account != f.account {
            f.approve_account(account).await;
        }
        let token = |kind, path| f.token_for(account, kind, SCOPES, path);
        let (user, agent) = (token("user", "/api"), token("agent", "/mcp"));
        let found = f.rest(&user, "GET", &format!("{API}/lists"), None);
        let lists = ["Shopping", "Chores", "Private"].map(|name| {
            let mut lists = found.body["items"].as_array().unwrap().iter();
            lists.find(|list| list["name"] == name).unwrap()["id"].clone()
        });
        Self {
            account,
            user,
            agent,
            lists,
        }
    }

    pub(crate) fn rest(&self, f: &Fixture, method: &str, path: &str, body: Value) -> Reply {
        let body = (method != "GET" && method != "DELETE").then_some(body);
        f.rest(&self.user, method, &format!("{API}{path}"), body)
    }

    pub(crate) fn send(&self, f: &Fixture, method: &str, path: &str, body: Value) -> Value {
        let reply = self.rest(f, method, path, body);
        assert!(reply.status < 300, "{method} {path}: {}", reply.text);
        reply.body
    }

    pub(crate) fn item(&self, f: &Fixture, label: &str, list: &Value) -> Value {
        self.send(
            f,
            "POST",
            "/shopping",
            json!({"label": label, "list_id": list}),
        )
    }

    pub(crate) fn chore(&self, f: &Fixture, title: &str, who: AccountId, list: &Value) -> Value {
        let chore =
            json!({"title": title, "due_on": "2027-01-05", "assignee": who, "list_id": list});
        self.send(f, "POST", "/chores", chore)
    }

    /// What this person finds in a list, one-time tasks first.
    pub(crate) fn found(&self, f: &Fixture, list: &Value) -> Vec<Value> {
        ["shopping", "chores"]
            .iter()
            .flat_map(|kind| {
                let path = format!("/{kind}?list_id={}", text(list));
                let page = self.send(f, "GET", &path, Value::Null);
                page["items"].as_array().unwrap().clone()
            })
            .collect()
    }

    pub(crate) fn asked(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
        let name = format!("tasks_{name}");
        f.mcp_call_as(&self.agent, &name, args, &json!({"elicitation": {}}))
    }

    /// Calls a tool and answers its question.
    pub(crate) fn answered(&self, f: &Fixture, name: &str, args: &Value, answer: &Value) -> Reply {
        let name = format!("tasks_{name}");
        f.mcp_answered(&self.agent, &name, args, answer)
    }

    pub(crate) fn tool(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
        self.answered(f, name, args, &yes())
    }

    pub(crate) fn hits(&self, f: &Fixture, query: &str) -> Vec<Value> {
        let path = format!("/api/v1/search?mode=lexical&query={query}");
        let found = f.rest(&self.user, "GET", &path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        found.body["items"].as_array().unwrap().clone()
    }
}

pub(crate) fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

pub(crate) fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}
