//! A person in a household with Calendar, on every surface.
use crate::{
    household::callers,
    parity::{Fixture, Reply},
    phone::Phone,
};
use serde_json::{Value, json};
use stube_sdk::{AccountId, GlobalId, db::sqlx, events::NewEvent};
use uuid::Uuid;

pub(crate) const API: &str = "/api/calendar/v1";

/// One person with a session, an assistant and a phone.
pub(crate) struct Person {
    pub(crate) account: AccountId,
    pub(crate) callers: (String, String),
    pub(crate) phone: Phone,
}

impl Person {
    pub(crate) async fn new(f: &Fixture, account: AccountId) -> Self {
        let callers = if account == f.account {
            callers(f)
        } else {
            f.approve_account(account).await;
            let scopes = "core:read core:write calendar:read calendar:write";
            let token = |kind, path| f.token_for(account, kind, scopes, path);
            (token("user", "/api"), token("agent", "/mcp"))
        };
        Self {
            account,
            callers,
            phone: Phone::new(f, account).await,
        }
    }

    pub(crate) fn rest(
        &self,
        f: &Fixture,
        method: &str,
        path: &str,
        tag: &str,
        body: &Value,
    ) -> Reply {
        let mut headers = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ];
        if !tag.is_empty() {
            headers.push(("If-Match", tag.to_owned()));
        }
        let body = matches!(method, "POST" | "PUT" | "PATCH").then(|| body.to_string());
        let path = format!("{API}{path}");
        f.rest_with_headers(&self.callers.0, method, &path, &headers, body.as_deref())
    }

    pub(crate) fn tool(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let mut input = input.clone();
        if !name.starts_with("list") && !name.starts_with("get") {
            input["idempotency_key"] = Uuid::now_v7().to_string().into();
        }
        f.mcp_call(&self.callers.1, &format!("calendar_{name}"), &input)
    }

    pub(crate) fn create(&self, f: &Fixture, calendar: &str, title: &str) -> (String, String) {
        let made = self.rest(f, "POST", "/events", "", &event(calendar, title));
        assert_eq!(made.status, 201, "{}", made.text);
        let id = made.body["id"].as_str().unwrap().rsplit(':').next();
        (id.unwrap().to_owned(), made.headers["etag"].clone())
    }

    pub(crate) fn text(&self, f: &Fixture, id: &str) -> Reply {
        self.rest(f, "GET", &format!("/events/{id}"), "", &Value::Null)
    }

    /// What the assistant asks before a call, which must have an idempotency key.
    pub(crate) fn asks(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let name = format!("calendar_{name}");
        f.mcp_call_as(&self.callers.1, &name, input, &json!({"elicitation": {}}))
    }

    pub(crate) fn answered(&self, f: &Fixture, name: &str, input: &Value, answer: &Value) -> Reply {
        let asked = self.asks(f, name, input);
        let state = &asked.body["result"]["requestState"];
        if state.is_null() {
            return asked;
        }
        let params = json!({"arguments": input, "requestState": state,
                            "inputResponses": {"confirm": answer}});
        let name = format!("calendar_{name}");
        f.mcp_call_params(&self.callers.1, &name, params, &json!({"elicitation": {}}))
    }

    /// A call with a yes to its question.
    pub(crate) fn confirmed(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let mut input = input.clone();
        if input["idempotency_key"].is_null() {
            input["idempotency_key"] = Uuid::now_v7().to_string().into();
        }
        self.answered(f, name, &input, &yes())
    }
}

pub(crate) fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

pub(crate) fn event(calendar: &str, title: &str) -> Value {
    let at = |time: &str| json!({"date_time": format!("2027-03-23T{time}:00"), "time_zone": "Europe/Berlin"});
    json!({"calendar": calendar, "title": title, "start": at("10:00"), "end": at("11:00"),
           "repeat": null, "location": null, "notes": null})
}

/// An owner or admin of the household who also runs the server.
pub(crate) async fn role(f: &Fixture, account: AccountId, role: &str) {
    set_role(f, account, role).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin=true WHERE id=$1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

pub(crate) async fn set_role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An answer without what differs between two requests of the same kind. Any other ID stays,
/// so that one which leaks shows.
pub(crate) fn shape(reply: &Reply, id: &str) -> (u16, String, Vec<String>) {
    let mut names: Vec<_> = reply.headers.keys().cloned().collect();
    names.sort();
    let mut body = reply.body.clone();
    if let Some(body) = body.as_object_mut() {
        body.remove("request_id");
        body.remove("instance");
    }
    let text = if body.is_null() {
        reply.text.clone()
    } else {
        body.to_string()
    };
    (reply.status, text.replace(id, "ID"), names)
}

/// One number from the whole database.
pub(crate) async fn count(f: &Fixture, query: &'static str) -> i64 {
    let pool = f.admin_pool().await;
    let found = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
    pool.close().await;
    found
}

pub(crate) fn audit(f: &Fixture, owner: AccountId) -> Vec<Value> {
    let token = f.token_for(owner, "user", "core:read core:admin", "/api");
    let page = f.rest(&token, "GET", "/api/v1/authz/audit?limit=200", None);
    assert_eq!(page.status, 200, "{}", page.text);
    page.body["items"].as_array().unwrap().clone()
}

pub(crate) async fn publish(f: &Fixture, type_: &str, account: AccountId) {
    let subject = GlobalId::from_parts("core", "account", account.uuid()).unwrap();
    let data = json!({"account": subject.to_string()}).to_string();
    let mut tx = f.db().instance_tx().await.unwrap();
    let event = NewEvent::new(format!("dev.stube.core.{type_}"), subject, data);
    stube_jobs::events::publish_instance(&mut tx, f.home, event)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

pub(crate) async fn join(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,$3,now())",
    )
    .bind(f.home)
    .bind(account)
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    publish(f, "membership.created", account).await;
}

/// Waits until the query answers with the number.
pub(crate) async fn reaches(f: &Fixture, query: &'static str, wanted: i64) {
    for _ in 0..200 {
        if count(f, query).await == wanted {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(count(f, query).await, wanted, "{query}");
}

/// Lets one person, or everyone except guests, see or change an added calendar, as a share
/// does.
pub(crate) async fn let_in(f: &Fixture, calendar: &str, role: &str, who: Option<&Person>) {
    let (kind, id, relation) = match who {
        Some(person) => ("core/account", person.account.uuid(), None),
        None => ("core/household", f.home.uuid(), Some("edit")),
    };
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.authz_tuples (id,household_id,object_type,object_id,relation,
             subject_type,subject_id,subject_relation,created_at)
         VALUES (gen_random_uuid(),$1,'calendar/added',$2::uuid,$3,$4,$5,$6,now())",
    )
    .bind(f.home.uuid())
    .bind(calendar.rsplit(':').next())
    .bind(role)
    .bind(kind)
    .bind(id)
    .bind(relation)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
}
