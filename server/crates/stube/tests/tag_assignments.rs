//! Putting tags on objects and reading them over REST and MCP (object-tags group 2).

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_authz::engine::Engine;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, CORE_ID, Principal};
use uuid::Uuid;

const ON: &str = "/api/v1/tag-assignments";
const SCOPES: &str = "core:read core:write files:read files:write photos:read music:read contacts:read contacts:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const VALIDATION: &str = "urn:stube:problem:validation";

/// A server with the modules whose objects these tests tag.
async fn server() -> Fixture {
    let tools: Vec<_> = photos_tools::startup_env().collect();
    let tools: Vec<_> = tools.iter().map(|(k, v)| (&**k, &**v)).collect();
    let files = Box::new(stube_files::Files::default());
    let photos = Box::new(stube_photos::Photos::default());
    let music = Box::new(stube_music::Music::default());
    Fixture::with_modules_and_env(vec![files, photos, music], &tools).await
}

struct Person {
    account: AccountId,
    rest: String,
}

impl Person {
    fn owner(f: &Fixture) -> Self {
        Self {
            account: f.account,
            rest: f.token("user", SCOPES, "/api", f.home),
        }
    }

    async fn member(f: &Fixture) -> Self {
        let account = f.new_member().await;
        Self {
            account,
            rest: f.token_for(account, "user", SCOPES, "/api"),
        }
    }

    async fn role(&self, f: &Fixture, role: &str) {
        sqlx::query("UPDATE core.memberships SET role = $2 WHERE account_id = $1")
            .bind(self.account)
            .bind(role)
            .execute(&f.admin_pool().await)
            .await
            .unwrap();
    }

    fn post(&self, f: &Fixture, path: &str, body: Value) -> Value {
        let key = Uuid::now_v7().to_string();
        let reply = f.rest_with_idempotency(&self.rest, "POST", path, Some(body), &key);
        assert!(reply.status < 300, "{}", reply.text);
        reply.body
    }

    fn tag(&self, f: &Fixture, name: &str, household: bool) -> Value {
        let tag = json!({"name": name, "household": household});
        self.post(f, "/api/v1/tags", tag)["id"].clone()
    }

    /// A folder in this person's own space.
    fn folder(&self, f: &Fixture, name: &str) -> Value {
        let spaces = f.rest(&self.rest, "GET", "/api/files/v1/spaces", None);
        let root = &spaces.body["items"][0]["root"];
        let folder = json!({"parent": root, "name": name});
        self.post(f, "/api/files/v1/folders", folder)["id"].clone()
    }

    fn let_see(&self, f: &Fixture, object: &Value, other: &Self) -> Value {
        let subject = format!("stube:core:account:{}", other.account.uuid());
        let share = json!({"object": object, "subject": subject, "role": "viewer"});
        self.post(f, "/api/v1/shares", share)["id"].clone()
    }

    fn change(&self, f: &Fixture, change: Value) -> Reply {
        f.rest(&self.rest, "POST", ON, Some(change))
    }

    fn put(&self, f: &Fixture, tag: &Value, objects: &[&Value]) -> Value {
        let reply = self.change(f, json!({"objects": objects, "add": [tag]}));
        assert_eq!(reply.status, 200, "{}", reply.text);
        reply.body
    }

    fn read(&self, f: &Fixture, objects: &[&Value]) -> Value {
        let objects: Vec<_> = objects.iter().map(|id| id.as_str().unwrap()).collect();
        let path = format!("{ON}?objects={}", objects.join(","));
        let reply = f.rest(&self.rest, "GET", &path, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        reply.body
    }

    /// What has the tag, in pages of `limit`.
    fn pages(&self, f: &Fixture, tag: &Value, limit: usize) -> Vec<Vec<Value>> {
        let path = format!(
            "/api/v1/tags/{}/objects?limit={limit}",
            tag.as_str().unwrap()
        );
        let mut pages = Vec::new();
        let mut cursor = String::new();
        loop {
            let page = f.rest(&self.rest, "GET", &format!("{path}{cursor}"), None);
            assert_eq!(page.status, 200, "{}", page.text);
            let items = page.body["items"].as_array().unwrap().iter();
            pages.push(items.map(|item| item["object"]["id"].clone()).collect());
            match page.body["next_cursor"].as_str() {
                Some(next) => cursor = format!("&cursor={next}"),
                None => return pages,
            }
        }
    }

    /// Everything that has the tag.
    fn tagged(&self, f: &Fixture, tag: &Value) -> Vec<Value> {
        self.pages(f, tag, 200).concat()
    }

    /// The names of the tags on one object.
    fn names(&self, f: &Fixture, object: &Value) -> Vec<String> {
        let read = self.read(f, &[object]);
        let tags = read["items"][0]["tags"].as_array().unwrap();
        let name = |tag: &Value| tag["name"].as_str().unwrap().to_owned();
        tags.iter().map(name).collect()
    }
}

fn unknown(kind: &str) -> Value {
    json!(format!("stube:{kind}:{}", Uuid::now_v7()))
}

async fn rows(f: &Fixture) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM core.tag_items")
        .fetch_one(&f.admin_pool().await)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn assignments_rest_mcp_parity() {
    let f = server().await;
    let anna = Person::owner(&f);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let (flat, taxes) = (anna.tag(&f, "Flat", false), anna.tag(&f, "Taxes", true));
    let (one, two) = (anna.folder(&f, "One"), anna.folder(&f, "Two"));
    let keyed = |mut args: Value| {
        args["idempotency_key"] = json!(Uuid::now_v7().to_string());
        args
    };

    let put = anna.put(&f, &flat, &[&one, &two, &one]);
    assert_eq!(put["items"].as_array().unwrap().len(), 2);
    let call = keyed(json!({"objects": [one], "add": [taxes], "remove": [flat]}));
    let first = f.mcp_agreed(&agent, "core_tag_objects", &call);
    let again = f.mcp_agreed(&agent, "core_tag_objects", &call);
    assert_eq!(first.structured(), again.structured());
    assert_eq!(first.structured()["items"][0]["tags"][0]["name"], "Taxes");

    let rest = anna.read(&f, &[&two, &one]);
    let call = json!({"objects": [two, one]});
    let tool = f.mcp_call(&agent, "core_read_tags", &call);
    assert_eq!(tool.structured(), &rest);
    assert_eq!(rest["items"][0]["object"], two);
    assert_eq!(anna.names(&f, &one), ["Taxes"]);
    assert_eq!(anna.names(&f, &two), ["Flat"]);

    let call = keyed(json!({"objects": [two], "add": [taxes], "remove": [flat]}));
    let able = json!({"elicitation": {}});
    f.admin_sql(&["UPDATE core.mcp_approvals SET unattended_writes = false"])
        .await;
    let asked = f.mcp_call_as(&agent, "core_tag_objects", &call, &able);
    let said = "put on Taxes, for everyone in the household. take off Flat, only for you";
    assert!(asked.text.contains(said), "{}", asked.text);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_changes_nothing() {
    let f = server().await;
    let anna = Person::owner(&f);
    let (tag, folder) = (anna.tag(&f, "Flat", false), anna.folder(&f, "One"));
    let send = |key: &str| {
        let change = json!({"objects": [folder], "add": [tag]});
        f.rest_with_idempotency(&anna.rest, "POST", ON, Some(change), key)
    };

    let first = send("one");
    for key in ["one", "two"] {
        assert_eq!(send(key).body, first.body, "{key}");
    }
    assert_eq!(rows(&f).await, 1);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn view_is_enough_to_tag() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let folder = anna.folder(&f, "Papers");
    let share = anna.let_see(&f, &folder, &ben);
    let path = format!(
        "/api/files/v1/nodes/{}",
        folder.as_str().unwrap().rsplit(':').next().unwrap()
    );
    let before = f.rest(&anna.rest, "GET", &path, None);

    ben.put(&f, &ben.tag(&f, "Mine", false), &[&folder]);
    let ours = ben.tag(&f, "Ours", true);
    ben.put(&f, &ours, &[&folder]);

    assert_eq!(ben.names(&f, &folder), ["Mine", "Ours"]);
    assert_eq!(anna.names(&f, &folder), ["Ours"]);
    let after = f.rest(&anna.rest, "GET", &path, None);
    assert_eq!(after.body, before.body);

    // Every member takes a household tag off, whoever put it on.
    let off = anna.change(&f, json!({"objects": [folder], "remove": [ours]}));
    assert_eq!(off.status, 200, "{}", off.text);
    assert_eq!(ben.names(&f, &folder), ["Mine"]);

    let share = format!("/api/v1/shares/{}", share.as_str().unwrap());
    let ended = f.rest(&anna.rest, "DELETE", &share, None);
    assert_eq!(ended.status, 204, "{}", ended.text);
    assert_eq!(ben.read(&f, &[&folder])["not_found"], json!([folder]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_after_the_share_ended_tells_nothing() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let folder = anna.folder(&f, "Papers");
    let share = anna.let_see(&f, &folder, &ben);
    let change = json!({"objects": [folder], "add": [ben.tag(&f, "Mine", false)]});
    let send = || f.rest_with_idempotency(&ben.rest, "POST", ON, Some(change.clone()), "one");
    let first = send();
    assert_eq!(first.status, 200, "{}", first.text);
    assert_eq!(send().body, first.body);

    let share = format!("/api/v1/shares/{}", share.as_str().unwrap());
    assert_eq!(f.rest(&anna.rest, "DELETE", &share, None).status, 204);

    assert_eq!(send().problem(), NOT_FOUND);

    let unknown = json!({"objects": [folder], "add": [unknown("core:tag")]});
    let send = || f.rest_with_idempotency(&ben.rest, "POST", ON, Some(unknown.clone()), "two");
    let refused = send();
    assert_eq!(refused.problem(), NOT_FOUND);
    assert_eq!((send().status, send().body), (404, refused.body));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_do_not_see_each_others_tags() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let folder = anna.folder(&f, "Papers");
    anna.let_see(&f, &folder, &ben);
    let secret = anna.tag(&f, "Anna", false);

    anna.put(&f, &secret, &[&folder]);
    anna.put(&f, &anna.tag(&f, "Taxes", true), &[&folder]);
    ben.put(&f, &ben.tag(&f, "Ben", false), &[&folder]);

    assert_eq!(anna.names(&f, &folder), ["Anna", "Taxes"]);
    assert_eq!(ben.names(&f, &folder), ["Ben", "Taxes"]);
    for key in ["add", "remove"] {
        let foreign = ben.change(&f, json!({"objects": [folder], (key): [secret]}));
        let nothing = json!({"objects": [folder], (key): [unknown("core:tag")]});
        let nothing = ben.change(&f, nothing);
        assert_eq!(foreign.problem(), NOT_FOUND);
        assert_eq!(foreign.body["detail"], nothing.body["detail"]);
    }
    assert_eq!(anna.names(&f, &folder), ["Anna", "Taxes"]);
    f.stop().await;
}

/// A photo whose row exists and that nobody may see. Search trusts its own check and would
/// name it, so nothing here may ask search's summaries without one.
async fn hidden_photo(f: &Fixture) -> Value {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, kind, \
         media_type, size, file_name, folder_path, state, width, height, taken_local, \
         taken_at, taken_source) VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 4, 'secret.jpg', \
         'Photos', 'ready', 320, 240, '2026-07-12 10:00:00', \
         '2026-07-12 10:00:00Z', 'exif')",
    )
    .bind(f.home)
    .bind(id)
    .bind(Uuid::now_v7())
    .execute(&f.admin_pool().await)
    .await
    .unwrap();
    json!(format!("stube:photos:asset:{id}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_object_out_of_reach_answers_like_an_unknown_one() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let (private, own) = (anna.folder(&f, "Secret"), ben.folder(&f, "Own"));
    let photo = hidden_photo(&f).await;
    let none = [unknown("files:folder"), unknown("photos:asset")];
    let tag = ben.tag(&f, "Ours", true);

    let missing = [&private, &none[0], &photo, &none[1], &json!(tag)];
    let mut asked = vec![&own];
    asked.extend(missing);
    let put = ben.put(&f, &tag, &asked);

    assert_eq!(put["not_found"], json!(missing));
    assert_eq!(put["items"].as_array().unwrap().len(), 1);
    assert_eq!(ben.read(&f, &asked), put);
    assert_eq!(rows(&f).await, 1);
    assert_eq!(anna.names(&f, &private), Vec::<String>::new());
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_module_scope_hides_its_objects() {
    let f = server().await;
    let anna = Person::owner(&f);
    let (tag, folder) = (anna.tag(&f, "Flat", false), anna.folder(&f, "One"));
    anna.put(&f, &tag, &[&folder]);
    let narrow = Person {
        account: f.account,
        rest: f.token("user", "core:read core:write photos:read", "/api", f.home),
    };

    assert_eq!(narrow.read(&f, &[&folder])["not_found"], json!([folder]));
    let off = narrow.change(&f, json!({"objects": [folder], "remove": [tag]}));
    assert_eq!(off.body["not_found"], json!([folder]));
    assert_eq!(anna.names(&f, &folder), ["Flat"]);

    let reader = f.token("user", "core:read files:read", "/api", f.home);
    let refused = json!({"objects": [folder], "remove": [tag]});
    let refused = f.rest(&reader, "POST", ON, Some(refused));
    assert_eq!(refused.problem(), FORBIDDEN);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_puts_no_household_tag() {
    let f = server().await;
    let (anna, guest) = (Person::owner(&f), Person::member(&f).await);
    let folder = anna.folder(&f, "Papers");
    let ours = anna.tag(&f, "Ours", true);
    anna.put(&f, &ours, &[&folder]);
    guest.role(&f, "guest").await;
    anna.let_see(&f, &folder, &guest);

    for key in ["add", "remove"] {
        let refused = guest.change(&f, json!({"objects": [folder], (key): [ours]}));
        assert_eq!(refused.status, 403, "{}", refused.text);
        assert_eq!(refused.problem(), FORBIDDEN);
    }
    guest.put(&f, &guest.tag(&f, "Mine", false), &[&folder]);
    assert_eq!(guest.names(&f, &folder), ["Mine", "Ours"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_limit_counts_only_my_own_items() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let ours = anna.tag(&f, "Ours", true);
    let tag: Uuid = ours
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    sqlx::query(
        "INSERT INTO core.tag_items (household_id, tag_id, subject, added_by) \
         SELECT $1, $2, 'stube:files:file:' || gen_random_uuid(), $3 FROM generate_series(1, 5000)",
    )
    .bind(f.home)
    .bind(tag)
    .bind(f.account)
    .execute(&f.admin_pool().await)
    .await
    .unwrap();
    let (folder, other) = (anna.folder(&f, "One"), ben.folder(&f, "Two"));

    let full = anna.change(&f, json!({"objects": [folder], "add": [ours]}));
    assert_eq!(full.status, 507, "{}", full.text);
    assert_eq!(anna.names(&f, &folder), Vec::<String>::new());
    ben.put(&f, &ours, &[&other]);
    assert_eq!(ben.names(&f, &other), ["Ours"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_makes_no_sense_is_refused() {
    let f = server().await;
    let anna = Person::owner(&f);
    let (tag, folder) = (anna.tag(&f, "Flat", false), anna.folder(&f, "One"));
    let many: Vec<_> = (0..101).map(|_| unknown("files:file")).collect();

    for (change, at) in [
        (json!({"objects": [], "add": [tag]}), "/objects"),
        (json!({"objects": many, "add": [tag]}), "/objects"),
        (json!({"objects": ["flat"], "add": [tag]}), "/objects/0"),
        (json!({"objects": [folder]}), "/add"),
        (
            json!({"objects": [folder], "add": [tag], "remove": [tag]}),
            "/remove",
        ),
    ] {
        let refused = anna.change(&f, change);
        assert_eq!(refused.problem(), VALIDATION, "{at}");
        assert_eq!(refused.body["errors"][0]["pointer"], at);
    }
    let refused = f.rest(&anna.rest, "GET", ON, None);
    assert_eq!(refused.problem(), VALIDATION);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contact_has_tags_for_who_sees_its_book() {
    let f = Fixture::with_modules(vec![Box::new(stube_contacts::Contacts::default())]).await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let books = f.rest(&anna.rest, "GET", "/api/contacts/v1/books", None);
    let books = books.body["items"].as_array().unwrap();
    let pool = f.admin_pool().await;
    let contact = async |kind: &str| {
        let book = books.iter().find(|book| book["kind"] == kind).unwrap();
        let card = json!({"book": book["id"], "first_name": kind});
        let made = anna.post(&f, "/api/contacts/v1/cards", card);
        let id: Uuid = sqlx::query_scalar("SELECT id FROM m_contacts.cards WHERE href = $1")
            .bind(made["href"].as_str())
            .fetch_one(&pool)
            .await
            .unwrap();
        json!(format!("stube:contacts:card:{id}"))
    };
    let (shared, private) = (contact("shared").await, contact("private").await);
    let ours = anna.tag(&f, "Ours", true);

    let put = anna.put(&f, &ours, &[&shared, &private]);
    assert_eq!(put["not_found"], json!([]));
    assert_eq!(ben.names(&f, &shared), ["Ours"]);
    assert_eq!(ben.read(&f, &[&private])["not_found"], json!([private]));
    f.stop().await;
}

/// The notes of this module answer for every ID that they are asked for, as the search
/// summaries of a module may.
#[tokio::test(flavor = "multi_thread")]
async fn a_type_that_only_search_knows_is_checked_first() {
    let f = Fixture::with_modules(vec![Box::new(parity::SearchSharedSummaryNotes)]).await;
    let (mut anna, mut ben) = (Person::owner(&f), Person::member(&f).await);
    for person in [&mut anna, &mut ben] {
        let scopes = "core:read core:write notes:read";
        person.rest = f.token_for(person.account, "user", scopes, "/api");
    }
    let note = f
        .seed_search_note("Invoice", "household invoice text")
        .await;
    let note = json!(note.to_string());
    let ours = anna.tag(&f, "Ours", true);

    assert_eq!(anna.put(&f, &ours, &[&note])["not_found"], json!([]));
    assert_eq!(ben.put(&f, &ours, &[&note])["not_found"], json!([note]));
    assert_eq!(anna.names(&f, &note), ["Ours"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tagged_rest_mcp_parity() {
    let f = server().await;
    let anna = Person::owner(&f);
    let agent = f.token("agent", SCOPES, "/mcp", f.home);
    let tag = anna.tag(&f, "Flat", false);
    let (one, two) = (anna.folder(&f, "One"), anna.folder(&f, "Two"));
    anna.put(&f, &tag, &[&one]);
    anna.put(&f, &tag, &[&two]);

    let path = format!("/api/v1/tags/{}/objects", tag.as_str().unwrap());
    let rest = f.rest(&anna.rest, "GET", &path, None);
    let tool = f.mcp_call(&agent, "core_list_tagged", &json!({"id": tag}));
    assert_eq!(tool.structured(), &rest.body);
    assert_eq!(rest.body["items"][0]["object"]["title"], "Two");
    assert_eq!(anna.tagged(&f, &tag), [two.clone(), one]);

    let call = json!({"id": tag, "type": "files/folder", "limit": 1});
    let tool = f.mcp_call(&agent, "core_list_tagged", &call);
    assert_eq!(tool.structured()["items"][0]["object"]["id"], two);
    for (kind, count) in [("files/folder", 2), ("files/file", 0), ("files/fold", 0)] {
        let some = f.rest(&anna.rest, "GET", &format!("{path}?type={kind}"), None);
        assert_eq!(
            some.body["items"].as_array().unwrap().len(),
            count,
            "{kind}"
        );
    }
    let wrong = f.rest(&anna.rest, "GET", &format!("{path}?type=folder"), None);
    assert_eq!(wrong.problem(), VALIDATION);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_household_tag_tells_nothing_of_a_private_file() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let (private, shared) = (anna.folder(&f, "Secret"), anna.folder(&f, "Shared"));
    anna.let_see(&f, &shared, &ben);
    let (taxes, mine) = (anna.tag(&f, "Taxes", true), anna.tag(&f, "Mine", false));
    anna.put(&f, &taxes, &[&private, &shared]);
    anna.put(&f, &mine, &[&shared]);

    assert_eq!(anna.tagged(&f, &taxes).len(), 2);
    let list = |tag: &Value| {
        let path = format!("/api/v1/tags/{}/objects?limit=1", tag.as_str().unwrap());
        f.rest(&ben.rest, "GET", &path, None)
    };
    let seen = list(&taxes);
    assert_eq!(seen.body["items"][0]["object"]["id"], shared);
    assert_eq!(seen.body["next_cursor"], Value::Null);
    assert!(!seen.text.contains("Secret"));
    for tag in [mine, unknown("core:tag")] {
        assert_eq!(list(&tag).problem(), NOT_FOUND);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ended_share_ends_the_item() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let folder = anna.folder(&f, "Papers");
    let share = anna.let_see(&f, &folder, &ben);
    let tag = ben.tag(&f, "Mine", false);
    ben.put(&f, &tag, &[&folder]);
    assert_eq!(ben.names(&f, &folder), ["Mine"]);
    assert_eq!(ben.tagged(&f, &tag).len(), 1);

    let share = format!("/api/v1/shares/{}", share.as_str().unwrap());
    assert_eq!(f.rest(&anna.rest, "DELETE", &share, None).status, 204);
    assert_eq!(ben.tagged(&f, &tag), Vec::<Value>::new());

    anna.let_see(&f, &folder, &ben);
    assert_eq!(ben.tagged(&f, &tag), [folder]);
    f.stop().await;
}

/// Puts `count` items that nobody can open under `tag`, between the others and after them.
async fn hide(f: &Fixture, tag: &Value, count: i32) {
    let tag = tag.as_str().unwrap().rsplit(':').next().unwrap();
    let hidden: Vec<String> = (0..count)
        .map(|_| format!("stube:files:folder:{}", Uuid::now_v7()))
        .collect();
    sqlx::query(
        "INSERT INTO core.tag_items (household_id, tag_id, subject, added_by, added_at) \
         SELECT $1, $2, subject, $1, '2026-01-01'::timestamptz + n * interval '1 minute' \
         FROM unnest($3::text[]) WITH ORDINALITY hidden(subject, n)",
    )
    .bind(f.home)
    .bind(Uuid::parse_str(tag).unwrap())
    .bind(hidden)
    .execute(&f.admin_pool().await)
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_and_cursors_are_the_same_with_and_without_hidden_items() {
    let f = server().await;
    let anna = Person::owner(&f);
    let tag = anna.tag(&f, "Taxes", true);
    for name in ["A", "B", "C", "D"] {
        anna.put(&f, &tag, &[&anna.folder(&f, name)]);
    }
    // Spread over the time of the hidden items, two of them at the same moment.
    f.admin_sql(&[
        "UPDATE core.tag_items SET added_at = '2026-01-01'::timestamptz + place / 2 \
         * interval '1000 minutes' + interval '5 seconds' FROM (SELECT subject AS s, \
         row_number() OVER (ORDER BY subject) AS place FROM core.tag_items) places \
         WHERE subject = s",
    ])
    .await;
    let before: Vec<_> = [1, 2, 3, 4, 50]
        .map(|limit| anna.pages(&f, &tag, limit))
        .into();
    assert_eq!(before[1].len(), 2);
    assert_eq!(before[3].len(), 1);

    hide(&f, &tag, 3_000).await;

    let after: Vec<_> = [1, 2, 3, 4, 50]
        .map(|limit| anna.pages(&f, &tag, limit))
        .into();
    assert_eq!(after, before);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_foreign_cursor_is_refused() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let (one, two) = (anna.tag(&f, "One", true), anna.tag(&f, "Two", true));
    for name in ["A", "B"] {
        anna.put(&f, &one, &[&anna.folder(&f, name)]);
    }
    let list = |who: &Person, tag: &Value, query: &str| {
        let path = format!("/api/v1/tags/{}/objects?{query}", tag.as_str().unwrap());
        f.rest(&who.rest, "GET", &path, None)
    };
    let first = list(&anna, &one, "limit=1");
    let cursor = format!("cursor={}", first.body["next_cursor"].as_str().unwrap());

    assert_eq!(list(&anna, &one, &cursor).status, 200);
    let typed = format!("type=files/folder&{cursor}");
    for refused in [
        list(&ben, &one, &cursor),
        list(&anna, &two, &cursor),
        list(&anna, &one, &typed),
        list(&anna, &one, "cursor=nonsense"),
    ] {
        assert_eq!(refused.problem(), VALIDATION, "{}", refused.text);
        assert_eq!(refused.status, 400);
    }
    f.stop().await;
}

/// A file in the person's own space.
fn file(f: &Fixture, who: &Person) -> Value {
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", "4".to_owned()),
        ("Content-Type", "text/plain".to_owned()),
    ];
    let bytes = f.rest_with_headers(&who.rest, "POST", "/api/v1/uploads", &headers, Some("text"));
    let spaces = f.rest(&who.rest, "GET", "/api/files/v1/spaces", None);
    let file = json!({
        "blob": bytes.body["blake3"], "parent": spaces.body["items"][0]["root"], "name": "a.txt"
    });
    who.post(f, "/api/files/v1/files", file)["id"].clone()
}

fn uuid(id: &Value) -> Uuid {
    id.as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// Says that `object` has `relation` to `subject`, as the modules do.
async fn relate(f: &Fixture, object: ObjectRef, relation: &'static str, subject: SubjectRef) {
    let core = stube_authz::builtins::builtins();
    let (files, photos) = (stube_files::authz::types(), stube_photos::authz::types());
    let music = stube_music::authz::types();
    let of = |module, types| std::iter::repeat(module).zip::<std::slice::Iter<'_, _>>(types);
    let types = of(CORE_ID, core.iter())
        .chain(of("files", files.iter()))
        .chain(of("photos", photos.iter()))
        .chain(of("music", music.iter()));
    let engine = Engine::new(stube_authz::schema::compile(types).unwrap().into());
    let scopes: Scopes = ["core:read"].into_iter().collect();
    let owner = Principal::mint(PrincipalKind::User, Jti::new("tags"), scopes)
        .with_account_id(f.account)
        .with_household_id(f.home)
        .with_membership_role(Role::Owner);
    let source = stube_db::ModuleTxSource::new(f.db().clone(), "photos").unwrap();
    let scope = TxScope::for_job(f.home, "photos.tags-test");
    let mut tx = source.begin(&scope).await.unwrap();
    let add = [TupleWrite::permanent(TupleKey::new(
        object, relation, subject,
    ))];
    engine.write(&mut tx, &owner, &add, &[]).await.unwrap();
    tx.commit().await.unwrap();
}

/// A photo or video that Photos made from `file`. Its version is newer than the file's, so that
/// the event about the text file does not remove it.
async fn asset(f: &Fixture, file: &Value, kind: &str) -> Value {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, kind, \
         media_type, size, file_name, folder_path, state, taken_local, taken_at, taken_source) \
         VALUES ($1, $2, $3, 99, 'managed', $4, 'image/jpeg', 4, 'private-name.jpg', 'Photos', \
         'ready', '2026-07-12 10:00:00', '2026-07-12 10:00:00Z', 'exif')",
    )
    .bind(f.home)
    .bind(id)
    .bind(uuid(file))
    .bind(kind)
    .execute(&f.admin_pool().await)
    .await
    .unwrap();
    let from = SubjectRef::new("files/file", uuid(file));
    relate(f, ObjectRef::new("photos/asset", id), "source", from).await;
    json!(format!("stube:photos:asset:{id}"))
}

/// What `made` from `file` and the file itself have in common.
fn share_their_tags(f: &Fixture, anna: &Person, file: &Value, made: &Value) {
    let (one, two) = (anna.tag(f, "One", false), anna.tag(f, "Two", true));
    anna.put(f, &one, &[made]);
    anna.put(f, &two, &[file, made]);
    for object in [file, made] {
        assert_eq!(anna.names(f, object), ["One", "Two"]);
    }
    let off = anna.change(f, json!({"objects": [file], "remove": [one]}));
    assert_eq!(off.status, 200, "{}", off.text);
    let off = anna.change(f, json!({"objects": [made], "remove": [two]}));
    assert_eq!(off.status, 200, "{}", off.text);
    for object in [file, made] {
        assert_eq!(anna.names(f, object), Vec::<String>::new());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_and_its_file_have_the_same_tags() {
    let f = server().await;
    let anna = Person::owner(&f);
    let file = file(&f, &anna);
    let photo = asset(&f, &file, "photo").await;
    share_their_tags(&f, &anna, &file, &photo);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_and_its_file_have_the_same_tags() {
    let f = server().await;
    let anna = Person::owner(&f);
    let file = file(&f, &anna);
    let video = asset(&f, &file, "video").await;
    share_their_tags(&f, &anna, &file, &video);

    // Tags name a video, but still nobody can make a link to it.
    let ids = json!({"ids": [video]});
    let resolved = f.rest(&anna.rest, "POST", "/api/v1/objects/resolve", Some(ids));
    assert_eq!(resolved.body["not_found"], json!([video]));
    let ben = Person::member(&f).await;
    assert_eq!(ben.read(&f, &[&video])["not_found"], json!([video]));
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_track_and_its_file_have_the_same_tags() {
    let f = server().await;
    let anna = Person::owner(&f);
    let file = file(&f, &anna);
    let id = Uuid::now_v7();
    // Newer than the file, as in `asset`.
    sqlx::query(
        "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
         folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key) \
         VALUES ($1, $2, $3, 99, $2, $2, 4, 'audio/flac', 'Music', 'a.flac', 'indexed', 'A', 'a', \
         'a')",
    )
    .bind(f.home)
    .bind(id)
    .bind(uuid(&file))
    .execute(&f.admin_pool().await)
    .await
    .unwrap();
    let from = SubjectRef::new("files/file", uuid(&file));
    relate(&f, ObjectRef::new("music/track", id), "source", from).await;
    let track = json!(format!("stube:music:track:{id}"));
    share_their_tags(&f, &anna, &file, &track);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_seen_through_an_album_names_no_file() {
    let f = server().await;
    let (anna, ben) = (Person::owner(&f), Person::member(&f).await);
    let file = file(&f, &anna);
    let photo = asset(&f, &file, "photo").await;
    let album = Uuid::now_v7();
    let sees = SubjectRef::new("core/account", ben.account.uuid());
    relate(&f, ObjectRef::new("photos/album", album), "viewer", sees).await;
    let holds = SubjectRef::new("photos/album", album);
    let held = ObjectRef::new("photos/asset", uuid(&photo));
    relate(&f, held, "in_album", holds).await;

    let (mine, ours) = (ben.tag(&f, "Mine", false), ben.tag(&f, "Ours", true));
    let put = ben.put(&f, &mine, &[&photo, &file]);
    assert_eq!(put["not_found"], json!([file]));
    ben.put(&f, &ours, &[&photo]);

    let path = |tag: &Value| format!("/api/v1/tags/{}/objects", tag.as_str().unwrap());
    let mut list = f.rest(&ben.rest, "GET", &path(&mine), None);
    assert_eq!(list.body["items"][0]["object"]["id"], photo);
    list.text.push_str(&ben.read(&f, &[&photo]).to_string());
    for secret in [
        uuid(&file).to_string(),
        "private-name".into(),
        "a.txt".into(),
    ] {
        assert!(!list.text.contains(&secret), "{secret}: {}", list.text);
    }
    // The file has the household's tag for whoever can open it.
    assert_eq!(anna.names(&f, &file), ["Ours"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_is_listed_once() {
    let f = server().await;
    let anna = Person::owner(&f);
    let (file, other) = (file(&f, &anna), anna.folder(&f, "Papers"));
    let photo = asset(&f, &file, "photo").await;
    let (flat, taxes) = (anna.tag(&f, "Flat", false), anna.tag(&f, "Taxes", false));
    anna.put(&f, &flat, &[&photo]);
    anna.put(&f, &flat, &[&file, &other]);
    anna.put(&f, &taxes, &[&file]);

    // As what got the tag first.
    assert_eq!(anna.tagged(&f, &flat), [other, photo.clone()]);
    assert_eq!(anna.tagged(&f, &taxes), [file.clone()].to_vec());
    for tag in [&flat, &taxes] {
        for (kind, form) in [("photos/asset", &photo), ("files/file", &file)] {
            let path = format!("/api/v1/tags/{}/objects?type={kind}", tag.as_str().unwrap());
            let list = f.rest(&anna.rest, "GET", &path, None);
            assert_eq!(
                list.body["items"].as_array().unwrap().len(),
                1,
                "{}",
                list.text
            );
            assert_eq!(&list.body["items"][0]["object"]["id"], form);
        }
    }

    // Without access to Photos it is the file.
    let scopes = "core:read core:write files:read";
    let rest = f.token("user", scopes, "/api", f.home);
    let (account, files_only) = (f.account, rest);
    let narrow = Person {
        account,
        rest: files_only,
    };
    assert!(narrow.tagged(&f, &flat).contains(&file));
    f.stop().await;
}
