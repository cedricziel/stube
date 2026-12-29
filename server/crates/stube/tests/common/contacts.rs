//! A household with contacts in its shared book.
#![allow(dead_code, reason = "each test binary uses a part")]
use crate::parity::{Fixture, Reply};
use base64::Engine as _;
use serde_json::json;
use std::sync::Arc;
use stube_identity::{
    clock::SystemClock,
    tokens::app_passwords::{AppPasswords, NewAppPassword},
};
use stube_sdk::{AccountId, db::sqlx};

pub(crate) const CARDS: &str = "/api/contacts/v1/cards";
pub(crate) const BOOKS: &str = "/api/contacts/v1/books";
pub(crate) const BOOK: &str = "/dav/contacts/household/";
pub(crate) const PHONE_A: &str = include_str!("../../../../../docs/contacts/samples/phone-a.vcf");
pub(crate) const PHONE_B: &str = include_str!("../../../../../docs/contacts/samples/phone-b.vcf");

pub(crate) async fn enabled() -> Fixture {
    Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await
}

/// A member's session, and an agent acting for the same person.
pub(crate) fn callers(f: &Fixture) -> (String, String) {
    let scopes = "core:read contacts:read contacts:write";
    (
        f.token("user", scopes, "/api", f.home),
        f.token("agent", scopes, "/mcp", f.home),
    )
}

/// The household's book and the person's own, as REST and MCP both name them.
pub(crate) fn books(f: &Fixture, (rest, agent): &(String, String)) -> [String; 2] {
    let listed = f.rest(rest, "GET", BOOKS, None);
    assert_eq!(listed.status, 200, "{}", listed.text);
    let tool = f.mcp_call(agent, "contacts_list_books", &json!({}));
    assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    ["shared", "private"].map(|kind| {
        let found = items.iter().find(|item| item["kind"] == kind).unwrap();
        found["id"].as_str().unwrap().to_owned()
    })
}

/// Makes the account a guest who never had a private book.
pub(crate) async fn demote(f: &Fixture, account: AccountId) {
    let pool = f.admin_pool().await;
    sqlx::query("DELETE FROM m_contacts.books WHERE account_id=$1")
        .bind(account)
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    set_role(f, account, "guest").await;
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

/// A phone with its own app password.
pub(crate) struct Phone {
    pub(crate) address: String,
    pub(crate) auth: String,
}

impl Phone {
    pub(crate) async fn new(f: &Fixture, account: AccountId) -> Self {
        Self::allowed(f, account, &["contacts:read", "contacts:write"]).await
    }

    pub(crate) async fn allowed(f: &Fixture, account: AccountId, scopes: &[&str]) -> Self {
        let mut tx = f.db().instance_tx().await.unwrap();
        let name: String = sqlx::query_scalar("SELECT username FROM core.accounts WHERE id=$1")
            .bind(account)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                account,
                f.home,
                &NewAppPassword {
                    name: "test phone",
                    scopes,
                },
            )
            .await
            .unwrap();
        let encoded = base64::engine::general_purpose::STANDARD
            .encode(format!("{name}:{}", password.value.as_str()));
        Self {
            address: f.addr.clone(),
            auth: format!("Basic {encoded}"),
        }
    }

    pub(crate) fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Reply {
        let mut all = vec![
            ("Authorization".into(), self.auth.clone()),
            ("Content-Length".into(), body.len().to_string()),
        ];
        all.extend(
            headers
                .iter()
                .map(|(k, v)| (String::from(*k), String::from(*v))),
        );
        crate::parity::request(&self.address, method, path, &all, Some(body))
    }

    /// Saves a new card. Returns its revision.
    pub(crate) fn save(&self, name: &str, card: &str) -> String {
        let headers = [("If-None-Match", "*"), ("Content-Type", "text/vcard")];
        let saved = self.send("PUT", &format!("{BOOK}{name}"), &headers, card);
        assert_eq!(saved.status, 201, "{}", saved.text);
        saved.headers["etag"].trim_matches('"').to_owned()
    }

    /// The stored card, byte for byte.
    pub(crate) fn card(&self, name: &str) -> String {
        self.send("GET", &format!("{BOOK}{name}"), &[], "").text
    }
}

/// The same contact through REST and MCP, with one refusal.
pub(crate) fn same(f: &Fixture, (rest, agent): &(String, String), name: &str) -> Reply {
    let shown = f.rest(rest, "GET", &format!("{CARDS}/{name}"), None);
    let tool = f.mcp_call(agent, "contacts_get_card", &json!({"card": name}));
    assert!(tool.text.contains(shown.problem()), "{}", tool.text);
    shown
}
