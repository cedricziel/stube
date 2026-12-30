//! A person in a household with Contacts, on every surface.
use crate::{
    household::{BOOKS, CARDS, Phone},
    parity::{Fixture, Reply},
};
use serde_json::{Value, json};
use std::time::Duration;
use stube_sdk::AccountId;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

pub(crate) const HOME: &str = "/dav/contacts/";
pub(crate) const LIST: [(&str, &str); 1] = [("Depth", "1")];

/// One person with a session, an assistant and a phone.
pub(crate) struct Person {
    pub(crate) account: AccountId,
    pub(crate) rest: String,
    pub(crate) agent: String,
    pub(crate) phone: Phone,
}

pub(crate) fn key() -> String {
    Uuid::now_v7().to_string()
}

pub(crate) fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

pub(crate) fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

impl Person {
    pub(crate) async fn new(f: &Fixture, account: AccountId) -> Self {
        if account != f.account {
            f.approve_account(account).await;
        }
        let scopes = "core:read core:write contacts:read contacts:write";
        let token = |kind, path| f.token_for(account, kind, scopes, path);
        Self {
            account,
            rest: token("user", "/api"),
            agent: token("agent", "/mcp"),
            phone: Phone::new(f, account).await,
        }
    }

    pub(crate) fn send(
        &self,
        f: &Fixture,
        method: &str,
        path: &str,
        revision: &str,
        body: &Value,
    ) -> Reply {
        self.repeat(f, method, path, revision, body, &key())
    }

    pub(crate) fn repeat(
        &self,
        f: &Fixture,
        method: &str,
        path: &str,
        revision: &str,
        body: &Value,
        key: &str,
    ) -> Reply {
        let mut headers = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        if !revision.is_empty() {
            headers.push(("If-Match", format!("\"{revision}\"")));
        }
        let body = (!body.is_null()).then(|| body.to_string());
        f.rest_with_headers(&self.rest, method, path, &headers, body.as_deref())
    }

    /// Calls a tool and agrees when it asks.
    pub(crate) fn tool(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
        let mut args = args.clone();
        if !name.starts_with("list")
            && !name.starts_with("get")
            && args["idempotency_key"].is_null()
        {
            args["idempotency_key"] = key().into();
        }
        f.mcp_agreed(&self.agent, &format!("contacts_{name}"), &args)
    }

    /// The books as REST and MCP both show them.
    pub(crate) fn books(&self, f: &Fixture, deleted: bool) -> Vec<Value> {
        let path = format!("{BOOKS}?deleted={deleted}");
        let listed = self.send(f, "GET", &path, "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let tool = self.tool(f, "list_books", &json!({"deleted": deleted}));
        assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        listed.body["items"].as_array().unwrap().clone()
    }

    pub(crate) fn book(&self, f: &Fixture, kind: &str) -> String {
        let books = self.books(f, false);
        let found = books.iter().find(|book| book["kind"] == kind).unwrap();
        text(&found["id"]).to_owned()
    }

    pub(crate) fn add(&self, f: &Fixture, name: &str) -> String {
        let made = self.send(f, "POST", BOOKS, "", &json!({"name": name}));
        assert_eq!(made.status, 201, "{}", made.text);
        text(&made.body["id"]).to_owned()
    }

    /// Saves a contact. Returns its name in the book and its revision.
    pub(crate) fn create(&self, f: &Fixture, book: &str, name: &str) -> (String, String) {
        let made = self.send(f, "POST", CARDS, "", &contact(book, name));
        assert_eq!(made.status, 201, "{}", made.text);
        let of = |key: &str| text(&made.body[key]).to_owned();
        (of("href"), of("revision"))
    }

    /// The names that this person finds in a book, or in all of them.
    pub(crate) fn names(&self, f: &Fixture, book: &str) -> Vec<String> {
        let path = format!("{CARDS}?book={book}");
        let listed = self.send(f, "GET", &path, "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let items = listed.body["items"].as_array().unwrap();
        items
            .iter()
            .map(|item| text(&item["name"]).into())
            .collect()
    }

    pub(crate) fn hits(&self, f: &Fixture) -> Vec<String> {
        let path = "/api/v1/search?mode=lexical&query=clinic";
        let found = f.rest(&self.rest, "GET", path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        let items = found.body["items"].as_array().unwrap();
        items.iter().map(|item| text(&item["id"]).into()).collect()
    }

    /// Waits until search has as many contacts for this person.
    pub(crate) async fn finds(&self, f: &Fixture, wanted: usize) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let hits = self.hits(f);
            if hits.len() == wanted {
                return hits;
            }
            assert!(Instant::now() < deadline, "{hits:?}");
            sleep(Duration::from_millis(50)).await;
        }
    }

    pub(crate) fn folders(&self) -> String {
        let answer = self.phone.send("PROPFIND", HOME, &LIST, "");
        assert_eq!(answer.status, 207, "{}", answer.text);
        answer.text
    }
}

pub(crate) fn contact(book: &str, name: &str) -> Value {
    json!({"book": book, "first_name": name, "phones": [{"value": "+1 202 555 0177"}]})
}

pub(crate) fn at(href: &str, book: &str) -> String {
    format!("{CARDS}/{href}?book={book}")
}

pub(crate) fn folder(book: &str) -> String {
    format!("{HOME}{}/", last(book))
}

/// An answer without what differs between two requests of the same kind. Any other ID stays, so
/// that one which leaks shows.
pub(crate) fn shape(reply: &Reply, id: &str) -> (u16, String) {
    let mut body = reply.body.clone();
    let mut parts = vec![&mut body];
    while let Some(part) = parts.pop() {
        if let Some(part) = part.as_object_mut() {
            for key in ["instance", "trace_id", "request_id"] {
                part.remove(key);
            }
            parts.extend(part.values_mut());
        }
    }
    let said = if body.is_null() {
        reply.text.clone()
    } else {
        body.to_string()
    };
    (reply.status, said.replace(id, "ID"))
}

pub(crate) async fn two(f: &Fixture) -> [Person; 2] {
    let anna = Person::new(f, f.new_member().await).await;
    [anna, Person::new(f, f.new_member().await).await]
}
