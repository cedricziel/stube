//! What each person can do with a task list that somebody else added and lets them see or change,
//! on every surface.
#![cfg(feature = "tasks")]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/task_people.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod people;
#[path = "common/phone.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod phone;
#[path = "common/task_ways.rs"]
mod ways;

use parity::{Fixture, Reply};
use people::{API, Person, setup, text};
use phone::Phone;
use serde_json::{Value, json};
use std::slice::from_ref;
use std::time::Duration;
use stube_sdk::{db::sqlx, principal::Role};
use tokio::time::{Instant, sleep};
use ways::{add, asked, key, lists, member, shape, ways};

const SHARES: &str = "/api/v1/shares";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const NONE: [Value; 0] = [];
const WRITES: [&str; 4] = ["write-content", "write-properties", "bind", "unbind"];
const TODO: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//Phone//EN\r\nBEGIN:VTODO\r\nUID:new\r\nSUMMARY:Rope\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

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

fn give(list: &Value, subject: &str, role: &str) -> Value {
    let object = format!("stube:tasks:added:{}", text(list));
    let mut share = json!({"object": object, "subject": subject, "role": role});
    if subject.starts_with("stube:core:household:") {
        share["audience"] = "members".into();
    }
    share
}

/// Shares it through the screen's route. Returns the address of the share.
fn let_in(f: &Fixture, owner: &Person, list: &Value, subject: &str, role: &str) -> String {
    let share = give(list, subject, role);
    let made = f.rest(&owner.user, "POST", SHARES, Some(share));
    assert!(made.status < 300, "{}", made.text);
    format!("{SHARES}/{}", text(&made.body["id"]))
}

fn end(f: &Fixture, owner: &Person, share: &str) {
    let ended = f.rest(&owner.user, "DELETE", share, None);
    assert_eq!(ended.status, 204, "{}", ended.text);
}

/// The list as REST and MCP both show it.
fn listed(f: &Fixture, who: &Person, list: &Value) -> Option<Value> {
    let mut lists = lists(f, who, false).into_iter();
    lists.find(|item| item["id"] == *list)
}

/// Who sees it, whether the caller changes it, whose it is and who the others are.
fn info(f: &Fixture, who: &Person, list: &Value) -> Value {
    let list = listed(f, who, list).unwrap();
    json!(["seen_by", "can_change", "owner", "people"].map(|key| list[key].clone()))
}

/// What the assistant asks before this call.
fn question(f: &Fixture, who: &Person, tool: &str, args: &Value) -> String {
    let mut args = args.clone();
    args["idempotency_key"] = key();
    let asked = f.mcp_call_as(&who.agent, tool, &args, &json!({"elicitation": {}}));
    let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
    assert!(message.is_string(), "nobody was asked: {}", asked.text);
    text(message).to_owned()
}

async fn role(f: &Fixture, who: &Person, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(who.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn phone(f: &Fixture, who: &Person) -> Phone {
    Phone::scoped(f, who.account, &["tasks:read", "tasks:write"]).await
}

fn folder(list: &Value) -> String {
    format!("/dav/tasks/{}/", text(list))
}

/// The folders that a phone finds.
fn folders(phone: &Phone) -> String {
    let found = phone.send("PROPFIND", "/dav/tasks/", &[("Depth", "1")], "");
    assert_eq!(found.status, 207, "{}", found.text);
    found.text
}

/// Something of each kind in a list, and what its owner deleted there.
struct Things {
    list: Value,
    item: Value,
    chore: Value,
    deletion: Value,
}

impl Things {
    fn new(f: &Fixture, owner: &Person) -> Self {
        let list = add(f, owner, "Club")["id"].clone();
        let gone = owner.item(f, "Cake", &list);
        let path = format!("/shopping/{}?revision=0", text(&gone["id"]));
        Self {
            item: owner.item(f, "Tent", &list),
            chore: owner.chore(f, "Practice", owner.account, &list),
            deletion: owner.send(f, "DELETE", &path, Value::Null)["deletion_id"].clone(),
            list,
        }
    }

    fn id(&self, of: &str) -> &Value {
        match of {
            "item" => &self.item["id"],
            "chore" => &self.chore["id"],
            "deletion" => &self.deletion,
            _ => &self.list,
        }
    }
}

fn refused(answers: &[Reply; 2], problem: &str, what: &str) {
    let [rest, tool] = answers;
    assert_eq!(rest.problem(), problem, "{what}: {}", rest.text);
    assert_eq!(
        tool.tool_problem()["type"],
        problem,
        "{what}: {}",
        tool.text
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chosen_member_sees_and_others_do_not() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let (cleo, admin) = (member(&f).await, member(&f).await);
    role(&f, &admin, "admin").await;
    let things = Things::new(&f, &anna);
    let club = &things.list;
    let mine = json!(["you", true, account(&anna), null]);
    assert_eq!(info(&f, &anna, club), mine);

    let_in(&f, &anna, club, &account(&ben), "viewer");
    // They publish nothing there, so nobody tells them who else reads it.
    let seen = json!(["people", false, account(&anna), null]);
    assert_eq!(info(&f, &ben, club), seen);
    let list = listed(&f, &ben, club).unwrap();
    assert_eq!(
        json!([list["name"], list["kind"], list["tasks"], list["deletable"]]),
        json!(["Club", "added", 2, false])
    );
    assert_eq!(ben.found(&f, club), anna.found(&f, club));
    assert_eq!(ben.found(&f, club).len(), 2);
    let ben_phone = phone(&f, &ben).await;
    assert!(folders(&ben_phone).contains(&folder(club)));
    let file = format!("{}{}.ics", folder(club), text(&things.item["id"]));
    assert_eq!(ben_phone.send("GET", &file, &[], "").status, 200);

    for who in [&cleo, &admin] {
        assert_eq!(listed(&f, who, club), None);
        assert!(!folders(&phone(&f, who).await).contains(text(club)));
        let path = format!("{API}/shopping?list_id={}", text(club));
        assert_eq!(f.rest(&who.user, "GET", &path, None).problem(), NOT_FOUND);
        // Who cannot see it does not share it either.
        let share = give(club, &account(who), "viewer");
        let denied = f.rest(&who.user, "POST", SHARES, Some(share));
        assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    }
    let_in(&f, &anna, club, &account(&cleo), "editor");
    let mut people = [account(&anna), account(&ben)];
    people.sort();
    let shared = json!(["people", true, account(&anna), people]);
    assert_eq!(info(&f, &cleo, club), shared);
    // A token that may not write changes nothing, whoever holds it.
    let reader = f.token_for(cleo.account, "user", "tasks:read", "/api");
    let page = f.rest(&reader, "GET", &format!("{API}/lists"), None);
    let items = page.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "{}", page.text);
    assert!(items.iter().all(|item| item["can_change"] == false));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whole_household_without_guests() {
    let f = setup().await;
    let (anna, guest) = (member(&f).await, member(&f).await);
    let things = Things::new(&f, &anna);
    let club = &things.list;
    let_in(&f, &anna, club, &home(&f), "editor");
    // Also by name, which gives a guest nothing.
    let_in(&f, &anna, club, &account(&guest), "viewer");
    role(&f, &guest, "guest").await;
    assert_eq!(listed(&f, &guest, club), None);
    let path = format!("/shopping?list_id={}", text(club));
    let denied = guest.rest(&f, "GET", &path, Value::Null);
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));

    // Who joins later is among them.
    let later = member(&f).await;
    for who in [&anna, &later] {
        let everyone = json!(["household", true, account(&anna), null]);
        assert_eq!(info(&f, who, club), everyone);
        who.item(&f, "New", club);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_and_household_cannot_be_shared() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    for (list, kind, seen_by) in [
        (&anna.lists[2], "private", "you"),
        (&anna.lists[0], "list", "household"),
    ] {
        for kind in [kind, "added"] {
            for role in ["viewer", "editor", "owner", "member"] {
                let mut share = give(list, &account(&ben), role);
                share["object"] = json!(format!("stube:tasks:{kind}:{}", text(list)));
                let denied = f.rest(&anna.user, "POST", SHARES, Some(share));
                assert!((400..500).contains(&denied.status), "{}", denied.text);
            }
        }
        let alone = json!([seen_by, true, null, null]);
        assert_eq!(info(&f, &anna, list), alone);
    }
    assert_eq!(listed(&f, &ben, &anna.lists[2]), None);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewer_changes_nothing() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let things = Things::new(&f, &anna);
    let club = &things.list;
    let_in(&f, &anna, club, &account(&ben), "viewer");
    let before = anna.found(&f, club);
    let own = ben.item(&f, "Mine", &ben.lists[2]);
    for (of, tool, route, args) in ways(&ben, &own) {
        let answers = asked(&f, &ben, &own, (tool, route, &args), things.id(of));
        match tool {
            "list_shopping" | "list_chores" => {
                assert_eq!(answers[0].status, 200, "{}", answers[0].text);
                assert_eq!(answers[1].structured(), &answers[0].body);
            }
            // Of a list that is not deleted, nobody learns more here.
            "restore_list" => refused(&answers, NOT_FOUND, route),
            // It was deleted before they could see the list.
            _ if of == "deletion" => refused(&answers, NOT_FOUND, route),
            _ => refused(&answers, FORBIDDEN, route),
        }
    }
    // What was deleted before is nothing that they see.
    let recent = format!("/lists/{}/deletions", text(club));
    assert_eq!(
        ben.rest(&f, "GET", &recent, Value::Null).problem(),
        FORBIDDEN
    );
    let tool = ben.tool(&f, "list_deletions", &json!({"id": club}));
    assert_eq!(tool.tool_problem()["type"], FORBIDDEN, "{}", tool.text);
    let share = give(club, &account(&ben), "editor");
    let denied = f.rest(&ben.user, "POST", SHARES, Some(share));
    assert_eq!((denied.status, denied.problem()), (403, FORBIDDEN));

    let phone = phone(&f, &ben).await;
    let file = format!("{}{}.ics", folder(club), text(&things.item["id"]));
    let tag = phone.send("GET", &file, &[], "").headers["etag"].clone();
    let text = ("Content-Type", "text/calendar; charset=utf-8");
    let new = format!("{}new.ics", folder(club));
    for (method, path, headers) in [
        ("PUT", &file, [text, ("If-Match", tag.as_str())]),
        ("PUT", &new, [text, ("If-None-Match", "*")]),
        ("DELETE", &file, [text, ("If-Match", tag.as_str())]),
    ] {
        let denied = phone.send(method, path, &headers, TODO);
        assert_eq!(denied.status, 403, "{method} {}", denied.text);
    }
    assert_eq!(anna.found(&f, club), before);
    assert_eq!(listed(&f, &anna, club).unwrap()["revision"], 0);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn can_see_is_read_only_on_the_phone() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let item = anna.item(&f, "Tent", &club);
    let_in(&f, &anna, &club, &account(&ben), "viewer");
    let (theirs, mine) = (phone(&f, &ben).await, phone(&f, &anna).await);
    let folder = folder(&club);
    let path = format!("{folder}{}.ics", text(&item["id"]));
    let new = format!("{folder}new.ics");
    let kept = theirs.send("GET", &path, &[], "");
    assert_eq!(kept.status, 200, "{}", kept.text);
    let kind = ("Content-Type", "text/calendar; charset=utf-8");
    let saved = ("If-Match", kept.headers["etag"].as_str());
    for (method, path, header, right, at) in [
        ("PUT", &path, saved, "write-content", &path),
        ("PUT", &new, ("If-None-Match", "*"), "bind", &folder),
        ("DELETE", &path, saved, "unbind", &folder),
    ] {
        let refused = theirs.send(method, path, &[kind, header], TODO);
        assert_eq!(refused.status, 403, "{method} {}", refused.text);
        assert!(refused.text.contains(&lacks(right, at)), "{}", refused.text);
    }
    let rights = |phone: &Phone| {
        let found = phone.send("PROPFIND", &folder, &[("Depth", "0")], "").text;
        assert!(may(&found, "read"), "{found}");
        WRITES.map(|right| may(&found, right))
    };
    assert_eq!(rights(&theirs), [false; 4]);
    assert_eq!(rights(&mine), [true; 4]);
    let reader = Phone::scoped(&f, anna.account, &["tasks:read"]).await;
    assert_eq!(rights(&reader), [false; 4]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_share_leaves_the_phones_list() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let item = anna.item(&f, "Tent", &club);
    let share = let_in(&f, &anna, &club, &account(&ben), "viewer");
    let phone = phone(&f, &ben).await;
    assert!(folders(&phone).contains(text(&club)));
    end(&f, &anna, &share);
    let left = folders(&phone);
    assert!(
        !left.contains(text(&club)) && !left.contains("Club"),
        "{left}"
    );
    let nowhere = key();
    for method in ["GET", "PUT", "DELETE", "PROPFIND"] {
        let ask = |list: &Value| {
            let path = format!("{}{}.ics", folder(list), text(&item["id"]));
            let answer = phone.send(method, &path, &[], TODO);
            (answer.status, answer.text.replace(text(list), ""))
        };
        let ended = ask(&club);
        assert_eq!(ended.0, 404, "{method}");
        assert_eq!(ended, ask(&nowhere), "{method}");
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn editor_changes_tasks_and_not_the_list() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let things = Things::new(&f, &anna);
    let club = &things.list;
    let_in(&f, &anna, club, &account(&ben), "editor");
    let own = ben.item(&f, "Mine", &ben.lists[2]);
    for (of, tool, route, args) in ways(&ben, &own) {
        if ["rename_list", "delete_list"].contains(&tool) {
            let answers = asked(&f, &ben, &own, (tool, route, &args), things.id(of));
            refused(&answers, FORBIDDEN, route);
        }
    }
    let share = give(club, &account(&ben), "viewer");
    let denied = f.rest(&ben.user, "POST", SHARES, Some(share));
    assert_eq!((denied.status, denied.problem()), (403, FORBIDDEN));

    let path = format!("/shopping/{}/checked", text(&things.item["id"]));
    ben.send(&f, "PUT", &path, json!({"checked": true, "revision": 0}));
    let text = ("Content-Type", "text/calendar; charset=utf-8");
    let new = format!("{}new.ics", folder(club));
    let headers = [text, ("If-None-Match", "*")];
    let made = phone(&f, &ben).await.send("PUT", &new, &headers, TODO);
    assert_eq!(made.status, 201, "{}", made.text);
    let found = anna.found(&f, club);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().any(|task| task["checked"] == true));
    f.stop().await;
}

/// The deletions of a list, which REST and MCP show alike, the newest first.
fn deletions(f: &Fixture, who: &Person, list: &Value) -> Vec<Value> {
    let path = format!("/lists/{}/deletions", text(list));
    let page = who.send(f, "GET", &path, Value::Null);
    let tool = who.tool(f, "list_deletions", &json!({"id": list}));
    assert_eq!(tool.structured(), &page);
    let items = page["items"].as_array().unwrap().iter();
    items.map(|row| row["id"].clone()).collect()
}

fn delete(f: &Fixture, who: &Person, list: &Value, name: &str) -> Value {
    let id = who.item(f, name, list)["id"].clone();
    let path = format!("/shopping/{}?revision=0", text(&id));
    who.send(f, "DELETE", &path, Value::Null)["deletion_id"].clone()
}

/// Brings it back over REST and MCP.
fn undo(f: &Fixture, who: &Person, deletion: &Value) -> [Reply; 2] {
    let path = format!("/deletions/{}/restore", text(deletion));
    let tool = json!({"id": deletion, "idempotency_key": key()});
    [
        who.rest(f, "POST", &path, json!({})),
        who.tool(f, "undo_delete", &tool),
    ]
}

/// Restoring it answers as for a deletion that never was.
fn unknown(f: &Fixture, who: &Person, deletion: &Value) {
    let ask = |id: &Value| {
        let answers = undo(f, who, id);
        refused(&answers, NOT_FOUND, "undo");
        [shape(&answers[0], false), shape(&answers[1], true)]
    };
    assert_eq!(ask(deletion), ask(&key()));
}

/// Sharing "Move house" does not show Anna's deleted "Gift for Ben" to Ben.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_before_the_share_stays_with_the_owner() {
    let f = setup().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let gift = delete(&f, &anna, &club, "Gift");
    let share = let_in(&f, &anna, &club, &account(&ben), "editor");
    assert_eq!(deletions(&f, &ben, &club), NONE);
    unknown(&f, &ben, &gift);

    // What is deleted afterwards is for everyone who can change the list then.
    let rope = delete(&f, &anna, &club, "Rope");
    let lamp = delete(&f, &ben, &club, "Lamp");
    assert_eq!(deletions(&f, &ben, &club), [lamp.clone(), rope.clone()]);
    let_in(&f, &anna, &club, &home(&f), "editor");
    assert_eq!(deletions(&f, &cleo, &club), NONE);
    unknown(&f, &cleo, &rope);
    assert_eq!(deletions(&f, &ben, &club), [lamp.clone(), rope.clone()]);
    let all = [lamp, rope.clone(), gift.clone()];
    assert_eq!(deletions(&f, &anna, &club), all);
    for back in undo(&f, &ben, &rope) {
        assert_eq!(back.status, 200, "{}", back.text);
    }
    end(&f, &anna, &share);
    let back = &undo(&f, &anna, &gift)[0];
    assert_eq!(back.status, 200, "{}", back.text);
    assert_eq!(deletions(&f, &anna, &club), all[..1]);
    f.stop().await;
}

/// Whoever joins the household after a deletion does not see it, and nobody but the owner sees
/// one from before the server kept who saw the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deletion_from_before_somebody_joined_stays_unknown() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let_in(&f, &anna, &club, &home(&f), "editor");
    let rope = delete(&f, &anna, &club, "Rope");
    let dora = member(&f).await;
    assert_eq!(info(&f, &dora, &club)[1], true);
    assert_eq!(deletions(&f, &dora, &club), NONE);
    unknown(&f, &dora, &rope);
    assert_eq!(deletions(&f, &ben, &club), from_ref(&rope));
    let lamp = delete(&f, &ben, &club, "Lamp");
    assert_eq!(deletions(&f, &dora, &club), from_ref(&lamp));

    let admin = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    sqlx::query("UPDATE m_tasks.shopping_items SET deletion_seen_by=NULL")
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(deletions(&f, &ben, &club), NONE);
    unknown(&f, &ben, &lamp);
    assert_eq!(deletions(&f, &anna, &club), [lamp, rope]);
    f.stop().await;
}

/// How many deletions this person is kept as a viewer of.
async fn kept(f: &Fixture, who: &Person) -> i64 {
    let admin = sqlx::PgPool::connect(f.admin_url()).await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM m_tasks.shopping_items WHERE $1=ANY(deletion_seen_by)")
        .bind(who.account)
        .fetch_one(&admin)
        .await
        .unwrap()
}

/// Waits until the server has handled the events of the shares.
async fn forgotten(f: &Fixture, who: &Person) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while kept(f, who).await > 0 {
        assert!(Instant::now() < deadline, "the older deletions stay");
        sleep(Duration::from_millis(100)).await;
    }
}

/// Access that ended and is given back shows nothing older, and never what was deleted before
/// the first access.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn access_given_back_shows_no_older_deletion() {
    let f = setup().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let gift = delete(&f, &anna, &club, "Gift");
    let_in(&f, &anna, &club, &account(&cleo), "editor");
    let mut share = let_in(&f, &anna, &club, &account(&ben), "editor");
    let mut all = vec![gift.clone()];
    for handled in [true, false] {
        let rope = delete(&f, &ben, &club, "Rope");
        assert_eq!(deletions(&f, &ben, &club), from_ref(&rope));
        end(&f, &anna, &share);
        if handled {
            forgotten(&f, &ben).await;
        }
        share = let_in(&f, &anna, &club, &account(&ben), "editor");
        // Before the event, at most what he could see before is there.
        let seen = deletions(&f, &ben, &club);
        assert!(seen.iter().all(|id| !handled && *id == rope), "{seen:?}");
        unknown(&f, &ben, &gift);
        forgotten(&f, &ben).await;
        assert_eq!(deletions(&f, &ben, &club), NONE);
        unknown(&f, &ben, &rope);
        all.insert(0, rope);
        assert_eq!(deletions(&f, &cleo, &club), all[..all.len() - 1]);
    }
    let lamp = delete(&f, &cleo, &club, "Lamp");
    assert_eq!(deletions(&f, &ben, &club), from_ref(&lamp));
    all.insert(0, lamp);
    assert_eq!(deletions(&f, &anna, &club), all);
    f.stop().await;
}

/// Someone who leaves the household and comes back finds nothing that was deleted before, also in
/// a list that everyone sees.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn member_who_comes_back_sees_no_older_deletion() {
    let f = setup().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let_in(&f, &anna, &club, &home(&f), "editor");
    let own = add(&f, &ben, "Own")["id"].clone();
    let (rope, lamp) = (
        delete(&f, &anna, &club, "Rope"),
        delete(&f, &ben, &own, "Lamp"),
    );
    assert_eq!(deletions(&f, &ben, &club), from_ref(&rope));

    let accounts = stube_identity::accounts::Accounts::new(f.db().clone());
    let left = accounts.remove_member(f.home, ben.account, ben.account);
    left.await.unwrap();
    forgotten(&f, &ben).await;
    let back = accounts.add_member(f.home, ben.account, Role::Member);
    back.await.unwrap();
    assert_eq!(info(&f, &ben, &club)[1], true);
    assert_eq!(deletions(&f, &ben, &club), NONE);
    unknown(&f, &ben, &rope);
    assert_eq!(deletions(&f, &cleo, &club), from_ref(&rope));
    // His own list is his again, with what he deleted.
    assert_eq!(deletions(&f, &ben, &own), [lamp]);
    f.stop().await;
}

/// Who can change the list can do its weekly tasks, and nobody else.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn weekly_task_goes_to_who_can_change_the_list() {
    let f = setup().await;
    let (anna, ben, cleo) = (member(&f).await, member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let share = let_in(&f, &anna, &club, &account(&ben), "editor");
    let_in(&f, &anna, &club, &account(&cleo), "viewer");
    let bins = anna.chore(&f, "Bins", ben.account, &club);
    let weekly = json!({"title": "Lawn", "due_on": "2027-01-05", "assignee": cleo.account,
                        "list_id": club});
    assert_eq!(anna.rest(&f, "POST", "/chores", weekly).status, 400);
    for who in [&anna, &ben, &cleo] {
        assert_eq!(who.found(&f, &club)[0]["assignee"], json!(ben.account));
    }

    // It has nobody once they can only see the list, and is then for who takes it over.
    end(&f, &anna, &share);
    let_in(&f, &anna, &club, &account(&ben), "viewer");
    assert_eq!(anna.found(&f, &club)[0]["assignee"], Value::Null);
    let path = format!("/chores/{}/complete", text(&bins["id"]));
    let take = json!({"due_on": "2027-01-05", "take_over": true});
    let denied = ben.rest(&f, "POST", &path, take.clone());
    assert_eq!((denied.status, denied.problem()), (403, FORBIDDEN));
    let done = anna.send(&f, "POST", &path, take);
    assert_eq!(done["assignee"], json!(anna.account));
    f.stop().await;
}

/// One after the other, the answers for a list whose share ended and for one that never was.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_share_answers_like_an_unknown_one() {
    for half in 0..2 {
        ended(half).await;
    }
}

async fn ended(half: usize) {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let things = Things::new(&f, &anna);
    let club = &things.list;
    let share = let_in(&f, &anna, club, &account(&ben), "editor");
    let own = ben.item(&f, "Mine", &ben.lists[2]);
    let (path, new) = (
        format!("{API}/shopping"),
        json!({"label": "Rope", "list_id": club}),
    );
    let again = || f.rest_with_idempotency(&ben.user, "POST", &path, Some(new.clone()), "once");
    let first = again();
    assert_eq!(first.status, 201, "{}", first.text);
    assert_eq!(again().body, first.body);
    let phone = phone(&f, &ben).await;
    let file = format!("{}{}.ics", folder(club), text(&things.item["id"]));
    assert_eq!(phone.send("GET", &file, &[], "").status, 200);

    end(&f, &anna, &share);
    let share = let_in(&f, &anna, club, &account(&ben), "viewer");
    // A stored answer to a change needs the right to change something now.
    let denied = again();
    assert_eq!((denied.status, denied.problem()), (403, FORBIDDEN));
    end(&f, &anna, &share);
    let denied = again();
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));

    assert_eq!(listed(&f, &ben, club), None);
    assert_eq!(ben.hits(&f, "Tent"), NONE);
    assert!(!folders(&phone).contains(text(club)));
    for method in ["GET", "PUT", "DELETE"] {
        let gone = phone.send(method, &file, &[], TODO);
        assert_eq!(gone.status, 404, "{method} {}", gone.text);
    }
    let before = anna.found(&f, club);
    for (of, tool, route, args) in ways(&ben, &own).into_iter().skip(half).step_by(2) {
        let ask = |id: &Value| {
            let answers = asked(&f, &ben, &own, (tool, route, &args), id);
            refused(&answers, NOT_FOUND, route);
            [shape(&answers[0], false), shape(&answers[1], true)]
        };
        assert_eq!(ask(things.id(of)), ask(&key()), "{route}");
    }
    assert_eq!(anna.found(&f, club), before);
    f.stop().await;
}

/// The core shares every type alike, which Calendar's tests show in full.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_parity() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let answer = |reply: &Value| {
        let object = ["id", "type", "title", "deep_link"].map(|key| &reply["object"][key]);
        json!([object, reply["subject"], reply["role"]])
    };
    for subject in [account(&ben), home(&f)] {
        let share = give(&club, &subject, "viewer");
        let rest = f.rest(&anna.user, "POST", SHARES, Some(share.clone()));
        assert!(rest.status < 300, "{}", rest.text);
        assert!(listed(&f, &ben, &club).is_some());
        end(&f, &anna, &format!("{SHARES}/{}", text(&rest.body["id"])));
        assert_eq!(listed(&f, &ben, &club), None);

        let mut args = share;
        args["idempotency_key"] = key();
        let tool = f.mcp_agreed(&anna.agent, "core_share", &args);
        let answers = [answer(tool.structured()), answer(&rest.body)];
        assert_eq!(answers[0], answers[1], "{}", tool.text);
        assert!(listed(&f, &ben, &club).is_some());
        let id = text(&tool.structured()["id"]);
        end(&f, &anna, &format!("{SHARES}/{id}"));
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_question_says_how_much_becomes_visible() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    // The name says something false, so it stands after what is true.
    let club = add(&f, &anna, "Seen only by you")["id"].clone();
    let (one, all) = (account(&ben), home(&f));
    let gained = |who: &Person, subject: &str, role: &str| {
        question(&f, who, "core_share", &give(&club, subject, role))
    };
    assert!(gained(&anna, &one, "viewer").starts_with("All its tasks can be seen. Give"));
    anna.item(&f, "Tent", &club);
    assert!(gained(&anna, &one, "viewer").starts_with("Its 1 task can be seen. Give"));
    anna.item(&f, "Rope", &club);
    let said = "All 2 tasks can be seen and changed, also by people who join later. Give";
    assert!(gained(&anna, &all, "editor").starts_with(said));
    // Somebody else's says no more than one that does not exist.
    assert!(gained(&ben, &one, "viewer").starts_with("All its tasks can be seen. Give"));

    let share = let_in(&f, &anna, &club, &one, "editor");
    let own = ben.item(&f, "Mine", &ben.lists[2]);
    let to = json!({"id": own["id"], "revision": own["revision"], "list_id": club});
    let told = question(&f, &ben, "tasks_move_item", &to);
    let words = "To an added list, seen by you and 1 other person: Mine, list Seen only by you";
    assert!(told.contains(words), "{told}");
    let gone = json!({"id": club, "revision": 0});
    let gone = question(&f, &anna, "tasks_delete_list", &gone);
    let words = "With all 2 tasks, restorable for 30 days, then only for you: Added list, seen \
                 by you and 1 other person (Seen only by you)";
    assert!(gone.contains(words), "{gone}");

    // Who can only see it hears nothing about it before the refusal.
    end(&f, &anna, &share);
    let_in(&f, &anna, &club, &one, "viewer");
    let told = question(&f, &ben, "tasks_move_item", &to);
    assert!(
        !told.contains("Mine") && !told.contains("seen by"),
        "{told}"
    );
    f.stop().await;
}

/// Everyone loses it with its deletion, and only the owner has it after a restore.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_list_loses_its_shares() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = Things::new(&f, &anna).list;
    let_in(&f, &anna, &club, &account(&ben), "editor");
    let path = format!("/lists/{}", text(&club));
    anna.send(&f, "DELETE", &format!("{path}?revision=0"), Value::Null);
    assert_eq!(listed(&f, &ben, &club), None);
    assert_eq!(lists(&f, &ben, true), NONE);
    let deleted = &lists(&f, &anna, true)[0];
    assert_eq!(
        json!([
            deleted["seen_by"],
            deleted["can_change"],
            deleted["deletable"]
        ]),
        json!(["you", false, true])
    );
    let share = give(&club, &account(&ben), "viewer");
    let denied = f.rest(&anna.user, "POST", SHARES, Some(share));
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let restore = format!("{path}/restore");
    let denied = ben.rest(&f, "POST", &restore, Value::Null);
    assert_eq!((denied.status, denied.problem()), (404, NOT_FOUND));
    let back = anna.send(&f, "POST", &restore, Value::Null);
    let alone = json!(["you", true, account(&anna), null]);
    assert_eq!(info(&f, &anna, &club), alone);
    assert_eq!(listed(&f, &anna, &club), Some(back));
    assert_eq!(listed(&f, &ben, &club), None);
    f.stop().await;
}

/// The due weekly tasks as REST and MCP both show them: name, list and who does it.
fn due(f: &Fixture, who: &Person) -> Vec<[Value; 3]> {
    let listed = who.send(f, "GET", "/chores/due?by=2027-01-05", Value::Null);
    let tool = who.tool(f, "list_due_chores", &json!({"by": "2027-01-05"}));
    assert_eq!(tool.structured(), &listed, "{}", tool.text);
    assert_eq!(listed["next_cursor"], Value::Null);
    let rows = listed["items"].as_array().unwrap().iter();
    rows.map(|row| ["title", "list_name", "assignee"].map(|key| row[key].clone()))
        .collect()
}

/// One read has what is due in every list that the caller can see, and in no other.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn due_tasks_come_from_every_list_that_the_caller_sees() {
    let f = setup().await;
    let (anna, ben) = (member(&f).await, member(&f).await);
    let club = add(&f, &anna, "Club")["id"].clone();
    let later = json!({"title": "Later", "due_on": "2027-01-06", "assignee": anna.account});
    anna.send(&f, "POST", "/chores", later);
    let early = json!({"title": "Early", "due_on": "2026-12-30", "assignee": ben.account});
    anna.send(&f, "POST", "/chores", early);
    anna.chore(&f, "Shop", ben.account, &anna.lists[0]);
    anna.chore(&f, "Own", anna.account, &anna.lists[2]);
    anna.chore(&f, "Lawn", anna.account, &club);
    let gone = anna.chore(&f, "Gone", anna.account, &club);
    let path = format!("/chores/{}?revision=0", text(&gone["id"]));
    anna.send(&f, "DELETE", &path, Value::Null);

    let row = |title: &str, list: &str, who: &Person| json!([title, list, who.account]);
    let shared = [row("Early", "Chores", &ben), row("Shop", "Shopping", &ben)];
    let own = [row("Own", "Private", &anna), row("Lawn", "Club", &anna)];
    assert_eq!(json!(due(&f, &anna)), json!([&shared[..], &own].concat()));
    assert_eq!(json!(due(&f, &ben)), json!(shared));
    let share = let_in(&f, &anna, &club, &account(&ben), "viewer");
    let seen = [&shared[..], &own[1..]].concat();
    assert_eq!(json!(due(&f, &ben)), json!(seen));

    // Who can only see the list does not do its tasks any more.
    end(&f, &anna, &share);
    let share = let_in(&f, &anna, &club, &account(&ben), "editor");
    anna.chore(&f, "Hedge", ben.account, &club);
    end(&f, &anna, &share);
    let hedge = json!(["Hedge", "Club", null]);
    assert_eq!(json!(due(&f, &anna).last()), hedge);

    // A guest has only their own, and another household knows none of them.
    let_in(&f, &anna, &club, &account(&ben), "viewer");
    ben.chore(&f, "Mine", ben.account, &ben.lists[2]);
    role(&f, &ben, "guest").await;
    let mine = row("Mine", "Private", &ben);
    assert_eq!(json!(due(&f, &ben)), json!([mine]));
    f.join_other().await;
    let foreign = f.token("user", "tasks:read", "/api", f.other);
    let path = format!("{API}/chores/due?by=2027-01-05");
    let none = f.rest(&foreign, "GET", &path, None);
    assert_eq!((none.status, &none.body["items"]), (200, &json!([])));
    f.stop().await;
}

/// It says when there is more, and goes on in the order of the days.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn due_tasks_go_on_after_the_limit() {
    let f = setup().await;
    let anna = member(&f).await;
    for (title, day) in [
        ("C", "2027-01-05"),
        ("A", "2026-12-29"),
        ("B", "2027-01-04"),
    ] {
        let weekly = json!({"title": title, "due_on": day, "assignee": anna.account});
        anna.send(&f, "POST", "/chores", weekly);
    }
    let path = "/chores/due?by=2027-01-05&limit=2";
    let first = anna.send(&f, "GET", path, Value::Null);
    let titles = |page: &Value| json!([page["items"][0]["title"], page["items"][1]["title"]]);
    assert_eq!(titles(&first), json!(["A", "B"]));
    assert_eq!(first["items"][0]["list_id"], anna.lists[1]);
    let path = format!("{path}&cursor={}", text(&first["next_cursor"]));
    let last = anna.send(&f, "GET", &path, Value::Null);
    assert_eq!(titles(&last), json!(["C", null]));
    assert_eq!(last["next_cursor"], Value::Null);
    for path in ["/chores/due", "/chores/due?by=2027-02-30"] {
        let wrong = anna.rest(&f, "GET", path, Value::Null);
        assert_eq!(wrong.problem(), "urn:stube:problem:validation", "{path}");
    }
    f.stop().await;
}

/// The first read of a household's tasks, before anybody opened its lists, misses none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn due_tasks_are_there_before_anybody_opened_the_lists() {
    let f = setup().await;
    let user = f.token("user", "tasks:read tasks:write", "/api", f.home);
    let weekly = json!({"title": "Bins", "due_on": "2027-01-05", "assignee": f.account});
    let made = f.rest(&user, "POST", &format!("{API}/chores"), Some(weekly));
    assert_eq!(made.status, 201, "{}", made.text);
    let path = format!("{API}/chores/due?by=2027-01-05");
    let found = f.rest(&user, "GET", &path, None);
    assert_eq!(found.body["items"][0]["title"], "Bins", "{}", found.text);
    f.stop().await;
}
