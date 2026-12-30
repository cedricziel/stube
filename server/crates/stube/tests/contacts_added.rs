//! Address books that a person adds for themselves, on every surface.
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

use household::{BOOKS, CARDS, PHONE_A, Phone, enabled, set_role};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use std::time::Duration;
use stube_sdk::{AccountId, db::sqlx};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const INVALID: &str = "urn:stube:problem:validation";
const FULL: &str = "urn:stube:problem:insufficient-storage";
const NAME: &str = "Quiet Club";
const SECRET: &str = "Clinic Example";
const NOTHING: [&str; 0] = [];
const NO_BOOK: [Value; 0] = [];
const HOME: &str = "/dav/contacts/";
const LIST: [(&str, &str); 1] = [("Depth", "1")];

/// One person with a session, an assistant and a phone.
struct Person {
    account: AccountId,
    rest: String,
    agent: String,
    phone: Phone,
}

fn key() -> String {
    Uuid::now_v7().to_string()
}

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

impl Person {
    async fn new(f: &Fixture, account: AccountId) -> Self {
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

    fn send(&self, f: &Fixture, method: &str, path: &str, revision: &str, body: &Value) -> Reply {
        self.repeat(f, method, path, revision, body, &key())
    }

    fn repeat(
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
    fn tool(&self, f: &Fixture, name: &str, args: &Value) -> Reply {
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
    fn books(&self, f: &Fixture, deleted: bool) -> Vec<Value> {
        let path = format!("{BOOKS}?deleted={deleted}");
        let listed = self.send(f, "GET", &path, "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let tool = self.tool(f, "list_books", &json!({"deleted": deleted}));
        assert_eq!(tool.structured(), &listed.body, "{}", tool.text);
        listed.body["items"].as_array().unwrap().clone()
    }

    fn book(&self, f: &Fixture, kind: &str) -> String {
        let books = self.books(f, false);
        let found = books.iter().find(|book| book["kind"] == kind).unwrap();
        text(&found["id"]).to_owned()
    }

    fn add(&self, f: &Fixture, name: &str) -> String {
        let made = self.send(f, "POST", BOOKS, "", &json!({"name": name}));
        assert_eq!(made.status, 201, "{}", made.text);
        text(&made.body["id"]).to_owned()
    }

    /// Saves a contact. Returns its name in the book and its revision.
    fn create(&self, f: &Fixture, book: &str, name: &str) -> (String, String) {
        let made = self.send(f, "POST", CARDS, "", &contact(book, name));
        assert_eq!(made.status, 201, "{}", made.text);
        let of = |key: &str| text(&made.body[key]).to_owned();
        (of("href"), of("revision"))
    }

    /// The names that this person finds in a book, or in all of them.
    fn names(&self, f: &Fixture, book: &str) -> Vec<String> {
        let path = format!("{CARDS}?book={book}");
        let listed = self.send(f, "GET", &path, "", &Value::Null);
        assert_eq!(listed.status, 200, "{}", listed.text);
        let items = listed.body["items"].as_array().unwrap();
        items
            .iter()
            .map(|item| text(&item["name"]).into())
            .collect()
    }

    fn hits(&self, f: &Fixture) -> Vec<String> {
        let path = "/api/v1/search?mode=lexical&query=clinic";
        let found = f.rest(&self.rest, "GET", path, None);
        assert_eq!(found.status, 200, "{}", found.text);
        let items = found.body["items"].as_array().unwrap();
        items.iter().map(|item| text(&item["id"]).into()).collect()
    }

    /// Waits until search has as many contacts for this person.
    async fn finds(&self, f: &Fixture, wanted: usize) -> Vec<String> {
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

    fn folders(&self) -> String {
        let answer = self.phone.send("PROPFIND", HOME, &LIST, "");
        assert_eq!(answer.status, 207, "{}", answer.text);
        answer.text
    }
}

fn contact(book: &str, name: &str) -> Value {
    json!({"book": book, "first_name": name, "phones": [{"value": "+1 202 555 0177"}]})
}

fn at(href: &str, book: &str) -> String {
    format!("{CARDS}/{href}?book={book}")
}

fn folder(book: &str) -> String {
    format!("{HOME}{}/", last(book))
}

/// An answer without what differs between two requests of the same kind. Any other ID stays, so
/// that one which leaks shows.
fn shape(reply: &Reply, id: &str) -> (u16, String) {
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

async fn two(f: &Fixture) -> [Person; 2] {
    let anna = Person::new(f, f.new_member().await).await;
    [anna, Person::new(f, f.new_member().await).await]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn create_book_parity() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, " Club ");
    let work = anna.tool(&f, "create_book", &json!({"name": "Work"}));
    let work = text(&work.structured()["id"]).to_owned();
    anna.create(&f, &club, "Ada");
    let shown: Vec<_> = anna
        .books(&f, false)
        .into_iter()
        .map(|book| json!([book["kind"], book["name"], book["contacts"], book["id"]]))
        .collect();
    let (shared, private) = (anna.book(&f, "shared"), anna.book(&f, "private"));
    assert_eq!(
        shown,
        [
            json!(["shared", "Household", 0, shared]),
            json!(["private", "Private", 0, private]),
            json!(["added", "Club", 1, club]),
            json!(["added", "Work", 0, work]),
        ]
    );
    assert_eq!(ben.books(&f, false).len(), 2);

    let path = |book: &str| format!("{BOOKS}/{}", last(book));
    let named = anna.send(&f, "PATCH", &path(&club), "", &json!({"name": "Choir"}));
    assert_eq!((named.status, &named.body["name"]), (200, &json!("Choir")));
    assert_eq!(named.body["contacts"], 1);
    let args = json!({"book": work, "name": "Office"});
    let named = anna.tool(&f, "rename_book", &args);
    assert_eq!(named.structured()["name"], "Office", "{}", named.text);

    for name in [
        "",
        " ",
        &"x".repeat(61),
        "Private",
        "household",
        "Cl\u{202e}ub",
    ] {
        let body = json!({"name": name});
        for (method, path) in [("POST", BOOKS.to_owned()), ("PATCH", path(&club))] {
            let refused = anna.send(&f, method, &path, "", &body);
            assert_eq!((refused.status, refused.problem()), (400, INVALID));
            assert_eq!(refused.body["errors"][0]["pointer"], "/name");
        }
        let refused = anna.tool(&f, "create_book", &body);
        assert_eq!(refused.tool_problem()["type"], INVALID);
    }
    for book in [&shared, &private] {
        let body = json!({"name": "Mine"});
        for (method, body) in [("PATCH", &body), ("DELETE", &Value::Null)] {
            let refused = anna.send(&f, method, &path(book), "", body);
            assert_eq!((refused.status, refused.problem()), (400, INVALID));
        }
    }

    for n in 2..20 {
        anna.add(&f, &format!("Book {n}"));
    }
    let gone = anna.send(&f, "DELETE", &path(&club), "", &Value::Null);
    assert_eq!(gone.status, 204, "{}", gone.text);
    let full = anna.send(&f, "POST", BOOKS, "", &json!({"name": "One more"}));
    assert_eq!((full.status, full.problem()), (507, FULL));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_goes_into_an_added_book() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let import = format!("{BOOKS}/{}/import", last(&club));
    let file = [("Content-Type", "text/vcard".to_owned())];
    let send = |who: &Person, query: &str| {
        let path = format!("{import}{query}");
        f.rest_with_headers(&who.rest, "POST", &path, &file, Some(PHONE_A))
    };
    let preview = send(&anna, "?dry_run=true");
    assert_eq!(preview.status, 200, "{}", preview.text);
    let args = json!({"book": club, "file": PHONE_A, "dry_run": true});
    let tool = anna.tool(&f, "import_cards", &args);
    assert_eq!(tool.structured()["counts"], preview.body["counts"]);
    let done = send(&anna, "");
    assert_eq!(done.status, 200, "{}", done.text);
    assert_eq!(
        done.body["counts"]["added"],
        preview.body["counts"]["added"]
    );
    let there = anna.names(&f, &club);
    assert_eq!(json!(there.len()), done.body["counts"]["added"]);
    let shared = anna.names(&f, &anna.book(&f, "shared"));
    assert_eq!(shared, Vec::<String>::new());
    let refused = send(&ben, "");
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retried_creation_makes_one_book() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (once, body) = (key(), json!({"name": NAME}));
    let make = || anna.repeat(&f, "POST", BOOKS, "", &body, &once);
    let first = make();
    assert_eq!(first.status, 201, "{}", first.text);
    assert_eq!(make().body, first.body);
    let args = json!({"name": "Work", "idempotency_key": key()});
    let tool = || anna.tool(&f, "create_book", &args);
    let work = tool();
    assert_eq!(tool().structured(), work.structured());
    assert_eq!(anna.books(&f, false).len(), 4);

    // A guest gets no earlier answer about a book that they cannot use.
    set_role(&f, anna.account, "guest").await;
    let again = make();
    assert_eq!((again.status, again.problem()), (403, FORBIDDEN));
    assert_eq!(tool().tool_problem()["type"], FORBIDDEN);
    let named = anna.books(&f, false);
    assert_eq!(named.len(), 1);
    set_role(&f, anna.account, "member").await;
    let book = text(&first.body["id"]);
    let path = format!("{BOOKS}/{}", last(book));
    let gone = anna.send(&f, "DELETE", &path, "", &Value::Null);
    assert_eq!(gone.status, 204, "{}", gone.text);
    let again = make();
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    f.stop().await;
}

/// The contact in the book of somebody else, and one of the caller in their own book.
struct Asked {
    href: String,
    mine: String,
    own: (String, String),
}

/// Every request and every phone that names a book or a contact in it.
fn ask(f: &Fixture, who: &Person, book: &str, asked: &Asked) -> Vec<Reply> {
    let Asked { href, mine, own } = asked;
    let path = format!("{BOOKS}/{}", last(book));
    let mut answers = Vec::new();
    for (method, path, revision, body) in [
        ("PATCH", path.clone(), "", json!({"name": "Mine"})),
        ("DELETE", path.clone(), "", Value::Null),
        ("POST", format!("{path}/restore"), "", json!({})),
        ("GET", format!("{path}/export"), "", Value::Null),
        ("GET", format!("{CARDS}?book={book}"), "", Value::Null),
        ("GET", at(href, book), "", Value::Null),
        (
            "GET",
            format!("{CARDS}/{href}/photo?book={book}"),
            "",
            Value::Null,
        ),
        ("PATCH", at(href, book), &own.1, json!({"company": "X"})),
        ("DELETE", at(href, book), &own.1, Value::Null),
        ("POST", CARDS.to_owned(), "", contact(book, "Mine")),
        (
            "POST",
            format!("{CARDS}/{}/move?book={mine}", own.0),
            &own.1,
            json!({"to": book}),
        ),
    ] {
        answers.push(who.send(f, method, &path, revision, &body));
    }
    let file = [("Content-Type", "text/vcard".to_owned())];
    let import = format!("{path}/import");
    answers.push(f.rest_with_headers(&who.rest, "POST", &import, &file, Some(PHONE_A)));
    assert!(answers.iter().all(|answer| answer.status == 404));
    let share = json!({"object": book, "role": "viewer",
                       "subject": format!("stube:core:account:{}", who.account.uuid())});
    for (path, body) in [
        ("/api/v1/shares", share),
        ("/api/v1/objects/resolve", json!({"ids": [book]})),
    ] {
        answers.push(who.send(f, "POST", path, "", &body));
    }
    let folder = folder(book);
    let card = format!("{folder}{href}");
    for (method, path, body) in [
        ("PROPFIND", &folder, ""),
        ("REPORT", &folder, ""),
        ("PROPPATCH", &folder, ""),
        ("GET", &card, ""),
        ("PUT", &card, PHONE_A),
        ("DELETE", &card, ""),
    ] {
        let answer = who.phone.send(method, path, &LIST, body);
        assert_eq!(answer.status, 404, "{method} {path}: {}", answer.text);
        answers.push(answer);
    }
    answers
}

/// Every tool that names a book. The assistant may ask only so often, so these have tests of
/// their own.
fn ask_tools(f: &Fixture, who: &Person, book: &str, asked: &Asked) -> Vec<Reply> {
    let Asked { href, mine, own } = asked;
    let mut answers = Vec::new();
    for (name, args) in [
        ("rename_book", json!({"book": book, "name": "Mine"})),
        ("delete_book", json!({"book": book})),
        ("restore_book", json!({"book": book})),
        ("list_cards", json!({"book": book})),
        ("get_card", json!({"book": book, "card": href})),
        ("create_card", contact(book, "Mine")),
        (
            "move_card",
            json!({"card": own.0, "book": mine, "revision": own.1, "to": book}),
        ),
        (
            "import_cards",
            json!({"book": book, "vcard": PHONE_A, "dry_run": true}),
        ),
    ] {
        answers.push(who.tool(f, name, &args));
    }
    answers
}

type Ask = fn(&Fixture, &Person, &str, &Asked) -> Vec<Reply>;

/// The answers about a book are those about one that never was.
fn same(f: &Fixture, who: &Person, ask: Ask, book: &str, asked: &Asked) {
    let nowhere = format!("stube:contacts:added:{}", key());
    let unknown = ask(f, who, &nowhere, asked);
    let theirs = ask(f, who, book, asked);
    for (n, (theirs, unknown)) in theirs.iter().zip(&unknown).enumerate() {
        let known = shape(theirs, last(book));
        assert_eq!(known, shape(unknown, last(&nowhere)), "{n}");
        assert!(!theirs.text.contains(NAME) && !theirs.text.contains(SECRET));
    }
    assert_eq!(who.names(f, "all"), ["Mine"]);
    assert_eq!(who.books(f, false).len(), 2);
    assert_eq!(who.books(f, true), NO_BOOK);
}

/// A foreign, a deleted and an abandoned book. One of `states` when it is named.
async fn finds_no_added_book(set: &str, ask: Ask, states: &[&str]) {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let who = Person::new(&f, f.new_member().await).await;
    // An owner or admin also runs the server here; a member has no rights beyond their own.
    if set != "member" {
        set_role(&f, who.account, set).await;
        f.admin_sql(&["UPDATE core.accounts SET instance_admin=true"])
            .await;
    }
    let club = anna.add(&f, NAME);
    let (href, _) = anna.create(&f, &club, SECRET);
    anna.finds(&f, 1).await;
    let mine = who.book(&f, "private");
    let own = who.create(&f, &mine, "Mine");
    let asked = Asked { href, mine, own };
    let path = format!("{BOOKS}/{}", last(&club));
    for state in states {
        match *state {
            "deleted" => {
                let gone = anna.send(&f, "DELETE", &path, "", &Value::Null);
                assert_eq!(gone.status, 204, "{}", gone.text);
            }
            // Its owner deleted their account while others could see it.
            "abandoned" => {
                f.admin_sql(&[
                    "UPDATE m_contacts.books SET account_id=NULL,deleted_at=NULL WHERE added",
                    "DELETE FROM core.authz_tuples WHERE object_type='contacts/added'",
                ])
                .await;
                assert_eq!(anna.books(&f, false).len(), 2);
                assert_eq!(anna.names(&f, "all"), NOTHING);
                assert_eq!(anna.hits(&f), NOTHING);
                assert!(!anna.folders().contains(NAME));
                let file = anna.send(&f, "GET", &format!("{path}/export"), "", &Value::Null);
                assert_eq!(file.status, 404);
            }
            _ => assert_eq!(anna.names(&f, &club), [SECRET]),
        }
        same(&f, &who, ask, &club, &asked);
        assert_eq!(who.hits(&f), NOTHING);
        let folders = who.folders();
        assert!(!folders.contains(last(&club)) && !folders.contains(NAME));
    }
    // The ID with the type of the default books names nothing either.
    let other = club.replace(":added:", ":book:");
    let path = format!("{CARDS}?book={other}");
    assert_eq!(who.send(&f, "GET", &path, "", &Value::Null).status, 404);
    f.stop().await;
}

const STATES: [&str; 3] = ["foreign", "deleted", "abandoned"];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn added_book_is_unknown_to_the_owner() {
    finds_no_added_book("owner", ask, &STATES).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn added_book_is_unknown_to_an_admin() {
    finds_no_added_book("admin", ask, &STATES).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn added_book_is_unknown_to_a_member() {
    finds_no_added_book("member", ask, &STATES).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_tool_finds_a_foreign_book() {
    finds_no_added_book("owner", ask_tools, &["foreign"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_tool_finds_a_deleted_book() {
    finds_no_added_book("member", ask_tools, &["deleted"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_tool_finds_an_abandoned_book() {
    finds_no_added_book("member", ask_tools, &["abandoned"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_deleted_book_leaves_search_and_comes_back_with_its_contacts() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, NAME);
    let first = anna.create(&f, &club, SECRET);
    let second = anna.create(&f, &club, "Clinic Two");
    let before = anna.finds(&f, 2).await;
    let shown = anna.books(&f, false);
    let deletion = json!({"book": club});
    let able = json!({"elicitation": {}});
    let mut named = deletion.clone();
    named["idempotency_key"] = key().into();
    let asked = f.mcp_call_as(&anna.agent, "contacts_delete_book", &named, &able);
    let question = "With all 2 contacts, restorable for 30 days: Added book, seen only by you";
    assert!(asked.text.contains(question), "{}", asked.text);
    let gone = anna.tool(&f, "delete_book", &deletion);
    assert_eq!(
        gone.structured(),
        &json!({"deleted": true}),
        "{}",
        gone.text
    );

    assert_eq!(anna.hits(&f), NOTHING);
    assert_eq!(anna.names(&f, "all"), NOTHING);
    assert_eq!(anna.books(&f, false).len(), 2);
    let answer = anna.phone.send("PROPFIND", &folder(&club), &LIST, "");
    assert_eq!(answer.status, 404, "{}", answer.text);
    let kept = anna.books(&f, true);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (&kept[0]["id"], &kept[0]["contacts"]),
        (&json!(club), &json!(2))
    );
    assert!(kept[0]["restorable_until"].is_string());
    // A new index run brings nothing of it back.
    let token = f.token("user", "core:write core:admin", "/api", f.home);
    let path = "/api/v1/search/reindex";
    f.rest_with_idempotency(&token, "POST", path, Some(json!({})), &key());
    let private = anna.book(&f, "private");
    anna.create(&f, &private, "Clinic Three");
    anna.finds(&f, 1).await;
    let documents = "SELECT count(*) FROM core.search_documents WHERE kind='contacts/card'";
    let pool = f.admin_pool().await;
    let left: i64 = sqlx::query_scalar(documents)
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    assert_eq!(left, 1);

    let restore = format!("{BOOKS}/{}/restore", last(&club));
    let denied = ben.send(&f, "POST", &restore, "", &json!({}));
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let back = anna.tool(&f, "restore_book", &deletion);
    assert_eq!(back.structured(), &shown[2], "{}", back.text);
    let mut hits = anna.finds(&f, 3).await;
    hits.retain(|hit| before.contains(hit));
    assert_eq!(hits.len(), 2);
    assert_eq!(ben.hits(&f), NOTHING);
    for (href, revision) in [&first, &second] {
        let read = anna.send(&f, "GET", &at(href, &club), "", &Value::Null);
        assert_eq!(read.body["revision"], *revision, "{}", read.text);
    }
    f.stop().await;
}

/// The index says who finds a contact. A result is checked again, in case the index is behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_result_is_checked_again_when_the_index_is_behind() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let (club, shared) = (anna.add(&f, NAME), anna.book(&f, "shared"));
    anna.create(&f, &shared, "Clinic Two");
    let open = ben.finds(&f, 1).await;
    anna.create(&f, &club, SECRET);
    anna.finds(&f, 2).await;

    let pool = f.admin_pool().await;
    let behind = "UPDATE core.search_documents SET audience_kind='contacts/book', audience_id=$1
                  WHERE audience_kind='contacts/added'";
    let shared: Uuid = last(&shared).parse().unwrap();
    let done = sqlx::query(behind).bind(shared).execute(&pool).await;
    assert_eq!(done.unwrap().rows_affected(), 1);
    assert_eq!(ben.hits(&f), open);
    assert_eq!(anna.hits(&f).len(), 2);

    let deleted = "UPDATE m_contacts.books SET deleted_at=now() WHERE added";
    let done = sqlx::query(deleted).execute(&pool).await;
    assert_eq!(done.unwrap().rows_affected(), 1);
    pool.close().await;
    assert_eq!(anna.hits(&f), open);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_finds_added_books_with_names() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Zoë & \"Club\"");
    let folders = anna.folders();
    let shown = "<D:displayname>Zoë &amp; ";
    assert!(
        folders.contains(&folder(&club)) && folders.contains(shown),
        "{folders}"
    );
    for path in ["household/", "private/"] {
        assert!(folders.contains(&format!("{HOME}{path}")));
    }
    assert_eq!(ben.folders().matches("<D:response>").count(), 3);

    let path = format!("{}shop.vcf", folder(&club));
    let new = [("If-None-Match", "*"), ("Content-Type", "text/vcard")];
    let saved = anna.phone.send("PUT", &path, &new, PHONE_A);
    assert_eq!(saved.status, 201, "{}", saved.text);
    assert_eq!(anna.names(&f, &club).len(), 1);
    let read = anna.phone.send("GET", &path, &[], "");
    assert_eq!(read.text, PHONE_A);
    let ask = format!(
        r#"<C:addressbook-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:carddav"><D:prop><C:address-data/></D:prop><D:href>{path}</D:href></C:addressbook-multiget>"#
    );
    let many = anna.phone.send("REPORT", &folder(&club), &LIST, &ask);
    assert!(many.text.contains("BEGIN:VCARD"), "{}", many.text);

    let file = format!("{BOOKS}/{}/export", last(&club));
    let file = f.rest(&anna.rest, "GET", &file, None);
    assert_eq!(
        file.headers["content-disposition"],
        "attachment; filename=\"Zo_ & _Club_.vcf\"; filename*=UTF-8''Zo%C3%AB%20%26%20%22Club%22.vcf"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moved_contact_stays_on_the_phone() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let (club, shared) = (anna.add(&f, NAME), anna.book(&f, "shared"));
    let card = anna.create(&f, &shared, SECRET);
    assert_eq!(ben.names(&f, "all"), [SECRET]);
    let path = format!("{CARDS}/{}/move?book={shared}", card.0);
    let (once, to) = (key(), json!({"to": club}));
    let moved = || anna.repeat(&f, "POST", &path, &card.1, &to, &once);
    let first = moved();
    assert_eq!((first.status, &first.body["book"]), (200, &json!(club)));
    assert_eq!(moved().body, first.body);
    assert_eq!(anna.names(&f, "all"), [SECRET]);
    assert_eq!(ben.names(&f, "all"), NOTHING);
    let list = anna.phone.send("PROPFIND", &folder(&club), &LIST, "").text;
    let href = text(&first.body["href"]);
    assert!(list.contains(&format!("{}{href}", folder(&club))), "{list}");
    // Without the book, the earlier answer names nothing that is there.
    let path = format!("{BOOKS}/{}", last(&club));
    anna.send(&f, "DELETE", &path, "", &Value::Null);
    let again = moved();
    assert_eq!((again.status, again.problem()), (404, NOT_FOUND));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_cannot_rename_or_add_a_book() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = folder(&anna.add(&f, NAME));
    let name = r#"<D:propertyupdate xmlns:D="DAV:"><D:set><D:prop><D:displayname>Mine</D:displayname></D:prop></D:set></D:propertyupdate>"#;
    let household = format!("{HOME}household/");
    for path in [&club, &household] {
        let answer = anna.phone.send("PROPPATCH", path, &[], name);
        assert_eq!(answer.status, 403, "{path}: {}", answer.text);
    }
    // Whether the address is taken, and by whom, does not show.
    let free = format!("{HOME}{}/", key());
    for path in [&free, &club, &household, &format!("{HOME}new/")] {
        let answer = ben.phone.send("MKCOL", path, &[], "");
        assert_eq!((answer.status, answer.text.as_str()), (403, ""), "{path}");
    }
    assert_eq!(anna.books(&f, false)[2]["name"], NAME);
    assert_eq!(ben.books(&f, false).len(), 2);
    f.stop().await;
}
