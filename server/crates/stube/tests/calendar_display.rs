//! What a person hides or recolours for themselves: it is theirs alone, and it ends with
//! their access.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/calendar.rs"]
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

use household::{MARCH, demote, enabled, occurrences, shared_id};
use parity::{Fixture, Reply};
use people::{API, Person, count, publish, reaches, role, set_role, shape};
use serde_json::{Value, json};
use std::fmt::Write as _;
use uuid::Uuid;

const CHOICES: &str = "SELECT count(*) FROM m_calendar.calendar_display";
const SHARES: &str = "/api/v1/shares";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const VALIDATION: &str = "urn:stube:problem:validation";

fn last(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

async fn member(f: &Fixture) -> Person {
    Person::new(f, f.new_member().await).await
}

fn add(f: &Fixture, who: &Person, name: &str) -> String {
    let draft = json!({"name": name, "colour": "red"});
    let made = who.rest(f, "POST", "/calendars", "", &draft);
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn display(f: &Fixture, who: &Person, calendar: &str, choice: &Value) -> Reply {
    let path = format!("/calendars/{}/display", last(calendar));
    who.rest(f, "PATCH", &path, "", choice)
}

fn hide(f: &Fixture, who: &Person, calendar: &str) {
    let hidden = display(f, who, calendar, &json!({"hidden": true}));
    assert_eq!(hidden.status, 200, "{}", hidden.text);
    assert_eq!(hidden.body["hidden"], true, "{}", hidden.text);
}

/// The calendars as REST and MCP both list them.
fn list(f: &Fixture, who: &Person) -> Vec<Value> {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    let tool = who.tool(f, "list_calendars", &json!({}));
    assert_eq!(tool.structured(), &list.body, "{}", tool.text);
    list.body["items"].as_array().unwrap().clone()
}

fn listed(f: &Fixture, who: &Person, calendar: &str) -> Value {
    let mut items = list(f, who).into_iter();
    items.find(|item| item["id"] == calendar).unwrap()
}

/// Whether it is hidden, and its colour.
fn look(calendar: &Value) -> (bool, &str) {
    let hidden = calendar["hidden"].as_bool().unwrap();
    (hidden, calendar["colour"].as_str().unwrap())
}

fn own(f: &Fixture, who: &Person) -> String {
    let mut items = list(f, who).into_iter();
    let own = items.find(|item| item["kind"] == "private").unwrap();
    own["id"].as_str().unwrap().to_owned()
}

/// The titles in March, with these further questions.
fn titles(f: &Fixture, who: &Person, more: &[(&str, &str)]) -> Vec<String> {
    let found = occurrences(f, &who.callers, &[&MARCH, more].concat());
    assert_eq!(found.status, 200, "{}", found.text);
    let items = found.body["items"].as_array().unwrap().iter();
    items
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect()
}

/// Shares a calendar as its owner does on the screen. Returns the address of the share.
fn share(f: &Fixture, owner: &Person, calendar: &str, who: Option<&Person>) -> String {
    let mut share = json!({"object": calendar, "role": "viewer"});
    if let Some(who) = who {
        share["subject"] = format!("stube:core:account:{}", who.account.uuid()).into();
    } else {
        share["subject"] = format!("stube:core:household:{}", f.home.uuid()).into();
        share["audience"] = "members".into();
    }
    let made = f.rest(&owner.callers.0, "POST", SHARES, Some(share));
    assert!(made.status < 300, "{}", made.text);
    format!("{SHARES}/{}", made.body["id"].as_str().unwrap())
}

/// Its own server for each, because an assistant may call only so often.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn display_parity() {
    for (kind, colour) in [("shared", "blue"), ("private", "teal"), ("added", "red")] {
        hides_and_recolours(kind, colour).await;
    }
}

async fn hides_and_recolours(kind: &str, colour: &str) {
    let f = enabled().await;
    let anna = member(&f).await;
    add(&f, &anna, "Club");
    let calendars = list(&f, &anna);
    let calendar = calendars.iter().find(|item| item["kind"] == kind).unwrap();
    assert_eq!(look(calendar), (false, colour));
    let calendar = calendar["id"].as_str().unwrap();
    anna.create(&f, calendar, "Practice");
    for (choice, after) in [
        (json!({"hidden": true}), (true, colour)),
        (json!({"colour": "green"}), (true, "green")),
        // Its own colour again, and still hidden.
        (json!({"colour": null}), (true, colour)),
        (json!({"hidden": false, "colour": "pink"}), (false, "pink")),
        (json!({"hidden": true}), (true, "pink")),
    ] {
        let rest = display(&f, &anna, calendar, &choice);
        assert_eq!((rest.status, look(&rest.body)), (200, after), "{choice}");
        // Said only for a choice of their own.
        let chosen = after.1 != colour;
        let own = rest.body.get("calendar_colour");
        assert_eq!(own, chosen.then(|| json!(colour)).as_ref(), "{choice}");
        let mut input = choice.clone();
        input["calendar"] = calendar.into();
        let tool = anna.tool(&f, "set_display", &input);
        assert_eq!(tool.structured(), &rest.body, "{}", tool.text);
        assert_eq!(listed(&f, &anna, calendar), rest.body);
    }
    let one = ("calendar", calendar);
    for (more, there) in [
        (&[("shown", "true")][..], false),
        (&[one, ("shown", "true")], false),
        (&[one, ("shown", "false")], true),
        (&[one], true),
        (&[], true),
    ] {
        let expected: &[&str] = if there { &["Practice"] } else { &[] };
        assert_eq!(titles(&f, &anna, more), expected, "{more:?}");
    }
    // The phone has its own switches.
    let name = match kind {
        "shared" => "household",
        "private" => kind,
        _ => last(calendar),
    };
    let depth = [("Depth", "1")];
    let folders = anna.phone.send("PROPFIND", "/dav/calendar/", &depth, "");
    let folder = format!("<D:href>/dav/calendar/{name}/</D:href>");
    assert!(folders.text.contains(&folder), "{}", folders.text);
    let back = json!({"hidden": false, "colour": null});
    let back = display(&f, &anna, calendar, &back);
    assert_eq!(look(&back.body), (false, colour));
    assert_eq!(titles(&f, &anna, &[("shown", "true")]), ["Practice"]);
    assert_eq!(count(&f, CHOICES).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wrong_choice_changes_nothing() {
    let f = enabled().await;
    let anna = member(&f).await;
    let club = add(&f, &anna, "Club");
    for wrong in [
        json!({}),
        json!({"colour": "salmon"}),
        json!({"hidden": null}),
        json!({"hidden": "yes"}),
        json!({"hidden": true, "name": "Mine"}),
    ] {
        let rest = display(&f, &anna, &club, &wrong);
        assert_eq!((rest.status, rest.problem()), (400, VALIDATION), "{wrong}");
        let mut input = wrong.clone();
        input["calendar"] = club.as_str().into();
        let tool = anna.tool(&f, "set_display", &input);
        // The host refuses some of them by the schema.
        let refused = tool.body["result"]["isError"] == true || tool.body["error"].is_object();
        assert!(refused, "{}", tool.text);
    }
    assert_eq!(count(&f, CHOICES).await, 0);
    // A new colour for everyone shows, and the calendar stays hidden.
    display(&f, &anna, &club, &json!({"hidden": true, "colour": "pink"}));
    let path = format!("/calendars/{}", last(&club));
    let changed = anna.rest(&f, "PATCH", &path, "", &json!({"colour": "grey"}));
    assert_eq!(look(&changed.body), (true, "grey"), "{}", changed.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_choice_the_colour_follows_the_owner() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    share(&f, &anna, &club, Some(&ben));
    let paint = |colour: &str| {
        let path = format!("/calendars/{}", last(&club));
        let changed = anna.rest(&f, "PATCH", &path, "", &json!({"colour": colour}));
        assert_eq!(changed.status, 200, "{}", changed.text);
        // The owner does not learn that Ben chose one.
        assert!(changed.body.get("calendar_colour").is_none());
    };
    let seen = || {
        let club = listed(&f, &ben, &club);
        let text = |name: &str| club[name].as_str().map(str::to_owned);
        (text("colour").unwrap(), text("calendar_colour"))
    };
    // The same colour as the calendar's is a choice too: it stays when the owner's changes.
    display(&f, &ben, &club, &json!({"colour": "red"}));
    assert_eq!(seen(), ("red".to_owned(), Some("red".to_owned())));
    paint("grey");
    assert_eq!(seen(), ("red".to_owned(), Some("grey".to_owned())));
    display(&f, &ben, &club, &json!({"colour": null}));
    assert_eq!(seen(), ("grey".to_owned(), None));
    paint("purple");
    assert_eq!(seen(), ("purple".to_owned(), None));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn own_choice_is_invisible_to_others() {
    const TRACES: &str = "SELECT (SELECT count(*) FROM core.events)
        + (SELECT count(*) FROM core.activities) + (SELECT count(*) FROM core.notifications)
        + (SELECT count(*) FROM core.search_documents) + (SELECT count(*) FROM core.change_log)
        + (SELECT count(*) FROM core.authz_audit) + (SELECT acl_epoch FROM core.authz_revisions)";
    let f = enabled().await;
    let (anna, ben, admin) = (member(&f).await, member(&f).await, member(&f).await);
    role(&f, admin.account, "admin").await;
    let club = add(&f, &anna, "Club");
    share(&f, &anna, &club, None);
    let home = shared_id(&f);
    let shares = |who: &Person| {
        let path = format!("{SHARES}?object={club}");
        f.rest(&who.callers.0, "GET", &path, None).body
    };
    let seen = || {
        let lists = [&anna, &admin].map(|who| (list(&f, who), titles(&f, who, &MARCH[..0])));
        (lists, shares(&anna))
    };
    let before = (seen(), count(&f, TRACES).await);
    for calendar in [&home, &club] {
        let choice = json!({"hidden": true, "colour": "orange"});
        let hidden = display(&f, &ben, calendar, &choice);
        assert_eq!(look(&hidden.body), (true, "orange"), "{}", hidden.text);
        let input = json!({"calendar": calendar, "hidden": true});
        let tool = ben.tool(&f, "set_display", &input);
        assert_eq!(tool.structured(), &hidden.body, "{}", tool.text);
    }
    assert_eq!((seen(), count(&f, TRACES).await), before);
    // Someone else's new name leaves the choice as it is.
    let path = format!("/calendars/{}", last(&club));
    let renamed = anna.rest(
        &f,
        "PATCH",
        &path,
        "",
        &json!({"name": "Go", "colour": "grey"}),
    );
    assert_eq!(look(&renamed.body), (false, "grey"), "{}", renamed.text);
    let theirs = listed(&f, &ben, &club);
    assert_eq!(
        (look(&theirs), &theirs["name"]),
        ((true, "orange"), &json!("Go"))
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hidden_events_do_not_use_up_the_answer() {
    let f = enabled().await;
    let anna = member(&f).await;
    let club = add(&f, &anna, "Club");
    // More days than one answer finds.
    let mut file = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test\r\n".to_owned();
    for n in 0..60 {
        write!(
            file,
            "BEGIN:VEVENT\r\nUID:daily-{n}\r\nDTSTAMP:20270101T000000Z\r\n\
             DTSTART;VALUE=DATE:20270101\r\nRRULE:FREQ=DAILY\r\nSUMMARY:Daily\r\nEND:VEVENT\r\n"
        )
        .unwrap();
    }
    file.push_str("END:VCALENDAR\r\n");
    let headers = [("Content-Type", "text/calendar".to_owned())];
    let path = format!("{API}/calendars/{}/import", last(&club));
    let stored = f.rest_with_headers(&anna.callers.0, "POST", &path, &headers, Some(&file));
    assert_eq!(stored.status, 200, "{}", stored.text);
    anna.create(&f, &own(&f, &anna), "Dentist");
    let year = [
        ("from", "2027-01-01"),
        ("to", "2028-02-01"),
        ("time_zone", "Europe/Berlin"),
    ];
    let ask = |more: &[(&str, &str)]| occurrences(&f, &anna.callers, &[&year, more].concat());
    assert_eq!(ask(&[]).body["incomplete"], true);
    hide(&f, &anna, &club);
    assert_eq!(ask(&[]).body["incomplete"], true);
    let shown = ask(&[("shown", "true")]);
    assert_eq!(shown.body["incomplete"], false, "{}", shown.text);
    assert_eq!(shown.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(shown.body["items"][0]["title"], "Dentist");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn display_of_a_foreign_calendar_is_not_found() {
    let f = enabled().await;
    let (anna, ben, admin) = (member(&f).await, member(&f).await, member(&f).await);
    role(&f, admin.account, "admin").await;
    let (club, private) = (add(&f, &anna, "Club"), own(&f, &anna));
    let gone = add(&f, &ben, "Gone");
    let path = format!("/calendars/{}", last(&gone));
    assert_eq!(ben.rest(&f, "DELETE", &path, "", &Value::Null).status, 204);
    let choice = json!({"hidden": true});
    let refused = |who: &Person, calendar: &str| {
        let rest = display(&f, who, calendar, &choice);
        assert_eq!(
            (rest.status, rest.problem()),
            (404, NOT_FOUND),
            "{}",
            rest.text
        );
        let tool = who.tool(
            &f,
            "set_display",
            &json!({"calendar": calendar, "hidden": true}),
        );
        assert!(tool.text.contains(NOT_FOUND), "{}", tool.text);
        shape(&rest, last(calendar))
    };
    for who in [&ben, &admin] {
        let unknown = format!("stube:calendar:added:{}", Uuid::now_v7());
        let answer = refused(who, &unknown);
        for calendar in [&club, &private, &gone] {
            assert_eq!(refused(who, calendar), answer);
        }
    }
    // A token needs both scopes, and a guest has only what is theirs.
    let path = format!("{API}/calendars/{}/display", last(&private));
    for scope in ["calendar:read", "calendar:write"] {
        let token = f.token_for(anna.account, "user", scope, "/api");
        let answer = f.rest(&token, "PATCH", &path, Some(choice.clone()));
        assert_eq!(
            (answer.status, answer.problem()),
            (403, FORBIDDEN),
            "{scope}"
        );
    }
    let home = shared_id(&f);
    set_role(&f, anna.account, "guest").await;
    refused(&anna, &home);
    refused(&anna, &club);
    hide(&f, &anna, &private);
    demote(&f, ben.account).await;
    let nothing = display(&f, &ben, &home, &choice);
    assert_eq!((nothing.status, nothing.problem()), (403, FORBIDDEN));
    assert_eq!(count(&f, CHOICES).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn choices_go_with_the_account() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    share(&f, &anna, &club, Some(&ben));
    for calendar in [&shared_id(&f), &own(&f, &ben), &club] {
        hide(&f, &ben, calendar);
    }
    hide(&f, &anna, &club);
    assert_eq!(count(&f, CHOICES).await, 4);
    publish(&f, "account.deleted", ben.account).await;
    reaches(&f, CHOICES, 1).await;
    assert_eq!(look(&listed(&f, &anna, &club)), (true, "red"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn choices_end_with_the_access() {
    let f = enabled().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let end = |share: &str| {
        let ended = f.rest(&anna.callers.0, "DELETE", share, None);
        assert_eq!(ended.status, 204, "{}", ended.text);
    };
    hide(&f, &anna, &club);
    // Whoever gets the calendar again finds it as new. Its owner and others keep theirs.
    let by_name = share(&f, &anna, &club, Some(&ben));
    let by_household = share(&f, &anna, &club, None);
    hide(&f, &ben, &club);
    hide(&f, &cleo, &club);
    end(&by_household);
    reaches(&f, CHOICES, 2).await;
    assert_eq!(look(&listed(&f, &ben, &club)), (true, "red"));
    end(&by_name);
    reaches(&f, CHOICES, 1).await;
    share(&f, &anna, &club, None);
    for who in [&ben, &cleo] {
        assert_eq!(look(&listed(&f, who, &club)), (false, "red"));
    }

    // A deletion ends every share at once.
    hide(&f, &ben, &club);
    let path = format!("/calendars/{}", last(&club));
    assert_eq!(anna.rest(&f, "DELETE", &path, "", &Value::Null).status, 204);
    assert_eq!(count(&f, CHOICES).await, 1);
    let restored = anna.rest(&f, "POST", &format!("{path}/restore"), "", &Value::Null);
    assert_eq!(look(&restored.body), (true, "red"), "{}", restored.text);

    // A guest keeps what they chose for their own calendars, which wait for them.
    share(&f, &anna, &club, Some(&ben));
    let (theirs, private) = (add(&f, &ben, "Mine"), own(&f, &ben));
    for calendar in [&club, &shared_id(&f), &theirs, &private] {
        hide(&f, &ben, calendar);
    }
    assert_eq!(count(&f, CHOICES).await, 5);
    set_role(&f, ben.account, "guest").await;
    publish(&f, "membership.updated", ben.account).await;
    reaches(&f, CHOICES, 3).await;
    set_role(&f, ben.account, "member").await;
    assert_eq!(look(&listed(&f, &ben, &club)), (false, "red"));
    assert_eq!(look(&listed(&f, &ben, &theirs)), (true, "red"));
    f.stop().await;
}
