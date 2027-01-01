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

use household::{BOOK, BOOKS, CARDS, PHONE_A, Phone, books, demote, enabled, set_role};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use std::sync::Arc;
use stube_identity::{clock::SystemClock, tokens::app_passwords::AppPasswords};
use stube_sdk::{AccountId, GlobalId, db::sqlx, events::NewEvent};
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
async fn private_write_leaves_no_event_or_activity_and_one_search_document() {
    const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
        + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
        + (SELECT count(*) FROM core.change_log)";
    const FOUND: &str = "SELECT count(*) FROM core.search_documents WHERE kind='contacts/card'";
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let [_, private] = anna.books(&f);
    let before = count(&f, TRACES).await;
    let (href, revision) = anna.create(&f, &private, SECRET);
    let path = at(&href, &private);
    let changed = anna.rest(&f, "PATCH", &path, &revision, &json!({"notes": "Monday"}));
    assert_eq!(changed.status, 200, "{}", changed.text);
    // Only she finds it, see `contact_search.rs`.
    reaches(&f, FOUND, 1).await;
    let revision = changed.body["revision"].as_str().unwrap();
    let gone = anna.rest(&f, "DELETE", &path, revision, &Value::Null);
    assert_eq!(gone.status, 204);
    assert_eq!(count(&f, FOUND).await, 0);
    assert_eq!(count(&f, TRACES).await, before);
    f.stop().await;
}

const PRIVATE_BOOKS: &str = "SELECT count(*) FROM m_contacts.books WHERE account_id IS NOT NULL";
const LEFT: &str = "SELECT count(*) FROM m_contacts.books WHERE left_at IS NOT NULL";

async fn publish(f: &Fixture, type_: &str, account: AccountId) {
    let subject = GlobalId::from_parts("core", "account", account.uuid()).unwrap();
    let data = json!({"account": subject.to_string()}).to_string();
    let mut tx = f.db().instance_tx().await.unwrap();
    let event = NewEvent::new(format!("dev.stube.core.{type_}"), subject, data);
    stube_jobs::events::publish_instance(&mut tx, f.home, event)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Waits until the query answers with the number.
async fn reaches(f: &Fixture, query: &'static str, wanted: i64) {
    for _ in 0..200 {
        if count(f, query).await == wanted {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(count(f, query).await, wanted, "{query}");
}

async fn join(f: &Fixture, account: AccountId, role: &str) {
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

/// Anna's private and shared contact, after she left. With each its name and revision.
struct Left {
    anna: Person,
    owner: Person,
    shared: String,
    private: String,
    mine: (String, String),
    ours: (String, String),
}

async fn left(f: &Fixture) -> Left {
    let anna = Person::new(f, f.new_member().await).await;
    let owner = Person::new(f, f.account).await;
    role(f, f.account, "owner").await;
    let [shared, private] = anna.books(f);
    let mine = anna.create(f, &private, SECRET);
    let ours = anna.create(f, &shared, "Plumber");
    f.leave_home(anna.account).await;
    publish(f, "membership.removed", anna.account).await;
    reaches(f, LEFT, 1).await;
    Left {
        anna,
        owner,
        shared,
        private,
        mine,
        ours,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removed_member_and_owner_get_nothing() {
    let f = enabled().await;
    let all = left(&f).await;
    let (href, revision) = &all.mine;
    for path in [BOOKS.to_owned(), at(href, &all.private)] {
        let denied = all.anna.rest(&f, "GET", &path, "", &Value::Null);
        assert!(matches!(denied.status, 401 | 403), "{}", denied.text);
        assert!(!denied.text.contains(SECRET));
    }
    let tool = all.anna.tool(&f, "list_books", &json!({}));
    assert!(!tool.text.contains(&all.private), "{}", tool.text);
    let phone = all.anna.phone.send("PROPFIND", BOOK, &[], "");
    assert!(matches!(phone.status, 401 | 403));
    assert_same(&f, &all.owner, &all.private, href, revision);
    assert!(!all.owner.books(&f).contains(&all.private));
    let ours = all.owner.read(&f, &all.shared, &all.ours.0);
    assert_eq!(ours.body["contact"]["first_name"], "Plumber");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn returning_member_finds_their_contacts() {
    let f = enabled().await;
    let all = left(&f).await;
    let href = &all.mine.0;
    // As a guest first: the private book is theirs in any role.
    join(&f, all.anna.account, "guest").await;
    reaches(&f, LEFT, 0).await;
    let read = all.anna.read(&f, &all.private, href);
    assert_eq!(read.body["contact"]["first_name"], SECRET, "{}", read.text);
    set_role(&f, all.anna.account, "member").await;
    publish(&f, "membership.updated", all.anna.account).await;
    // A repeated and late event changes nothing.
    publish(&f, "membership.removed", all.anna.account).await;
    assert_eq!(all.anna.books(&f), [all.shared, all.private.clone()]);
    assert_eq!(all.anna.read(&f, &all.private, href).status, 200);
    assert_eq!(all.owner.read(&f, &all.private, href).status, 404);
    assert_eq!(count(&f, PRIVATE_BOOKS).await, 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_account_leaves_no_private_contact() {
    let f = enabled().await;
    let all = left(&f).await;
    assert_eq!(count(&f, ALL_CARDS).await, 2);
    // Also while Contacts is off: this event comes once.
    switch(&f, "contacts", false).await;
    publish(&f, "account.deleted", all.anna.account).await;
    reaches(&f, ALL_CARDS, 1).await;
    assert_eq!(count(&f, PRIVATE_BOOKS).await, 1);
    let held = "SELECT count(*) FROM core.authz_held_tuples";
    assert_eq!(count(&f, held).await, 0);
    let kept = "SELECT count(*) FROM m_contacts.cards WHERE book_id IS NULL";
    assert_eq!(count(&f, kept).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_keeps_their_private_book_only() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.books(&f);
    let (mine, revision) = anna.create(&f, &private, SECRET);
    let (ours, theirs) = anna.create(&f, &shared, "Plumber");
    set_role(&f, anna.account, "guest").await;

    let listed = anna.rest(&f, "GET", BOOKS, "", &Value::Null);
    let only = json!({"items": [{"id": private, "kind": "private",
                                "name": "Private", "contacts": 1,
                                "can_change": true, "seen_by": "you"}]});
    assert_eq!(listed.body, only);
    let tool = anna.tool(&f, "list_books", &json!({}));
    assert_eq!(tool.structured(), &only);
    let listed = anna.list(&f, &private, "");
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    let change = json!({"notes": "Monday"});
    let changed = anna.rest(&f, "PATCH", &at(&mine, &private), &revision, &change);
    assert_eq!(changed.status, 200, "{}", changed.text);
    anna.create(&f, &private, "Another");

    // Without a name it is the shared book, and that is not for guests.
    let list = anna.rest(&f, "GET", CARDS, "", &Value::Null);
    assert_eq!(list.problem(), "urn:stube:problem:forbidden");
    let list = anna.tool(&f, "list_cards", &json!({}));
    assert_eq!(list.tool_problem()["status"], 403, "{}", list.text);
    let old = json!({"href": ours, "revision": theirs, "phone": "1"});
    let old = anna.rest(&f, "PUT", &format!("{CARDS}/phone"), "", &old);
    assert_eq!(old.status, 403, "{}", old.text);
    let named = anna.read(&f, &shared, &ours);
    assert_eq!(shape(&named, &shared), {
        let nothing = nowhere();
        shape(&anna.read(&f, &nothing, &ours), &nothing)
    });
    let made = anna.rest(&f, "POST", CARDS, "", &contact(&shared, "Baker"));
    assert_eq!(made.status, 404);

    assert_eq!(found(&anna.phone), [PRIVATE]);
    let name = format!("{BOOK}{ours}");
    for (method, path) in [
        ("PROPFIND", BOOK),
        ("REPORT", BOOK),
        ("GET", &name),
        ("PUT", &name),
        ("DELETE", &name),
    ] {
        let denied = anna.phone.send(method, path, &NEW, PHONE_A);
        assert_eq!((denied.status, denied.text.as_str()), (403, ""), "{method}");
        assert!(!denied.headers.contains_key("etag"));
    }

    set_role(&f, anna.account, "member").await;
    publish(&f, "membership.updated", anna.account).await;
    assert_eq!(anna.books(&f), [shared, private.clone()]);
    assert_eq!(anna.read(&f, &private, &mine).status, 200);
    f.stop().await;
}

async fn switch(f: &Fixture, module: &'static str, on: bool) {
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.household_modules (household_id,module_id,enabled,updated_by)
         VALUES ($1,$2,$3,$4)
         ON CONFLICT (household_id,module_id) DO UPDATE SET enabled=$3",
    )
    .bind(f.home)
    .bind(module)
    .bind(on)
    .bind(f.account)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    // The server keeps for 5 seconds what a job asked before this, and a real switch would
    // have told it.
    let token = f.token("user", "core:read", "/api", f.home);
    let mut tries = 0;
    loop {
        let modules = f.rest(&token, "GET", "/api/v1/household/modules", None);
        // Someone who does not belong there any more cannot ask.
        let Some(items) = modules.body["items"].as_array() else {
            return;
        };
        let is_on = |item: &Value| item["id"] == module && item["enabled"] == true;
        if items.iter().any(is_on) == on {
            return;
        }
        tries += 1;
        assert!(tries < 120, "the server never saw the switch of {module}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Both modules handle the same membership events, each with its own data.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calendar_and_contacts_work_without_each_other() {
    const CALENDARS: &str = "/api/calendar/v1/calendars";
    let f = Fixture::with_modules(vec![
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_calendar::Calendar::default()),
    ])
    .await;
    let account = f.new_member().await;
    f.approve_account(account).await;
    let scopes = "core:read contacts:read contacts:write calendar:read calendar:write";
    let token = f.token_for(account, "user", scopes, "/api");
    let own = |path: &str| {
        let listed = f.rest(&token, "GET", path, None);
        let items = listed.body["items"].as_array().cloned();
        items.map(|items| items[1]["id"].as_str().unwrap().to_owned())
    };
    switch(&f, "calendar", true).await;
    let (book, calendar) = (own(BOOKS), own(CALENDARS));
    assert!(book.is_some() && calendar.is_some());
    for (off, on, path, wanted) in [
        ("calendar", "contacts", BOOKS, &book),
        ("contacts", "calendar", CALENDARS, &calendar),
    ] {
        switch(&f, on, true).await;
        switch(&f, off, false).await;
        assert_eq!(&own(path), wanted, "{off} is off");
        f.leave_home(account).await;
        publish(&f, "membership.removed", account).await;
        let gone = match on {
            "contacts" => LEFT,
            _ => "SELECT count(*) FROM m_calendar.calendars WHERE left_at IS NOT NULL",
        };
        reaches(&f, gone, 1).await;
        join(&f, account, "member").await;
        reaches(&f, gone, 0).await;
        assert_eq!(&own(path), wanted, "{off} is off");
    }
    f.stop().await;
}

/// The core indexes again by itself after an upgrade. That is its own work: it announces no
/// such run and answers nobody about one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runs_the_core_starts_are_not_announced() {
    const EVENTS: &str = "SELECT count(*) FROM core.events";
    const REBUILT: &str = "SELECT count(DISTINCT kind) FROM core.search_reindex_runs
        WHERE state='completed' AND kind IN ('calendar/event','contacts/card')";
    let f = Fixture::with_modules(vec![
        Box::new(stube_contacts::Contacts::default()),
        Box::new(stube_calendar::Calendar::default()),
    ])
    .await;
    let anna = f.new_member().await;
    f.approve_account(anna).await;
    role(&f, f.account, "owner").await;
    switch(&f, "calendar", true).await;
    let scopes = "core:read contacts:read contacts:write calendar:read calendar:write";
    let token = f.token_for(anna, "user", scopes, "/api");
    let own = |path: &str| {
        let listed = f.rest(&token, "GET", path, None);
        listed.body["items"][1]["id"].as_str().unwrap().to_owned()
    };
    let card = contact(&own(BOOKS), SECRET);
    let at = |time| json!({"date_time": time, "time_zone": "Europe/Berlin"});
    let event = json!({
        "calendar": own("/api/calendar/v1/calendars"), "title": SECRET,
        "start": at("2027-03-23T10:00:00"), "end": at("2027-03-23T11:00:00"),
    });
    for (path, entry) in [(CARDS, card), ("/api/calendar/v1/events", event)] {
        let made = f.rest_with_idempotency(&token, "POST", path, Some(entry), &fresh());
        assert_eq!(made.status, 201, "{}", made.text);
    }
    let documents = "SELECT count(*) FROM core.search_documents";
    reaches(&f, documents, 2).await;
    let manager = f.token("user", "core:read core:write core:admin", "/api", f.home);
    let seen = || {
        [
            ("/api/v1/activity", "orderedItems"),
            ("/api/v1/search?mode=lexical&query=clinic", "items"),
        ]
        .map(|(path, items)| {
            let answer = f.rest(&manager, "GET", path, None);
            assert_eq!(answer.status, 200, "{}", answer.text);
            answer.body[items].clone()
        })
    };
    let before = seen();
    assert_eq!(before, [json!([]), json!([])]);

    f.admin_sql(&[
        "DELETE FROM core.search_source_versions WHERE kind IN ('calendar/event','contacts/card')",
        "UPDATE core.job_schedules SET next_run_at=now() WHERE name='core.search-versions'",
    ])
    .await;
    reaches(&f, REBUILT, 2).await;
    assert_eq!(count(&f, EVENTS).await, 0);
    assert_eq!(seen(), before);

    let pool = f.admin_pool().await;
    let runs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM core.search_reindex_runs")
        .fetch_all(&pool)
        .await
        .unwrap();
    let state = |id: &str| {
        let path = format!("/api/v1/search/reindex/{id}");
        f.rest(&manager, "GET", &path, None)
    };
    for run in runs {
        let run = run.to_string();
        assert_eq!(shape(&state(&run), &run), {
            let nothing = fresh();
            shape(&state(&nothing), &nothing)
        });
        assert_eq!(state(&run).problem(), NOT_FOUND);
    }

    // A run that a person starts is announced, with the run and its type.
    let path = "/api/v1/search/reindex";
    let input = json!({"type": "contacts/card"});
    let started = f.rest_with_idempotency(&manager, "POST", path, Some(input), &fresh());
    assert_eq!(started.status, 202, "{}", started.text);
    reaches(&f, EVENTS, 1).await;
    let run = started.body["id"].as_str().unwrap();
    assert_eq!(state(run).body["state"], "completed");
    let data: String = sqlx::query_scalar("SELECT (envelope->'data')::text FROM core.events")
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    let data: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        data,
        json!({"id": started.body["id"], "kind": "contacts/card"})
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_contact_is_named_in_the_language_of_the_reader() {
    const GERMAN: &str = "Nicht lesbarer Kontakt";
    const ENGLISH: &str = "Unreadable contact";
    const FOUND: &str = "SELECT count(*) FROM core.search_documents WHERE kind='contacts/card'";
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let [_, private] = anna.books(&f);
    anna.create(&f, &private, SECRET);
    reaches(&f, FOUND, 1).await;
    f.admin_sql(&["UPDATE m_contacts.cards SET payload='no card', summary=NULL"])
        .await;
    let path = format!("{CARDS}?book={private}");
    let listed = |asked: Option<&str>| {
        let headers: Vec<_> = asked
            .map(|asked| ("Accept-Language", asked.to_owned()))
            .into_iter()
            .collect();
        let answer = f.rest_with_headers(&anna.callers.0, "GET", &path, &headers, None);
        assert_eq!(answer.status, 200, "{}", answer.text);
        let vary = answer.headers.get("vary").unwrap().to_ascii_lowercase();
        assert!(vary.contains("accept-language"), "{vary}");
        answer.body["items"][0]["name"].as_str().unwrap().to_owned()
    };
    // The account follows the device.
    assert_eq!(listed(None), ENGLISH);
    assert_eq!(listed(Some("de-AT,en;q=0.5")), GERMAN);
    // The search still knows the contact by its name from before. It has no headers.
    let scopes = "core:read contacts:read";
    let token = f.token_for(anna.account, "user", scopes, "/api");
    let searched = || {
        let path = "/api/v1/search?mode=lexical&query=clinic";
        let answer = f.rest(&token, "GET", path, None);
        answer.body["items"][0]["title"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(searched(), ENGLISH);

    // A choice counts at once, whatever the device asks for.
    f.admin_sql(&["UPDATE core.accounts SET language='de-x-formal'"])
        .await;
    assert_eq!(listed(Some("en")), GERMAN);
    assert_eq!(searched(), GERMAN);
    // An assistant gets the stored English, as it does in notices.
    let tool = anna.tool(&f, "list_cards", &json!({"book": private}));
    assert_eq!(tool.structured()["items"][0]["name"], ENGLISH);
    f.admin_sql(&["UPDATE core.accounts SET language='en'"])
        .await;
    assert_eq!(listed(Some("de")), ENGLISH);
    f.stop().await;
}

const HOME: &str = "/dav/contacts/";
const PRIVATE: &str = "/dav/contacts/private/";
const VCARD: (&str, &str) = ("Content-Type", "text/vcard");
const NEW: [(&str, &str); 2] = [("If-None-Match", "*"), VCARD];

/// A phone's question for one contact.
fn multiget(path: &str, attributes: &str) -> String {
    format!(
        r#"<C:addressbook-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav"><D:prop><D:getetag/><C:address-data{attributes}/></D:prop><D:href>{path}</D:href></C:addressbook-multiget>"#
    )
}

/// The addresses of the books that a phone finds under the account's home.
fn found(phone: &Phone) -> Vec<&'static str> {
    let home = phone.send("PROPFIND", HOME, &[("Depth", "1")], "");
    assert_eq!(home.status, 207, "{}", home.text);
    [(BOOK, "Household"), (PRIVATE, "Private")]
        .into_iter()
        .filter(|(path, name)| {
            let listed = home.text.contains(&format!("<D:href>{path}</D:href>"));
            let name = format!("<D:displayname>{name}</D:displayname>");
            assert_eq!(listed, home.text.contains(&name), "{}", home.text);
            listed
        })
        .map(|(path, _)| path)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_finds_both_books() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let phone = &anna.phone;
    assert_eq!(found(phone), [BOOK, PRIVATE]);

    let source = PHONE_A.replace("FN:", &format!("FN:{SECRET} "));
    let mine = format!("{PRIVATE}ada.vcf");
    let ours = format!("{BOOK}ada.vcf");
    let made = phone.send("PUT", &mine, &NEW, &source);
    assert_eq!(made.status, 201, "{}", made.text);
    // The same name and UID are free in the other book.
    assert_eq!(phone.send("PUT", &ours, &NEW, PHONE_A).status, 201);
    let [shared, private] = anna.books(&f);
    for (book, path, stored, count) in [
        (&private, &mine, source.as_str(), 1),
        (&shared, &ours, PHONE_A, 0),
    ] {
        assert_eq!(
            anna.list(&f, book, "").body["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let clinic = anna.list(&f, book, "clinic").body;
        assert_eq!(clinic["items"].as_array().unwrap().len(), count);
        let collection = path.strip_suffix("ada.vcf").unwrap();
        assert_eq!(phone.send("GET", path, &[], "").text, stored);
        let listing = phone.send("PROPFIND", collection, &[("Depth", "1")], "");
        assert_eq!(listing.text.matches("ada.vcf").count(), 1);
        assert!(listing.text.contains(path), "{}", listing.text);
        let report = phone.send("REPORT", collection, &[], &multiget(path, ""));
        assert_eq!(report.status, 207, "{}", report.text);
        assert_eq!(report.text.contains(SECRET), count == 1);
        let other = if *path == mine { &ours } else { &mine };
        let other = phone.send("REPORT", collection, &[], &multiget(other, ""));
        assert_eq!(other.status, 400);
        // Names the contact with this UID in the same book.
        let twice = phone.send("PUT", &format!("{collection}twice.vcf"), &NEW, stored);
        assert_eq!(twice.status, 403);
        assert!(twice.text.contains(&format!("<D:href>{path}</D:href>")));
    }
    let edit = [("If-Match", made.headers["etag"].as_str()), VCARD];
    let saved = phone.send(
        "PUT",
        &mine,
        &edit,
        &source.replace("Clinic", "Late clinic"),
    );
    assert_eq!(saved.status, 204, "{}", saved.text);
    assert_eq!(phone.send("GET", &ours, &[], "").text, PHONE_A);
    let tag = [("If-Match", saved.headers["etag"].as_str())];
    assert_eq!(phone.send("DELETE", &mine, &tag, "").status, 204);
    assert_eq!(phone.send("GET", &mine, &[], "").status, 404);
    assert_eq!(phone.send("GET", &ours, &[], "").status, 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn same_address_shows_each_member_their_own() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let admin = Person::new(&f, f.new_member().await).await;
    let guest = Person::new(&f, f.new_member().await).await;
    let source = PHONE_A.replace("FN:", &format!("FN:{SECRET} "));
    let path = format!("{PRIVATE}ada.vcf");
    let made = anna.phone.send("PUT", &path, &NEW, &source);
    assert_eq!(made.status, 201);
    let tag = made.headers["etag"].as_str();
    role(&f, owner.account, "owner").await;
    role(&f, admin.account, "admin").await;
    // A guest keeps a private address book but gets no new one. Without this, it depends on
    // when the search job ran whether this guest has one.
    guest.books(&f);
    set_role(&f, guest.account, "guest").await;

    let unknown = format!("{PRIVATE}unknown.vcf");
    for other in [&owner, &admin, &guest] {
        let phone = &other.phone;
        for (method, headers) in [
            ("GET", vec![]),
            ("HEAD", vec![]),
            ("PROPFIND", vec![("Depth", "0")]),
            ("PUT", vec![("If-Match", tag), VCARD]),
            ("DELETE", vec![("If-Match", tag)]),
        ] {
            let body = if method == "PUT" { PHONE_A } else { "" };
            let taken = phone.send(method, &path, &headers, body);
            let free = phone.send(method, &unknown, &headers, body);
            let answers = format!(
                "{method} answered {} {:?} for a taken address and {} {:?} for a free one",
                taken.status, taken.text, free.status, free.text
            );
            assert_eq!(shape(&taken, "-"), shape(&free, "-"), "{answers}");
            assert!(matches!(taken.status, 404 | 412), "{answers}");
        }
        let listing = phone.send("PROPFIND", PRIVATE, &[("Depth", "1")], "");
        assert!(!listing.text.contains(".vcf"), "{}", listing.text);
        let report = phone.send("REPORT", PRIVATE, &[], &multiget(&path, ""));
        assert_eq!(report.status, 207, "{}", report.text);
        assert!(!report.text.contains("getetag"), "{}", report.text);
        assert!(!report.text.contains(SECRET), "{}", report.text);
        // Nothing says that somebody else has this name and UID.
        assert_eq!(phone.send("PUT", &path, &NEW, PHONE_A).status, 201);
        assert_eq!(phone.send("GET", &path, &[], "").text, PHONE_A);
    }
    assert_eq!(found(&guest.phone), [PRIVATE]);
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, source);

    demote(&f, guest.account).await;
    for path in [HOME, PRIVATE, &path, &unknown, BOOK] {
        let denied = guest.phone.send("PROPFIND", path, &[("Depth", "1")], "");
        assert_eq!((denied.status, denied.text.as_str()), (403, ""));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoked_password_opens_neither_book() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let path = format!("{PRIVATE}ada.vcf");
    assert_eq!(anna.phone.send("PUT", &path, &NEW, PHONE_A).status, 201);
    let passwords = AppPasswords::new(f.db().clone(), Arc::new(SystemClock));
    for password in passwords.list(anna.account).await.unwrap() {
        passwords.revoke(anna.account, password.id).await.unwrap();
    }
    for path in [HOME, BOOK, PRIVATE, &path] {
        let denied = anna.phone.send("PROPFIND", path, &[("Depth", "1")], "");
        assert_eq!(denied.status, 401);
        assert!(!denied.text.contains(PRIVATE));
        assert!(!denied.headers.contains_key("etag"));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn household_book_keeps_its_address() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let anna = Person::new(&f, f.new_member().await).await;
    let revision = phone.save("ada.vcf", PHONE_A);
    let before = phone.send("PROPFIND", BOOK, &[("Depth", "1")], "");
    let [_, private] = anna.books(&f);
    anna.create(&f, &private, SECRET);

    let after = phone.send("PROPFIND", BOOK, &[("Depth", "1")], "");
    assert_eq!(after.text, before.text);
    assert!(
        after
            .text
            .contains("<D:displayname>Household</D:displayname>")
    );
    assert!(after.text.contains(&revision));
    let tag = format!("\"{revision}\"");
    let path = format!("{BOOK}ada.vcf");
    let unchanged = phone.send("GET", &path, &[("If-None-Match", &tag)], "");
    assert_eq!(unchanged.status, 304);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_with_another_version_learns_why_it_is_refused() {
    const REFUSED: &str = "<C:supported-address-data/>";
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    for book in [BOOK, PRIVATE] {
        let path = format!("{book}ada.vcf");
        for version in ["4.0", "2.1"] {
            let card = PHONE_A.replace("VERSION:3.0", &format!("VERSION:{version}"));
            let refused = anna.phone.send("PUT", &path, &NEW, &card);
            assert_eq!(refused.status, 403);
            assert!(refused.text.contains(REFUSED), "{}", refused.text);
        }
        let broken = anna.phone.send("PUT", &path, &NEW, "BEGIN:VCARD");
        assert!(broken.text.contains("valid-address-data"));
        assert_eq!(anna.phone.send("PUT", &path, &NEW, PHONE_A).status, 201);
        for (attributes, status) in [
            (r#" content-type="text/vcard" version="4.0""#, 403),
            (r#" content-type="application/vcard+json""#, 403),
            (r#" content-type="text/vcard" version="3.0""#, 207),
        ] {
            let asked = multiget(&path, attributes);
            let report = anna.phone.send("REPORT", book, &[], &asked);
            assert_eq!(report.status, status, "{}", report.text);
            assert_eq!(report.text.contains(REFUSED), status == 403);
        }
    }
    f.stop().await;
}

const MOVE: &str = "contacts_move_card";
const CONFLICT: &str = "urn:stube:problem:conflict";
const STALE: &str = "urn:stube:problem:precondition-failed";

/// One contact in one revision.
struct Shown {
    book: String,
    href: String,
    revision: String,
}

impl Shown {
    fn of(answer: &Value) -> Self {
        let text = |key: &str| answer[key].as_str().unwrap().to_owned();
        Self {
            book: text("book"),
            href: text("href"),
            revision: text("revision"),
        }
    }

    fn args(&self, to: &str, key: &str) -> Value {
        json!({"card": self.href, "book": self.book, "revision": self.revision, "to": to,
               "idempotency_key": key})
    }
}

fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

impl Person {
    fn save(&self, f: &Fixture, book: &str, name: &str) -> Shown {
        let (href, revision) = self.create(f, book, name);
        Shown {
            book: book.to_owned(),
            href,
            revision,
        }
    }

    fn move_by_rest(&self, f: &Fixture, card: &Shown, to: &str, key: &str) -> Reply {
        let path = format!("{CARDS}/{}/move?book={}", card.href, card.book);
        self.rest_once(f, "POST", &path, &card.revision, &json!({"to": to}), key)
    }

    /// What the assistant asks before it moves a contact.
    fn asked(&self, f: &Fixture, args: &Value) -> Reply {
        f.mcp_call_as(&self.callers.1, MOVE, args, &json!({"elicitation": {}}))
    }

    /// Moves through the assistant, with an answer to its question.
    fn move_by_tool(&self, f: &Fixture, args: &Value, answer: &Value) -> Reply {
        self.answer(f, args, self.asked(f, args), answer)
    }

    fn answer(&self, f: &Fixture, args: &Value, asked: Reply, answer: &Value) -> Reply {
        let state = &asked.body["result"]["requestState"];
        if state.is_null() {
            return asked;
        }
        let params = json!({"arguments": args, "requestState": state,
                            "inputResponses": {"confirm": answer}});
        f.mcp_call_params(&self.callers.1, MOVE, params, &json!({"elicitation": {}}))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn move_card_parity() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    let [shared, private] = anna.books(&f);
    // With lines that Stube does not know.
    let made = anna
        .phone
        .send("PUT", &format!("{PRIVATE}ada.vcf"), &NEW, PHONE_A);
    let mine = Shown {
        book: private.clone(),
        href: "ada.vcf".into(),
        revision: made.headers["etag"].trim_matches('"').into(),
    };

    let public = anna.move_by_rest(&f, &mine, &shared, "there");
    assert_eq!(public.status, 200, "{}", public.text);
    let there = Shown::of(&public.body);
    assert_eq!(there.book, shared);
    assert_eq!(public.headers["etag"], format!("\"{}\"", there.revision));
    assert_ne!(there.href, mine.href);
    assert_eq!(ben.phone.card(&there.href), PHONE_A);
    let seen = ben.read(&f, &shared, &there.href);
    assert_eq!(seen.body["revision"], there.revision);

    let back = anna.move_by_tool(&f, &there.args(&private, "back"), &yes());
    let here = Shown::of(back.structured());
    assert_eq!(here.book, private);
    let path = format!("{PRIVATE}{}", here.href);
    assert_eq!(anna.phone.send("GET", &path, &[], "").text, PHONE_A);
    assert_eq!(ben.read(&f, &shared, &there.href).status, 404);

    // The other book holds a contact with the same UID.
    anna.phone.save("same.vcf", PHONE_A);
    let old = Shown {
        revision: fresh(),
        ..Shown::of(back.structured())
    };
    for (card, to, status, problem) in [
        (&here, &shared, 409, CONFLICT),
        (&old, &shared, 412, STALE),
        (&here, &private, 400, INVALID),
    ] {
        let rest = anna.move_by_rest(&f, card, to, &fresh());
        assert_eq!((rest.status, rest.problem()), (status, problem));
        let tool = anna.move_by_tool(&f, &card.args(to, &fresh()), &yes());
        assert!(tool.text.contains(problem), "{}", tool.text);
    }
    let path = format!("{CARDS}/{}/move?book={private}", here.href);
    let body = json!({"to": shared});
    let unnamed = anna.rest(&f, "POST", &path, "", &body);
    assert_eq!((unnamed.status, unnamed.problem()), (400, INVALID));
    assert_eq!(anna.read(&f, &private, &here.href).status, 200);
    assert_eq!(count(&f, ALL_CARDS).await, 2);

    let scopes = "core:read contacts:write";
    let writer = Person {
        callers: (
            f.token_for(anna.account, "user", scopes, "/api"),
            f.token_for(anna.account, "agent", scopes, "/mcp"),
        ),
        ..anna
    };
    let rest = writer.move_by_rest(&f, &here, &shared, "writer");
    assert_eq!(rest.status, 403, "{}", rest.text);
    let args = here.args(&shared, "assistant");
    let asked = writer.asked(&f, &args);
    // The sealed state can hold any letters.
    let mut said = asked.body.clone();
    assert!(said["result"]["requestState"].take().is_string());
    assert!(!said.to_string().contains("Ada"), "{said}");
    let tool = writer.answer(&f, &args, asked, &yes());
    assert!(tool.text.contains("\"status\":403"), "{}", tool.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moved_card_has_no_old_name() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.account).await;
    let [shared, private] = anna.books(&f);
    let old = anna.save(&f, &shared, SECRET);
    assert_eq!(ben.read(&f, &shared, &old.href).status, 200);
    let new = Shown::of(&anna.move_by_rest(&f, &old, &private, "mine").body);

    for (who, href) in [(&anna, &old.href), (&ben, &old.href), (&ben, &new.href)] {
        let unknown = format!("{}.vcf", fresh());
        let gone = who.read(&f, &shared, href);
        let none = who.read(&f, &shared, &unknown);
        assert_eq!(gone.status, 404);
        assert_eq!(shape(&gone, href), shape(&none, &unknown));
        let gone = who.phone.send("GET", &format!("{BOOK}{href}"), &[], "");
        assert_eq!(gone.status, 404);
    }
    // Naming the private book with either name says nothing to the others.
    assert_same(&f, &ben, &private, &new.href, &new.revision);
    assert_eq!(ben.list(&f, &shared, "clinic").body["items"], json!([]));
    for phone in [&anna.phone, &ben.phone] {
        let listing = phone.send("PROPFIND", BOOK, &[("Depth", "1")], "");
        assert!(!listing.text.contains(".vcf"), "{}", listing.text);
    }
    let own = format!("{PRIVATE}{}", new.href);
    assert_eq!(anna.phone.send("GET", &own, &[], "").status, 200);
    assert_eq!(ben.phone.send("GET", &own, &[], "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn move_into_a_foreign_book_is_not_found() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    let guest = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.books(&f);
    let mine = anna.save(&f, &private, SECRET);
    let ours = anna.save(&f, &shared, "Plumber");
    let own = guest.save(&f, &guest.books(&f)[1], "Their own");
    role(&f, owner.account, "owner").await;
    set_role(&f, guest.account, "guest").await;
    let of_owner = owner.books(&f)[1].clone();
    let nothing = nowhere();

    // Somebody else's contact, their book, and for a guest the household's.
    for (who, card, to) in [
        (&owner, &mine, &shared),
        (&owner, &mine, &of_owner),
        (&owner, &ours, &private),
        (&anna, &mine, &of_owner),
        (&guest, &mine, &private),
        (&guest, &ours, &private),
        (&guest, &own, &shared),
    ] {
        let denied = who.move_by_rest(&f, card, to, &fresh());
        assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
        let none = who.move_by_rest(&f, card, &nothing, &fresh());
        assert_eq!(shape(&denied, &card.href), shape(&none, &card.href));
        let args = card.args(to, &fresh());
        // Neither the contact nor what kind of book it is.
        let asked = who.asked(&f, &args);
        if card.href == mine.href {
            let knows = who.account == anna.account;
            assert_eq!(asked.text.contains(SECRET), knows, "{}", asked.text);
        }
        if *to == private || *to == of_owner && who.account == anna.account {
            assert!(asked.text.contains("To another book"), "{}", asked.text);
        }
        let tool = who.answer(&f, &args, asked, &yes());
        assert!(tool.text.contains(NOT_FOUND), "{}", tool.text);
    }
    f.join_other().await;
    let scopes = "core:read contacts:read contacts:write";
    let away = Person {
        callers: (f.token("user", scopes, "/api", f.other), String::new()),
        ..owner
    };
    let denied = away.move_by_rest(&f, &mine, &shared, &fresh());
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let kept = anna.read(&f, &private, &mine.href);
    assert_eq!(kept.body["revision"], mine.revision);
    let kept = anna.read(&f, &shared, &ours.href);
    assert_eq!(kept.body["revision"], ours.revision);
    assert_eq!(count(&f, ALL_CARDS).await, 3);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_move_makes_one_contact() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.books(&f);
    let clinic = anna.save(&f, &private, SECRET);
    let first = anna.move_by_rest(&f, &clinic, &shared, "once");
    let again = anna.move_by_rest(&f, &clinic, &shared, "once");
    assert!(again.idempotency_replayed());
    assert_eq!((again.status, &again.body), (200, &first.body));

    let other = anna.save(&f, &private, "Dentist");
    let args = other.args(&shared, "twice");
    let first = anna.move_by_tool(&f, &args, &yes());
    let again = anna.move_by_tool(&f, &args, &yes());
    assert_eq!(first.structured(), again.structured(), "{}", again.text);
    assert_eq!(count(&f, ALL_CARDS).await, 2);

    // The earlier answer names a contact that a guest can no longer see.
    set_role(&f, anna.account, "guest").await;
    let again = anna.move_by_rest(&f, &clinic, &shared, "once");
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    let again = anna.move_by_tool(&f, &args, &yes());
    assert!(again.text.contains(NOT_FOUND), "{}", again.text);
    f.stop().await;
}

/// Also with the approval to change things unattended, which the fixture gives.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn assistant_asks_before_every_move() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let [shared, private] = anna.books(&f);
    let mine = anna.save(&f, &private, SECRET);
    let args = mine.args(&shared, "move");
    let refused = f.mcp_call(&anna.callers.1, MOVE, &args);
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(refused.text.contains(required), "{}", refused.text);
    let asked = anna.asked(&f, &args);
    let question = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    let question = question.as_str().unwrap();
    let start = format!(
        "Move a contact to another address book: \"To Household, seen by all but guests: {SECRET}\""
    );
    assert!(question.starts_with(&start), "{question}");
    let no = anna.move_by_tool(&f, &args, &json!({"action": "decline"}));
    let declined = "urn:stube:problem:mcp:confirmation-declined";
    assert!(no.text.contains(declined), "{}", no.text);
    assert_eq!(anna.read(&f, &private, &mine.href).status, 200);

    let answer = anna.move_by_tool(&f, &args, &yes());
    let there = Shown::of(answer.structured());
    let asked = anna.asked(&f, &there.args(&private, "back"));
    let start = format!("To Private, seen only by you: {SECRET}");
    assert!(asked.text.contains(&start), "{}", asked.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_list_holds_all_books_of_the_caller() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.account).await;
    role(&f, owner.account, "owner").await;
    let [shared, private] = anna.books(&f);
    // The same contact with the same name in both, as two phones would save it.
    for path in [BOOK, PRIVATE] {
        let path = format!("{path}ada.vcf");
        assert_eq!(anna.phone.send("PUT", &path, &NEW, PHONE_A).status, 201);
    }
    anna.create(&f, &private, SECRET);
    let books = |listed: &Reply| -> Vec<String> {
        let items = listed.body["items"].as_array().unwrap();
        let book = |item: &Value| item["book"].as_str().unwrap().to_owned();
        items.iter().map(book).collect()
    };
    let mut both = books(&anna.list(&f, "all", "ada"));
    both.sort();
    let mut wanted = [shared.clone(), private.clone()];
    wanted.sort();
    assert_eq!(both, wanted);
    let whole = anna.list(&f, "all", "").body["items"].clone();
    assert_eq!(whole.as_array().unwrap().len(), 3);
    // A page may end between the two.
    let mut found = Vec::new();
    let mut cursor = String::new();
    loop {
        let path = format!("{CARDS}?book=all&limit=1{cursor}");
        let page = anna.rest(&f, "GET", &path, "", &Value::Null);
        found.extend(page.body["items"].as_array().unwrap().clone());
        let Some(next) = page.body["next_cursor"].as_str() else {
            break;
        };
        cursor = format!("&cursor={next}");
    }
    assert_eq!(json!(found), whole);

    assert_eq!(books(&owner.list(&f, "all", "")), [shared]);
    assert_eq!(owner.list(&f, "all", "clinic").body["items"], json!([]));
    set_role(&f, anna.account, "guest").await;
    let own = vec![private.clone(); 2];
    assert_eq!(books(&anna.list(&f, "all", "")), own);
    f.stop().await;
}

/// The tag that a phone compares before it lists what is in a folder.
fn ctag(phone: &Phone, path: &str) -> String {
    const ASK: &str = r#"<D:propfind xmlns:D="DAV:"><D:prop><S:getctag xmlns:S="http://calendarserver.org/ns/"/></D:prop></D:propfind>"#;
    let found = phone.send("PROPFIND", path, &[("Depth", "0")], ASK);
    assert_eq!(found.status, 207, "{path}: {}", found.text);
    let tag = found.text.split("getctag").nth(1).unwrap();
    let tag = tag.split_once('>').unwrap().1.split('<').next().unwrap();
    assert_eq!(tag.len(), 64, "{}", found.text);
    // The parent folder says the same, where a phone asks for all of them at once.
    let home = phone.send("PROPFIND", HOME, &[("Depth", "1")], ASK);
    assert!(home.text.contains(tag), "{}", home.text);
    tag.to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_tag_of_a_book_follows_every_change() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let tags = || [BOOK, PRIVATE].map(|path| ctag(&anna.phone, path));
    let empty = tags();
    assert_eq!(tags(), empty);

    let file = format!("{PRIVATE}ada.vcf");
    assert_eq!(anna.phone.send("PUT", &file, &NEW, PHONE_A).status, 201);
    let added = tags();
    assert_eq!(added[0], empty[0]);
    assert_ne!(added[1], empty[1]);

    let found = anna.phone.send("GET", &file, &[], "");
    let old = [("If-Match", found.headers["etag"].as_str()), VCARD];
    let text = PHONE_A.replace("FN:", "FN:New ");
    assert_eq!(anna.phone.send("PUT", &file, &old, &text).status, 204);
    let changed = tags();
    assert_ne!(changed[1], added[1]);

    let found = anna.phone.send("GET", &file, &[], "");
    let old = [("If-Match", found.headers["etag"].as_str())];
    assert_eq!(anna.phone.send("DELETE", &file, &old, "").status, 204);
    assert_eq!(tags(), empty);

    // Two people who see the same cannot find that out from the tag.
    assert_ne!(ctag(&ben.phone, BOOK), empty[0]);
    f.stop().await;
}
