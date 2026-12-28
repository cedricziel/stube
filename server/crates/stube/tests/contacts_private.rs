//! What nobody but its owner learns about a private address book.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/contacts.rs"]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use household::{BOOK, BOOKS, CARDS, PHONE_A, Phone, books, demote, enabled};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::{AccountId, db::sqlx};
use uuid::Uuid;

const SECRET: &str = "Clinic Example";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const INVALID: &str = "urn:stube:problem:validation";

/// One person with a session, an assistant and a phone.
struct Person {
    account: AccountId,
    callers: (String, String),
    phone: Phone,
}

fn fresh() -> String {
    Uuid::now_v7().to_string()
}

/// A book that nobody has.
fn nowhere() -> String {
    format!("stube:contacts:book:{}", fresh())
}

impl Person {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        if account != f.account {
            f.approve_account(account).await;
        }
        let scopes = "core:read contacts:read contacts:write";
        let token = |kind, path| f.token_for(account, kind, scopes, path);
        Self {
            account,
            callers: (token("user", "/api"), token("agent", "/mcp")),
            phone: Phone::new(f, account).await,
        }
    }

    fn rest(&self, f: &Fixture, method: &str, path: &str, revision: &str, body: &Value) -> Reply {
        self.rest_once(f, method, path, revision, body, &fresh())
    }

    fn rest_once(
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
        let body = matches!(method, "POST" | "PUT" | "PATCH").then(|| body.to_string());
        f.rest_with_headers(&self.callers.0, method, path, &headers, body.as_deref())
    }

    fn tool(&self, f: &Fixture, name: &str, input: &Value) -> Reply {
        let mut input = input.clone();
        if !name.starts_with("list") && !name.starts_with("get") {
            input["idempotency_key"] = fresh().into();
        }
        f.mcp_call(&self.callers.1, &format!("contacts_{name}"), &input)
    }

    fn books(&self, f: &Fixture) -> [String; 2] {
        books(f, &self.callers)
    }

    /// Saves a contact. Returns its name in the book and its revision.
    fn create(&self, f: &Fixture, book: &str, name: &str) -> (String, String) {
        let made = self.rest(f, "POST", CARDS, "", &contact(book, name));
        assert_eq!(made.status, 201, "{}", made.text);
        assert_eq!(made.body["book"], book);
        let text = |key: &str| made.body[key].as_str().unwrap().to_owned();
        (text("href"), text("revision"))
    }

    fn read(&self, f: &Fixture, book: &str, href: &str) -> Reply {
        self.rest(f, "GET", &at(href, book), "", &Value::Null)
    }

    /// What this person's list of a book holds, the same through REST and MCP.
    fn list(&self, f: &Fixture, book: &str, q: &str) -> Reply {
        let path = format!("{CARDS}?book={book}&q={q}");
        let listed = self.rest(f, "GET", &path, "", &Value::Null);
        let tool = self.tool(f, "list_cards", &json!({"book": book, "q": q}));
        if listed.status == 200 {
            assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        } else {
            assert!(tool.text.contains(listed.problem()), "{}", tool.text);
        }
        listed
    }
}

fn contact(book: &str, name: &str) -> Value {
    json!({"book": book, "first_name": name, "phones": [{"value": "+1 202 555 0177"}]})
}

fn at(href: &str, book: &str) -> String {
    format!("{CARDS}/{href}?book={book}")
}

async fn set_role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An owner or admin of the household who also runs the server.
async fn role(f: &Fixture, account: AccountId, role: &str) {
    set_role(f, account, role).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin=true WHERE id=$1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An answer without what differs between two requests of the same kind. Only the ID that was
/// asked for is hidden, so that any other one which leaks shows.
fn shape(reply: &Reply, id: &str) -> (u16, String, Vec<String>) {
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

/// Every way to name a contact or a book answers as for one that never existed.
fn assert_same(f: &Fixture, who: &Person, book: &str, href: &str, revision: &str) {
    let (nothing, nobody) = (nowhere(), format!("{}.vcf", fresh()));
    let change = json!({"notes": "Mine"});
    for (method, end) in [
        ("GET", ""),
        ("PATCH", ""),
        ("DELETE", ""),
        ("GET", "/photo"),
    ] {
        // Their book, and the contact's name in the book that the caller has.
        let ask = |book: &str, href: &str| {
            let place = if book.is_empty() {
                String::new()
            } else {
                format!("?book={book}")
            };
            let path = format!("{CARDS}/{href}{end}{place}");
            who.rest(f, method, &path, revision, &change)
        };
        let answer = ask(book, href);
        assert_eq!((answer.status, answer.problem()), (404, NOT_FOUND));
        assert_eq!(shape(&answer, book), shape(&ask(&nothing, href), &nothing));
        let answer = ask("", href);
        assert_eq!(shape(&answer, href), shape(&ask("", &nobody), &nobody));
        assert!(!answer.text.contains(SECRET));
    }
    for (name, input) in [
        ("get_card", json!({})),
        (
            "update_card",
            json!({"revision": revision, "notes": "Mine"}),
        ),
        ("delete_card", json!({"revision": revision})),
    ] {
        let ask = |book: &str, href: &str| {
            let mut input = input.clone();
            input["card"] = href.into();
            if !book.is_empty() {
                input["book"] = book.into();
            }
            who.tool(f, name, &input)
        };
        let answer = ask(book, href);
        assert_eq!(answer.tool_problem()["type"], NOT_FOUND, "{name}");
        assert_eq!(shape(&answer, book), shape(&ask(&nothing, href), &nothing));
        let answer = ask("", href);
        assert_eq!(shape(&answer, href), shape(&ask("", &nobody), &nobody));
        assert!(!answer.text.contains(SECRET), "{name}");
    }
    // The older way to change a number, which knows the shared book only.
    let old = |href: &str| {
        let body = json!({"href": href, "revision": revision, "phone": "1"});
        let rest = who.rest(f, "PUT", &format!("{CARDS}/phone"), "", &body);
        let tool = who.tool(f, "update_phone", &body);
        [shape(&rest, href), shape(&tool, href)]
    };
    assert_eq!(old(href), old(&nobody));
    for path in [CARDS, &format!("{CARDS}?q=0177")] {
        let join = if path.contains('?') { '&' } else { '?' };
        let ask = |book: &str| {
            let path = format!("{path}{join}book={book}");
            who.rest(f, "GET", &path, "", &Value::Null)
        };
        let answer = ask(book);
        assert_eq!(answer.status, 404, "{}", answer.text);
        assert_eq!(shape(&answer, book), shape(&ask(&nothing), &nothing));
    }
    let ask = |book: &str| who.rest(f, "POST", CARDS, "", &contact(book, "Mine"));
    let answer = ask(book);
    assert_eq!(answer.status, 404);
    assert_eq!(shape(&answer, book), shape(&ask(&nothing), &nothing));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_and_admin_find_no_private_contact() {
    // Each with a server of its own, because of the limit for tool calls.
    for role in ["owner", "admin"] {
        finds_nothing(role).await;
    }
}

async fn finds_nothing(given: &str) {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let who = Person::new(&f, f.account).await;
    role(&f, who.account, given).await;
    let [shared, private] = anna.books(&f);
    anna.create(&f, &shared, "Plumber");
    let before = who.list(&f, &shared, "").body;
    let (href, revision) = anna.create(&f, &private, SECRET);
    let mine = anna.read(&f, &private, &href);
    assert_eq!(mine.body["contact"]["first_name"], SECRET);
    assert_eq!(mine.body["book"], private);
    let found = anna.list(&f, &private, "0177");
    assert_eq!(found.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(found.body["items"][0]["book"], private);

    let [same, own] = who.books(&f);
    assert_eq!(same, shared);
    assert_ne!(own, private);
    assert_eq!(who.list(&f, &shared, "").body, before);
    assert_eq!(who.list(&f, &shared, "clinic").body["items"], json!([]));
    assert_eq!(who.list(&f, &own, "").body["items"], json!([]));
    // The ID of the book is in the audit, so an owner and an admin can name it.
    assert_same(&f, &who, &private, &href, &revision);
    let name = format!("{BOOK}{href}");
    let listing = who.phone.send("PROPFIND", BOOK, &[("Depth", "1")], "");
    assert_eq!(listing.status, 207);
    assert!(!listing.text.contains(&href), "{}", listing.text);
    assert_eq!(who.phone.send("GET", &name, &[], "").status, 404);
    let tag = format!("\"{revision}\"");
    let tags = [("If-Match", tag.as_str())];
    let unknown = format!("{BOOK}{}.vcf", fresh());
    let gone = who.phone.send("DELETE", &name, &tags, "");
    let none = who.phone.send("DELETE", &unknown, &tags, "");
    assert_eq!(shape(&gone, "-"), shape(&none, "-"));
    assert_eq!(anna.read(&f, &private, &href).body, mine.body);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_uid_is_free_in_a_private_book() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.account).await;
    let [shared, private] = anna.books(&f);
    let (href, _) = anna.create(&f, &private, SECRET);
    let uid = href.strip_suffix(".vcf").unwrap();
    // The same name and UID as Anna's have in her book.
    let card = PHONE_A
        .lines()
        .map(|line| match line.split_once(':') {
            Some(("UID", _)) => format!("UID:{uid}\r\n"),
            _ => format!("{line}\r\n"),
        })
        .collect::<String>();
    bert.phone.save(&href, &card);
    assert_eq!(bert.phone.card(&href), card);
    let ours = anna.read(&f, &shared, &href);
    assert_eq!(ours.body["contact"]["first_name"], "Ada");
    let mine = anna.read(&f, &private, &href);
    assert_eq!(mine.body["contact"]["first_name"], SECRET);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_household_and_a_guest_reach_no_private_contact() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [_, private] = anna.books(&f);
    let (href, revision) = anna.create(&f, &private, SECRET);
    f.join_other().await;
    let away = f.token("user", "core:read contacts:read", "/api", f.other);
    let denied = f.rest(&away, "GET", &at(&href, &private), None);
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let guest = Person::new(&f, f.account).await;
    demote(&f, f.account).await;
    for (method, path) in [
        ("GET", at(&href, &private)),
        ("DELETE", at(&href, &private)),
        ("GET", format!("{CARDS}/{href}/photo?book={private}")),
        ("GET", format!("{CARDS}?book={private}")),
        ("GET", CARDS.to_owned()),
        ("GET", BOOKS.to_owned()),
    ] {
        let denied = guest.rest(&f, method, &path, &revision, &Value::Null);
        assert_eq!(denied.status, 403, "{}", denied.text);
        assert!(!denied.text.contains(&href));
    }
    let scopes = "core:read contacts:write";
    let writer = f.token_for(anna.account, "user", scopes, "/api");
    let denied = f.rest(&writer, "GET", BOOKS, None);
    assert_eq!(denied.problem(), "urn:stube:problem:forbidden");
    f.stop().await;
}

/// One number from the whole database.
async fn count(f: &Fixture, query: &'static str) -> i64 {
    let pool = f.admin_pool().await;
    let found = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
    pool.close().await;
    found
}

const ALL_CARDS: &str = "SELECT count(*) FROM m_contacts.cards";

fn audit(f: &Fixture, owner: AccountId) -> Vec<Value> {
    let token = f.token_for(owner, "user", "core:read core:admin", "/api");
    let page = f.rest(&token, "GET", "/api/v1/authz/audit?limit=200", None);
    assert_eq!(page.status, 200, "{}", page.text);
    page.body["items"].as_array().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn audit_is_unchanged_when_a_member_starts_using_contacts() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    role(&f, f.account, "owner").await;
    Person::new(&f, f.account).await.books(&f);
    let before = audit(&f, f.account);
    let made = before
        .iter()
        .filter(|entry| entry["object"].as_str().unwrap().contains(":book:"));
    // For every member at once, so neither the entry nor its time tells about one of them.
    assert_eq!(made.count(), 3);
    let [_, private] = anna.books(&f);
    let (href, _) = anna.create(&f, &private, SECRET);
    assert_eq!(anna.read(&f, &private, &href).status, 200);
    assert_eq!(audit(&f, f.account), before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_needs_a_book() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let bert = Person::new(&f, f.account).await;
    let [_, private] = anna.books(&f);
    let mut unnamed = contact("", "Ada");
    unnamed.as_object_mut().unwrap().remove("book");
    let refused = anna.rest(&f, "POST", CARDS, "", &unnamed);
    assert_eq!((refused.status, refused.problem()), (400, INVALID));
    assert_eq!(refused.body["errors"][0]["pointer"], "/book");
    let tool = anna.tool(&f, "create_card", &unnamed);
    assert!(tool.text.contains("book"), "{}", tool.text);
    assert_eq!(count(&f, ALL_CARDS).await, 0);
    let made = anna.tool(&f, "create_card", &contact(&private, "Ada"));
    assert_eq!(made.structured()["book"], private, "{}", made.text);
    let foreign = bert.tool(&f, "create_card", &contact(&private, "Ada"));
    assert_eq!(foreign.tool_problem()["type"], NOT_FOUND);
    assert_eq!(count(&f, ALL_CARDS).await, 1);
    f.stop().await;
}

/// An earlier answer is given again only to someone who still has the book.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_book_ends_repeated_answers() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.books(&f);
    let (href, revision) = anna.create(&f, &shared, "Plumber");
    let change = json!({"notes": "Calls back"});
    let make = || anna.rest_once(&f, "POST", CARDS, "", &contact(&shared, "Baker"), "make");
    let path = at(&href, &shared);
    let edit = || anna.rest_once(&f, "PATCH", &path, &revision, &change, "edit");
    let mut args = contact(&shared, "Miller");
    args["idempotency_key"] = "tool".into();
    let tool = || f.mcp_call(&anna.callers.1, "contacts_create_card", &args);
    let first = [make(), edit()];
    assert_eq!([first[0].status, first[1].status], [201, 200]);
    assert!(make().idempotency_replayed() && edit().idempotency_replayed());
    assert_eq!(tool().structured(), tool().structured());

    set_role(&f, anna.account, "guest").await;
    for again in [make(), edit()] {
        assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    }
    assert_eq!(tool().tool_problem()["type"], NOT_FOUND);
    let own = anna.create(&f, &private, SECRET);
    assert_eq!(anna.read(&f, &private, &own.0).status, 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_write_leaves_no_event_activity_or_search_document() {
    const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
        + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
        + (SELECT count(*) FROM core.search_documents) + (SELECT count(*) FROM core.change_log)";
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let [_, private] = anna.books(&f);
    let before = count(&f, TRACES).await;
    let (href, revision) = anna.create(&f, &private, SECRET);
    let path = at(&href, &private);
    let changed = anna.rest(&f, "PATCH", &path, &revision, &json!({"notes": "Monday"}));
    assert_eq!(changed.status, 200, "{}", changed.text);
    let revision = changed.body["revision"].as_str().unwrap();
    let gone = anna.rest(&f, "DELETE", &path, revision, &Value::Null);
    assert_eq!(gone.status, 204);
    assert_eq!(count(&f, TRACES).await, before);
    f.stop().await;
}
