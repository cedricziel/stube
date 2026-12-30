//! Taking over an address book whose owner is gone, and what an owner finds who comes back.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/contacts.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/leaving.rs"]
mod leaving;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/contacts_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;

use household::{BOOKS, enabled};
use leaving::{join, leave, set_role, vanish};
use parity::{Fixture, Reply};
use people::{Person, at, last, two};
use serde_json::{Value, json};

const CONFLICT: &str = "urn:stube:problem:conflict";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const FULL: &str = "urn:stube:problem:insufficient-storage";
const INVALID: &str = "urn:stube:problem:validation";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const SHARES: &str = "/api/v1/shares";
const TABLE: &str = "m_contacts.books";

fn account(who: &Person) -> String {
    format!("stube:core:account:{}", who.account.uuid())
}

fn let_in(f: &Fixture, owner: &Person, book: &str, who: &Person, role: &str) {
    let share = json!({"object": book, "subject": account(who), "role": role});
    let made = owner.send(f, "POST", SHARES, "", &share);
    assert!(made.status < 300, "{}", made.text);
}

/// The book as REST and MCP both list it.
fn listed(f: &Fixture, who: &Person, book: &str) -> Option<Value> {
    let books = who.books(f, false);
    books.into_iter().find(|item| item["id"] == book)
}

fn take(f: &Fixture, who: &Person, book: &str) -> Reply {
    let path = format!("{BOOKS}/{}/take-over", last(book));
    who.send(f, "POST", &path, "", &Value::Null)
}

fn rename(f: &Fixture, who: &Person, book: &str) -> u16 {
    let path = format!("{BOOKS}/{}", last(book));
    who.send(f, "PATCH", &path, "", &json!({"name": "Chess"}))
        .status
}

/// Refused in the same way through REST and MCP.
fn refused(f: &Fixture, who: &Person, book: &str, problem: &str) {
    let rest = take(f, who, book);
    assert_eq!(rest.problem(), problem, "{}", rest.text);
    assert!(!rest.text.contains("Club"), "{}", rest.text);
    let tool = who.tool(f, "take_over_book", &json!({"book": book}));
    assert_eq!(tool.tool_problem()["type"], problem, "{}", tool.text);
}

/// Its own server for each way, because a book is taken over only once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn take_over_parity() {
    let mut answers = Vec::new();
    for tool in [false, true] {
        let f = enabled().await;
        // A standing approval does not cover it.
        f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = true"])
            .await;
        let [anna, ben] = two(&f).await;
        let other = Person::new(&f, f.new_member().await).await;
        let club = anna.add(&f, "Club");
        let (href, revision) = anna.create(&f, &club, "Ada");
        let_in(&f, &anna, &club, &ben, "editor");
        let_in(&f, &anna, &club, &other, "viewer");
        vanish(&f, anna.account, TABLE, 1).await;
        let found = listed(&f, &ben, &club).unwrap();
        assert_eq!(found["can_take_over"], true, "{found}");
        assert!(found.get("owner").is_none(), "{found}");

        let mut answer = if tool {
            let args = json!({"book": club, "idempotency_key": "take over"});
            let name = "contacts_take_over_book";
            let asked = f.mcp_call_as(&ben.agent, name, &args, &json!({"elicitation": {}}));
            let question = "As owner you can share and delete it: Added book, seen by you and 1 other person (Club)";
            assert!(asked.text.contains(question), "{}", asked.text);
            assert_eq!(listed(&f, &ben, &club).unwrap(), found);
            let done = ben.tool(&f, "take_over_book", &args);
            let again = ben.tool(&f, "take_over_book", &args);
            assert_eq!(done.structured(), again.structured(), "{}", again.text);
            done.structured().clone()
        } else {
            let done = take(&f, &ben, &club);
            assert_eq!(done.status, 200, "{}", done.text);
            done.body
        };
        assert_eq!(listed(&f, &ben, &club).unwrap(), answer);
        assert_eq!(answer["id"], club);
        assert_eq!(answer["owner"], account(&ben));
        assert_eq!(answer["people"], json!([account(&other)]));
        for field in ["id", "owner", "people"] {
            answer.as_object_mut().unwrap().remove(field);
        }
        answers.push(answer);

        // It is his in every way, and nothing in it changed.
        let kept = other.send(&f, "GET", &at(&href, &club), "", &Value::Null);
        assert_eq!(
            (kept.status, &kept.body["revision"]),
            (200, &json!(revision))
        );
        assert_eq!(rename(&f, &other, &club), 403);
        assert_eq!(rename(&f, &ben, &club), 200);
        // His own share ended: an owner in the list of people could be shut out of it.
        let shares = ben.send(
            &f,
            "GET",
            &format!("{SHARES}?object={club}"),
            "",
            &Value::Null,
        );
        let shares = shares.body["items"].as_array().unwrap().clone();
        assert_eq!(shares.len(), 1);
        assert_eq!(shares[0]["subject"], account(&other));
        let path = format!("{BOOKS}/{}", last(&club));
        assert_eq!(ben.send(&f, "DELETE", &path, "", &Value::Null).status, 204);
        assert_eq!(listed(&f, &other, &club), None);
        f.stop().await;
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0]["name"], "Club");
    assert!(answers[0].get("can_take_over").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_one_outlives_its_owner() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let carl = Person::new(&f, f.new_member().await).await;
    let club = anna.add(&f, "Club");
    let mine = anna.add(&f, "Mine");
    anna.create(&f, &club, "Ada");
    let_in(&f, &anna, &club, &ben, "editor");
    let_in(&f, &anna, &club, &carl, "viewer");
    // For 30 days it waits for her. Nobody else can have it meanwhile.
    leave(&f, anna.account, TABLE, 2).await;
    refused(&f, &ben, &club, CONFLICT);
    let seen = listed(&f, &ben, &club).unwrap();
    assert_eq!(seen["owner"], account(&anna));
    assert!(seen.get("can_take_over").is_none(), "{seen}");
    join(&f, anna.account, TABLE).await;
    assert_eq!(rename(&f, &anna, &club), 200);
    refused(&f, &ben, &club, CONFLICT);

    vanish(&f, anna.account, TABLE, 1).await;
    assert_eq!(ben.names(&f, &club), ["Ada"]);
    refused(&f, &carl, &club, FORBIDDEN);
    assert_eq!(listed(&f, &carl, &club).unwrap().get("can_take_over"), None);
    // What only she saw is gone, and one of the household's managers learns of neither.
    let admin = Person::new(&f, f.account).await;
    for book in [&club, &mine] {
        refused(&f, &admin, book, NOT_FOUND);
        assert_eq!(listed(&f, &admin, book), None);
    }
    // A guest cannot change it, whatever names him, so a person who only looks can have it.
    set_role(&f, ben.account, "guest").await;
    refused(&f, &ben, &club, NOT_FOUND);
    assert_eq!(listed(&f, &carl, &club).unwrap()["can_take_over"], true);
    assert_eq!(take(&f, &carl, &club).status, 200);
    set_role(&f, ben.account, "member").await;
    refused(&f, &ben, &club, CONFLICT);
    ben.create(&f, &club, "Bo");
    assert_eq!(rename(&f, &ben, &club), 403);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn second_take_over_conflicts() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let carl = Person::new(&f, f.new_member().await).await;
    let (club, more) = (anna.add(&f, "Club"), anna.add(&f, "More"));
    for who in [&ben, &carl] {
        let_in(&f, &anna, &club, who, "editor");
    }
    let_in(&f, &anna, &more, &ben, "editor");
    vanish(&f, anna.account, TABLE, 2).await;
    assert_eq!(take(&f, &ben, &club).status, 200);
    refused(&f, &carl, &club, CONFLICT);
    refused(&f, &ben, &club, CONFLICT);
    for kind in ["shared", "private"] {
        refused(&f, &ben, &ben.book(&f, kind), INVALID);
    }
    let read = f.token_for(ben.account, "user", "core:read contacts:read", "/api");
    let route = format!("{BOOKS}/{}/take-over", last(&more));
    assert_eq!(f.rest(&read, "POST", &route, None).problem(), FORBIDDEN);
    // It counts for him like one that he added.
    for n in 1..20 {
        ben.add(&f, &format!("Book {n}"));
    }
    refused(&f, &ben, &more, FULL);
    assert!(listed(&f, &ben, &more).unwrap().get("owner").is_none());
    f.stop().await;
}
