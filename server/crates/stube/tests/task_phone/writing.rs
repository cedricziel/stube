//! What a phone writes, what the web makes of it, and what stays as the phone wrote it.
use std::time::Duration;

use super::*;
use tokio::time::{Instant, sleep};

const TEXT: (&str, &str) = ("Content-Type", "text/calendar; charset=utf-8");
const NEW: [(&str, &str); 2] = [TEXT, ("If-None-Match", "*")];

/// A task with a note, a place, a link to another task and an alarm.
pub(super) fn todo(uid: &str, lines: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Phone//EN\r\nBEGIN:VTODO\r\nUID:{uid}\r\n{lines}\
         DESCRIPTION:Oat\\, not almond\r\nLOCATION:Corner shop\r\nRELATED-TO:parent\r\n\
         BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
    )
}

const KEPT: [&str; 4] = [
    "DESCRIPTION:Oat\\, not almond\r\n",
    "LOCATION:Corner shop\r\n",
    "RELATED-TO:parent\r\n",
    "TRIGGER:-PT15M\r\n",
];

pub(super) fn put(phone: &Phone, path: &str, tag: Option<&str>, body: &str) -> Reply {
    match tag {
        Some(tag) => phone.send("PUT", path, &[TEXT, ("If-Match", tag)], body),
        None => phone.send("PUT", path, &NEW, body),
    }
}

/// Stores a new file and answers with its version.
pub(super) fn created(phone: &Phone, path: &str, body: &str) -> String {
    let reply = put(phone, path, None, body);
    assert_eq!(reply.status, 201, "{path}: {}", reply.text);
    let tag = reply.headers["etag"].clone();
    let stored = read(phone, path);
    assert_eq!(
        (&stored.text, &stored.headers["etag"]),
        (&body.to_owned(), &tag)
    );
    tag
}

fn check(f: &Fixture, who: &Person, task: &Value, checked: bool) -> Reply {
    let path = format!("/shopping/{}/checked", text(&task["id"]));
    let ticked = json!({"checked": checked, "revision": task["revision"]});
    who.rest(f, "PUT", &path, ticked)
}

pub(super) fn complete(f: &Fixture, who: &Person, task: &Value) -> Reply {
    let path = format!("/chores/{}/complete", text(&task["id"]));
    let seen = json!({"due_on": task["due_on"], "take_over": false});
    who.rest(f, "POST", &path, seen)
}

/// Waits until search, which follows a little later, has these kinds of tasks for a word.
async fn finds(f: &Fixture, who: &Person, word: &str, kinds: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let hits = who.hits(f, word);
        if hits
            .iter()
            .map(|hit| text(&hit["type"]))
            .eq(kinds.iter().copied())
        {
            return;
        }
        assert!(Instant::now() < deadline, "{word}: {hits:?}");
        sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn task_from_the_phone_is_on_the_web() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let [shopping, chores, private] = &anna.lists;
    let milk = todo("milk", "SUMMARY:Milk\r\n");
    let path = format!("{}milk.ics", at(shopping));
    let tag = created(&phone, &path, &milk);
    let found = ben.found(&f, shopping);
    assert_eq!((found.len(), &found[0]["label"]), (1, &json!("Milk")));
    finds(&f, &ben, "Milk", &["tasks/item"]).await;

    // Everyone's phone has it, and may change it.
    let done = milk.replace("SUMMARY:Milk", "SUMMARY:Oat milk\r\nSTATUS:COMPLETED");
    let changed = put(&other, &path, Some(&tag), &done);
    assert_eq!(changed.status, 204, "{}", changed.text);
    let now = &anna.found(&f, shopping)[0];
    assert_eq!(
        (&now["label"], &now["checked"]),
        (&json!("Oat milk"), &json!(true))
    );
    assert_eq!(now["id"], found[0]["id"]);
    assert_eq!(read(&phone, &path).text, done);
    finds(&f, &anna, "Oat", &["tasks/item"]).await;
    assert_eq!(anna.hits(&f, "almond"), Vec::<Value>::new());

    // A weekly one belongs to who writes it, in any list.
    let weekly = "DUE;VALUE=DATE:20270105\r\nRRULE:FREQ=WEEKLY\r\n";
    let bins = todo("bins", &format!("SUMMARY:Bins\r\n{weekly}"));
    created(&phone, &format!("{}bins.ics", at(chores)), &bins);
    let found = &ben.found(&f, chores)[0];
    assert_eq!(
        (&found["title"], &found["due_on"]),
        (&json!("Bins"), &json!("2027-01-05"))
    );
    assert_eq!(found["assignee"], json!(anna.account));

    // One in Private stays there.
    let gift = todo("gift", &format!("SUMMARY:Present\r\n{weekly}"));
    let secret = format!("{PRIVATE}gift.ics");
    let tag = created(&phone, &secret, &gift);
    assert_eq!(anna.found(&f, private).len(), 1);
    assert_eq!(anna.hits(&f, "Present"), Vec::<Value>::new());
    assert_eq!(other.send("GET", &secret, &[], "").status, 404);
    assert_eq!(put(&other, &secret, Some(&tag), &gift).status, 412);
    // The same name in one's own list says nothing about the other's.
    created(&other, &secret, &gift);

    // A phone's name that no list holds is shown shorter, and stays on the phone.
    for (name, shown) in [
        (String::new(), "(No name)".to_owned()),
        ("SUMMARY:Two\\nlines\r\n".to_owned(), "Two lines".to_owned()),
        (
            format!("SUMMARY:{}\r\n", "x".repeat(300)),
            format!("{}…", "x".repeat(199)),
        ),
    ] {
        let list = add(&f, &anna, "Names", "added");
        let path = format!("{}a.ics", at(&list));
        let sent = todo("a", &name);
        let tag = created(&phone, &path, &sent);
        let task = &anna.found(&f, &list)[0];
        assert_eq!(task["label"], json!(shown));
        // A tick does not take the shorter name over.
        assert_eq!(check(&f, &anna, task, true).status, 200);
        let now = read(&phone, &path);
        assert!(now.text.contains(&name) && now.headers["etag"] != tag);
    }
    // Nor does a phone take over the one line that it saw of a name from the web.
    let lines = anna.item(&f, "Eggs\nand flour", shopping);
    let path = file(&at(shopping), &lines);
    let seen = read(&phone, &path);
    let ticked = seen.text.replace("NEEDS-ACTION", "COMPLETED");
    let tag = &seen.headers["etag"];
    assert_eq!(put(&phone, &path, Some(tag), &ticked).status, 204);
    let found = anna.found(&f, shopping);
    let task = found.iter().find(|task| task["id"] == lines["id"]).unwrap();
    assert_eq!(
        (&task["label"], &task["checked"]),
        (&json!("Eggs\nand flour"), &json!(true))
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn web_change_keeps_notes_and_alarms() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let [shopping, chores, _] = &anna.lists;
    let path = format!("{}milk.ics", at(shopping));
    let tag = created(&phone, &path, &todo("milk", "SUMMARY:Milk\r\n"));
    let task = anna.found(&f, shopping).remove(0);
    let named = json!({"label": "Oat milk; 2 l", "revision": task["revision"]});
    let item = format!("/shopping/{}", text(&task["id"]));
    let task = anna.send(&f, "PUT", &item, named);
    assert_eq!(check(&f, &anna, &task, true).status, 200);
    let now = read(&phone, &path);
    assert_ne!(now.headers["etag"], tag);
    for line in KEPT {
        assert!(now.text.contains(line), "{line}: {}", now.text);
    }
    for line in [
        "SUMMARY:Oat milk\\; 2 l\r\n",
        "STATUS:COMPLETED\r\n",
        "UID:milk\r\n",
    ] {
        assert!(now.text.contains(line), "{line}: {}", now.text);
    }

    let path = format!("{}bins.ics", at(chores));
    let weekly = "SUMMARY:Bins\r\nDUE;TZID=Europe/Berlin:20270105T070000\r\nRRULE:FREQ=WEEKLY\r\n";
    let bins = todo("bins", weekly);
    created(&phone, &path, &bins);
    let task = anna.found(&f, chores).remove(0);
    assert_eq!(complete(&f, &anna, &task).status, 200);
    let now = read(&phone, &path).text;
    assert!(
        now.contains("DUE;TZID=Europe/Berlin:20270112T070000\r\n"),
        "{now}"
    );
    let task = anna.found(&f, chores).remove(0);
    let edit = json!({"title": "Bins", "due_on": "2027-01-06", "assignee": anna.account,
        "revision": task["revision"]});
    anna.send(&f, "PUT", &format!("/chores/{}", text(&task["id"])), edit);
    let now = read(&phone, &path).text;
    assert!(
        now.contains("DUE;TZID=Europe/Berlin:20270106T070000\r\n"),
        "{now}"
    );
    for line in KEPT {
        assert!(now.contains(line), "{line}: {now}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_completes_a_weekly_task() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let chores = &anna.lists[1];
    let bins = anna.chore(&f, "Bins", ben.account, chores);
    let path = file(&at(chores), &bins);
    let done = |phone: &Phone| {
        let seen = read(phone, &path);
        let ticked = seen.text.replace("NEEDS-ACTION", "COMPLETED");
        let ticked = ticked.replace("END:VTODO", "DESCRIPTION:Green one\r\nEND:VTODO");
        let tag = seen.headers["etag"].clone();
        let reply = put(phone, &path, Some(&tag), &ticked);
        assert_eq!(reply.status, 204, "{}", reply.text);
        // The phone has to read what was stored.
        assert!(!reply.headers.contains_key("etag"));
        // An answer that got lost does not move it on twice.
        assert_eq!(put(phone, &path, Some(&tag), &ticked).status, 412);
        read(phone, &path).text
    };
    let now = done(&phone);
    for line in [
        "DUE;VALUE=DATE:20270112\r\n",
        "DTSTART;VALUE=DATE:20270112\r\n",
        "STATUS:NEEDS-ACTION\r\n",
        "DESCRIPTION:Green one\r\n",
    ] {
        assert!(now.contains(line), "{line}: {now}");
    }
    assert!(!now.contains("COMPLETED"), "{now}");
    let task = &anna.found(&f, chores)[0];
    assert_eq!(
        (&task["due_on"], &task["assignee"]),
        (&json!("2027-01-12"), &json!(ben.account))
    );

    // One that belongs to nobody keeps so when it is only renamed, and goes to who does it.
    f.leave_home(ben.account).await;
    assert_eq!(other.send("GET", &path, &[], "").status, 401);
    let seen = read(&phone, &path);
    let named = seen.text.replace("SUMMARY:Bins", "SUMMARY:All bins");
    assert_eq!(
        put(&phone, &path, Some(&seen.headers["etag"]), &named).status,
        204
    );
    let task = &anna.found(&f, chores)[0];
    assert_eq!(
        (&task["title"], &task["assignee"]),
        (&json!("All bins"), &Value::Null)
    );
    done(&phone);
    let task = &anna.found(&f, chores)[0];
    assert_eq!(
        (&task["due_on"], &task["assignee"]),
        (&json!("2027-01-19"), &json!(anna.account))
    );

    // A date from the phone is a date on the web, and without a repeat it is one to tick off.
    let seen = read(&phone, &path);
    let moved = seen.text.replace("20270119", "20270121");
    let reply = put(&phone, &path, Some(&seen.headers["etag"]), &moved);
    assert_eq!(anna.found(&f, chores)[0]["due_on"], "2027-01-21");
    let once = moved.replace("RRULE:FREQ=WEEKLY\r\n", "");
    let reply = put(&phone, &path, Some(&reply.headers["etag"]), &once);
    let found = anna.found(&f, chores);
    assert_eq!((found.len(), &found[0]["label"]), (1, &json!("All bins")));
    finds(&f, &anna, "bins", &["tasks/item"]).await;
    let reply = put(&phone, &path, Some(&reply.headers["etag"]), &moved);
    assert_eq!(anna.found(&f, chores)[0]["title"], "All bins");
    finds(&f, &anna, "bins", &["tasks/chore"]).await;
    let last = todo(
        text(&task["id"]),
        "SUMMARY:End\r\nSTATUS:COMPLETED\r\nDUE;VALUE=DATE:99991231\r\nRRULE:FREQ=WEEKLY\r\n",
    );
    let refused = put(&phone, &path, Some(&reply.headers["etag"]), &last);
    assert_eq!(refused.status, 403);
    assert!(refused.text.contains("valid-calendar-object-resource"));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_repeats_are_kept() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let shopping = &anna.lists[0];
    let path = format!("{}filter.ics", at(shopping));
    let monthly = "SUMMARY:Filter\r\nDTSTART;VALUE=DATE:20270105\r\nDUE;VALUE=DATE:20270105\r\nRRULE:FREQ=MONTHLY\r\n";
    created(&phone, &path, &todo("filter", monthly));
    let task = anna.found(&f, shopping).remove(0);
    assert_eq!(task["checked"], false);
    assert_eq!(task["repeats_on_phone"], true);
    let refused = check(&f, &anna, &task, true);
    assert_eq!(refused.status, 409);
    assert_eq!(
        refused.body["title"],
        "Tick it off in your reminders or calendar app."
    );
    let args = json!({"id": task["id"], "checked": true, "revision": task["revision"]});
    let told = anna.tool(&f, "set_checked", &args);
    assert!(
        told.text
            .contains("Tick it off in your reminders or calendar app."),
        "{}",
        told.text
    );
    let named = json!({"label": "Clean the filter", "revision": task["revision"]});
    let item = format!("/shopping/{}", text(&task["id"]));
    anna.send(&f, "PUT", &item, named);
    let now = read(&phone, &path);
    assert!(now.text.contains("RRULE:FREQ=MONTHLY\r\n") && now.text.contains("Clean the filter"));
    // The phone itself ends the series, or goes to the next month.
    let ended = now.text.replace("SUMMARY", "STATUS:COMPLETED\r\nSUMMARY");
    assert_eq!(
        put(&phone, &path, Some(&now.headers["etag"]), &ended).status,
        204
    );
    let task = anna.found(&f, shopping).remove(0);
    assert_eq!(
        (&task["checked"], &task["repeats_on_phone"]),
        (&json!(true), &json!(true))
    );
    let refused = check(&f, &anna, &task, false);
    assert_eq!(refused.status, 409);
    assert_eq!(
        refused.body["title"],
        "Reopen it in your reminders or calendar app."
    );
    let gone = format!("{item}?revision={}", task["revision"]);
    anna.send(&f, "DELETE", &gone, Value::Null);
    assert_eq!(phone.send("GET", &path, &[], "").status, 404);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_and_the_web_at_once() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (_, other) = member(&f).await;
    let shopping = &anna.lists[0];
    let path = format!("{}milk.ics", at(shopping));
    let mut tag = created(&phone, &path, &todo("milk", "SUMMARY:Milk\r\n"));
    for round in 0..8 {
        let task = anna.found(&f, shopping).remove(0);
        let item = format!("/shopping/{}", text(&task["id"]));
        let named = json!({"label": format!("Web {round}"), "revision": task["revision"]});
        let body = todo("milk", &format!("SUMMARY:Phone {round}\r\n"));
        let (web, first, second) = std::thread::scope(|threads| {
            let web = threads.spawn(|| anna.rest(&f, "PUT", &item, named));
            let first = threads.spawn(|| put(&phone, &path, Some(&tag), &body));
            let second = threads.spawn(|| put(&other, &path, Some(&tag), &body));
            (
                web.join().unwrap(),
                first.join().unwrap(),
                second.join().unwrap(),
            )
        });
        let mut answers = [web.status, first.status, second.status];
        // Exactly one of them wins, and the others are told.
        assert!(
            matches!(answers, [200, 412, 412] | [409, 204, 412] | [409, 412, 204]),
            "{answers:?}"
        );
        answers.sort_unstable();
        let now = read(&phone, &path);
        let found = anna.found(&f, shopping);
        assert_eq!(found.len(), 1);
        let name = text(&found[0]["label"]).to_owned();
        assert_eq!(name.starts_with("Web"), web.status == 200);
        assert!(now.text.contains(&format!("SUMMARY:{name}\r\n")) && now.text.contains(KEPT[0]));
        tag = now.headers["etag"].clone();
    }
    // Two phones that add under one name, and a deletion against a change.
    let new = format!("{}bread.ics", at(shopping));
    let body = todo("bread", "SUMMARY:Bread\r\n");
    let (first, second) = std::thread::scope(|threads| {
        let first = threads.spawn(|| put(&phone, &new, None, &body).status);
        let second = threads.spawn(|| put(&other, &new, None, &body).status);
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_eq!((first.min(second), first.max(second)), (201, 412));
    assert_eq!(anna.found(&f, shopping).len(), 2);
    let gone = phone.send("DELETE", &path, &[("If-Match", &tag)], "");
    assert_eq!(gone.status, 204);
    assert_eq!(put(&other, &path, Some(&tag), &body).status, 412);
    assert_eq!(
        phone
            .send("DELETE", &path, &[("If-Match", &tag)], "")
            .status,
        404
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_undo_never_meets_a_new_task() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let list = add(&f, &anna, "Club", "added");
    let folder = at(&list);
    let kept = format!("{folder}milk.ics");
    created(&phone, &kept, &todo("milk", "SUMMARY:Milk\r\n"));
    let bread = anna.item(&f, "Bread", &list);
    let made = file(&folder, &bread);
    // The web deletes both, so there is something to undo.
    let mut undo = Vec::new();
    for task in anna.found(&f, &list) {
        let path = format!(
            "/shopping/{}?revision={}",
            text(&task["id"]),
            task["revision"]
        );
        undo.push(anna.send(&f, "DELETE", &path, Value::Null)["deletion_id"].clone());
    }
    assert_eq!(hrefs(&listed(&phone, &folder)), [folder.as_str()]);
    // The phone brings both back itself, one under its old name and one under its old UID.
    created(&phone, &kept, &todo("other", "SUMMARY:New milk\r\n"));
    created(&phone, &made, &todo("milk", "SUMMARY:New bread\r\n"));
    let uid = todo(text(&bread["id"]), "SUMMARY:Third\r\n");
    created(&phone, &format!("{folder}third.ics"), &uid);
    for id in undo {
        anna.send(
            &f,
            "POST",
            &format!("/deletions/{}/restore", text(&id)),
            json!({}),
        );
    }
    assert_eq!(anna.found(&f, &list).len(), 5);
    let all = listed(&phone, &folder);
    let mut names = hrefs(&all);
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 6, "{all}");
    let mut uids: Vec<_> = names[1..]
        .iter()
        .map(|name| {
            let text = read(&phone, name).text;
            let uid = text.split("UID:").nth(1).unwrap();
            uid.split("\r\n").next().unwrap().to_owned()
        })
        .collect();
    uids.sort_unstable();
    uids.dedup();
    assert_eq!(uids.len(), 5, "{uids:?}");
    let old = names
        .iter()
        .map(|name| (*name != folder).then(|| read(&phone, name).text));
    let old: Vec<_> = old
        .flatten()
        .filter(|text| text.contains("SUMMARY:Milk"))
        .collect();
    assert!(
        old[0].contains(KEPT[0]) && !old[0].contains("RELATED-TO"),
        "{old:?}"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_moved_task_takes_its_notes_and_no_link() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (_, other) = member(&f).await;
    let [shopping, _, private] = &anna.lists;
    let old = format!("{PRIVATE}milk.ics");
    let tag = created(&phone, &old, &todo("milk", "SUMMARY:Milk\r\n"));
    let task = anna.found(&f, private).remove(0);
    let to = json!({"list_id": shopping, "revision": task["revision"]});
    let path = format!("/shopping/{}/move", text(&task["id"]));
    let moved = anna.send(&f, "POST", &path, to);
    let new = file(&at(shopping), &moved);
    let now = read(&other, &new).text;
    let uid = format!("UID:{}\r\n", text(&moved["id"]));
    assert!(
        now.contains(&uid) && now.contains(KEPT[0]) && now.contains(KEPT[3]),
        "{now}"
    );
    assert!(
        !now.contains("RELATED-TO") && !now.contains("milk\r\n"),
        "{now}"
    );
    for known in ["If-None-Match", "If-Match"] {
        assert_eq!(phone.send("GET", &old, &[(known, &tag)], "").status, 404);
    }
    assert_eq!(put(&phone, &old, Some(&tag), &now).status, 412);
    assert_eq!(hrefs(&listed(&phone, PRIVATE)), [PRIVATE]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_phone_writes_only_where_it_may() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let (ben, other) = member(&f).await;
    let club = add(&f, &anna, "Club", "added");
    let milk = todo("milk", "SUMMARY:Milk\r\n");
    let path = format!("{}milk.ics", at(&club));
    let tag = created(&phone, &path, &milk);
    let writes = |phone: &Phone, path: &str| {
        let delete = phone.send("DELETE", path, &[("If-Match", &tag)], "").status;
        [
            put(phone, path, None, &milk).status,
            put(phone, path, Some(&tag), &milk).status,
            delete,
        ]
    };
    for path in [
        path.clone(),
        format!("{}milk.ics", at(&json!(Uuid::now_v7()))),
    ] {
        assert_eq!(writes(&other, &path), [404; 3]);
    }
    let reader = Phone::scoped(&f, anna.account, &["tasks:read"]).await;
    assert_eq!(writes(&reader, &path), [403; 3]);
    let may = |phone: &Phone| listed(phone, &at(&club)).contains("<D:privilege><D:bind/>");
    assert!(may(&phone) && !may(&reader));

    // Every change names the version that it is about.
    let send = |method, path: &str, headers: &[(&str, &str)], body: &str| {
        phone.send(method, path, headers, body)
    };
    assert_eq!(send("PUT", &path, &[TEXT], &milk).status, 428);
    assert_eq!(
        send("PUT", &path, &[TEXT, ("If-Match", "*")], &milk).status,
        428
    );
    assert_eq!(send("DELETE", &path, &[], "").status, 428);
    assert_eq!(put(&phone, &path, None, &milk).status, 412);
    let old = "\"00000000-0000-7000-8000-000000000000-1\"";
    assert_eq!(put(&phone, &path, Some(old), &milk).status, 412);
    assert_eq!(send("DELETE", &path, &[("If-Match", old)], "").status, 412);
    assert_eq!(
        send("DELETE", &at(&club), &[("If-Match", &tag)], "").status,
        403
    );
    let plain = [("Content-Type", "text/plain"), ("If-None-Match", "*")];
    let new = format!("{}new.ics", at(&club));
    assert_eq!(send("PUT", &new, &plain, &milk).status, 415);
    for name in ["new", "ne%20w.ics", "a/new.ics", ".ics"] {
        assert_eq!(
            put(&phone, &format!("{}{name}", at(&club)), None, &milk).status,
            404
        );
    }
    // One UID is once in a list, and never changes.
    let taken = put(&phone, &new, None, &milk);
    assert_eq!(taken.status, 403);
    assert!(
        taken
            .text
            .contains(&format!("<C:no-uid-conflict><D:href>{path}")),
        "{}",
        taken.text
    );
    let bread = anna.item(&f, "Bread", &club);
    let taken = put(&phone, &new, None, &todo(text(&bread["id"]), ""));
    assert!(
        taken.text.contains(&file(&at(&club), &bread)),
        "{}",
        taken.text
    );
    let renamed = put(&phone, &path, Some(&tag), &todo("other", ""));
    assert!(renamed.text.contains("no-uid-conflict"));
    let event = milk.replace("VTODO", "VEVENT");
    for bad in ["", "BEGIN:VCALENDAR", event.as_str()] {
        let refused = put(&phone, &new, None, bad);
        assert!(
            refused.text.contains("valid-calendar-object-resource"),
            "{}",
            refused.text
        );
    }
    let note = "DESCRIPTION:".to_owned() + &"x".repeat(1 << 20);
    assert_eq!(put(&phone, &new, None, &note).status, 413);
    assert_eq!(read(&phone, &path).text, milk);

    let fill = "INSERT INTO m_tasks.shopping_items (household_id,id,list_id,label)
                SELECT household_id,gen_random_uuid(),id,'x' FROM m_tasks.lists,generate_series(1,4998)
                WHERE added";
    sql(&f, fill).await;
    assert_eq!(put(&phone, &new, None, &todo("last", "")).status, 507);

    // Who left keeps nothing on the phone, and gets it all back within the 30 days.
    f.leave_home(anna.account).await;
    assert_eq!(writes(&phone, &path), [401; 3]);
    drop(ben);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notes_reach_no_record() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let secret = todo("gift", "SUMMARY:Present\r\n");
    created(&phone, &format!("{PRIVATE}gift.ics"), &secret);
    created(
        &phone,
        &format!("{}milk.ics", at(&anna.lists[0])),
        &todo("milk", ""),
    );
    let task = anna.found(&f, &anna.lists[2]).remove(0);
    assert_eq!(check(&f, &anna, &task, true).status, 200);
    // What waits in a queue has its text in it, so nothing can be missed here.
    let pool = f.admin_pool().await;
    for words in ["almond", "Corner shop", "Present"] {
        let found: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM core.events t WHERE t::text LIKE $1)
               + (SELECT count(*) FROM core.activities t WHERE t::text LIKE $1)
               + (SELECT count(*) FROM core.notifications t WHERE t::text LIKE $1)
               + (SELECT count(*) FROM core.search_documents t WHERE t::text LIKE $1)
               + (SELECT count(*) FROM core.search_pending t WHERE t::text LIKE $1)
               + (SELECT count(*) FROM core.change_log t WHERE t::text LIKE $1)
               + (SELECT count(*) FROM core.jobs t WHERE t::text LIKE $1)",
        )
        .bind(format!("%{words}%"))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(found, 0, "{words}");
    }
    pool.close().await;
    f.stop().await;
}

/// The fixture lets the assistant change things unattended. A phone would ring for others, so
/// the person is asked all the same.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn phone_notes_are_in_the_question() {
    let f = setup().await;
    let (anna, phone) = member(&f).await;
    let [shopping, chores, private] = &anna.lists;
    let plain = todo("plain", "SUMMARY:Plain\r\n");
    let plain = plain.split("DESCRIPTION").next().unwrap().to_owned();
    let plain = plain + "X-ORDER:12\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    created(&phone, &format!("{PRIVATE}plain.ics"), &plain);
    created(
        &phone,
        &format!("{PRIVATE}gift.ics"),
        &todo("gift", "SUMMARY:Present\r\n"),
    );
    let weekly = "SUMMARY:Plants\r\nDUE;VALUE=DATE:20270105\r\nRRULE:FREQ=WEEKLY\r\n";
    created(
        &phone,
        &format!("{PRIVATE}plants.ics"),
        &todo("plants", weekly),
    );
    let found = anna.found(&f, private);
    let named = |name: &str| {
        let is = |task: &&Value| task["label"] == name || task["title"] == name;
        found.iter().find(is).unwrap().clone()
    };
    assert_eq!(named("Plain").get("has_phone_notes"), None);
    for name in ["Present", "Plants"] {
        assert_eq!(named(name)["has_phone_notes"], true);
    }
    let args = |task: &Value, to: &Value| {
        json!({"id": task["id"], "list_id": to, "revision": task["revision"],
            "idempotency_key": Uuid::now_v7()})
    };
    let question = |tool: &str, task: &Value, to: &Value| {
        let asked = anna.asked(&f, tool, &args(task, to));
        let said = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        let said = said.as_str();
        said.unwrap_or_else(|| panic!("{tool} {task} to {to}: {}", asked.text))
            .to_owned()
    };
    let seen = "To the household, seen by all but guests";
    let notes = ", with what a phone added, such as notes";
    for (tool, name, to, says) in [
        (
            "move_item",
            "Plain",
            shopping,
            format!("{seen}: Plain, list Shopping"),
        ),
        (
            "move_item",
            "Present",
            shopping,
            format!("{seen}{notes}: Present, list Shopping"),
        ),
        (
            "move_chore",
            "Plants",
            chores,
            format!("{seen}{notes}: Plants, list Chores"),
        ),
    ] {
        let said = question(tool, &named(name), to);
        assert!(said.ends_with(&format!("\"{says}\"")), "{said}");
    }
    let refused = f.mcp_call(
        &anna.agent,
        "tasks_move_item",
        &args(&named("Present"), shopping),
    );
    assert!(
        refused.text.contains("confirmation-required"),
        "{}",
        refused.text
    );
    assert_eq!(anna.found(&f, private).len(), 3);

    // Between lists that the same people see, nothing more is shown to anybody.
    let moved = anna.tool(&f, "move_item", &args(&named("Present"), shopping));
    let moved = &moved.body["result"]["structuredContent"];
    assert_eq!(moved["has_phone_notes"], true, "{moved}");
    let said = question("move_item", moved, private);
    assert!(!said.contains("such as notes"), "{said}");
    let said = question("move_item", moved, &add(&f, &anna, "Garden", "shared"));
    assert!(!said.contains("such as notes"), "{said}");
    f.stop().await;
}
