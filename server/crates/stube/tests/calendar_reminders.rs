//! Reminders of events through REST and MCP, and when an assistant has to ask first.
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
#[expect(dead_code, reason = "only what other test binaries use needs a phone")]
mod phone;

use household::{demote, enable, enabled};
use parity::{Fixture, Reply};
use people::{Person, count, event, let_in, yes};
use serde_json::{Value, json};
use uuid::Uuid;

const REQUIRED: &str = "urn:stube:problem:mcp:confirmation-required";
const FOR_HOUSEHOLD: &str = "Household, seen by all but guests: ";
const DAY: &str = "23 March 2027, 10:00 (Europe/Berlin)";

async fn member(f: &Fixture) -> Person {
    Person::new(f, f.new_member().await).await
}

/// The household's calendar or the caller's own.
fn calendar(f: &Fixture, who: &Person, kind: &str) -> String {
    let list = who.rest(f, "GET", "/calendars", "", &Value::Null);
    let items = list.body["items"].as_array().unwrap();
    let found = items.iter().find(|item| item["kind"] == kind).unwrap();
    found["id"].as_str().unwrap().to_owned()
}

fn add(f: &Fixture, who: &Person, name: &str) -> String {
    let made = who.rest(f, "POST", "/calendars", "", &json!({"name": name}));
    assert_eq!(made.status, 201, "{}", made.text);
    made.body["id"].as_str().unwrap().to_owned()
}

fn with(calendar: &str, reminders: Value) -> Value {
    let mut event = event(calendar, "Choir");
    event["reminders"] = reminders;
    event
}

fn before(minutes: i32) -> Value {
    json!({"minutes_before_start": minutes})
}

/// The last part of the ID, and the revision.
fn made(reply: &Value) -> (String, String) {
    let id = reply["id"].as_str().unwrap().rsplit(':').next().unwrap();
    (id.to_owned(), reply["etag"].as_str().unwrap().to_owned())
}

fn create(f: &Fixture, who: &Person, calendar: &str, reminders: Value) -> (String, String) {
    let saved = who.rest(f, "POST", "/events", "", &with(calendar, reminders));
    assert_eq!(saved.status, 201, "{}", saved.text);
    made(&saved.body)
}

fn save(f: &Fixture, who: &Person, calendar: &str, ical: &str) -> (String, String) {
    let id = Uuid::now_v7().to_string();
    let body = json!({"calendar": calendar, "ical": ical});
    let saved = who.rest(f, "PUT", &format!("/events/{id}"), "", &body);
    assert_eq!(saved.status, 200, "{}", saved.text);
    (id, saved.headers["etag"].clone())
}

/// The arguments of a call on a stored event.
fn on((id, tag): &(String, String), more: Value) -> Value {
    let mut args = more;
    args["id"] = format!("stube:calendar:event:{id}").into();
    args["if_match"] = tag.as_str().into();
    args
}

fn keyed(mut args: Value) -> Value {
    args["idempotency_key"] = Uuid::now_v7().to_string().into();
    args
}

/// What the person is asked, without the title of the tool. `None` when the call ran.
fn asked(f: &Fixture, who: &Person, tool: &str, args: &Value) -> Option<String> {
    let reply = who.asks(f, tool, &keyed(args.clone()));
    let message = &reply.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    let Some(message) = message.as_str() else {
        assert_eq!(reply.body["result"]["isError"], false, "{}", reply.text);
        return None;
    };
    let (_, text) = message.split_once(": \"").unwrap();
    Some(text.split_once('"').unwrap().0.to_owned())
}

/// The alarms of the stored event, as they are written.
fn alarms(f: &Fixture, who: &Person, id: &str) -> Vec<String> {
    let read = who.text(f, id);
    let ical = read.body["ical"].as_str().unwrap().replace("\r\n", "\n");
    ical.split("BEGIN:VALARM\n")
        .skip(1)
        .map(|rest| rest.split("END:VALARM").next().unwrap().to_owned())
        .collect()
}

fn text(rule: &str, alarms: &[&str]) -> String {
    let alarms: String = alarms.iter().map(|alarm| alarm_text(alarm)).collect();
    format!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Example//Phone//EN\nBEGIN:VEVENT\nUID:choir@example.org\nDTSTAMP:20270101T000000Z\nSUMMARY:Choir\nDTSTART:20270323T090000Z\nDTEND:20270323T100000Z\n{rule}{alarms}END:VEVENT\nEND:VCALENDAR\n"
    )
    .replace('\n', "\r\n")
}

fn alarm_text(trigger: &str) -> String {
    format!(
        "BEGIN:VALARM\nACTION:AUDIO\nTRIGGER:{trigger}\nDESCRIPTION:Choir\nX-SOUND:Bell\nEND:VALARM\n"
    )
}

/// The same series with an alarm of its own on this day of March.
fn changed_day(series: &str, day: u8, trigger: &str) -> String {
    let part = format!(
        "BEGIN:VEVENT\nUID:choir@example.org\nRECURRENCE-ID:202703{day}T090000Z\nDTSTAMP:20270101T000000Z\nSUMMARY:Choir\nDTSTART:202703{day}T090000Z\nDTEND:202703{day}T100000Z\n{}END:VEVENT\nEND:VCALENDAR",
        alarm_text(trigger)
    );
    series.replace("END:VCALENDAR", &part.replace('\n', "\r\n"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reminders_through_rest_and_mcp_are_the_same() {
    let f = enabled().await;
    let anna = member(&f).await;
    let private = calendar(&f, &anna, "private");
    let event = with(&private, json!([before(10), before(1_440)]));
    let rest = anna.rest(&f, "POST", "/events", "", &event);
    assert_eq!(rest.status, 201, "{}", rest.text);
    let mcp = anna.tool(&f, "create_event", &event);
    let numbered =
        json!([{"id": 0, "minutes_before_start": 10}, {"id": 1, "minutes_before_start": 1_440}]);
    for (n, saved) in [&rest.body, mcp.structured()].into_iter().enumerate() {
        assert_eq!(saved["event"]["reminders"], numbered, "{saved}");
        let (id, tag) = made(saved);
        let read = anna.text(&f, &id);
        let tool = anna.tool(&f, "get_event", &json!({"id": saved["id"]}));
        assert_eq!(tool.structured(), &read.body);
        assert_eq!(read.body["event"], saved["event"]);
        assert_eq!(read.body["has_reminder"], true);
        assert!(alarms(&f, &anna, &id)[0].contains("TRIGGER:-PT10M\n"));

        // One stays, one gets another time, and a new one comes.
        let list =
            json!({"reminders": [{"id": 1}, {"id": 0, "minutes_before_start": 30}, before(0)]});
        let changed = if n == 0 {
            anna.rest(&f, "PATCH", &format!("/events/{id}"), &tag, &list)
                .body
        } else {
            let changed = anna.tool(&f, "update_event", &on(&(id.clone(), tag), list));
            changed.structured().clone()
        };
        let times: Vec<_> = changed["event"]["reminders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["minutes_before_start"].as_i64().unwrap())
            .collect();
        assert_eq!(times, [30, 1_440, 0], "{changed}");
        let (_, tag) = made(&changed);
        let none = anna.rest(
            &f,
            "PATCH",
            &format!("/events/{id}"),
            &tag,
            &json!({"reminders": []}),
        );
        assert_eq!(none.body["event"].get("reminders"), None, "{}", none.text);
        assert_eq!(anna.text(&f, &id).body["has_reminder"], false);
    }

    // The same answer to what cannot be stored.
    for (reminders, at) in [
        (json!([before(-1)]), "/reminders/0"),
        (json!([before(10), before(10)]), "/reminders/1"),
        (json!([1, 2, 3, 4, 5, 6].map(before)), "/reminders/0"),
        (json!([{"id": 0}]), "/reminders/0"),
        (json!([{"minutes_before_start": null}]), "/reminders/0"),
    ] {
        let event = with(&private, reminders);
        let rest = anna.rest(&f, "POST", "/events", "", &event);
        assert_eq!(rest.status, 400, "{}", rest.text);
        assert_eq!(rest.body["type"], "urn:stube:problem:validation");
        assert_eq!(rest.body["errors"][0]["pointer"], at, "{}", rest.text);
        let mcp = anna.tool(&f, "create_event", &event);
        assert!(mcp.text.contains(at), "{}", mcp.text);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_without_reminders_keeps_them() {
    let f = enabled().await;
    let anna = member(&f).await;
    let source = text("", &["-PT25M", "-PT5M"]);
    let (id, tag) = save(&f, &anna, &calendar(&f, &anna, "private"), &source);
    let stored = alarms(&f, &anna, &id);
    let path = format!("/events/{id}");
    let changed = anna.rest(&f, "PATCH", &path, &tag, &json!({"title": "Late choir"}));
    assert_eq!(
        changed.body["event"]["reminders"][0],
        json!({"id": 0, "minutes_before_start": 25})
    );
    assert_eq!(alarms(&f, &anna, &id), stored);

    // Only the time of one changes, and its sound stays.
    let (_, tag) = made(&changed.body);
    let list = json!({"reminders": [{"id": 0, "minutes_before_start": 30}, {"id": 1}]});
    let changed = anna.rest(&f, "PATCH", &path, &tag, &list);
    assert_eq!(changed.status, 200, "{}", changed.text);
    let now = alarms(&f, &anna, &id);
    assert_eq!(now[0], stored[0].replace("-PT25M", "-PT30M"));
    assert_eq!(now[1], stored[1]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stale_revision_changes_no_reminder() {
    let f = enabled().await;
    let anna = member(&f).await;
    let private = calendar(&f, &anna, "private");
    let (id, old) = create(&f, &anna, &private, json!([before(10)]));
    let path = format!("/events/{id}");
    let newer = anna.rest(
        &f,
        "PATCH",
        &path,
        &old,
        &json!({"reminders": [before(20)]}),
    );
    assert_eq!(newer.status, 200, "{}", newer.text);
    let list = json!({"reminders": [{"id": 0, "minutes_before_start": 60}]});
    let stale = anna.rest(&f, "PATCH", &path, &old, &list);
    assert_eq!(stale.status, 412, "{}", stale.text);
    let stale = anna.tool(&f, "update_event", &on(&(id.clone(), old), list));
    assert!(stale.text.contains("\"status\":412"), "{}", stale.text);
    assert!(alarms(&f, &anna, &id)[0].contains("-PT20M"));
    f.stop().await;
}

/// The status of an answer through either surface.
fn status(reply: &Reply) -> u64 {
    let problem = &reply.body["result"]["_meta"]["dev.stube/problem"]["status"];
    problem.as_u64().unwrap_or_else(|| reply.status.into())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn can_see_cannot_set_a_reminder() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club");
    let_in(&f, &club, "viewer", Some(&ben)).await;
    let event = create(&f, &anna, &club, json!([before(10)]));
    let stored = alarms(&f, &anna, &event.0);
    let list = json!({"reminders": [before(5)]});
    let path = format!("/events/{}", event.0);
    // Ben sees it, and nobody asks him to agree to what he cannot do.
    assert_eq!(
        ben.text(&f, &event.0).body["event"]["reminders"][0]["minutes_before_start"],
        10
    );
    for denied in [
        ben.rest(&f, "PATCH", &path, &event.1, &list),
        ben.rest(&f, "POST", "/events", "", &with(&club, json!([before(5)]))),
        ben.confirmed(&f, "update_event", &on(&event, list.clone())),
        ben.confirmed(&f, "create_event", &with(&club, json!([before(5)]))),
    ] {
        assert_eq!(status(&denied), 403, "{}", denied.text);
    }
    assert_eq!(alarms(&f, &anna, &event.0), stored);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_and_outsider_cannot_set_a_reminder() {
    let f = enabled().await;
    let anna = member(&f).await;
    let guest = member(&f).await;
    let shared = calendar(&f, &anna, "shared");
    let event = create(&f, &anna, &shared, json!([before(10)]));
    let stored = alarms(&f, &anna, &event.0);
    demote(&f, guest.account).await;
    f.join_other().await;
    enable(&f, f.other).await;
    let away = f.token(
        "user",
        "core:read calendar:read calendar:write",
        "/api",
        f.other,
    );

    let list = json!({"reminders": [before(5)]});
    let path = format!("/events/{}", event.0);
    let plain = guest.rest(&f, "PATCH", &path, &event.1, &json!({"title": "Mine"}));
    let denied = guest.rest(&f, "PATCH", &path, &event.1, &list);
    assert!([403, 404].contains(&denied.status), "{}", denied.text);
    assert_eq!(denied.status, plain.status);
    let denied = guest.rest(
        &f,
        "POST",
        "/events",
        "",
        &with(&shared, list["reminders"].clone()),
    );
    assert!([403, 404].contains(&denied.status), "{}", denied.text);
    let denied = guest.confirmed(&f, "update_event", &on(&event, list.clone()));
    assert!(
        status(&denied) >= 400 || denied.body["error"].is_object(),
        "{}",
        denied.text
    );
    let headers = [
        ("If-Match", event.1.clone()),
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", "\"away\"".to_owned()),
    ];
    let path = format!("/api/calendar/v1{path}");
    let foreign = f.rest_with_headers(&away, "PATCH", &path, &headers, Some(&list.to_string()));
    assert_eq!(foreign.status, 404, "{}", foreign.text);
    assert_eq!(alarms(&f, &anna, &event.0), stored);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reminders_reach_no_log_audit_or_activity() {
    const NAMED: &str = "SELECT sum(n)::bigint FROM (
        SELECT count(*) AS n FROM core.events t WHERE t::text ~* 'minutes_before|valarm|remind'
        UNION ALL SELECT count(*) FROM core.activities t WHERE t::text ~* 'minutes_before|valarm|remind'
        UNION ALL SELECT count(*) FROM core.notifications t WHERE t::text ~* 'minutes_before|valarm|remind'
        UNION ALL SELECT count(*) FROM core.search_documents t WHERE t::text ~* 'minutes_before|valarm|remind'
        UNION ALL SELECT count(*) FROM core.change_log t WHERE t::text ~* 'minutes_before|valarm|remind'
        UNION ALL SELECT count(*) FROM core.mcp_audit t WHERE t::text ~* 'minutes_before|valarm|remind'
        UNION ALL SELECT count(*) FROM core.authz_audit t WHERE t::text ~* 'minutes_before|valarm|remind') AS found";
    let f = enabled().await;
    let anna = member(&f).await;
    let shared = calendar(&f, &anna, "shared");
    let event = with(&shared, json!([before(10)]));
    let made_one = anna.confirmed(&f, "create_event", &event);
    let event = made(made_one.structured());
    let list = json!({"reminders": [before(20)]});
    let changed = anna.confirmed(&f, "update_event", &on(&event, list));
    assert_eq!(status(&changed), 200, "{}", changed.text);
    assert_eq!(count(&f, NAMED).await, 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_event_asks_only_for_a_reminder_that_rings_for_others() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let [shared, private] = ["shared", "private"].map(|kind| calendar(&f, &anna, kind));
    let club = add(&f, &anna, "Club");
    let ten = || json!([before(10)]);
    let create = |calendar: &str, reminders: Value| {
        asked(&f, &anna, "create_event", &with(calendar, reminders))
    };
    // Everything here runs with the standing choice.
    assert_eq!(create(&shared, json!([])), None);
    assert_eq!(create(&private, ten()), None);
    assert_eq!(create(&club, ten()), None);
    let words = "Reminder 10 minutes before";
    assert_eq!(
        create(&shared, ten()).unwrap(),
        format!("{FOR_HOUSEHOLD}{words}, for them too: {DAY}: Choir")
    );
    assert_eq!(
        create(&shared, json!([before(10), before(20), before(30)])).unwrap(),
        format!("{FOR_HOUSEHOLD}{words} and 2 more, for them too: {DAY}: Choir")
    );
    let_in(&f, &club, "viewer", Some(&ben)).await;
    assert_eq!(
        create(&club, ten()).unwrap(),
        format!(
            "Added calendar, seen by you and 1 other person (Club): {words}, for them too: {DAY}: Choir"
        )
    );

    // A calendar that nobody has asks like somebody else's.
    let nowhere = format!("stube:calendar:added:{}", Uuid::now_v7());
    let foreign = add(&f, &ben, "Secret");
    for calendar in [nowhere, foreign, calendar(&f, &ben, "private")] {
        assert_eq!(
            create(&calendar, ten()).unwrap(),
            format!("Unknown calendar: {words}, perhaps for others too: {DAY}: Choir")
        );
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_standing_choice_never_covers_a_reminder_for_others() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let [shared, private] = ["shared", "private"].map(|kind| calendar(&f, &anna, kind));
    let event = create(&f, &anna, &shared, json!([before(10)]));
    let update = |event: &(String, String), args: Value| {
        let args = on(event, args);
        // Runs nothing: an app that cannot ask either gets a refusal or would change it.
        asked(&f, &anna, "update_event", &args)
    };
    let another = |minutes: i32| json!({"reminders": [{"id": 0, "minutes_before_start": minutes}]});
    let says = |words: &str| {
        Some(format!(
            "{FOR_HOUSEHOLD}Reminder {words}, for them too: {DAY}: Choir"
        ))
    };
    assert_eq!(update(&event, another(60)), says("1 hour before"));
    let more = json!({"reminders": [{"id": 0}, before(0)]});
    assert_eq!(update(&event, more), says("at the start"));

    // An app that cannot ask stores nothing.
    let mut new = with(&shared, json!([before(10)]));
    new["title"] = "Never stored".into();
    let ical = text("", &["-PT10M"]);
    let id = format!("stube:calendar:event:{}", Uuid::now_v7());
    for (tool, args) in [
        ("create_event", new),
        ("update_event", on(&event, another(60))),
        (
            "put_event",
            json!({"id": id, "calendar": shared, "ical": ical}),
        ),
    ] {
        let refused = anna.tool(&f, tool, &args);
        assert!(refused.text.contains(REQUIRED), "{}", refused.text);
        assert!(
            !refused.text.contains("without asking me"),
            "{}",
            refused.text
        );
    }
    assert_eq!(count(&f, "SELECT count(*) FROM m_calendar.events").await, 1);
    assert_eq!(anna.text(&f, &event.0).body["etag"], event.1);

    // Whoever cannot read the event is asked in the same words as for one that is not there.
    let own = create(&f, &anna, &private, json!([before(10)]));
    let nobody = (Uuid::now_v7().to_string(), event.1.clone());
    for hidden in [&own, &nobody] {
        let said = asked(&f, &ben, "update_event", &on(hidden, another(60)));
        let said = said.unwrap();
        assert_eq!(
            said,
            "Unknown calendar: Reminder, perhaps for others too: The whole event"
        );
    }

    // In a calendar that only the caller has, and for what adds no reminder, it runs.
    assert_eq!(update(&own, another(60)), None);
    let mut tag = event.1.clone();
    for args in [
        json!({"title": "Choir", "reminders": [{"id": 0}]}),
        another(10),
        json!({"start": {"date_time": "2027-03-23T09:30:00", "time_zone": "Europe/Berlin"}}),
        json!({"reminders": []}),
    ] {
        let kept = anna.tool(&f, "update_event", &on(&(event.0.clone(), tag), args));
        assert_eq!(kept.body["result"]["isError"], false, "{}", kept.text);
        tag = made(kept.structured()).1;
    }
    let agreed = anna.confirmed(
        &f,
        "update_event",
        &on(&(event.0.clone(), tag), json!({"reminders": [before(5)]})),
    );
    assert_eq!(
        agreed.structured()["event"]["reminders"][0]["minutes_before_start"],
        5
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_as_text_with_a_new_alarm_asks() {
    let f = enabled().await;
    let anna = member(&f).await;
    let shared = calendar(&f, &anna, "shared");
    let series = text("RRULE:FREQ=DAILY;COUNT=5\n", &["-PT10M"]);
    let stored = changed_day(&series, 24, "-PT5M");
    let mut event = save(&f, &anna, &shared, &stored);
    let put = |event: &(String, String), ical: &str| {
        asked(&f, &anna, "put_event", &on(event, json!({"ical": ical})))
    };
    let says = |words: &str| Some(format!("{FOR_HOUSEHOLD}Reminder {words}, for them too: "));
    for (ical, words) in [
        (stored.replace("-PT10M", "-PT15M"), "15 minutes before"),
        // The alarm of the series on a day that did not have it, and the other way round.
        (changed_day(&stored, 25, "-PT10M"), "10 minutes before"),
        (changed_day(&stored, 25, "-PT5M"), "5 minutes before"),
        (stored.replace("-PT10M", "-PT5M"), "5 minutes before"),
    ] {
        let said = put(&event, &ical);
        assert!(
            said.as_ref().unwrap().starts_with(&says(words).unwrap()),
            "{said:?}"
        );
        assert!(said.unwrap().ends_with(": Choir"));
    }

    // Another title, one alarm less, and one that never rings.
    let silent = stored.replace("SUMMARY:Choir", "SUMMARY:Late choir");
    let less = silent.replace(&alarm_text("-PT5M").replace('\n', "\r\n"), "");
    let none = "BEGIN:VALARM\r\nACTION:NONE\r\nTRIGGER:-PT1M\r\nEND:VALARM\r\nEND:VEVENT";
    let quiet = less.replacen("END:VEVENT", none, 1);
    for ical in [silent, less, quiet] {
        assert_eq!(put(&event, &ical), None);
        event.1 = anna.text(&f, &event.0).body["etag"]
            .as_str()
            .unwrap()
            .to_owned();
    }
    // Text that is refused anyway needs no yes first.
    let refused = anna.tool(
        &f,
        "put_event",
        &on(&event, json!({"ical": "BEGIN:NOTHING"})),
    );
    assert_eq!(status(&refused), 400, "{}", refused.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_move_names_the_reminder() {
    let f = enabled().await;
    let anna = member(&f).await;
    let [shared, private] = ["shared", "private"].map(|kind| calendar(&f, &anna, kind));
    let own = add(&f, &anna, "Mine");
    let event = create(&f, &anna, &private, json!([before(10)]));
    let plain = create(&f, &anna, &private, json!([]));
    let to = |event: &(String, String), calendar: &str| {
        asked(
            &f,
            &anna,
            "move_event",
            &on(event, json!({"calendar": calendar})),
        )
        .unwrap()
    };
    assert_eq!(
        to(&event, &shared),
        format!("To {FOR_HOUSEHOLD}Its reminder rings for them too: {DAY}: Choir")
    );
    assert!(!to(&event, &own).contains("reminder"));
    assert!(!to(&plain, &shared).contains("reminder"));
    f.stop().await;
}

/// The person agreed before the calendar had other people, and the question did not name any.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_yes_from_before_the_share_does_not_count() {
    let f = enabled().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let pool = f.admin_pool().await;
    // Without the standing choice, so that a change of her own calendar asks too.
    stube_sdk::db::sqlx::query("UPDATE core.mcp_approvals SET unattended_writes = false")
        .execute(&pool)
        .await
        .unwrap();
    let private = calendar(&f, &anna, "private");
    let club = add(&f, &anna, "Club");
    let changed = create(&f, &anna, &club, json!([before(10)]));
    let put = save(&f, &anna, &club, &text("", &[]));
    let moved = create(&f, &anna, &private, json!([before(10)]));
    let calls = [
        (
            "update_event",
            on(&changed, json!({"reminders": [before(5)]})),
        ),
        ("put_event", on(&put, json!({"ical": text("", &["-PT5M"])}))),
        ("move_event", on(&moved, json!({"calendar": club}))),
    ]
    .map(|(tool, args)| (tool, keyed(args)));
    let asked = calls.each_ref().map(|(tool, args)| {
        let asked = anna.asks(&f, tool, args);
        assert!(!asked.text.contains("for them too"), "{}", asked.text);
        asked.body["result"]["requestState"].clone()
    });

    let_in(&f, &club, "viewer", Some(&ben)).await;
    for ((tool, args), state) in calls.iter().zip(asked) {
        let answer = |state: &Value| {
            let params = json!({"arguments": args, "requestState": state,
                                "inputResponses": {"confirm": yes()}});
            let name = format!("calendar_{tool}");
            f.mcp_call_params(&anna.callers.1, &name, params, &json!({"elicitation": {}}))
        };
        let again = answer(&state);
        let question = &again.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        let question = question
            .as_str()
            .unwrap_or_else(|| panic!("{tool} ran: {}", again.text));
        assert!(question.contains("for them too"), "{question}");
        let done = answer(&again.body["result"]["requestState"]);
        assert_eq!(
            done.body["result"]["isError"], false,
            "{tool}: {}",
            done.text
        );
    }
    pool.close().await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_with_a_time_refuses_a_reminder_after_its_start() {
    let f = enabled().await;
    let anna = member(&f).await;
    let private = calendar(&f, &anna, "private");
    let mut day = with(&private, json!([before(900), before(-540)]));
    day["start"] = json!({"date": "2027-03-23"});
    day["end"] = json!({"date": "2027-03-24"});
    let saved = anna.rest(&f, "POST", "/events", "", &day);
    let (id, tag) = made(&saved.body);
    let timed = |reminders: Option<Value>| {
        let mut change = event(&private, "Choir");
        let fields = change.as_object_mut().unwrap();
        fields.retain(|name, _| name == "start" || name == "end");
        if let Some(reminders) = reminders {
            fields.insert("reminders".into(), reminders);
        }
        change
    };
    let path = format!("/events/{id}");
    for (reminders, at) in [
        (None, "/reminders/1"),
        (Some(json!([{"id": 1}])), "/reminders/0"),
        (
            Some(json!([{"id": 0}, {"id": 1, "minutes_before_start": -60}])),
            "/reminders/1",
        ),
    ] {
        let change = timed(reminders);
        let rest = anna.rest(&f, "PATCH", &path, &tag, &change);
        assert_eq!(rest.status, 400, "{}", rest.text);
        assert_eq!(rest.body["errors"][0]["pointer"], at, "{}", rest.text);
        let mcp = anna.tool(&f, "update_event", &on(&(id.clone(), tag.clone()), change));
        assert!(status(&mcp) == 400 && mcp.text.contains(at), "{}", mcp.text);
    }
    assert_eq!(anna.text(&f, &id).body["etag"], tag);
    let moved = timed(Some(json!([{"id": 1, "minutes_before_start": 10}])));
    let changed = anna.rest(&f, "PATCH", &path, &tag, &moved);
    assert_eq!(
        changed.body["event"]["reminders"],
        json!([{"id": 0, "minutes_before_start": 10}])
    );

    // A phone is not asked, and what it leaves is shown with its time.
    let (id, _) = save(&f, &anna, &private, &text("", &["PT9H"]));
    let read = anna.text(&f, &id);
    assert_eq!(
        read.body["event"]["reminders"][0]["minutes_before_start"],
        -540
    );
    f.stop().await;
}
