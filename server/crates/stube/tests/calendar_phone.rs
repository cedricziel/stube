//! Calendars that a person adds, as their phone and the phones of others find them.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/calendar_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/phone.rs"]
mod phone;

use household::enabled;
use parity::{Fixture, Reply};
use people::{Person, role, shape};
use phone::Phone;
use serde_json::{Value, json};
use uuid::Uuid;

const NAME: &str = "Chess <club>";
const HOME: &str = "/dav/calendar/";
const HOUSEHOLD: &str = "/dav/calendar/household/";
const PRIVATE: &str = "/dav/calendar/private/";
const PICKUP: &str = include_str!("../../../../docs/calendar/pickup.ics");
const NEW: [(&str, &str); 2] = [("If-None-Match", "*"), ("Content-Type", "text/calendar")];
const LIST: [(&str, &str); 1] = [("Depth", "1")];
const WRITES: [&str; 4] = ["write-content", "write-properties", "bind", "unbind"];

/// Adds a calendar. Returns its ID in a path and its address for a phone.
fn add(f: &Fixture, who: &Person, draft: &Value) -> (String, String) {
    let made = who.rest(f, "POST", "/calendars", "", draft);
    assert_eq!(made.status, 201, "{}", made.text);
    let id = made.body["id"].as_str().unwrap().rsplit(':').next();
    let id = id.unwrap().to_owned();
    let folder = format!("{HOME}{id}/");
    (id, folder)
}

/// What a phone finds at an address, without what is inside.
fn at(phone: &Phone, path: &str) -> String {
    let found = phone.send("PROPFIND", path, &[("Depth", "0")], "");
    assert_eq!(found.status, 207, "{path}: {}", found.text);
    found.text
}

fn coloured(text: &str, colour: &str) -> bool {
    text.contains(&format!("ical/\">{colour}FF</"))
}

fn may(text: &str, privilege: &str) -> bool {
    text.contains(&format!("<D:privilege><D:{privilege}/></D:privilege>"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_finds_added_calendars_with_name_and_colour() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (id, club) = add(&f, &anna, &json!({"name": NAME, "colour": "red"}));
    let home = anna.phone.send("PROPFIND", HOME, &LIST, "").text;
    for path in [HOUSEHOLD, PRIVATE, &club] {
        assert!(home.contains(&format!("<D:href>{path}</D:href>")), "{home}");
    }
    let found = at(&anna.phone, &club);
    let named = "<D:displayname>Chess &lt;club&gt;</D:displayname>";
    assert!(found.contains(named), "{found}");
    assert!(coloured(&found, "#B0361C"), "{found}");
    assert!(coloured(&at(&anna.phone, HOUSEHOLD), "#3767B5"));
    assert!(coloured(&at(&anna.phone, PRIVATE), "#1B6B62"));
    let reader = Phone::scoped(&f, anna.account, &["calendar:read"]).await;
    for path in [HOUSEHOLD, PRIVATE, &club] {
        let (writer, reader) = (at(&anna.phone, path), at(&reader, path));
        for text in [&writer, &reader] {
            assert!(may(text, "read") && may(text, "read-current-user-privilege-set"));
        }
        // The app password decides too, not only the person.
        assert!(WRITES.iter().all(|name| may(&writer, name)), "{writer}");
        assert!(!WRITES.iter().any(|name| may(&reader, name)), "{reader}");
    }

    let file = format!("{club}pickup.ics");
    let made = anna.phone.send("PUT", &file, &NEW, PICKUP);
    assert_eq!(made.status, 201, "{}", made.text);
    let path = format!("/calendars/{id}");
    let renamed = anna.rest(&f, "PATCH", &path, "", &json!({"name": "Go club"}));
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    assert_eq!(renamed.body["events"], 1);
    let after = anna.phone.send("PROPFIND", &club, &LIST, "").text;
    assert!(after.contains("<D:displayname>Go club</D:displayname>"));
    assert!(after.contains(made.headers["etag"].trim_matches('"')));
    let report = format!(
        r#"<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:prop><D:getetag/><C:calendar-data/></D:prop><D:href>{file}</D:href></C:calendar-multiget>"#
    );
    let report = anna.phone.send("REPORT", &club, &LIST, &report);
    assert_eq!(report.status, 207, "{}", report.text);
    assert!(report.text.contains("Practice pickup"), "{}", report.text);
    // The same file is not in the other calendars.
    for other in [HOUSEHOLD, PRIVATE] {
        let path = format!("{other}pickup.ics");
        assert_eq!(anna.phone.send("GET", &path, &[], "").status, 404);
    }
    let tag = [("If-Match", made.headers["etag"].as_str())];
    assert_eq!(anna.phone.send("DELETE", &club, &tag, "").status, 403);
    assert_eq!(anna.phone.send("DELETE", &file, &tag, "").status, 204);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn default_addresses_and_etags_are_unchanged() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let mut tags = Vec::new();
    for folder in [HOUSEHOLD, PRIVATE] {
        let file = format!("{folder}pickup.ics");
        let made = anna.phone.send("PUT", &file, &NEW, PICKUP);
        assert_eq!(made.status, 201, "{}", made.text);
        tags.push((file, made.headers["etag"].clone()));
    }
    let listed = |path| anna.phone.send("PROPFIND", path, &LIST, "").text;
    let before = [HOUSEHOLD, PRIVATE].map(listed);
    let (_, club) = add(&f, &anna, &json!({"name": NAME}));
    let file = format!("{club}pickup.ics");
    assert_eq!(anna.phone.send("PUT", &file, &NEW, PICKUP).status, 201);
    assert_eq!([HOUSEHOLD, PRIVATE].map(listed), before);
    for (file, tag) in &tags {
        let known = [("If-None-Match", tag.as_str())];
        assert_eq!(anna.phone.send("GET", file, &known, "").status, 304);
    }
    f.stop().await;
}

/// The answers of every method at a calendar's address and at an event in it.
fn tried(who: &Person, folder: &str) -> Vec<Reply> {
    let file = format!("{folder}pickup.ics");
    let edit = [("If-Match", "\"x\""), ("Content-Type", "text/calendar")];
    let mut answers = Vec::new();
    for path in [folder, &file] {
        for method in ["OPTIONS", "PROPFIND", "REPORT", "GET", "HEAD", "DELETE"] {
            answers.push(who.phone.send(method, path, &LIST, ""));
        }
        for headers in [NEW, edit] {
            answers.push(who.phone.send("PUT", path, &headers, PICKUP));
        }
    }
    answers
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_deleted_and_unknown_addresses_answer_alike() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let owner = Person::new(&f, f.new_member().await).await;
    role(&f, owner.account, "owner").await;
    let (id, club) = add(&f, &anna, &json!({"name": NAME}));
    let file = format!("{club}pickup.ics");
    assert_eq!(anna.phone.send("PUT", &file, &NEW, PICKUP).status, 201);
    let nothing = Uuid::now_v7().to_string();
    let unknown = format!("{HOME}{nothing}/");
    let alike = |who: &Person| {
        let (theirs, free) = (tried(who, &club), tried(who, &unknown));
        for (n, (theirs, free)) in theirs.iter().zip(&free).enumerate() {
            assert_eq!(theirs.status, 404, "{n}: {}", theirs.text);
            assert_eq!(shape(theirs, &id), shape(free, &nothing), "{n}");
        }
        let home = who.phone.send("PROPFIND", HOME, &LIST, "").text;
        assert!(!home.contains(&id) && !home.contains("Chess"), "{home}");
    };
    alike(&owner);
    // Another way to write the address opens nothing.
    for path in [
        format!("{HOME}{id}"),
        format!("{HOME}{}/", id.to_uppercase()),
        format!("{HOME}{}/", id.replace('-', "")),
    ] {
        let answer = anna.phone.send("PROPFIND", &path, &LIST, "");
        assert_eq!(answer.status, 404, "{path}");
    }

    let path = format!("/calendars/{id}");
    let gone = anna.rest(&f, "DELETE", &path, "", &Value::Null);
    assert_eq!(gone.status, 204, "{}", gone.text);
    alike(&anna);
    let path = format!("{path}/restore");
    let back = anna.rest(&f, "POST", &path, "", &Value::Null);
    assert_eq!(back.status, 200, "{}", back.text);
    assert_eq!(anna.phone.send("GET", &file, &[], "").text, PICKUP);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mkcalendar_is_refused() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (_, club) = add(&f, &anna, &json!({"name": NAME}));
    let free = format!("{HOME}{}/", Uuid::now_v7());
    for method in ["MKCALENDAR", "MKCOL"] {
        // Whether the address is taken, and by whom, does not show.
        for path in [&free, &club, HOUSEHOLD, "/dav/calendar/new/"] {
            let answer = ben.phone.send(method, path, &[], "");
            assert_eq!((answer.status, answer.text.as_str()), (403, ""), "{path}");
        }
    }
    let home = ben.phone.send("PROPFIND", HOME, &LIST, "").text;
    assert_eq!(home.matches("<D:response>").count(), 3, "{home}");
    f.stop().await;
}

const PALE: &str = "#D6409FFF";
const PINK: &str = "#A83F73";
const CHOICES: &str = "SELECT count(*) FROM m_calendar.calendar_display";

/// Sets properties, given as XML.
fn patch(phone: &Phone, path: &str, props: &str) -> Reply {
    let body = format!(
        r#"<D:propertyupdate xmlns:D="DAV:" xmlns:A="http://apple.com/ns/ical/"><D:set><D:prop>{props}</D:prop></D:set></D:propertyupdate>"#
    );
    phone.send("PROPPATCH", path, &[], &body)
}

fn paint(phone: &Phone, path: &str, colour: &str) -> Reply {
    let props = format!("<A:calendar-color>{colour}</A:calendar-color>");
    patch(phone, path, &props)
}

/// The colour of a calendar in the list, by its name.
fn listed(f: &Fixture, who: &Person, name: &str) -> String {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    let items = list.body["items"].as_array().unwrap();
    let found = items.iter().find(|item| item["name"] == name).unwrap();
    found["colour"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_colour_becomes_the_nearest_own_colour() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (id, club) = add(&f, &anna, &json!({"name": "Club", "colour": "red"}));
    for (path, name) in [
        (HOUSEHOLD, "Household"),
        (PRIVATE, "Private"),
        (club.as_str(), "Club"),
    ] {
        let set = paint(&anna.phone, path, PALE);
        assert_eq!(set.status, 207, "{}", set.text);
        assert!(set.text.contains("HTTP/1.1 200 OK"), "{}", set.text);
        assert!(!set.text.contains("HTTP/1.1 4"), "{}", set.text);
        assert!(coloured(&at(&anna.phone, path), PINK), "{name}");
        assert_eq!(listed(&f, &anna, name), "pink");
    }
    assert!(coloured(&at(&ben.phone, HOUSEHOLD), "#3767B5"));
    assert_eq!(listed(&f, &ben, "Household"), "blue");
    assert_eq!(listed(&f, &ben, "Private"), "teal");
    assert_eq!(people::count(&f, CHOICES).await, 3);

    // One that cannot be read changes nothing.
    let odd = paint(&anna.phone, &club, "salmon");
    assert!(odd.text.contains("HTTP/1.1 409 Conflict"), "{}", odd.text);
    assert_eq!(listed(&f, &anna, "Club"), "pink");
    // The person changes the colour in Stube later. That is what they see from then on.
    let change = |body: Value| {
        let saved = anna.rest(&f, "PATCH", &format!("/calendars/{id}"), "", &body);
        assert_eq!(saved.status, 200, "{}", saved.text);
        saved.body["colour"].clone()
    };
    assert_eq!(change(json!({"name": "Club"})), "pink");
    assert_eq!(change(json!({"colour": "green"})), "green");
    assert!(coloured(&at(&anna.phone, &club), "#3F7029"));
    let remove = r#"<D:propertyupdate xmlns:D="DAV:" xmlns:A="http://apple.com/ns/ical/"><D:remove><D:prop><A:calendar-color/></D:prop></D:remove></D:propertyupdate>"#;
    let removed = anna.phone.send("PROPPATCH", HOUSEHOLD, &[], remove);
    assert_eq!(removed.status, 207, "{}", removed.text);
    assert_eq!(listed(&f, &anna, "Household"), "blue");

    // A phone that may only read, and somebody else's calendar.
    let reader = Phone::scoped(&f, anna.account, &["calendar:read"]).await;
    assert_eq!(paint(&reader, HOUSEHOLD, PALE).status, 403);
    let nothing = Uuid::now_v7().to_string();
    let theirs = paint(&ben.phone, &club, PALE);
    let unknown = paint(&ben.phone, &format!("{HOME}{nothing}/"), PALE);
    assert_eq!(theirs.status, 404);
    assert_eq!(shape(&theirs, &id), shape(&unknown, &nothing));
    assert_eq!(people::count(&f, CHOICES).await, 1);
    // What is left goes with the account.
    people::publish(&f, "account.deleted", anna.account).await;
    people::reaches(&f, CHOICES, 0).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_cannot_rename_a_calendar() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let (_, club) = add(&f, &anna, &json!({"name": "Club", "colour": "red"}));
    for path in [HOUSEHOLD, PRIVATE, &club] {
        let before = at(&anna.phone, path);
        for fixed in [
            "<D:displayname>Family</D:displayname>",
            "<A:calendar-order>3</A:calendar-order>",
        ] {
            let colour = format!("<A:calendar-color>{PALE}</A:calendar-color>");
            let answer = patch(&anna.phone, path, &format!("{colour}{fixed}"));
            assert_eq!(answer.status, 207, "{}", answer.text);
            for part in [
                "HTTP/1.1 403 Forbidden",
                "<D:error><D:cannot-modify-protected-property/></D:error>",
                "HTTP/1.1 424 Failed Dependency",
            ] {
                assert!(answer.text.contains(part), "{part}: {}", answer.text);
            }
        }
        assert_eq!(at(&anna.phone, path), before);
    }
    assert_eq!(people::count(&f, CHOICES).await, 0);
    for path in [HOME, "/dav/calendar/me/"] {
        assert_eq!(paint(&anna.phone, path, PALE).status, 405);
    }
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
    let home = phone.send("PROPFIND", HOME, &LIST, ASK);
    assert!(home.text.contains(tag), "{}", home.text);
    tag.to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_tag_of_a_calendar_follows_every_change() {
    let f = enabled().await;
    let anna = Person::new(&f, f.new_member().await).await;
    let ben = Person::new(&f, f.new_member().await).await;
    let (club_id, club) = add(&f, &anna, &json!({"name": "Club", "colour": "red"}));
    let tags = || [HOUSEHOLD, PRIVATE, &club].map(|path| ctag(&anna.phone, path));
    let empty = tags();
    assert_eq!(tags(), empty);

    let file = format!("{PRIVATE}pickup.ics");
    assert_eq!(anna.phone.send("PUT", &file, &NEW, PICKUP).status, 201);
    let added = tags();
    assert_ne!(added[1], empty[1]);
    assert_eq!([&added[0], &added[2]], [&empty[0], &empty[2]]);

    // The same name with another text.
    let found = anna.phone.send("GET", &file, &[], "");
    let old = [("If-Match", found.headers["etag"].as_str()), NEW[1]];
    let text = PICKUP.replace("SUMMARY:", "SUMMARY:New ");
    assert_eq!(anna.phone.send("PUT", &file, &old, &text).status, 204);
    let changed = tags();
    assert_ne!(changed[1], added[1]);

    // A move changes both sides.
    let days = "/occurrences?from=2027-03-01&to=2027-04-01&time_zone=UTC";
    let listed = anna.rest(&f, "GET", days, "", &json!(null));
    let event = &listed.body["items"][0];
    let id = event["id"].as_str().unwrap().rsplit(':').next().unwrap();
    let calendars = anna.rest(&f, "GET", "/calendars", "", &json!(null)).body;
    let mut calendars = calendars["items"].as_array().unwrap().iter();
    let to = calendars.find(|one| one["id"].as_str().unwrap().ends_with(&club_id));
    let to = json!({"calendar": to.unwrap()["id"]});
    let path = format!("/events/{id}/move");
    let moved = anna.rest(&f, "POST", &path, event["etag"].as_str().unwrap(), &to);
    assert_eq!(moved.status, 200, "{}", moved.text);
    let after = tags();
    assert_eq!(after[1], empty[1], "nothing is left in it");
    assert_ne!(after[2], changed[2]);

    // Two people who see the same cannot find that out from the tag.
    assert_ne!(ctag(&ben.phone, HOUSEHOLD), after[0]);
    assert_eq!(ben.phone.send("PROPFIND", &club, &LIST, "").status, 404);

    let removed = anna.rest(
        &f,
        "DELETE",
        &format!("/calendars/{club_id}"),
        "",
        &json!(null),
    );
    assert!(removed.status < 300, "{}", removed.text);
    let back = anna.rest(
        &f,
        "POST",
        &format!("/calendars/{club_id}/restore"),
        "",
        &json!(null),
    );
    assert!(back.status < 300, "{}", back.text);
    assert_eq!(tags(), after, "the same events are back");
    f.stop().await;
}
