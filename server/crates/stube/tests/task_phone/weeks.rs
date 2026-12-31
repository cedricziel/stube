//! Single weeks of a weekly task, as programs write them that keep the task itself open.
use super::{
    writing::{complete, created, put},
    *,
};

const RULE: &str = "RRULE:FREQ=WEEKLY\r\n";
const DAYS: &str = "DTSTART;VALUE=DATE:20270105\r\nDUE;VALUE=DATE:20270105\r\n";

/// The file with one more `VTODO`, which is about a single week.
fn single(source: &str, uid: &str, lines: &str) -> String {
    let week = format!("BEGIN:VTODO\r\nUID:{uid}\r\n{lines}END:VTODO\r\nEND:VCALENDAR\r\n");
    source.replace("END:VCALENDAR\r\n", &week)
}

/// The file after somebody ticked off the week of this day in January 2027.
fn ticked(source: &str, uid: &str, day: &str) -> String {
    let lines = format!(
        "SUMMARY:Bins\r\nSTATUS:COMPLETED\r\nRECURRENCE-ID;VALUE=DATE:202701{day}\r\n\
         DTSTART;VALUE=DATE:202701{day}\r\nDUE;VALUE=DATE:202701{day}\r\n\
         COMPLETED:20270105T091751Z\r\nPERCENT-COMPLETE:100\r\nSEQUENCE:1\r\n"
    );
    single(source, uid, &lines)
}

/// Bins, which are out on Tuesdays, with a note and a line that Stube does not know.
fn bins(uid: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Desk//EN\r\nBEGIN:VTODO\r\n\
         UID:{uid}\r\nSUMMARY:Bins\r\nSTATUS:NEEDS-ACTION\r\n{RULE}{DAYS}\
         DESCRIPTION:Green one\r\nX-GENERATION:1\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
    )
}

/// Lets this person look at a list, and not change it.
fn share(f: &Fixture, owner: &Person, list: &Value, who: &Person) {
    let share = json!({
        "object": format!("stube:tasks:added:{}", text(list)),
        "subject": format!("stube:core:account:{}", who.account.uuid()),
        "role": "viewer",
    });
    let made = f.rest(&owner.user, "POST", "/api/v1/shares", Some(share));
    assert!(made.status < 300, "{}", made.text);
}

/// The only task of the list, with its date and person.
fn only(f: &Fixture, who: &Person, list: &Value) -> (Value, Value, Value) {
    let found = who.found(f, list);
    assert_eq!(found.len(), 1, "{found:?}");
    let field = |name: &str| found[0][name].clone();
    (field("id"), field("due_on"), field("assignee"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tick_of_this_week_moves_the_task_on() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, _) = member(&f).await;
    let chores = &anna.lists[1];
    let task = anna.chore(&f, "Bins", ben.account, chores);
    let (id, path) = (text(&task["id"]).to_owned(), file(&at(chores), &task));
    let mut tag = read(&phone, &path).headers["etag"].clone();
    let mut held = bins(&id);
    for (day, next) in [("05", "12"), ("12", "19")] {
        let sent = ticked(&held, &id, day);
        let reply = put(&phone, &path, Some(&tag), &sent);
        assert_eq!(reply.status, 204, "{}", reply.text);
        // The client has to read what was stored.
        assert!(!reply.headers.contains_key("etag"));
        let due = json!(format!("2027-01-{next}"));
        let expected = (json!(id), due, json!(ben.account));
        assert_eq!(only(&f, &anna, chores), expected);
        // An answer that got lost does not move it on twice.
        assert_eq!(put(&phone, &path, Some(&tag), &sent).status, 412);
        let now = read(&phone, &path);
        // Nor does one that only asked for the new version.
        let again = put(&phone, &path, Some(&now.headers["etag"]), &sent);
        assert_eq!(again.status, 204);
        assert_eq!(only(&f, &anna, chores), expected);
        let now = read(&phone, &path);
        for line in [
            &format!("DUE;VALUE=DATE:202701{next}\r\n"),
            &format!("DTSTART;VALUE=DATE:202701{next}\r\n"),
            "STATUS:NEEDS-ACTION\r\n",
            "DESCRIPTION:Green one\r\n",
            "X-GENERATION:1\r\n",
            RULE,
        ] {
            assert!(now.text.contains(line), "{line}: {}", now.text);
        }
        assert_eq!(now.text.matches("BEGIN:VTODO").count(), 1, "{}", now.text);
        assert!(!now.text.contains("COMPLETED"), "{}", now.text);
        (held, tag) = (now.text, now.headers["etag"].clone());
    }

    // One that belongs to nobody goes to who does it, and not to who only leaves a week out.
    f.leave_home(ben.account).await;
    let without = held.replace(RULE, &format!("{RULE}EXDATE;VALUE=DATE:20270119\r\n"));
    let reply = put(&phone, &path, Some(&tag), &without);
    assert_eq!(reply.status, 204, "{}", reply.text);
    let expected = (json!(id), json!("2027-01-26"), Value::Null);
    assert_eq!(only(&f, &anna, chores), expected);
    let now = read(&phone, &path);
    let sent = ticked(&now.text, &id, "26");
    let reply = put(&phone, &path, Some(&now.headers["etag"]), &sent);
    assert_eq!(reply.status, 204, "{}", reply.text);
    let expected = (json!(id), json!("2027-02-02"), json!(anna.account));
    assert_eq!(only(&f, &anna, chores), expected);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_week_that_is_done_early_is_left_out_later() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, _) = member(&f).await;
    let chores = &anna.lists[1];
    let task = anna.chore(&f, "Bins", ben.account, chores);
    let (id, path) = (text(&task["id"]).to_owned(), file(&at(chores), &task));
    let tag = read(&phone, &path).headers["etag"].clone();
    // The 12th is done and the 19th is left out, while this week is still open.
    let early = bins(&id).replace(RULE, &format!("{RULE}EXDATE;VALUE=DATE:20270119\r\n"));
    let early = ticked(&early, &id, "12");
    let reply = put(&phone, &path, Some(&tag), &early);
    assert_eq!(reply.status, 204, "{}", reply.text);
    // It is stored as it came.
    let now = read(&phone, &path);
    assert_eq!(
        (&now.text, &now.headers["etag"]),
        (&early, &reply.headers["etag"])
    );
    let expected = |day: &str| {
        (
            json!(id),
            json!(format!("2027-01-{day}")),
            json!(ben.account),
        )
    };
    assert_eq!(only(&f, &anna, chores), expected("05"));
    let task = anna.found(&f, chores).remove(0);
    let done = complete(&f, &anna, &task);
    assert_eq!(
        (done.status, &done.body["due_on"]),
        (200, &json!("2027-01-26"))
    );
    let now = read(&phone, &path);
    assert!(
        now.text.contains("DUE;VALUE=DATE:20270126\r\n"),
        "{}",
        now.text
    );
    assert!(!now.text.contains("RECURRENCE-ID") && !now.text.contains("EXDATE"));

    // A name for one week is something that Stube cannot show, so the phone goes on with it.
    let other = "SUMMARY:Bins and paper\r\nRECURRENCE-ID;VALUE=DATE:20270202\r\n\
                 DTSTART;VALUE=DATE:20270202\r\nDUE;VALUE=DATE:20270202\r\n";
    let named = single(&now.text, &id, other);
    let reply = put(&phone, &path, Some(&now.headers["etag"]), &named);
    assert_eq!(reply.status, 204);
    let found = anna.found(&f, chores).remove(0);
    assert_eq!(
        (&found["id"], &found["repeats_on_phone"], &found["checked"]),
        (&json!(id), &json!(true), &json!(false))
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tick_that_was_stored_as_an_item_heals_with_the_next_write() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let chores = &anna.lists[1];
    let path = format!("{}bins.ics", at(chores));
    let monthly = ticked(&bins("bins"), "bins", "05").replace("WEEKLY", "MONTHLY");
    let tag = created(&phone, &path, &monthly);
    let id = anna.found(&f, chores)[0]["id"].clone();
    // As an older server kept it.
    sql(
        &f,
        "UPDATE m_tasks.phone_tasks SET ical=replace(ical,'MONTHLY','WEEKLY')",
    )
    .await;
    let held = read(&phone, &path);
    assert_eq!(held.headers["etag"], tag);
    let sent = ticked(&held.text, "bins", "12");
    let reply = put(&phone, &path, Some(&tag), &sent);
    assert_eq!(reply.status, 204, "{}", reply.text);
    // Nobody knows any more whose it was.
    let expected = (id, json!("2027-01-19"), json!(anna.account));
    assert_eq!(only(&f, &anna, chores), expected);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tick_of_this_week_needs_the_right_to_change() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let club = add(&f, &anna, "Club", "added");
    let task = anna.chore(&f, "Bins", anna.account, &club);
    let (id, path) = (text(&task["id"]).to_owned(), file(&at(&club), &task));
    let tag = read(&phone, &path).headers["etag"].clone();
    let sent = ticked(&bins(&id), &id, "05");
    let unknown = format!("{HOME}{}/{id}.ics", Uuid::now_v7());
    let refused = |phone: &Phone| {
        let foreign = put(phone, &path, Some(&tag), &sent);
        let missing = put(phone, &unknown, Some(&tag), &sent);
        assert_eq!((foreign.status, foreign.text), (404, missing.text));
    };
    refused(&other);
    let foreign = Phone::scoped_in(&f, f.other, f.stranger().await, &SCOPES).await;
    refused(&foreign);
    // Somebody who may only look.
    share(&f, &anna, &club, &ben);
    let seen = put(&other, &path, Some(&tag), &sent);
    assert_eq!(seen.status, 403);
    assert!(seen.text.contains("need-privileges"), "{}", seen.text);
    let (_, due, person) = only(&f, &anna, &club);
    assert_eq!((due, person), (json!("2027-01-05"), json!(anna.account)));
    f.stop().await;
}
