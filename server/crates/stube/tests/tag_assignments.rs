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
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;
use uuid::Uuid;

const ON: &str = "/api/v1/tag-assignments";
const SCOPES: &str =
    "core:read core:write files:read files:write photos:read contacts:read contacts:write";
const NOT_FOUND: &str = "urn:stube:problem:not-found";
const FORBIDDEN: &str = "urn:stube:problem:forbidden";
const VALIDATION: &str = "urn:stube:problem:validation";

/// A server with the modules whose objects these tests tag.
async fn server() -> Fixture {
    let tools: Vec<_> = photos_tools::startup_env().collect();
    let tools: Vec<_> = tools.iter().map(|(k, v)| (&**k, &**v)).collect();
    let files = Box::new(stube_files::Files::default());
    let photos = Box::new(stube_photos::Photos::default());
    Fixture::with_modules_and_env(vec![files, photos], &tools).await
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
