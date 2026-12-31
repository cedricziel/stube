//! Finding contacts through household search on the real server, and who never does.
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

use household::{CARDS, PHONE_A, Phone, books, enabled, set_role};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use std::{
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};
use stube_sdk::{AccountId, GlobalId, db::sqlx, events::NewEvent};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

const NOBODY: [&str; 0] = [];

/// One person with a session and an assistant.
struct Person {
    account: AccountId,
    callers: (String, String),
    shared: String,
    private: String,
}

impl Person {
    async fn new(f: &Fixture, account: AccountId) -> Self {
        if account != f.account {
            f.approve_account(account).await;
        }
        let scopes = "core:read contacts:read contacts:write";
        let token = |kind, path| f.token_for(account, kind, scopes, path);
        let callers = (token("user", "/api"), token("agent", "/mcp"));
        let [shared, private] = books(f, &callers);
        Self {
            account,
            callers,
            shared,
            private,
        }
    }

    fn send(&self, f: &Fixture, method: &str, path: &str, revision: &str, body: &Value) -> Value {
        let mut headers = vec![
            ("Content-Type", "application/json".to_owned()),
            ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
        ];
        if !revision.is_empty() {
            headers.push(("If-Match", format!("\"{revision}\"")));
        }
        let body = body.to_string();
        let answer = f.rest_with_headers(&self.callers.0, method, path, &headers, Some(&body));
        assert!(answer.status < 300, "{method} {path}: {}", answer.text);
        answer.body
    }

    /// Saves a contact with this first name. The rest comes from `more`.
    fn create(&self, f: &Fixture, book: &str, name: &str, more: Value) -> Saved {
        let mut card = json!({"book": book, "first_name": name});
        if let Value::Object(more) = more {
            card.as_object_mut().unwrap().extend(more);
        }
        Saved::of(&self.send(f, "POST", CARDS, "", &card), book)
    }

    fn found(&self, f: &Fixture, q: &str) -> Vec<String> {
        titles(&search(f, &self.callers.0, q))
    }

    /// Waits until the index job has made `q` find these names.
    async fn finds(&self, f: &Fixture, q: &str, wanted: &[&str]) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let found = self.found(f, q);
            if found == wanted {
                return;
            }
            assert!(Instant::now() < deadline, "{q}: {found:?}");
            sleep(Duration::from_millis(50)).await;
        }
    }
}

/// A saved contact.
struct Saved {
    path: String,
    revision: String,
}

impl Saved {
    fn of(answer: &Value, book: &str) -> Self {
        let href = answer["href"].as_str().unwrap();
        Self {
            path: format!("{CARDS}/{href}?book={book}"),
            revision: answer["revision"].as_str().unwrap().to_owned(),
        }
    }
}

fn search(f: &Fixture, token: &str, q: &str) -> Reply {
    let q = q.replace('+', "%2B").replace(' ', "%20");
    let path = format!("/api/v1/search?mode=lexical&query={q}");
    let answer = f.rest(token, "GET", &path, None);
    assert_eq!(answer.status, 200, "{}", answer.text);
    answer
}

fn titles(answer: &Reply) -> Vec<String> {
    let items = answer.body["items"].as_array().unwrap();
    let mut titles: Vec<_> = items
        .iter()
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect();
    titles.sort();
    titles
}

async fn count(f: &Fixture, query: &'static str) -> i64 {
    let pool = f.admin_pool().await;
    let found = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
    pool.close().await;
    found
}

/// Everything that search keeps of contacts.
const KEPT: &str = "SELECT (SELECT count(*) FROM core.search_documents WHERE kind='contacts/card')
    + (SELECT count(*) FROM core.search_pending WHERE kind='contacts/card' AND op='upsert')";

async fn reindex(f: &Fixture) {
    let token = f.token("user", "core:write core:admin", "/api", f.home);
    let key = Uuid::now_v7().to_string();
    let path = "/api/v1/search/reindex";
    // The server may be busy with a run of its own, for the version of a source.
    loop {
        let started = f.rest_with_idempotency(&token, "POST", path, Some(json!({})), &key);
        if started.status == 202 {
            break;
        }
        assert_eq!(started.status, 409, "{}", started.text);
        sleep(Duration::from_millis(100)).await;
    }
    let running = "SELECT count(*) FROM core.search_reindex_runs WHERE finished_at IS NULL";
    let deadline = Instant::now() + Duration::from_secs(20);
    while count(f, running).await > 0 {
        assert!(Instant::now() < deadline, "the index run did not end");
        sleep(Duration::from_millis(50)).await;
    }
}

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

/// Anna, and Bert who manages the household and the server.
async fn two(f: &Fixture) -> [Person; 2] {
    let anna = Person::new(f, f.new_member().await).await;
    set_role(f, f.account, "owner").await;
    f.admin_sql(&["UPDATE core.accounts SET instance_admin=true"])
        .await;
    [anna, Person::new(f, f.account).await]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_contact_is_found_by_name_company_number_and_note() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let words = json!({"last_name": "Example", "company": "Dental Practice",
        "phones": [{"value": "+1 (202) 555-0177"}], "emails": [{"value": "ada@example.test"}],
        "addresses": [{"street": "Harbour Road 5", "city": "Springfield"}],
        "notes": "Ask for the winter plan"});
    let saved = anna.create(&f, &anna.shared, "Ada", words);
    for q in [
        "ada",
        "dental",
        "+1 (202) 555-0177",
        "12025550177",
        "1202555",
        "ada@example.test",
        "harbour springfield",
        "winter plan",
    ] {
        bert.finds(&f, q, &["Ada Example"]).await;
    }
    anna.create(
        &f,
        &anna.private,
        "Clinic",
        json!({"phones": [{"value": "0177"}]}),
    );
    anna.finds(&f, "clinic", &["Clinic"]).await;

    let hit = |who: &Person, q: &str| search(&f, &who.callers.0, q).body["items"][0].clone();
    let shared = hit(&bert, "ada");
    assert_eq!(shared["type"], "contacts/card");
    assert_eq!(shared["subtitle"], "Dental Practice · Household");
    let line = json!({"about": "Dental Practice", "place": "household"});
    assert_eq!(shared["line"], line);
    let clinic = hit(&anna, "clinic");
    assert_eq!(clinic["subtitle"], "0177 · Private");
    assert_eq!(clinic["line"], json!({"about": "0177", "place": "private"}));
    let id = shared["id"].as_str().unwrap();
    assert_eq!(shared["deep_link"], format!("/contacts/contact/{id}"));

    // The ID of a result opens the contact, and says how to change it.
    let opened = f.rest(&bert.callers.0, "GET", &format!("{CARDS}/{id}"), None);
    assert_eq!(
        opened.body["contact"]["name"], "Ada Example",
        "{}",
        opened.text
    );
    assert_eq!(opened.body["book"], bert.shared);
    assert_eq!(opened.body["revision"], saved.revision);
    let tool = f.mcp_call(&bert.callers.1, "contacts_get_card", &json!({"card": id}));
    assert_eq!(tool.structured(), &opened.body, "{}", tool.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_parts_of_a_line_reach_only_people_with_access() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let long = "Harbour Road Dental Practice ".repeat(8);
    let words = json!({"company": long.trim()});
    anna.create(&f, &anna.private, "Clinic", words);
    anna.create(&f, &anna.shared, "Clinic Desk", json!({}));
    anna.finds(&f, "clinic", &["Clinic", "Clinic Desk"]).await;
    let asked = json!({"query": "clinic", "mode": "lexical"});
    let both = |who: &Person| {
        let rest = search(&f, &who.callers.0, "clinic");
        let tool = f.mcp_call(&who.callers.1, "core_search", &asked);
        [rest.body, tool.structured().clone()]
    };
    let place = json!({"place": "household"});
    for body in both(&anna) {
        for item in body["items"].as_array().unwrap() {
            if item["title"] == "Clinic" {
                let line = json!({"about": long.trim(), "place": "private"});
                assert_eq!(item["line"], line);
                assert_eq!(item["subtitle"], format!("{} · Private", long.trim()));
            } else {
                assert_eq!(item["line"], place);
                assert_eq!(item["subtitle"], "Household");
            }
        }
    }
    for body in both(&bert) {
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{body}");
        assert_eq!(items[0]["line"], place);
        let text = body.to_string();
        assert!(
            !text.contains("Dental") && !text.contains("rivate"),
            "{text}"
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rest_and_mcp_find_the_same_contacts() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    anna.create(&f, &anna.shared, "Harbour", json!({}));
    anna.create(&f, &anna.private, "Harbour Clinic", json!({}));
    anna.finds(&f, "harbour", &["Harbour", "Harbour Clinic"])
        .await;
    for (who, wanted) in [(&anna, 2), (&bert, 1)] {
        let rest = search(&f, &who.callers.0, "harbour");
        let asked = json!({"query": "harbour", "mode": "lexical"});
        let tool = f.mcp_call(&who.callers.1, "core_search", &asked);
        let ids = |body: &Value| -> Vec<Value> {
            let items = body["items"].as_array().unwrap();
            items.iter().map(|item| item["id"].clone()).collect()
        };
        assert_eq!(ids(&rest.body).len(), wanted);
        assert_eq!(ids(tool.structured()), ids(&rest.body), "{}", tool.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_or_deleted_contact_follows() {
    let f = enabled().await;
    let anna = Person::new(&f, f.account).await;
    let saved = anna.create(&f, &anna.private, "Glacier", json!({}));
    anna.finds(&f, "glacier", &["Glacier"]).await;
    let change = json!({"first_name": "Summit"});
    let changed = anna.send(&f, "PATCH", &saved.path, &saved.revision, &change);
    anna.finds(&f, "summit", &["Summit"]).await;
    assert_eq!(anna.found(&f, "glacier"), NOBODY);
    let revision = changed["revision"].as_str().unwrap();
    anna.send(&f, "DELETE", &saved.path, revision, &Value::Null);
    assert_eq!(anna.found(&f, "summit"), NOBODY);

    // A phone and a file change the same contacts.
    let phone = Phone::new(&f, f.account).await;
    phone.save("ada.vcf", PHONE_A);
    anna.finds(&f, "ada", &[&name_of(PHONE_A)]).await;
    let card =
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:boat\r\nFN:Harbour\r\nN:;Harbour;;;\r\nEND:VCARD\r\n";
    let id = anna.private.rsplit(':').next().unwrap();
    for (card, wanted) in [
        (card.to_owned(), ["Harbour"]),
        (
            card.replace("FN:Harbour", "FN:Harbour Office"),
            ["Harbour Office"],
        ),
    ] {
        let path = format!("/api/contacts/v1/books/{id}/import?replace=true");
        let headers = [("Content-Type", "text/vcard".to_owned())];
        let done = f.rest_with_headers(&anna.callers.0, "POST", &path, &headers, Some(&card));
        assert_eq!(done.status, 200, "{}", done.text);
        anna.finds(&f, "harbour", &wanted).await;
    }
    f.stop().await;
}

fn name_of(card: &str) -> String {
    let name = card.lines().find_map(|line| line.strip_prefix("FN:"));
    name.unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_contacts_are_found_after_the_upgrade() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    anna.create(&f, &anna.shared, "Harbour", json!({}));
    anna.create(&f, &anna.private, "Harbour Clinic", json!({}));
    anna.finds(&f, "harbour", &["Harbour", "Harbour Clinic"])
        .await;
    // As the version before left them.
    f.admin_sql(&[
        "UPDATE m_contacts.cards SET id=NULL,revision=0",
        "DELETE FROM core.search_documents",
        "DELETE FROM core.search_pending",
    ])
    .await;
    assert_eq!(anna.found(&f, "harbour"), NOBODY);
    reindex(&f).await;
    anna.finds(&f, "harbour", &["Harbour", "Harbour Clinic"])
        .await;
    bert.finds(&f, "harbour", &["Harbour"]).await;
    f.stop().await;
}

/// An answer without what differs between two requests for the same thing.
fn plain(mut answer: Reply) -> Value {
    let more = answer.body["next_cursor"].is_string();
    answer.body["next_cursor"] = more.into();
    answer.body
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_and_admin_find_no_private_contact_in_search() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    for name in ["Harbour North", "Harbour South"] {
        anna.create(&f, &anna.shared, name, json!({}));
    }
    bert.finds(&f, "harbour", &["Harbour North", "Harbour South"])
        .await;
    let ask = || {
        [
            "query=harbour",
            "query=harbour&limit=1",
            "query=harbour&limit=2&facets=kind",
            "query=harbuor",
            "query=clinic",
            "limit=2",
        ]
        .map(|q| {
            let path = format!("/api/v1/search?mode=lexical&{q}");
            let answer = f.rest(&bert.callers.0, "GET", &path, None);
            assert_eq!(answer.status, 200, "{q}: {}", answer.text);
            plain(answer)
        })
    };
    let before = ask();
    let sizes = before
        .each_ref()
        .map(|page| page["items"].as_array().unwrap().len());
    assert_eq!(sizes, [2, 1, 2, 2, 0, 2]);
    let ours = "SELECT count(*) FROM core.search_documents WHERE audience_kind='contacts/book'";
    for at in 0..30 {
        anna.create(
            &f,
            &anna.private,
            &format!("Harbour Clinic {at}"),
            json!({}),
        );
    }
    for _ in 0..200 {
        if count(&f, ours).await == 32 {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(count(&f, ours).await, 32);
    assert_eq!(anna.found(&f, "clinic").len(), 20);
    assert_eq!(ask(), before);

    // Naming the ID of a private contact answers as for one that never existed.
    let hit = search(&f, &anna.callers.0, "clinic").body["items"][0]["id"].clone();
    let id = hit.as_str().unwrap();
    let nobody = format!("stube:contacts:card:{}", Uuid::now_v7());
    let answers = [id, nobody.as_str()].map(|id| {
        let mut rest = f.rest(&bert.callers.0, "GET", &format!("{CARDS}/{id}"), None);
        for key in ["request_id", "instance"] {
            rest.body.as_object_mut().unwrap().remove(key);
        }
        let tool = f.mcp_call(&bert.callers.1, "contacts_get_card", &json!({"card": id}));
        let refused = tool.tool_problem()["type"].clone();
        (rest.status, rest.body.to_string(), refused)
    });
    assert_eq!(answers[0].0, 404);
    assert_eq!(answers[0], answers[1]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_guest_finds_only_their_own() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    anna.create(&f, &anna.private, "Harbour Clinic", json!({}));
    bert.create(&f, &bert.shared, "Harbour", json!({}));
    anna.finds(&f, "harbour", &["Harbour", "Harbour Clinic"])
        .await;
    set_role(&f, anna.account, "guest").await;
    assert_eq!(anna.found(&f, "harbour"), ["Harbour Clinic"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_contacts_read_nothing_is_found() {
    let f = enabled().await;
    let [anna, _] = two(&f).await;
    anna.create(&f, &anna.private, "Harbour", json!({}));
    anna.finds(&f, "harbour", &["Harbour"]).await;
    let app = f.token_for(anna.account, "user", "core:read", "/api");
    let answer = search(&f, &app, "harbour");
    let unknown = search(&f, &app, "nothing");
    assert_eq!(plain(answer), plain(unknown));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_contact_moved_to_private_is_gone_at_once() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let saved = anna.create(&f, &anna.shared, "Harbour", json!({}));
    bert.finds(&f, "harbour", &["Harbour"]).await;
    let path = saved.path.replace('?', "/move?");
    let to = json!({"to": anna.private});
    anna.send(&f, "POST", &path, &saved.revision, &to);
    assert_eq!(bert.found(&f, "harbour"), NOBODY);
    anna.finds(&f, "harbour", &["Harbour"]).await;
    assert_eq!(bert.found(&f, "harbour"), NOBODY);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_removed_member_finds_nothing() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    anna.create(&f, &anna.private, "Harbour Clinic", json!({}));
    anna.create(&f, &anna.shared, "Harbour", json!({}));
    anna.finds(&f, "harbour", &["Harbour", "Harbour Clinic"])
        .await;
    f.leave_home(anna.account).await;
    let path = "/api/v1/search?mode=lexical&query=harbour";
    let denied = f.rest(&anna.callers.0, "GET", path, None);
    assert!(!denied.text.contains("Harbour"), "{}", denied.text);
    assert_eq!(bert.found(&f, "harbour"), ["Harbour"]);

    // With the account the private book goes, and all that search kept of it.
    publish(&f, "account.deleted", anna.account).await;
    for _ in 0..200 {
        if count(&f, KEPT).await == 1 {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(count(&f, KEPT).await, 1);
    reindex(&f).await;
    assert_eq!(count(&f, KEPT).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_audit_does_not_change() {
    let f = enabled().await;
    let [anna, bert] = two(&f).await;
    let audit = || {
        let token = f.token_for(bert.account, "user", "core:read core:admin", "/api");
        let page = f.rest(&token, "GET", "/api/v1/authz/audit?limit=200", None);
        assert_eq!(page.status, 200, "{}", page.text);
        page.body["items"].clone()
    };
    let before = audit();
    anna.create(&f, &anna.private, "Harbour", json!({}));
    anna.finds(&f, "harbour", &["Harbour"]).await;
    reindex(&f).await;
    assert_eq!(audit(), before);
    f.stop().await;
}

/// What the server logs.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_log_holds_no_name_or_query() {
    let log = Log::default();
    let writer = log.clone();
    // For every thread of the server. Other tests of this file may write to it too.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(move || writer.clone())
        .init();
    let f = enabled().await;
    let [anna, _] = two(&f).await;
    let more = json!({"notes": "Zaunpfosten"});
    anna.create(&f, &anna.private, "Xylophon", more);
    anna.finds(&f, "xylophon", &["Xylophon"]).await;
    anna.finds(&f, "zaunpfosten", &["Xylophon"]).await;
    reindex(&f).await;
    f.stop().await;
    tracing::info!("the end");
    let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("the end"));
    let text = text.to_lowercase();
    for word in ["xylophon", "zaunpfosten", "stube:contacts:card:"] {
        assert!(!text.contains(word), "{word}");
    }
}
