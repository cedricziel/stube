//! What each person can do with an address book that somebody else added and lets them see or
//! change, on every surface.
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
#[path = "common/contacts_people.rs"]
mod people;

use household::{BOOKS, CARDS, PHONE_A, Phone, enabled, set_role};
use parity::{Fixture, Reply};
use people::{Person, at, contact, folder, key, last, shape, text, two};
use serde_json::{Value, json};

const SHARES: &str = "/api/v1/shares";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const NOTHING: [&str; 0] = [];
const WRITES: [&str; 4] = ["write-content", "write-properties", "bind", "unbind"];

/// Whether `text` says that the caller has this right.
fn may(text: &str, privilege: &str) -> bool {
    text.contains(&format!("<D:privilege><D:{privilege}/></D:privilege>"))
}

/// What a phone reads when a right is missing at this address.
fn lacks(privilege: &str, at: &str) -> String {
    format!(
        "<D:need-privileges><D:resource><D:href>{at}</D:href>\
         <D:privilege><D:{privilege}/></D:privilege></D:resource></D:need-privileges>"
    )
}

fn account(who: &Person) -> String {
    format!("stube:core:account:{}", who.account.uuid())
}

fn home(f: &Fixture) -> String {
    format!("stube:core:household:{}", f.home.uuid())
}

fn give(book: &str, subject: &str, role: &str) -> Value {
    let mut share = json!({"object": book, "subject": subject, "role": role});
    if subject.starts_with("stube:core:household:") {
        share["audience"] = "members".into();
    }
    share
}

/// Shares it through the screen's route. Returns the address of the share.
fn let_in(f: &Fixture, owner: &Person, book: &str, subject: &str, role: &str) -> String {
    let made = owner.send(f, "POST", SHARES, "", &give(book, subject, role));
    assert!(made.status < 300, "{}", made.text);
    format!("{SHARES}/{}", text(&made.body["id"]))
}

fn end(f: &Fixture, owner: &Person, share: &str) {
    let ended = owner.send(f, "DELETE", share, "", &Value::Null);
    assert_eq!(ended.status, 204, "{}", ended.text);
}

/// The book as REST and MCP both list it.
fn listed(f: &Fixture, who: &Person, book: &str) -> Option<Value> {
    let books = who.books(f, false);
    books.into_iter().find(|item| item["id"] == book)
}

/// What the assistant asks before this call.
fn question(f: &Fixture, who: &Person, tool: &str, args: &Value) -> String {
    let mut args = args.clone();
    args["idempotency_key"] = key().into();
    let asked = f.mcp_call_as(&who.agent, tool, &args, &json!({"elicitation": {}}));
    let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    assert!(message.is_string(), "nobody was asked: {}", asked.text);
    text(message).to_owned()
}

fn all_refused(answers: &[Reply], problem: &str) {
    for (n, answer) in answers.iter().enumerate() {
        assert!(answer.text.contains(problem), "{n}: {}", answer.text);
    }
}

/// Everything that changes contacts of the book, or puts one there.
fn changes(f: &Fixture, who: &Person, book: &str, card: &(String, String)) -> Vec<Reply> {
    let mine = who.book(f, "private");
    let own = who.create(f, &mine, "Mine");
    let (href, revision) = card;
    let mut answers = Vec::new();
    for (method, path, revision, body) in [
        ("POST", CARDS.to_owned(), "", contact(book, "New")),
        (
            "PATCH",
            at(href, book),
            revision.as_str(),
            json!({"company": "X"}),
        ),
        ("DELETE", at(href, book), revision, Value::Null),
        (
            "POST",
            format!("{CARDS}/{href}/move?book={book}"),
            revision,
            json!({"to": mine}),
        ),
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
    for query in ["", "?dry_run=true"] {
        let path = format!("{BOOKS}/{}/import{query}", last(book));
        answers.push(f.rest_with_headers(&who.rest, "POST", &path, &file, Some(PHONE_A)));
    }
    for (tool, args) in [
        ("create_card", contact(book, "New")),
        (
            "update_card",
            json!({"book": book, "card": href, "revision": revision, "company": "X"}),
        ),
        (
            "delete_card",
            json!({"book": book, "card": href, "revision": revision}),
        ),
        (
            "move_card",
            json!({"book": book, "card": href, "revision": revision, "to": mine}),
        ),
        (
            "move_card",
            json!({"book": mine, "card": own.0, "revision": own.1, "to": book}),
        ),
        (
            "import_cards",
            json!({"book": book, "file": PHONE_A, "dry_run": true}),
        ),
    ] {
        answers.push(who.tool(f, tool, &args));
    }
    answers
}

/// What only the owner does.
fn manages(f: &Fixture, who: &Person, book: &str) -> Vec<Reply> {
    let path = format!("{BOOKS}/{}", last(book));
    let name = json!({"name": "Mine"});
    vec![
        who.send(f, "PATCH", &path, "", &name),
        who.send(f, "DELETE", &path, "", &Value::Null),
        who.send(f, "POST", SHARES, "", &give(book, &account(who), "editor")),
        who.tool(f, "rename_book", &json!({"book": book, "name": "Mine"})),
        who.tool(f, "delete_book", &json!({"book": book})),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chosen_member_sees_and_others_do_not() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let [cleo, admin] = two(&f).await;
    set_role(&f, admin.account, "admin").await;
    let club = anna.add(&f, "Club");
    let (href, revision) = anna.create(&f, &club, "Clinic Example");
    let info = listed(&f, &anna, &club).unwrap();
    assert_eq!(
        json!([
            info["seen_by"],
            info["can_change"],
            info["owner"],
            info["people"]
        ]),
        json!(["you", true, account(&anna), null])
    );

    let_in(&f, &anna, &club, &account(&ben), "viewer");
    let info = listed(&f, &ben, &club).unwrap();
    // They publish nothing there, so nobody tells them who else reads it.
    assert_eq!(
        json!([
            info["seen_by"],
            info["can_change"],
            info["owner"],
            info["people"]
        ]),
        json!(["people", false, account(&anna), null])
    );
    assert_eq!(
        (&info["name"], &info["contacts"]),
        (&json!("Club"), &json!(1))
    );
    let read = ben.send(&f, "GET", &at(&href, &club), "", &Value::Null);
    assert_eq!(read.body["revision"], revision, "{}", read.text);
    assert_eq!(ben.names(&f, "all"), ["Clinic Example"]);
    assert_eq!(ben.finds(&f, 1).await, anna.finds(&f, 1).await);
    assert!(ben.folders().contains(&folder(&club)));
    // Who can read it can take a copy.
    let copy = format!("{BOOKS}/{}/export", last(&club));
    assert_eq!(ben.send(&f, "GET", &copy, "", &Value::Null).status, 200);

    for who in [&cleo, &admin] {
        assert_eq!(listed(&f, who, &club), None);
        assert_eq!(who.hits(&f), NOTHING);
        assert!(!who.folders().contains(last(&club)));
        all_refused(&manages(&f, who, &club), NOT_FOUND);
    }
    let_in(&f, &anna, &club, &account(&cleo), "editor");
    let info = listed(&f, &cleo, &club).unwrap();
    let mut people = [account(&anna), account(&ben)];
    people.sort();
    assert_eq!(
        json!([info["can_change"], info["people"]]),
        json!([true, people])
    );
    // A token that may not write changes nothing, whoever holds it.
    let reader = f.token_for(cleo.account, "user", "contacts:read", "/api");
    let list = f.rest(&reader, "GET", BOOKS, None);
    let items = list.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{}", list.text);
    assert!(items.iter().all(|item| item["can_change"] == false));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whole_household_without_guests() {
    let f = enabled().await;
    let [anna, guest] = two(&f).await;
    let club = anna.add(&f, "Club");
    let (href, _) = anna.create(&f, &club, "Clinic Example");
    let_in(&f, &anna, &club, &home(&f), "editor");
    // Also by name, which gives a guest nothing.
    let_in(&f, &anna, &club, &account(&guest), "viewer");
    set_role(&f, guest.account, "guest").await;
    assert_eq!(listed(&f, &guest, &club), None);
    assert_eq!(guest.hits(&f), NOTHING);
    let read = guest.send(&f, "GET", &at(&href, &club), "", &Value::Null);
    assert_eq!((read.status, read.problem()), (404, NOT_FOUND));

    // Who joins later is among them.
    let [later, _] = two(&f).await;
    for who in [&anna, &later] {
        let info = listed(&f, who, &club).unwrap();
        assert_eq!(
            json!([info["seen_by"], info["can_change"], info["people"]]),
            json!(["household", true, null])
        );
        who.create(&f, &club, "New");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_and_household_cannot_be_shared() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    for (kind, seen_by) in [("private", "you"), ("shared", "household")] {
        let book = anna.book(&f, kind);
        for role in ["viewer", "editor", "owner", "member"] {
            let refused = anna.send(&f, "POST", SHARES, "", &give(&book, &account(&ben), role));
            assert!((400..500).contains(&refused.status), "{}", refused.text);
        }
        let info = listed(&f, &anna, &book).unwrap();
        assert_eq!(
            json!([
                info["seen_by"],
                info["can_change"],
                info["owner"],
                info["people"]
            ]),
            json!([seen_by, true, null, null])
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewer_changes_nothing() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let card = anna.create(&f, &club, "Ada");
    let_in(&f, &anna, &club, &account(&ben), "viewer");
    all_refused(&changes(&f, &ben, &club, &card), FORBIDDEN);
    all_refused(&manages(&f, &ben, &club), FORBIDDEN);
    let path = format!("{}{}", folder(&club), card.0);
    let tag = format!("\"{}\"", card.1);
    let new = format!("{}new.vcf", folder(&club));
    for (phone, status) in [
        (&ben.phone, 403),
        // A phone that may not read learns no more than about a book that is not there.
        (
            &Phone::allowed(&f, ben.account, &["contacts:write"]).await,
            404,
        ),
    ] {
        for (method, path, headers) in [
            ("PUT", &path, [("If-Match", tag.as_str())]),
            ("PUT", &new, [("If-None-Match", "*")]),
            ("DELETE", &path, [("If-Match", tag.as_str())]),
        ] {
            let refused = phone.send(method, path, &headers, PHONE_A);
            assert_eq!(refused.status, status, "{method} {}", refused.text);
        }
    }
    let kept = anna.send(&f, "GET", &at(&card.0, &club), "", &Value::Null);
    assert_eq!(kept.body["revision"], card.1);
    assert_eq!(listed(&f, &anna, &club).unwrap()["contacts"], 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn can_see_is_read_only_on_the_phone() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let card = anna.create(&f, &club, "Ada");
    let_in(&f, &anna, &club, &account(&ben), "viewer");
    let folder = folder(&club);
    let (path, new) = (format!("{folder}{}", card.0), format!("{folder}new.vcf"));
    let tag = format!("\"{}\"", card.1);
    let saved = ("If-Match", tag.as_str());
    for (method, path, header, right, at) in [
        ("PUT", &path, saved, "write-content", &path),
        ("PUT", &new, ("If-None-Match", "*"), "bind", &folder),
        ("DELETE", &path, saved, "unbind", &folder),
    ] {
        let refused = ben.phone.send(method, path, &[header], PHONE_A);
        assert_eq!(refused.status, 403, "{method} {}", refused.text);
        assert!(refused.text.contains(&lacks(right, at)), "{}", refused.text);
    }
    let rights = |phone: &Phone| {
        let found = phone.send("PROPFIND", &folder, &[("Depth", "0")], "").text;
        assert!(may(&found, "read"), "{found}");
        WRITES.map(|right| may(&found, right))
    };
    assert_eq!(rights(&ben.phone), [false; 4]);
    assert_eq!(rights(&anna.phone), [true; 4]);
    let reader = Phone::allowed(&f, anna.account, &["contacts:read"]).await;
    assert_eq!(rights(&reader), [false; 4]);
    // In the list of books it stands last, after the two that everyone has and can change.
    let list = ben
        .phone
        .send("PROPFIND", "/dav/contacts/", &[("Depth", "1")], "");
    let (before, club) = list
        .text
        .split_once(&format!("<D:href>{folder}</D:href>"))
        .unwrap();
    assert!(may(before, "bind") && !may(club, "bind"), "{}", list.text);
    assert_eq!(ben.phone.send("GET", &path, &[], "").status, 200);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_share_leaves_the_phones_list() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let card = anna.create(&f, &club, "Ada");
    let share = let_in(&f, &anna, &club, &account(&ben), "viewer");
    assert!(ben.folders().contains(last(&club)));
    end(&f, &anna, &share);
    let left = ben
        .phone
        .send("PROPFIND", "/dav/contacts/", &[("Depth", "1")], "")
        .text;
    assert!(
        !left.contains(last(&club)) && !left.contains("Club"),
        "{left}"
    );
    let nowhere = format!("stube:contacts:added:{}", key());
    for method in ["GET", "PUT", "DELETE", "PROPFIND"] {
        let ask = |book: &str| {
            let path = format!("{}{}", folder(book), card.0);
            shape(&ben.phone.send(method, &path, &[], PHONE_A), last(book))
        };
        let ended = ask(&club);
        assert_eq!(ended.0, 404, "{method}");
        assert_eq!(ended, ask(&nowhere), "{method}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn editor_changes_contacts_and_not_the_book() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let (href, revision) = anna.create(&f, &club, "Ada");
    let_in(&f, &anna, &club, &account(&ben), "editor");
    all_refused(&manages(&f, &ben, &club), FORBIDDEN);
    let company = json!({"company": "Example"});
    let changed = ben.send(&f, "PATCH", &at(&href, &club), &revision, &company);
    assert_eq!(changed.status, 200, "{}", changed.text);
    let read = anna.send(&f, "GET", &at(&href, &club), "", &Value::Null);
    assert_eq!(read.body["revision"], changed.body["revision"]);
    let path = format!("{}phone.vcf", folder(&club));
    let made = ben
        .phone
        .send("PUT", &path, &[("If-None-Match", "*")], PHONE_A);
    assert_eq!(made.status, 201, "{}", made.text);
    let import = format!("{BOOKS}/{}/import?dry_run=true", last(&club));
    let file = [("Content-Type", "text/vcard".to_owned())];
    let report = f.rest_with_headers(&ben.rest, "POST", &import, &file, Some(PHONE_A));
    assert_eq!(report.status, 200, "{}", report.text);
    f.stop().await;
}

/// One after the other, the answers for a book whose share ended and for one that never was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_share_answers_like_an_unknown_one() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let card = anna.create(&f, &club, "Clinic Example");
    let share = let_in(&f, &anna, &club, &account(&ben), "editor");
    ben.finds(&f, 1).await;
    let (once, new) = (key(), contact(&club, "New"));
    let again = || ben.repeat(&f, "POST", CARDS, "", &new, &once);
    assert_eq!(again().status, 201);
    assert_eq!(again().status, 201);

    end(&f, &anna, &share);
    let_in(&f, &anna, &club, &account(&ben), "viewer");
    // A stored answer to a change needs the right to change something now.
    let refused = again();
    assert_eq!((refused.status, refused.problem()), (403, FORBIDDEN));
    let shares = anna.send(
        &f,
        "GET",
        &format!("{SHARES}?object={club}"),
        "",
        &Value::Null,
    );
    let share = format!("{SHARES}/{}", text(&shares.body["items"][0]["id"]));
    end(&f, &anna, &share);

    let refused = again();
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    assert_eq!(listed(&f, &ben, &club), None);
    assert_eq!(ben.hits(&f), NOTHING);
    assert!(!ben.folders().contains(last(&club)));
    let nowhere = format!("stube:contacts:added:{}", key());
    let ask = |book: &str| {
        let list = format!("{CARDS}?book={book}");
        let copy = format!("{BOOKS}/{}/export", last(book));
        let mut answers = changes(&f, &ben, book, &card);
        for path in [list, at(&card.0, book), copy] {
            answers.push(ben.send(&f, "GET", &path, "", &Value::Null));
        }
        let file = format!("{}{}", folder(book), card.0);
        for method in ["GET", "PUT", "DELETE"] {
            answers.push(ben.phone.send(method, &file, &[], PHONE_A));
        }
        let told = answers.iter().map(|answer| shape(answer, last(book)));
        told.collect::<Vec<_>>()
    };
    for (n, (ended, never)) in ask(&club).iter().zip(ask(&nowhere)).enumerate() {
        assert_eq!(ended, &never, "{n}");
        assert!(
            ended.0 == 404 || ended.1.contains(NOT_FOUND),
            "{n} {ended:?}"
        );
    }
    f.stop().await;
}

/// The core shares every type alike, which Calendar's tests show in full.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_parity() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    let answer = |reply: &Value| {
        let object = ["id", "type", "title", "deep_link"].map(|key| &reply["object"][key]);
        json!([object, reply["subject"], reply["role"]])
    };
    for subject in [account(&ben), home(&f)] {
        let share = give(&club, &subject, "viewer");
        let rest = anna.send(&f, "POST", SHARES, "", &share);
        assert!(rest.status < 300, "{}", rest.text);
        assert!(listed(&f, &ben, &club).is_some());
        end(&f, &anna, &format!("{SHARES}/{}", text(&rest.body["id"])));
        assert_eq!(listed(&f, &ben, &club), None);

        let mut args = share.clone();
        args["idempotency_key"] = key().into();
        let tool = f.mcp_agreed(&anna.agent, "core_share", &args);
        assert_eq!(
            answer(tool.structured()),
            answer(&rest.body),
            "{}",
            tool.text
        );
        assert!(listed(&f, &ben, &club).is_some());
        let id = text(&tool.structured()["id"]);
        end(&f, &anna, &format!("{SHARES}/{id}"));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_question_says_how_much_becomes_visible() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    // The name says something false, so it stands after what is true.
    let club = anna.add(&f, "Seen only by you");
    let (one, two) = (account(&ben), home(&f));
    let gained = |who: &Person, subject: &str, role: &str| {
        question(&f, who, "core_share", &give(&club, subject, role))
    };
    assert!(gained(&anna, &one, "viewer").starts_with("All its contacts can be seen. Give"));
    anna.create(&f, &club, "Ada");
    assert!(gained(&anna, &one, "viewer").starts_with("Its 1 contact can be seen. Give"));
    anna.create(&f, &club, "Alan");
    let said = "All 2 contacts can be seen and changed, also by people who join later. Give";
    assert!(gained(&anna, &two, "editor").starts_with(said));
    // Somebody else's says no more than one that does not exist.
    assert!(gained(&ben, &one, "viewer").starts_with("All its contacts can be seen. Give"));

    let share = let_in(&f, &anna, &club, &one, "editor");
    let new = contact(&club, "Grace");
    let own = ben.create(&f, &ben.book(&f, "private"), "Mine");
    let to = json!({"card": own.0, "revision": own.1, "book": ben.book(&f, "private"), "to": club});
    let told = question(&f, &ben, "contacts_move_card", &to);
    let words = "Added book, seen by you and 1 other person (Seen only by you)";
    assert!(told.contains(words), "{told}");
    let gone = question(&f, &anna, "contacts_delete_book", &json!({"book": club}));
    let words = format!("With all 2 contacts, restorable for 30 days, then only for you: {words}");
    assert!(gone.contains(&words), "{gone}");
    end(&f, &anna, &share);
    let_in(&f, &anna, &club, &one, "viewer");
    // Who can only see it hears nothing about it before the refusal.
    let told = question(&f, &ben, "contacts_move_card", &to);
    assert!(told.contains("To another book: "), "{told}");
    assert_eq!(
        ben.tool(&f, "create_card", &new).tool_problem()["type"],
        FORBIDDEN
    );
    f.stop().await;
}

/// Everyone loses it with its deletion, and only the owner has it after a restore.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_book_loses_its_shares() {
    let f = enabled().await;
    let [anna, ben] = two(&f).await;
    let club = anna.add(&f, "Club");
    anna.create(&f, &club, "Clinic Example");
    let_in(&f, &anna, &club, &account(&ben), "editor");
    ben.finds(&f, 1).await;
    let path = format!("{BOOKS}/{}", last(&club));
    assert_eq!(anna.send(&f, "DELETE", &path, "", &Value::Null).status, 204);
    assert_eq!((listed(&f, &ben, &club), ben.hits(&f).len()), (None, 0));
    let share = give(&club, &account(&ben), "viewer");
    let refused = anna.send(&f, "POST", SHARES, "", &share);
    assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
    let restore = format!("{path}/restore");
    assert_eq!(ben.send(&f, "POST", &restore, "", &json!({})).status, 404);
    let back = anna.send(&f, "POST", &restore, "", &json!({}));
    assert_eq!(
        json!([back.body["seen_by"], back.body["can_change"]]),
        json!(["you", true]),
        "{}",
        back.text
    );
    anna.finds(&f, 1).await;
    assert_eq!((listed(&f, &ben, &club), ben.hits(&f).len()), (None, 0));
    f.stop().await;
}
