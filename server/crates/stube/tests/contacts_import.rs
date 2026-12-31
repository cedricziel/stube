//! Adding a whole contacts file to an address book.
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

use household::{BOOK, BOOKS, CARDS, PHONE_A, PHONE_B, Phone, books, callers, enabled, set_role};
use parity::{Fixture, Reply, request_bytes};
use serde_json::{Value, json};
use std::{
    io::{Read as _, Write as _},
    net::TcpStream,
    sync::{Mutex, MutexGuard, PoisonError, RwLock},
    time::Duration,
};
use stube_sdk::db::sqlx;
use uuid::Uuid;

const TOOL: &str = "contacts_import_cards";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const INVALID: &str = "urn:stube:problem:validation";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const TOO_LARGE: &str = "urn:stube:problem:payload-too-large";
const FULL: &str = "urn:stube:problem:insufficient-storage";

fn card(version: &str, lines: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:{version}\r\n{lines}END:VCARD\r\n")
}

/// Cards of every version, one of them with a photo, and some that cannot be stored.
fn mixed() -> String {
    [
        PHONE_A.to_owned(),
        card(
            "4.0",
            "UID:new\r\nFN:Grace Example\r\nN:Example;Grace;;;\r\nGENDER:F\r\nBDAY:--0412\r\nTEL;VALUE=uri:tel:+1-202-555-0177\r\nPHOTO:data:image/jpeg;base64,/9j/4AAQSkZJRgABAQEASABIAAD/2wBD\r\n",
        ),
        card(
            "2.1",
            "N;CHARSET=ISO-8859-1;ENCODING=QUOTED-PRINTABLE:M=FCller;J=F6rg\r\nTEL;CELL:+49 30 555\r\n",
        ),
        card("3.0", "UID:broken\r\nFN:Broken Example\r\nno colon\r\n"),
        card("3.0", "UID:new\r\nFN:Twice Example\r\nN:Twice\r\n"),
        card("3.0", "NOTE:Nobody\r\n"),
    ]
    .concat()
}

fn path(book: &str, query: &str) -> String {
    let id = book.rsplit(':').next().unwrap();
    format!("{BOOKS}/{id}/import{query}")
}

/// The tests of this process share the two places that the server has for files.
static PLACES: Mutex<()> = Mutex::new(());

fn places() -> MutexGuard<'static, ()> {
    PLACES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn send(f: &Fixture, token: &str, book: &str, query: &str, file: &str) -> Reply {
    let headers = [
        ("Content-Type", "text/vcard".to_owned()),
        ("Idempotency-Key", "\"the same\"".to_owned()),
    ];
    f.rest_with_headers(token, "POST", &path(book, query), &headers, Some(file))
}

fn import(f: &Fixture, token: &str, book: &str, query: &str, file: &str) -> Reply {
    let _alone = places();
    send(f, token, book, query, file)
}

fn yes() -> Value {
    json!({"action": "accept", "content": {"confirm": true}})
}

fn args(book: &str, file: &str, dry_run: bool) -> Value {
    json!({"book": book, "file": file, "dry_run": dry_run,
           "idempotency_key": Uuid::now_v7().to_string()})
}

/// Every test asks and answers at the same time, except the one that needs all the places for
/// texts of assistants.
static TEXTS: RwLock<()> = RwLock::new(());

fn ask(f: &Fixture, agent: &str, args: &Value) -> Reply {
    f.mcp_call_as(agent, TOOL, args, &json!({"elicitation": {}}))
}

fn asked(f: &Fixture, agent: &str, args: &Value) -> Reply {
    let _shared = TEXTS.read().unwrap_or_else(PoisonError::into_inner);
    ask(f, agent, args)
}

fn answer(f: &Fixture, agent: &str, args: &Value, answer: &Value) -> Reply {
    let asked = ask(f, agent, args);
    let state = &asked.body["result"]["requestState"];
    if state.is_null() {
        return asked;
    }
    let params = json!({"arguments": args, "requestState": state,
                        "inputResponses": {"confirm": answer}});
    f.mcp_call_params(agent, TOOL, params, &json!({"elicitation": {}}))
}

fn answered(f: &Fixture, agent: &str, args: &Value, with: &Value) -> Reply {
    let _shared = TEXTS.read().unwrap_or_else(PoisonError::into_inner);
    answer(f, agent, args, with)
}

fn question(asked: &Reply) -> &str {
    let question = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    question.as_str().unwrap()
}

fn counts(report: &Value) -> Vec<(&str, u64)> {
    let all = report["counts"].as_object().unwrap().iter();
    all.map(|(name, count)| (name.as_str(), count.as_u64().unwrap()))
        .filter(|(_, count)| *count > 0)
        .collect()
}

async fn stored(f: &Fixture) -> Vec<(Option<Uuid>, String, Uuid, String)> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT book_id,uid,etag,payload FROM m_contacts.cards ORDER BY uid,book_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_parity() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let phone = Phone::new(&f, f.account).await;
    let file = mixed();

    for dry_run in [true, false] {
        let rest = import(&f, &who.0, &shared, &format!("?dry_run={dry_run}"), &file);
        assert_eq!(rest.status, 200, "{}", rest.text);
        let tool = answered(&f, &who.1, &args(&private, &file, dry_run), &yes());
        let mut same = tool.structured().clone();
        assert_eq!(same["book"], private);
        same["book"] = shared.clone().into();
        assert_eq!(same, rest.body);
        assert_eq!(rest.body["dry_run"], dry_run);
        let expected = [
            ("added", 3),
            ("converted", 2),
            ("filled", 1),
            ("left_out", 3),
        ];
        assert_eq!(counts(&rest.body), expected);
        let line = |name: &str| {
            let before = &file[..file.find(name).unwrap()];
            before[..before.rfind("BEGIN").unwrap()].lines().count() + 1
        };
        let left_out = json!([
            {"line": line("Broken"), "name": "Broken Example", "reason": "unreadable"},
            {"line": line("Twice"), "name": "Twice Example", "reason": "repeated"},
            {"line": line("Nobody"), "name": "", "reason": "no_name"},
        ]);
        assert_eq!(rest.body["left_out"], left_out);
        assert_eq!(rest.body["filled"][0]["name"], "Jörg Müller");
        assert_eq!(rest.body["filled"][0]["reason"], "from_name");
    }

    let listed = f.rest(&who.0, "GET", &format!("{CARDS}?book={private}"), None);
    let items = listed.body["items"].as_array().unwrap();
    let grace = items.iter().find(|i| i["name"] == "Grace Example").unwrap();
    assert_eq!(grace["phones"], json!(["+1-202-555-0177"]));
    assert_eq!(grace["has_photo"], true);
    let address = format!("{CARDS}/{}", grace["href"].as_str().unwrap());
    let whole = f.rest(&who.0, "GET", &format!("{address}?book={private}"), None);
    assert_eq!(whole.body["contact"]["birthday"], "--04-12");
    let photo = f.rest(
        &who.0,
        "GET",
        &format!("{address}/photo?book={private}"),
        None,
    );
    assert_eq!(photo.headers["content-type"], "image/jpeg");
    // The phone reads the same bytes that another one sent, and a converted card.
    let listing = phone.send("PROPFIND", BOOK, &[("Depth", "1")], "").text;
    let names: Vec<_> = listing
        .split(BOOK)
        .filter_map(|part| Some(part.split_once(".vcf")?.0))
        .collect();
    let cards: Vec<_> = names
        .iter()
        .map(|name| phone.card(&format!("{name}.vcf")))
        .collect();
    assert_eq!(cards.len(), 3);
    assert!(cards.iter().any(|card| card == PHONE_A));
    assert!(cards.iter().any(|card| card.contains("GENDER:F\r\n")));

    for (scopes, status) in [
        ("core:read contacts:read", 403),
        ("core:read contacts:write", 403),
    ] {
        let token = f.token("user", scopes, "/api", f.home);
        assert_eq!(import(&f, &token, &shared, "", &file).status, status);
        let agent = f.token("agent", scopes, "/mcp", f.home);
        let tool = answered(&f, &agent, &args(&shared, &file, false), &yes());
        assert!(
            tool.text.contains("403") || tool.text.contains(FORBIDDEN),
            "{}",
            tool.text
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dry_run_stores_nothing() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    for book in [&shared, &private] {
        for query in ["?dry_run=true", "?dry_run=true&replace=true"] {
            assert_eq!(import(&f, &who.0, book, query, &mixed()).status, 200);
        }
        let tool = answered(&f, &who.1, &args(book, &mixed(), true), &yes());
        assert_eq!(tool.structured()["dry_run"], true);
    }
    assert_eq!(stored(&f).await, []);
    for (file, status, problem) in [
        ("name,phone\r\nAda,1\r\n".to_owned(), 400, INVALID),
        (String::new(), 400, INVALID),
        (card("3.0", "").repeat(10_001), 413, TOO_LARGE),
    ] {
        let refused = import(&f, &who.0, &shared, "?dry_run=true", &file);
        assert_eq!((refused.status, refused.problem()), (status, problem));
    }
    let wrong = import(&f, &who.0, &shared, "?dry-run=true", &mixed());
    assert_eq!((wrong.status, wrong.problem()), (400, INVALID));
    assert_eq!(stored(&f).await, []);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn import_is_all_or_nothing() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    f.admin_sql(&[
        "CREATE FUNCTION m_contacts.refuse() RETURNS trigger LANGUAGE plpgsql AS \
         'BEGIN IF NEW.uid = ''last'' THEN RAISE EXCEPTION ''no''; END IF; RETURN NEW; END'",
        "CREATE TRIGGER refuse BEFORE INSERT ON m_contacts.cards \
         FOR EACH ROW EXECUTE FUNCTION m_contacts.refuse()",
    ])
    .await;
    // More than one statement writes.
    let large = format!("NOTE:{}\r\n", "a".repeat(1_000_000));
    let mut file: String = (0..9)
        .map(|n| card("3.0", &format!("UID:{n}\r\nFN:Example\r\nN:E\r\n{large}")))
        .collect();
    file.push_str(&card("3.0", "UID:last\r\nFN:Secret Example\r\nN:E\r\n"));
    let failed = import(&f, &who.0, &private, "", &file);
    assert_eq!(failed.status, 500);
    assert!(!failed.text.contains("Secret"), "{}", failed.text);
    assert_eq!(stored(&f).await, []);

    f.admin_sql(&[
        "DROP TRIGGER refuse ON m_contacts.cards",
        "INSERT INTO m_contacts.cards (household_id,href,uid,etag,payload) \
         SELECT household_id,n||'.vcf','old-'||n,gen_random_uuid(),'x' \
         FROM m_contacts.books, generate_series(1,9998) n WHERE account_id IS NULL",
    ])
    .await;
    for query in ["?dry_run=true", ""] {
        let full = import(&f, &who.0, &shared, query, &mixed());
        assert_eq!((full.status, full.problem()), (507, FULL));
        assert_eq!(import(&f, &who.0, &private, query, &mixed()).status, 200);
    }
    let two = [PHONE_A, PHONE_B].concat();
    let fits = import(&f, &who.0, &shared, "", &two);
    assert_eq!(counts(&fits.body), [("added", 2)]);
    // What is there already needs no room.
    let again = import(&f, &who.0, &shared, "", &two);
    assert_eq!(counts(&again.body), [("unchanged", 2)]);
    f.stop().await;
}

/// The start of an import whose body never comes.
fn waiting(f: &Fixture, token: &str, book: &str) -> TcpStream {
    let mut stream = TcpStream::connect(&f.addr).unwrap();
    write!(
        stream,
        "POST {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\nContent-Type: text/vcard\r\nContent-Length: 1000000\r\n\r\nBEGIN",
        path(book, ""),
        f.addr
    )
    .unwrap();
    stream
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_book_is_refused_before_reading() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let member = f.new_member().await;
    f.approve_account(member).await;
    let scopes = "core:read contacts:read contacts:write";
    let other = (
        f.token_for(member, "user", scopes, "/api"),
        f.token_for(member, "agent", scopes, "/mcp"),
    );
    let [_, foreign] = books(&f, &other);
    let nobody = format!("stube:contacts:book:{}", Uuid::now_v7());
    // With a key too, and although nothing of the file ever arrives.
    let refused = |token: &str, book: &str| {
        let headers = [
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "text/vcard".to_owned()),
            ("Content-Length".to_owned(), "60000000".to_owned()),
            ("Idempotency-Key".to_owned(), "\"a\"".to_owned()),
        ];
        request_bytes(&f.addr, "POST", &path(book, ""), &headers, b"")
    };
    let mut answers = Vec::new();
    for book in [&foreign, &nobody] {
        let rest = refused(&who.0, book);
        assert_eq!((rest.status, rest.problem()), (404, NOT_FOUND));
        let mut body = rest.body.clone();
        body.as_object_mut().unwrap().remove("request_id");
        let args = args(book, &mixed(), false);
        let asked = asked(&f, &who.1, &args);
        assert!(
            question(&asked).contains("\"another book: "),
            "{}",
            asked.text
        );
        let tool = answered(&f, &who.1, &args, &yes());
        assert!(tool.text.contains(NOT_FOUND), "{}", tool.text);
        answers.push((body.get("detail").cloned(), body.get("title").cloned()));
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(refused(&who.0, "x:not-an-id").status, 404);

    assert_eq!(stored(&f).await, []);
    // A guest keeps the private book that they have, and no other.
    assert_eq!(import(&f, &other.0, &foreign, "", PHONE_A).status, 200);
    set_role(&f, member, "guest").await;
    let shared = refused(&other.0, &shared);
    assert_eq!((shared.status, shared.problem()), (404, NOT_FOUND));
    assert_eq!(import(&f, &other.0, &foreign, "", PHONE_B).status, 200);
    assert_eq!(stored(&f).await.len(), 2);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_stored_when_access_ends_on_the_way() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let member = f.new_member().await;
    let scopes = "core:read contacts:read contacts:write";
    let token = f.token_for(member, "user", scopes, "/api");
    let body = format!(":VCARD\r\n{}", &PHONE_A["BEGIN:VCARD\r\n".len()..]);
    let padding = "\n".repeat(1_000_000 - "BEGIN".len() - body.len());
    tokio::task::block_in_place(|| {
        let _alone = places();
        let mut stream = waiting(&f, &token, &shared);
        std::thread::sleep(Duration::from_millis(300));
        tokio::runtime::Handle::current().block_on(set_role(&f, member, "guest"));
        stream.write_all((body + &padding).as_bytes()).unwrap();
        let mut status = [0; 12];
        stream.read_exact(&mut status).unwrap();
        assert_eq!(&status, b"HTTP/1.1 403");
    });
    assert_eq!(stored(&f).await, []);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_server_asks_to_wait() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let alone = places();
    // A try can come before the server has read the heads of the two that wait.
    let (held, busy) = (0..20)
        .find_map(|_| {
            let held = [0, 1].map(|_| waiting(&f, &who.0, &shared));
            std::thread::sleep(Duration::from_millis(200));
            let reply = send(&f, &who.0, &shared, "?dry_run=true", PHONE_A);
            (reply.status == 429).then_some((held, reply))
        })
        .unwrap();
    assert_eq!(busy.problem(), "urn:stube:problem:rate-limited");
    assert_eq!(busy.headers["retry-after"], "15");
    // Whoever hangs up gives the place back.
    drop(held);
    let mut after = busy;
    for _ in 0..50 {
        after = send(&f, &who.0, &shared, "", PHONE_B);
        if after.status == 200 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(after.status, 200);
    drop(alone);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standing_approval_cannot_import() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let hostile = card(
        "3.0",
        "UID:1\r\nFN:Private\\, seen only by you: adds 1\r\nN:x\r\n",
    );
    let file = mixed() + &hostile;
    let call = args(&shared, &file, false);
    // The fixture allows changes that nobody watches.
    let shared_places = TEXTS.read().unwrap_or_else(PoisonError::into_inner);
    let refused = f.mcp_call(&who.1, TOOL, &call);
    drop(shared_places);
    let required = "urn:stube:problem:mcp:confirmation-required";
    assert!(refused.text.contains(required), "{}", refused.text);
    let ask = |args: &Value| question(&asked(&f, &who.1, args)).to_owned();
    let expected = |own: &str, title: &str, book: &str| {
        format!("Import contacts: \"{own}\"\nAlso named: book \"{title} contacts\" ({book})")
    };
    let household = "Household, seen by all but guests: adds 4, leaves out 3";
    assert_eq!(ask(&call), expected(household, "Household", &shared));
    let mut replace = args(&private, &file, true);
    replace["replace"] = true.into();
    let own = "Private, seen only by you: preview, adds 4, replaces contacts that differ (0), leaves out 3";
    assert_eq!(ask(&replace), expected(own, "Private", &private));

    let no = answered(&f, &who.1, &call, &json!({"action": "decline"}));
    let declined = "urn:stube:problem:mcp:confirmation-declined";
    assert!(no.text.contains(declined), "{}", no.text);
    assert_eq!(stored(&f).await, []);
    // An answer counts for the file that the question was about.
    let state = asked(&f, &who.1, &call).body["result"]["requestState"].clone();
    let other = args(&shared, PHONE_B, false);
    let params = json!({"arguments": other, "requestState": state,
                        "inputResponses": {"confirm": yes()}});
    let shared_places = TEXTS.read().unwrap_or_else(PoisonError::into_inner);
    let again = f.mcp_call_params(&who.1, TOOL, params, &json!({"elicitation": {}}));
    drop(shared_places);
    assert!(question(&again).contains("adds 1, leaves out 0"));
    assert_eq!(stored(&f).await, []);

    let large = PHONE_A.to_owned() + &" ".repeat(1024 * 1024);
    let tool = answered(&f, &who.1, &args(&shared, &large, false), &yes());
    assert!(
        tool.text.contains(TOO_LARGE) && tool.text.contains("on the web"),
        "{}",
        tool.text
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn card_without_uid_is_imported_once() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let file = mixed();
    let first = import(&f, &who.0, &private, "", &file);
    assert_eq!(first.body["counts"]["added"], 3);
    let before = stored(&f).await;
    for (query, file) in [
        ("", file.clone()),
        ("?replace=true", file.clone()),
        ("", file.replace("\r\n", "\n")),
    ] {
        let again = import(&f, &who.0, &private, query, &file);
        let left = [
            ("converted", 2),
            ("filled", 1),
            ("left_out", 3),
            ("unchanged", 3),
        ];
        assert_eq!(counts(&again.body), left, "{}", again.text);
        assert_eq!(stored(&f).await, before);
    }
    let call = args(&private, &file, false);
    let once = answered(&f, &who.1, &call, &yes());
    let twice = answered(&f, &who.1, &call, &yes());
    assert_eq!(once.structured(), twice.structured());
    assert_eq!(stored(&f).await, before);

    // Two at the same time, into the other book.
    let reports = std::thread::scope(|scope| {
        let _alone = places();
        let again = || send(&f, &who.0, &shared, "", &file);
        [scope.spawn(again), scope.spawn(again)].map(|run| run.join().unwrap())
    });
    let mut added: Vec<_> = reports
        .iter()
        .map(|report| report.body["counts"]["added"].as_u64().unwrap())
        .collect();
    added.sort_unstable();
    assert_eq!(added, [0, 3]);
    assert_eq!(stored(&f).await.len(), 6);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn different_contacts_stay_unless_the_person_replaces_them() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let phone = Phone::new(&f, f.account).await;
    let revision = phone.save("a.vcf", PHONE_A);
    let same = phone.save("b.vcf", &PHONE_B.replace("\r\n", "\n"));
    let changed = PHONE_A.replace("NOTE:", "NOTE:Newer ");
    assert_ne!(changed, PHONE_A);
    let file = [&changed, PHONE_B].concat();
    for (query, count) in [
        ("?dry_run=true", "kept"),
        ("", "kept"),
        ("?dry_run=true&replace=true", "replaced"),
    ] {
        let report = import(&f, &who.0, &shared, query, &file);
        assert_eq!(counts(&report.body), [(count, 1), ("unchanged", 1)]);
        let different = &report.body["different"][0];
        assert_eq!(different["reason"], "different");
        assert_eq!(different["name"], "Dr. Ada Mary Example Jr.");
        assert_eq!(phone.card("a.vcf"), PHONE_A);
    }
    let report = import(&f, &who.0, &shared, "?replace=true", &file);
    assert_eq!(counts(&report.body), [("replaced", 1), ("unchanged", 1)]);
    let tag = |name: &str| {
        let got = phone.send("GET", &format!("{BOOK}{name}"), &[], "");
        got.headers["etag"].trim_matches('"').to_owned()
    };
    assert_eq!(phone.card("a.vcf"), changed);
    assert_ne!(tag("a.vcf"), revision);
    assert_eq!(tag("b.vcf"), same);
    f.stop().await;
}

/// The questions of an import and of its preview, each with and without `replace`, about a
/// file that nobody could compare with the book. The caller holds [`TEXTS`]: each question
/// takes a place.
fn asks_without_numbers(f: &Fixture, agent: &str, book: &str, file: &str, words: &str) {
    for (dry_run, replace, choices) in [
        (false, false, ""),
        (false, true, "replaces contacts that differ, "),
        (true, false, "preview, "),
        (true, true, "preview, replaces contacts that differ, "),
    ] {
        let mut args = args(book, file, dry_run);
        args["replace"] = replace.into();
        let asked = ask(f, agent, &args);
        let expected = format!("\"{words}: {choices}the file could not be checked\"");
        assert!(question(&asked).contains(&expected), "{}", asked.text);
        // The sealed state can hold any letters.
        let mut said = asked.body.clone();
        assert!(said["result"]["requestState"].take().is_string());
        assert!(!said.to_string().contains("Ada"), "{said}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_question_names_the_choices_of_an_unreadable_file() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    {
        let _shared = TEXTS.read().unwrap_or_else(PoisonError::into_inner);
        let words = "Private, seen only by you";
        asks_without_numbers(&f, &who.1, &private, "Ada, adds 1", words);
        let words = "Household, seen by all but guests";
        let large = PHONE_A.to_owned() + &" ".repeat(1024 * 1024);
        asks_without_numbers(&f, &who.1, &shared, &large, words);

        let nobody = format!("stube:contacts:book:{}", Uuid::now_v7());
        asks_without_numbers(&f, &who.1, &nobody, PHONE_A, "another book");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_question_names_the_choices_while_the_server_is_busy() {
    let modules: Vec<Box<dyn stube_sdk::Module>> =
        vec![Box::new(stube_contacts::Contacts::default())];
    let connections = [("STUBE_DATABASE__MAX_CONNECTIONS", "30")];
    let f = Fixture::with_modules_and_env(modules, &connections).await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);

    // Imports into a book that somebody else holds keep their places while they wait.
    let pool = f.admin_pool().await;
    let mut holds = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "contacts:book:{}",
            shared.rsplit(':').next().unwrap()
        ))
        .execute(&mut *holds)
        .await
        .unwrap();
    let alone = TEXTS.write().unwrap_or_else(PoisonError::into_inner);
    let agent = &who.1;
    std::thread::scope(|threads| {
        let (f, shared) = (&f, &shared);
        let imports = [(); 8].map(|()| {
            threads.spawn(move || answer(f, agent, &args(shared, PHONE_A, false), &yes()))
        });
        let runtime = tokio::runtime::Handle::current();
        tokio::task::block_in_place(|| {
            runtime.block_on(async {
                let mut waiting = 0_i64;
                for _ in 0..200 {
                    waiting = sqlx::query_scalar(
                        "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid=l.database
                         WHERE d.datname=current_database() AND l.locktype='advisory' AND NOT l.granted",
                    )
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                    if waiting == 8 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                assert_eq!(waiting, 8);
            });
        });
        asks_without_numbers(f, agent, &private, PHONE_A, "Private, seen only by you");
        tokio::task::block_in_place(|| runtime.block_on(holds.commit())).unwrap();
        for import in imports {
            let done = import.join().unwrap();
            assert_eq!(done.body["result"]["isError"], false, "{}", done.text);
        }
    });
    drop(alone);
    pool.close().await;
    assert_eq!(stored(&f).await.len(), 1);
    f.stop().await;
}
