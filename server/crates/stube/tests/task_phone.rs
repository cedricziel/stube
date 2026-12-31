//! Task lists as a phone's own app finds them, and as its owner sees them on the web.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/task_people.rs"]
mod people;
#[path = "common/phone.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod phone;

#[path = "task_phone/deleted.rs"]
mod deleted;
#[path = "task_phone/weeks.rs"]
mod weeks;
#[path = "task_phone/writing.rs"]
mod writing;

use parity::{Fixture, Reply};
use people::{API, Person, setup, text};
use phone::Phone;
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use uuid::Uuid;

const HOME: &str = "/dav/tasks/";
const PRIVATE: &str = "/dav/tasks/private/";
const LIST: [(&str, &str); 1] = [("Depth", "1")];
const SCOPES: [&str; 2] = ["tasks:read", "tasks:write"];

async fn member(f: &Fixture) -> (Person, Phone) {
    let account = f.new_member().await;
    let person = Person::new(f, account).await;
    (person, Phone::scoped(f, account, &SCOPES).await)
}

fn add(f: &Fixture, who: &Person, name: &str, kind: &str) -> Value {
    let list = json!({"name": name, "kind": kind});
    who.send(f, "POST", "/lists", list)["id"].clone()
}

fn at(list: &Value) -> String {
    format!("{HOME}{}/", text(list))
}

fn file(folder: &str, task: &Value) -> String {
    format!("{folder}{}.ics", text(&task["id"]))
}

fn listed(phone: &Phone, path: &str) -> String {
    let found = phone.send("PROPFIND", path, &LIST, "");
    assert_eq!(found.status, 207, "{path}: {}", found.text);
    found.text
}

fn read(phone: &Phone, path: &str) -> Reply {
    let found = phone.send("GET", path, &[], "");
    assert_eq!(found.status, 200, "{path}: {}", found.text);
    found
}

fn hrefs(text: &str) -> Vec<&str> {
    let parts = text.split("<D:response><D:href>").skip(1);
    parts.map(|part| part.split('<').next().unwrap()).collect()
}

fn multiget(files: &[String]) -> String {
    let files = files
        .iter()
        .map(|file| format!("<D:href>{file}</D:href>"))
        .collect::<Vec<_>>()
        .concat();
    format!(
        r#"<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop>{files}</C:calendar-multiget>"#
    )
}

fn query(filter: &str) -> String {
    format!(
        r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><C:filter><C:comp-filter name="VCALENDAR">{filter}</C:comp-filter></C:filter></C:calendar-query>"#
    )
}

const TODO: &str = r#"<C:comp-filter name="VTODO"/>"#;

async fn sql(f: &Fixture, statement: &'static str) {
    let pool = f.admin_pool().await;
    sqlx::query(statement).execute(&pool).await.unwrap();
    pool.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_finds_every_list_with_its_name() {
    let f = setup().await;
    // Nobody has opened Tasks yet.
    let early = Phone::scoped(&f, f.new_member().await, &SCOPES).await;
    let first = listed(&early, HOME);
    assert_eq!(hrefs(&first).len(), 4, "{first}");
    for name in ["Shopping", "Chores", "Private"] {
        let name = format!("<D:displayname>{name}</D:displayname>");
        assert_eq!(first.matches(&name).count(), 1, "{first}");
    }

    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let club = add(&f, &anna, "Chess <club>", "added");
    let garden = add(&f, &anna, "Garden", "shared");
    let old = add(&f, &anna, "Old", "added");
    let path = format!("/lists/{}?revision=0", text(&old));
    anna.send(&f, "DELETE", &path, Value::Null);

    let home = listed(&phone, HOME);
    let mut expected = vec![HOME.to_owned(), PRIVATE.to_owned()];
    expected.extend([&anna.lists[0], &anna.lists[1], &club, &garden].map(at));
    let mut found = hrefs(&home);
    found.sort_unstable();
    expected.sort_unstable();
    assert_eq!(found, expected);
    assert!(home.contains("<D:displayname>Chess &lt;club&gt;</D:displayname>"));
    assert_eq!(home.matches(r#"name="VTODO""#).count(), 5);
    assert!(!home.contains("VEVENT"));
    let theirs = listed(&other, HOME);
    assert!(
        theirs.contains("Garden") && !theirs.contains("Chess"),
        "{theirs}"
    );

    // A new name is there the next time, at the same address.
    let renamed = json!({"name": "Go", "revision": 0});
    anna.send(&f, "PUT", &format!("/lists/{}", text(&club)), renamed);
    let again = phone.send("PROPFIND", &at(&club), &[("Depth", "0")], "");
    assert!(again.text.contains("<D:displayname>Go</D:displayname>"));
    let me = phone.send("PROPFIND", "/dav/tasks/me/", &[("Depth", "0")], "");
    assert!(me.text.contains(&format!("<D:href>{HOME}</D:href>")));
    drop(ben);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_reads_as_on_the_web() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let [shopping, chores, private] = &anna.lists;
    let milk = anna.item(&f, "Milk, 2 l", shopping);
    let bins = anna.chore(&f, "Bins", anna.account, chores);
    let mixed = anna.chore(&f, "Fridge", anna.account, shopping);
    let gift = anna.item(&f, "Present\nfor Ben", private);
    let (shop, week) = (at(shopping), at(chores));

    let expected = [file(&shop, &milk), file(&shop, &mixed)];
    let all = listed(&phone, &shop);
    let mut found = hrefs(&all);
    found.sort_unstable();
    assert_eq!(found, [shop.as_str(), &expected[0], &expected[1]]);
    let got = read(&phone, &expected[0]);
    assert!(
        got.text
            .contains("\r\nSUMMARY:Milk\\, 2 l\r\nSTATUS:NEEDS-ACTION\r\n")
    );
    assert!(!got.text.contains("RRULE"));
    assert_eq!(got.headers["content-type"], "text/calendar; charset=utf-8");
    let weekly = read(&phone, &file(&week, &bins)).text;
    for line in [
        "DUE;VALUE=DATE:20270105",
        "RRULE:FREQ=WEEKLY",
        "SUMMARY:Bins",
    ] {
        assert!(weekly.contains(&format!("\r\n{line}\r\n")), "{weekly}");
    }
    let gift = read(&phone, &file(PRIVATE, &gift)).text;
    assert!(gift.contains("\r\nSUMMARY:Present for Ben\r\n"), "{gift}");

    // The version stays until the task changes, and is the same everywhere.
    let tag = got.headers["etag"].clone();
    assert!(all.contains(tag.trim_matches('"')), "{all}");
    let known = [("If-None-Match", tag.as_str())];
    assert_eq!(phone.send("GET", &expected[0], &known, "").status, 304);
    let ctag = r#"<D:propfind xmlns:D="DAV:"><D:prop><S:getctag xmlns:S="http://calendarserver.org/ns/"/></D:prop></D:propfind>"#;
    let ctags = || phone.send("PROPFIND", HOME, &LIST, ctag).text;
    let before = ctags();
    assert_eq!(before, ctags());
    let path = format!("/shopping/{}/checked", text(&milk["id"]));
    let ticked = json!({"checked": true, "revision": milk["revision"]});
    anna.send(&f, "PUT", &path, ticked);
    assert_ne!(before, ctags());
    let after = phone.send("GET", &expected[0], &known, "");
    assert_eq!(after.status, 200);
    assert!(after.text.contains("\r\nSTATUS:COMPLETED\r\nCOMPLETED:"));
    assert_ne!(after.headers["etag"], tag);
    let head = phone.send("HEAD", &expected[0], &[], "");
    assert_eq!((head.status, head.text.as_str()), (200, ""));

    // Both reports say the same, and a name that is not there gets its own answer.
    let gone = format!("{shop}{}.ics", Uuid::now_v7());
    let named = [
        &expected[0],
        &expected[1],
        &gone,
        &format!("{shop}milk.ics"),
    ]
    .map(Clone::clone);
    let report = phone.send("REPORT", &shop, &LIST, &multiget(&named)).text;
    assert_eq!(hrefs(&report), named);
    assert_eq!(report.matches("404 Not Found").count(), 2, "{report}");
    assert!(report.contains("SUMMARY:Fridge&#13;\n"), "{report}");
    let report = phone.send("REPORT", &shop, &LIST, &query(TODO)).text;
    assert_eq!(hrefs(&report), expected);
    f.stop().await;
}

const METHODS: [&str; 6] = ["PROPFIND", "REPORT", "GET", "HEAD", "PROPPATCH", "OPTIONS"];

/// The answers at a list's address and at a task in it, also with a version known before.
fn answers(phone: &Phone, folder: &str, task: &str, tag: &str) -> Vec<(u16, String)> {
    let mut all = Vec::new();
    for path in [folder.to_owned(), format!("{folder}{task}.ics")] {
        for method in METHODS {
            for known in ["If-None-Match", "If-Match"] {
                let headers = [("Depth", "1"), (known, tag)];
                let body = if method == "REPORT" {
                    query(TODO)
                } else {
                    String::new()
                };
                let reply = phone.send(method, &path, &headers, &body);
                all.push((reply.status, reply.text));
            }
        }
    }
    all
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_deleted_and_unknown_lists_answer_alike() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let club = add(&f, &anna, "Club", "added");
    let shared = add(&f, &anna, "Garden", "shared");
    let secret = anna.item(&f, "Secret", &club);
    let task = text(&secret["id"]).to_owned();
    let tag = read(&phone, &file(&at(&club), &secret)).headers["etag"].clone();
    let unknown = answers(&other, &at(&json!(Uuid::now_v7())), &task, &tag);
    assert!(
        unknown.iter().all(|(status, _)| *status == 404),
        "{unknown:?}"
    );
    let same = |phone: &Phone, folder: &str| {
        assert_eq!(answers(phone, folder, &task, &tag), unknown, "{folder}");
    };
    same(&other, &at(&club));
    same(&other, &at(&anna.lists[2]));
    // The private list has one address, also for its owner.
    same(&phone, &at(&anna.lists[2]));
    for folder in [
        "/dav/tasks/household/",
        "/dav/tasks/x/",
        "/dav/tasks/PRIVATE/",
    ] {
        same(&other, folder);
    }
    // A task is only in its own list.
    for folder in [at(&shared), PRIVATE.to_owned()] {
        let path = format!("{folder}{task}.ics");
        for phone in [&phone, &other] {
            assert_eq!(
                phone
                    .send("GET", &path, &[("If-None-Match", &tag)], "")
                    .status,
                404
            );
        }
    }
    for id in [&club, &shared] {
        anna.send(
            &f,
            "DELETE",
            &format!("/lists/{}?revision=0", text(id)),
            Value::Null,
        );
        same(&phone, &at(id));
    }
    f.admin_sql(&["UPDATE core.accounts SET instance_admin=true"])
        .await;
    same(&other, &at(&club));
    drop(ben);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_that_moved_cannot_be_followed() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (_, other) = member(&f).await;
    let [shopping, _, private] = &anna.lists;
    let milk = anna.item(&f, "Milk", shopping);
    let old = file(&at(shopping), &milk);
    let tag = read(&other, &old).headers["etag"].clone();
    let path = format!("/shopping/{}/move", text(&milk["id"]));
    let to = json!({"list_id": private, "revision": milk["revision"]});
    let moved = anna.send(&f, "POST", &path, to);
    for phone in [&phone, &other] {
        assert_eq!(
            phone
                .send("GET", &old, &[("If-None-Match", &tag)], "")
                .status,
            404
        );
        let new = file(&at(shopping), &moved);
        assert_eq!(phone.send("GET", &new, &[], "").status, 404);
    }
    let new = file(PRIVATE, &moved);
    let text = read(&phone, &new).text;
    assert!(text.contains("SUMMARY:Milk") && !text.contains(milk["id"].as_str().unwrap()));
    assert_eq!(other.send("GET", &new, &[], "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removed_member_gets_nothing() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let milk = anna.item(&f, "Milk", &anna.lists[0]);
    let gift = anna.item(&f, "Present", &anna.lists[2]);
    let (milk, gift) = (file(&at(&anna.lists[0]), &milk), file(PRIVATE, &gift));
    let tag = read(&phone, &milk).headers["etag"].clone();
    let known = [("If-None-Match", tag.as_str())];

    // A guest has no part in the household's lists and keeps their own.
    sql(
        &f,
        "UPDATE core.memberships SET role='guest' WHERE role<>'owner'",
    )
    .await;
    assert_eq!(phone.send("GET", &milk, &known, "").status, 404);
    assert_eq!(hrefs(&listed(&phone, HOME)), [HOME, PRIVATE]);
    read(&phone, &gift);
    f.leave_home(anna.account).await;
    for path in [HOME, PRIVATE, &milk, &gift] {
        for method in METHODS {
            // Five refused sign-ins in a row would hide the answers to the rest.
            sql(&f, "DELETE FROM core.rate_limits").await;
            let answer = phone.send(method, path, &known, "");
            assert_eq!(answer.status, 401, "{method} {path}: {}", answer.text);
        }
    }
    assert_eq!(other.send("GET", &gift, &[], "").status, 404);
    // Only a password for tasks opens this address.
    for scopes in [&["calendar:read", "calendar:write"][..], &["tasks:write"]] {
        let phone = Phone::scoped(&f, ben.account, scopes).await;
        assert_eq!(phone.send("PROPFIND", HOME, &LIST, "").status, 403);
        assert_eq!(phone.send("GET", &milk, &known, "").status, 403);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_cannot_rename_or_add_a_list() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let club = add(&f, &anna, "Club", "added");
    let name = r#"<D:propertyupdate xmlns:D="DAV:"><D:set><D:prop><D:displayname>Mine</D:displayname></D:prop></D:set></D:propertyupdate>"#;
    for folder in [at(&club), PRIVATE.to_owned(), at(&anna.lists[0])] {
        assert_eq!(phone.send("PROPPATCH", &folder, &[], name).status, 403);
    }
    for folder in [at(&club), at(&json!(Uuid::now_v7())), format!("{HOME}new/")] {
        for method in ["MKCALENDAR", "MKCOL"] {
            assert_eq!(phone.send(method, &folder, &[], "").status, 403);
        }
    }
    let home = listed(&phone, HOME);
    assert!(home.contains("Club") && !home.contains("Mine"));
    assert_eq!(hrefs(&home).len(), 5, "{home}");
    let path = format!("{API}/lists");
    let lists = f.rest(&anna.user, "GET", &path, None);
    assert_eq!(lists.body["items"].as_array().unwrap().len(), 4);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_asks_within_limits() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let shop = at(&anna.lists[0]);
    let send = |method, depth, body: &str| {
        let reply = phone.send(method, &shop, &[("Depth", depth)], body);
        (reply.status, reply.text)
    };
    assert_eq!(send("PROPFIND", "infinity", "").0, 403);
    // Only spaces ask for everything, as no text does.
    assert_eq!(send("PROPFIND", "1", &" ".repeat(4 << 10)).0, 207);
    assert_eq!(send("PROPFIND", "1", &" ".repeat((4 << 10) + 1)).0, 413);
    assert_eq!(send("REPORT", "1", &" ".repeat((64 << 10) + 1)).0, 413);
    let names = |count| vec![format!("{shop}{}.ics", Uuid::nil()); count];
    assert_eq!(send("REPORT", "1", &multiget(&names(200))).0, 207);
    assert_eq!(send("REPORT", "1", &multiget(&names(201))).0, 400);
    for elsewhere in [
        "/dav/calendar/private/a.ics",
        "/dav/tasks/private/a.ics",
        "a.ics",
    ] {
        assert_eq!(
            send("REPORT", "1", &multiget(&[elsewhere.to_owned()])).0,
            400
        );
    }
    // Another question is refused, not answered as if it had asked for all tasks.
    let range =
        r#"<C:comp-filter name="VTODO"><C:time-range start="20270101T000000Z"/></C:comp-filter>"#;
    for filter in [
        range,
        r#"<C:comp-filter name="VEVENT"/>"#,
        r"<C:is-not-defined/>",
    ] {
        let (status, text) = send("REPORT", "1", &query(filter));
        assert_eq!(status, 403);
        assert!(text.contains("supported-filter"), "{text}");
    }
    assert_eq!(phone.send("REPORT", HOME, &LIST, &query(TODO)).status, 405);
    assert_eq!(phone.send("POST", &names(1)[0], &[], "").status, 405);

    let fill = "INSERT INTO m_tasks.shopping_items (household_id,id,label)
                SELECT household_id,gen_random_uuid(),'x' FROM m_tasks.lists,generate_series(1,5000)
                WHERE legacy='shopping'";
    sql(&f, fill).await;
    assert_eq!(hrefs(&listed(&phone, &shop)).len(), 5_001);
    assert_eq!(hrefs(&send("REPORT", "1", &query(TODO)).1).len(), 5_000);
    anna.item(&f, "One more", &anna.lists[0]);
    assert_eq!(send("PROPFIND", "1", "").0, 507);
    assert_eq!(send("REPORT", "1", &query(TODO)).0, 507);
    // The others are still there.
    listed(&phone, PRIVATE);
    f.stop().await;
}
