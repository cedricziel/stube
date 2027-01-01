//! The photos of a person (photo-intelligence spec, "Person filter for Photos"): the real
//! server finds the same face in some photos, makes a person of it, and shows each member
//! only the photos of that person which they may see.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/dav.rs"]
mod dav;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photo_worker.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod photo_worker;

use parity::{Fixture, Reply};
use photo_worker::{fake_worker, photo_of, server, upload_as, wait_for};
use serde_json::{Value, json};
use stube_ml_proto::testing::{TOKEN, with_faces};
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;

const SCOPES: &str = "core:read core:write photos:read photos:write";

/// The months of `person` as `account` sees them.
fn months(f: &Fixture, account: AccountId, person: &str) -> Reply {
    let token = f.token_for(account, "user", SCOPES, "/api");
    let path = format!("/api/photos/v1/timeline/buckets?person={person}");
    f.rest(&token, "GET", &path, None)
}

fn photos(f: &Fixture, account: AccountId, person: &str) -> Vec<String> {
    let token = f.token_for(account, "user", SCOPES, "/api");
    let mut ids = Vec::new();
    let months = months(f, account, person);
    assert_eq!(months.status, 200, "{}", months.text);
    for month in months.body["buckets"].as_array().unwrap() {
        let key = month["key"].as_str().unwrap();
        let path = format!("/api/photos/v1/timeline/buckets/{key}?person={person}");
        let reply = f.rest(&token, "GET", &path, None);
        let items = reply.body["items"].as_array().unwrap().iter();
        ids.extend(items.map(|item| item["id"].as_str().unwrap().to_owned()));
    }
    ids.sort_unstable();
    ids
}

/// The people that `account` gets listed.
fn people(f: &Fixture, account: AccountId) -> Vec<String> {
    let token = f.token_for(account, "user", SCOPES, "/api");
    let reply = f.rest(&token, "GET", "/api/photos/v1/persons", None);
    assert_eq!(reply.status, 200, "{}", reply.text);
    let items = reply.body["items"].as_array().unwrap().iter();
    items
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

/// The people whom `account` finds by `name`, over REST and with an assistant alike.
fn hits(f: &Fixture, account: AccountId, name: &str) -> Vec<String> {
    let app = f.token_for(account, "user", SCOPES, "/api");
    let assistant = f.token_for(account, "agent", SCOPES, "/mcp");
    let path = format!("/api/v1/search?query={name}&type=photos/person");
    let found = f.rest(&app, "GET", &path, None);
    assert_eq!(found.status, 200, "{}", found.text);
    let asked = json!({"query": name, "type": ["photos/person"]});
    let told = f.mcp_call(&assistant, "core_search", &asked);
    let ids = |page: &Value| -> Vec<String> {
        let items = page["items"].as_array().unwrap().iter();
        items
            .map(|item| {
                let id = item["id"].as_str().unwrap();
                assert_eq!(item["title"], name);
                assert_eq!(item["deep_link"], format!("/photos/person/{id}"));
                id.to_owned()
            })
            .collect()
    };
    let found = ids(&found.body);
    assert_eq!(ids(told.structured()), found);
    found
}

async fn both_find_her(f: &Fixture, bob: AccountId, admin: &sqlx::PgPool, anna: &str) {
    let indexed = "SELECT title FROM core.search_documents WHERE kind = 'photos/person'";
    wait_for(admin, indexed).await;
    for account in [bob, f.account] {
        assert_eq!(hits(f, account, "Anna"), [anna]);
    }
}

/// Bob may not see Anna any more. What else he finds must not tell him her name: a
/// similar title is found only while no word matches, and hers is no match for him.
async fn bob_learns_no_name_from_the_search(
    f: &Fixture,
    bob: AccountId,
    admin: &sqlx::PgPool,
    anna: &str,
) {
    assert_eq!(hits(f, bob, "Anna"), Vec::<String>::new());
    assert_eq!(hits(f, f.account, "Anna"), [anna]);
    let bob = f.token_for(bob, "user", SCOPES, "/api");
    let owner = f.token("user", SCOPES, "/api", f.home);
    let path = format!(
        "/api/photos/v1/persons/{}",
        anna.rsplit(':').next().unwrap()
    );
    let album_in = "SELECT title FROM core.search_documents WHERE title = 'Gisella'";
    let renamed_in = "SELECT title FROM core.search_documents WHERE title = 'Gisela'";
    let back_in = "SELECT title FROM core.search_documents \
                WHERE title = 'Anna' AND kind = 'photos/person'";
    let album = json!({"title": "Gisella"});
    let album = f.rest(&bob, "POST", "/api/photos/v1/albums", Some(album));
    assert_eq!(album.status, 201, "{}", album.text);
    wait_for(admin, album_in).await;
    let found = || -> Vec<Value> {
        let reply = f.rest(&bob, "GET", "/api/v1/search?query=Gisela", None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        let items = reply.body["items"].as_array().unwrap().iter();
        items.map(|item| item["id"].clone()).collect()
    };
    let before = found();
    assert_eq!(before, [album.body["id"].clone()]);
    for (name, indexed) in [("Gisela", renamed_in), ("Anna", back_in)] {
        let any = [("If-Match", "*".to_owned())];
        let name_it = json!({"name": name}).to_string();
        let named = f.rest_with_headers(&owner, "PATCH", &path, &any, Some(&name_it));
        assert_eq!(named.status, 200, "{}", named.text);
        wait_for(admin, indexed).await;
        assert_eq!(found(), before, "{name}");
    }
}

/// Uploads three photos of one person as the owner; the person whom the server makes of them.
async fn anna_in_three_photos(f: &Fixture) -> String {
    for number in 1..=3_u8 {
        // Each a photo of its own, or it would be a copy.
        let photo = photo_of(&format!("photo {number}"));
        let photo = with_faces(&photo, &[("Anna", [0.2, 0.2, 0.4, 0.4])]);
        upload_as(f, &format!("{number}.jpg"), photo).await;
    }
    let found = "SELECT 'stube:photos:person:' || person_id FROM m_photos.ml_faces \
                 WHERE person_id IS NOT NULL GROUP BY person_id HAVING count(*) = 3";
    wait_for(&f.admin_pool().await, found).await
}

/// Takes the face in `photo` out of `anna` and back again, and at last deletes it with a person
/// of its own. Each request is sent twice, as after
/// an answer that got lost, and happens once.
fn corrections_happen_once(f: &Fixture, anna: &str, photo: &str) {
    let owner = f.token("user", SCOPES, "/api", f.home);
    let local = |id: &str| id.rsplit(':').next().unwrap().to_owned();
    let twice = |method: &str, path: &str, body: &Value| {
        let path = format!("/api/photos/v1/{path}");
        let key = [("Idempotency-Key", format!("\"{method} {path}\""))];
        let body = body.to_string();
        let first = f.rest_with_headers(&owner, method, &path, &key, Some(&body));
        assert!(first.status < 300, "{}", first.text);
        let again = f.rest_with_headers(&owner, method, &path, &key, Some(&body));
        assert_eq!((again.status, &again.body), (first.status, &first.body));
        assert_eq!(again.headers["idempotency-replayed"], "true");
        assert_eq!(again.headers.get("location"), first.headers.get("location"));
        first.body
    };
    let path = format!("/api/photos/v1/assets/{}/faces", local(photo));
    let faces = f.rest(&owner, "GET", &path, None);
    let face = faces.body["items"][0]["id"].as_str().unwrap();

    let split = format!("persons/{}/split", local(anna));
    let ben = twice("POST", &split, &json!({"faces": [face], "name": "Ben"}));
    assert_eq!(ben["name"], "Ben");
    assert_eq!(people(f, f.account).len(), 2);
    let merge = format!("persons/{}/merge", local(anna));
    twice("POST", &merge, &json!({"sources": [ben["id"]]}));
    assert_eq!(people(f, f.account), [anna]);

    let assign = format!("faces/{}/person", local(face));
    let nobody = twice("PUT", &assign, &json!({"person": null}));
    assert_eq!(nobody["person"], json!(null));
    let path = format!("/api/photos/v1/{assign}");
    let back = f.rest(&owner, "PUT", &path, Some(json!({"person": anna})));
    assert_eq!(back.body["person"]["id"], anna, "{}", back.text);

    let remove = format!("persons/{}/assets/remove", local(anna));
    let off = twice("POST", &remove, &json!({"assets": [photo]}));
    assert_eq!(off, json!({"assets": [photo]}));
    let back = f.rest(&owner, "PUT", &path, Some(json!({"person": anna})));
    assert_eq!(back.body["person"]["id"], anna, "{}", back.text);

    let split = json!({"faces": [face]});
    let key = [("Idempotency-Key", "\"once\"".to_owned())];
    let path = format!("/api/photos/v1/persons/{}/split", local(anna));
    let new = f.rest_with_headers(&owner, "POST", &path, &[], Some(&split.to_string()));
    let new = new.body["id"].as_str().unwrap();
    let path = format!("/api/photos/v1/persons/{}", local(new));
    for replayed in [None, Some("true")] {
        let gone = f.rest_with_headers(&owner, "DELETE", &path, &key, None);
        assert_eq!((gone.status, gone.text.as_str()), (204, ""));
        let header = gone.headers.get("idempotency-replayed");
        assert_eq!(header.map(String::as_str), replayed);
    }
    assert_eq!(people(f, f.account), [anna]);
}

/// Bob says that the one face he sees is `anna`, and then that it is somebody new. While he does
/// not see her he does not get the first answer again. Gives both requests, to repeat them later.
fn bob_corrects(f: &Fixture, as_bob: &str, anna: &str, face: &str) -> [Correction; 2] {
    let owner = f.token("user", SCOPES, "/api", f.home);
    let id = anna.rsplit(':').next().unwrap();
    let path = format!("/api/photos/v1/faces/{face}/person");
    let given = |person: Option<&str>| {
        let reply = f.rest(&owner, "PUT", &path, Some(json!({"person": person})));
        assert_eq!(reply.status, 200, "{}", reply.text);
    };
    let assign = ("PUT", path.clone(), json!({"person": anna}).to_string());
    for _ in 0..2 {
        assert_eq!(repeat(f, as_bob, &assign).status, 200);
    }
    given(None);
    let refused = repeat(f, as_bob, &assign);
    assert_eq!(refused.status, 404, "he sees the face, but her no more");
    given(Some(anna));

    let faces = json!({"faces": [format!("stube:photos:face:{face}")], "name": "Lena"});
    let split = format!("/api/photos/v1/persons/{id}/split");
    let split = ("POST", split, faces.to_string());
    for _ in 0..2 {
        assert_eq!(repeat(f, as_bob, &split).status, 201);
    }
    given(Some(anna));
    [assign, split]
}

type Correction = (&'static str, String, String);

/// The same with an assistant. Gives both calls, to repeat them later.
fn bob_corrects_with_tools(
    f: &Fixture,
    bob: AccountId,
    anna: &str,
    face: &str,
) -> [(&'static str, Value); 2] {
    let face_id = format!("stube:photos:face:{face}");
    let calls = [
        (
            "assign_face",
            json!({"face": face_id, "person": anna, "idempotency_key": "bob assigns"}),
        ),
        (
            "split_person",
            json!({"person": anna, "faces": [face_id], "name": "Mia", "idempotency_key": "bob splits"}),
        ),
    ];
    for (tool, args) in &calls {
        let [first, again] =
            [(); 2].map(|()| told(f, bob, tool, args, &json!({"action": "accept"})));
        assert_eq!(first.structured(), again.structured(), "{}", again.text);
        assert!(first.structured().is_object(), "{}", first.text);
    }
    let owner = f.token("user", SCOPES, "/api", f.home);
    let path = format!("/api/photos/v1/faces/{face}/person");
    let back = f.rest(&owner, "PUT", &path, Some(json!({"person": anna})));
    assert_eq!(back.status, 200, "{}", back.text);
    calls
}

fn repeat(f: &Fixture, token: &str, (method, path, body): &Correction) -> Reply {
    let key = [("Idempotency-Key", format!("\"bob {method}\""))];
    f.rest_with_headers(token, method, path, &key, Some(body))
}

#[tokio::test(flavor = "multi_thread")]
async fn members_open_a_persons_photos_and_see_only_their_own_and_shared_ones() {
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    f.own_home().await;
    let bob = f.new_member().await;
    f.approve_account(bob).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let settings = "/api/v1/settings/photos/household";
    let switch = |on: bool| {
        let faces = json!({"face_recognition": on});
        let reply = f.rest(&owner, "PATCH", settings, Some(faces));
        assert_eq!(reply.status, 200, "{}", reply.text);
    };
    switch(true);
    let anna = anna_in_three_photos(&f).await;
    assert_eq!(people(&f, f.account), std::slice::from_ref(&anna));
    assert_eq!(people(&f, bob), Vec::<String>::new());

    let all = photos(&f, f.account, &anna);
    assert_eq!(all.len(), 3);
    let refused = months(&f, bob, &anna);
    let not_found = "urn:stube:problem:not-found";
    assert_eq!((refused.status, refused.problem()), (404, not_found));

    let albums = "/api/photos/v1/albums";
    let album = f.rest(&owner, "POST", albums, Some(json!({"title": "Anna"})));
    assert_eq!(album.status, 201, "{}", album.text);
    let album = album.body["id"].as_str().unwrap().to_owned();
    let items = format!("{albums}/{}/assets", album.rsplit(':').next().unwrap());
    let added = f.rest(&owner, "POST", &items, Some(json!({"assets": [&all[0]]})));
    assert_eq!(added.status, 200, "{}", added.text);
    let subject = format!("stube:core:account:{}", bob.uuid());
    let share = json!({"object": album, "subject": subject, "role": "viewer"});
    let shared = f.rest(&owner, "POST", "/api/v1/shares", Some(share));
    assert_eq!(shared.status, 201, "{}", shared.text);

    // A job passes the photos of an album on.
    let passed_on = "SELECT asset_id::text FROM m_photos.album_grants";
    wait_for(&admin, passed_on).await;
    assert_eq!(photos(&f, bob, &anna), all[..1]);
    assert_eq!(people(&f, bob), std::slice::from_ref(&anna));
    let photo = all[0].rsplit(':').next().unwrap();
    let as_bob = f.token_for(bob, "user", SCOPES, "/api");
    let path = format!("/api/photos/v1/assets/{photo}/faces");
    let faces = f.rest(&as_bob, "GET", &path, None);
    assert_eq!(faces.body["items"][0]["person"]["id"], anna);
    let found = faces.body["items"][0]["id"].as_str().unwrap();
    let found = found.rsplit(':').next().unwrap();
    let path = format!("/api/photos/v1/faces/{found}/thumbnail");
    assert_eq!(f.rest(&as_bob, "GET", &path, None).status, 200);

    // Bob names her for everybody, and a retry does not name her twice.
    let path = format!(
        "/api/photos/v1/persons/{}",
        anna.rsplit(':').next().unwrap()
    );
    let read = f.rest(&as_bob, "GET", &path, None);
    let revision = format!("\"{}\"", read.body["revision"]);
    let headers = [
        ("If-Match", revision),
        ("Idempotency-Key", "\"name\"".to_owned()),
    ];
    let name = json!({"name": "Anna"}).to_string();
    let named = f.rest_with_headers(&as_bob, "PATCH", &path, &headers, Some(&name));
    assert_eq!(named.status, 200, "{}", named.text);
    let again = f.rest_with_headers(&as_bob, "PATCH", &path, &headers, Some(&name));
    assert_eq!((again.status, &again.body), (200, &named.body));
    assert_eq!(again.headers["idempotency-replayed"], "true");
    let read = f.rest(&owner, "GET", &path, None);
    assert_eq!(read.body["name"], "Anna");
    assert_eq!(read.body["revision"], named.body["revision"]);

    let updated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.events WHERE type = 'dev.stube.photos.person.updated'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(updated, 1);

    both_find_her(&f, bob, &admin, &anna).await;
    corrections_happen_once(&f, &anna, &all[2]);
    let corrections = bob_corrects(&f, &as_bob, &anna, found);
    let by_tool = bob_corrects_with_tools(&f, bob, &anna, found);
    // The face in the third one went with the person whom it was given to.
    assert_eq!(photos(&f, f.account, &anna), all[..2]);

    // Whoever does not see her any more does not get the earlier answer either.
    let share = shared.body["id"].as_str().unwrap();
    let ended = f.rest(&owner, "DELETE", &format!("/api/v1/shares/{share}"), None);
    assert_eq!(ended.status, 204, "{}", ended.text);
    let gone = "SELECT 'gone' WHERE NOT EXISTS (SELECT FROM m_photos.album_grants)";
    wait_for(&admin, gone).await;
    bob_learns_no_name_from_the_search(&f, bob, &admin, &anna).await;
    let again = f.rest_with_headers(&as_bob, "PATCH", &path, &headers, Some(&name));
    assert_eq!((again.status, again.problem()), (404, not_found));
    for request in &corrections {
        let again = repeat(&f, &as_bob, request);
        assert_eq!((again.status, again.problem()), (404, not_found));
    }
    for (tool, args) in &by_tool {
        let again = told(&f, bob, tool, args, &json!({"action": "accept"}));
        assert_eq!(again.tool_problem()["type"], not_found, "{}", again.text);
    }

    switch(false);
    assert_eq!(f.rest(&owner, "GET", &path, None).status, 404);
    assert_eq!(people(&f, f.account), Vec::<String>::new());
    assert_eq!(hits(&f, f.account, "Anna"), Vec::<String>::new());
    assert_eq!(months(&f, f.account, &anna).status, 404);

    the_owner_deletes_all_faces(&f, bob, &admin).await;
    f.stop().await;
}

/// While faces are off, the owner and not Bob deletes all of them; a retry gets the same job.
async fn the_owner_deletes_all_faces(f: &Fixture, bob: AccountId, admin: &sqlx::PgPool) {
    let path = "/api/photos/v1/faces";
    let scopes = format!("{SCOPES} core:admin");
    let as_bob = f.token_for(bob, "user", &scopes, "/api");
    let without = f.token("user", SCOPES, "/api", f.home);
    for token in [as_bob, without] {
        let refused = f.rest(&token, "DELETE", path, None);
        assert_eq!(refused.status, 403, "{}", refused.text);
    }
    let owner = f.token("user", &scopes, "/api", f.home);
    let faces = |account| {
        let reader = f.token_for(account, "user", SCOPES, "/api");
        let status = f.rest(&reader, "GET", "/api/photos/v1/status", None);
        status.body["intelligence"]["faces"].clone()
    };
    assert_eq!(
        faces(f.account),
        json!({"enabled": false, "data": "stored"})
    );
    // Bob does not learn that there are faces.
    assert_eq!(faces(bob), json!({"enabled": false}));
    let key = [("Idempotency-Key", "\"all\"".to_owned())];
    let first = f.rest_with_headers(&owner, "DELETE", path, &key, None);
    assert_eq!(first.status, 202, "{}", first.text);
    let gone = "SELECT 'gone' WHERE NOT EXISTS (SELECT FROM m_photos.ml_faces) \
                  AND NOT EXISTS (SELECT FROM m_photos.ml_persons) \
                  AND NOT EXISTS (SELECT FROM core.search_documents \
                                  WHERE kind = 'photos/person') \
                  AND NOT EXISTS (SELECT FROM m_photos.ml_face_household_state)";
    wait_for(admin, gone).await;
    assert_eq!(faces(f.account)["data"], "none");
    let again = f.rest_with_headers(&owner, "DELETE", path, &key, None);
    assert_eq!((again.status, &again.body), (202, &first.body));
    assert_eq!(again.headers["idempotency-replayed"], "true");
    let job = first.body["job"].as_str().unwrap();
    let job = job.strip_prefix("stube:core:job:").unwrap();
    let job = f.rest(&owner, "GET", &format!("/api/v1/jobs/{job}"), None);
    assert_eq!(job.status, 200, "{}", job.text);
}

/// Asks for the same over REST and with a tool as `account`, and gives the one answer, or the
/// type of the one problem, that both must have.
fn both(f: &Fixture, account: AccountId, path: &str, tool: &str, args: &Value) -> Value {
    let app = f.token_for(account, "user", SCOPES, "/api");
    let assistant = f.token_for(account, "agent", SCOPES, "/mcp");
    let path = format!("/api/photos/v1/{path}");
    let rest = f.rest(&app, "GET", &path, None);
    let called = f.mcp_call(&assistant, tool, args);
    if rest.status == 200 {
        let [mut called, mut rest] = [called.structured().clone(), rest.body];
        // Each seals its own cursor.
        for page in [&mut called, &mut rest] {
            if page["next_cursor"].is_string() {
                page["next_cursor"] = json!("sealed");
            }
        }
        assert_eq!(called, rest, "{tool}");
        return rest;
    }
    let problem = json!(rest.problem());
    assert_eq!(called.tool_problem()["type"], problem, "{}", called.text);
    problem
}

/// Leaves `anna` hidden, without a name, at revision 3.
fn the_owner_names_and_hides_with_the_tool(f: &Fixture, anna: &str) {
    let id = anna.rsplit(':').next().unwrap();
    let app = f.token("user", SCOPES, "/api", f.home);
    let assistant = f.token("agent", SCOPES, "/mcp", f.home);
    let name = json!({"person": anna, "revision": 1, "name": "Anna"});
    let named = f.mcp_call(&assistant, "photos_update_person", &name);
    assert_eq!(named.structured()["name"], "Anna", "{}", named.text);
    let path = format!("/api/photos/v1/persons/{id}");
    assert_eq!(&f.rest(&app, "GET", &path, None).body, named.structured());
    let list = |path: &str, args| {
        let listed = both(f, f.account, path, "photos_list_persons", &args);
        listed["items"].as_array().unwrap().len()
    };
    assert_eq!(list("persons?q=an", json!({"q": "an"})), 1);
    assert_eq!(list("persons?q=b", json!({"q": "b"})), 0);
    let hide = json!({"person": anna, "revision": 2, "name": null, "hidden": true});
    let hidden = f.mcp_call(&assistant, "photos_update_person", &hide);
    let hidden = hidden.structured();
    assert_eq!(
        (&hidden["name"], &hidden["hidden"]),
        (&json!(null), &json!(true))
    );
    assert_eq!(list("persons", json!({})), 0);
    let all = json!({"include_hidden": true});
    assert_eq!(list("persons?include_hidden=true", all), 1);
    let long = json!({"person": anna, "revision": 3, "name": "a".repeat(101)});
    let refused = f.mcp_call(&assistant, "photos_update_person", &long);
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:validation"
    );
    let reader = f.token("agent", "core:read photos:read", "/mcp", f.home);
    let show = json!({"person": anna, "revision": 3, "hidden": false});
    let refused = f.mcp_call(&reader, "photos_update_person", &show);
    assert!(!refused.text.contains(id), "{}", refused.text);
    assert_eq!(f.rest(&app, "GET", &path, None).body["hidden"], true);
    let stale = f.mcp_call(&assistant, "photos_update_person", &name);
    assert_eq!(
        stale.tool_problem()["type"],
        "urn:stube:problem:precondition-failed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn assistants_read_and_name_people_as_their_member_may() {
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    f.own_home().await;
    let (bob, guest) = (f.new_member().await, f.new_member().await);
    sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
        .bind(guest.uuid())
        .execute(&f.admin_pool().await)
        .await
        .unwrap();
    f.approve_account(bob).await;
    f.approve_account(guest).await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let settings = "/api/v1/settings/photos/household";
    let on = json!({
        "module": "photos", "applies_to": "household", "changes": {"face_recognition": true},
        "idempotency_key": "switch-on",
    });
    let assistant = f.token("agent", SCOPES, "/mcp", f.home);
    let switched = f.mcp_agreed(&assistant, "core_update_settings", &on);
    assert_eq!(switched.structured()["household"]["face_recognition"], true);
    let anna = anna_in_three_photos(&f).await;
    let photo = photos(&f, f.account, &anna).remove(0);
    let (id, photo_id) = (
        anna.rsplit(':').next().unwrap(),
        photo.rsplit(':').next().unwrap(),
    );
    let one = format!("persons/{id}");
    let faces = format!("persons/{id}/faces?limit=2");
    let in_photo = format!("assets/{photo_id}/faces");
    let person = json!({"person": anna});
    let (first, asset) = (json!({"person": anna, "limit": 2}), json!({"asset": photo}));
    let reads = [
        ("persons", "photos_list_persons", &json!({})),
        (one.as_str(), "photos_get_person", &person),
        (faces.as_str(), "photos_list_person_faces", &first),
        (in_photo.as_str(), "photos_list_asset_faces", &asset),
    ];
    let ask = |account| reads.map(|(path, tool, args)| both(&f, account, path, tool, args));
    let (forbidden, not_found) = (
        json!("urn:stube:problem:forbidden"),
        json!("urn:stube:problem:not-found"),
    );

    let [listed, one, faces, in_photo] = ask(f.account);
    assert_eq!((&listed["items"][0], &one["id"]), (&one, &json!(anna)));
    assert_eq!(faces["next_cursor"], "sealed");
    assert_eq!(in_photo["items"][0]["person"]["id"], anna);
    let page = f.mcp_call(&assistant, "photos_list_person_faces", &first);
    let cursor = &page.structured()["next_cursor"];
    let rest = json!({"person": anna, "limit": 2, "cursor": cursor});
    let rest = f.mcp_call(&assistant, "photos_list_person_faces", &rest);
    assert_eq!(rest.structured()["items"].as_array().unwrap().len(), 1);

    let [listed, one, faces, in_photo] = ask(bob);
    assert_eq!(listed["items"], json!([]));
    assert_eq!(
        [one, faces, in_photo],
        [&not_found, &not_found, &not_found].map(Clone::clone)
    );
    let [listed, ..] = ask(guest);
    assert_eq!(listed, forbidden);

    let name = json!({"person": anna, "revision": 1, "name": "Anna"});
    for (account, problem) in [(bob, &not_found), (guest, &forbidden)] {
        let assistant = f.token_for(account, "agent", SCOPES, "/mcp");
        let refused = f.mcp_call(&assistant, "photos_update_person", &name);
        assert_eq!(&refused.tool_problem()["type"], problem, "{}", refused.text);
    }
    the_owner_names_and_hides_with_the_tool(&f, &anna);

    let off = json!({"face_recognition": false});
    assert_eq!(f.rest(&owner, "PATCH", settings, Some(off)).status, 200);
    let name = json!({"person": anna, "revision": 3, "name": "Hanna"});
    let refused = f.mcp_call(&assistant, "photos_update_person", &name);
    assert_eq!(
        refused.tool_problem()["type"],
        "urn:stube:problem:photos:faces-disabled"
    );
    let [listed, one, ..] = ask(f.account);
    assert_eq!((&listed["items"], &one), (&json!([]), &not_found));
    f.stop().await;
}

/// Calls `photos_<tool>` for `account`, whose person gives `answer` when they are asked.
fn told(f: &Fixture, account: AccountId, tool: &str, args: &Value, answer: &Value) -> Reply {
    let assistant = f.token_for(account, "agent", SCOPES, "/mcp");
    f.mcp_answered(&assistant, &format!("photos_{tool}"), args, answer)
}

/// Whoever may not change `anna`, or delete her, may not do it through an assistant either.
fn others_are_refused(f: &Fixture, [bob, guest]: [AccountId; 2], anna: &str, face: &str) {
    let ben = "stube:photos:person:0190aa00-0000-7000-8000-000000000001";
    for (tool, args, for_bob) in [
        (
            "split_person",
            json!({"person": anna, "faces": [face]}),
            "not-found",
        ),
        (
            "assign_face",
            json!({"face": face, "person": null}),
            "not-found",
        ),
        (
            "merge_persons",
            json!({"person": anna, "sources": [ben]}),
            "not-found",
        ),
        (
            "take_off_person",
            json!({"person": anna, "assets": ["stube:photos:asset:0190aa00-0000-7000-8000-000000000001"]}),
            "not-found",
        ),
        ("delete_person", json!({"person": anna}), "forbidden"),
    ] {
        for (account, problem) in [(bob, for_bob), (guest, "forbidden")] {
            let mut args = args.clone();
            args["idempotency_key"] = json!(format!("refused {tool}"));
            let refused = told(
                f,
                account,
                tool,
                &args,
                &json!({"action": "accept", "content": {"confirm": true}}),
            );
            let problem = json!(format!("urn:stube:problem:{problem}"));
            assert_eq!(refused.tool_problem()["type"], problem, "{}", refused.text);
        }
    }
}

/// Makes somebody new of `id` through an assistant and through the API, and leaves it nobody's.
fn somebody_new_either_way(f: &Fixture, app: &str, id: &str) {
    let yes = json!({"action": "accept", "content": {"confirm": true}});
    let args = json!({"face": id, "person": null, "name": "Lena", "idempotency_key": "new"});
    let before = people(f, f.account).len();
    let [lena, again] = [(); 2].map(|()| told(f, f.account, "assign_face", &args, &yes));
    assert_eq!(lena.structured(), again.structured(), "{}", again.text);
    let lena = &lena.structured()["person"];
    assert_eq!(lena["name"], "Lena");
    assert_eq!(people(f, f.account).len(), before + 1);
    let local = id.rsplit(':').next().unwrap();
    let path = format!("/api/photos/v1/faces/{local}/person");
    let put = |body: Value| f.rest(app, "PUT", &path, Some(body)).body["person"].clone();
    assert_eq!(&put(json!({"person": null, "name": "Lena"})), lena);
    let mia = json!({"person": null, "name": "Mia"}).to_string();
    let key = [("Idempotency-Key", "\"mia\"".to_owned())];
    let [first, again] = [(); 2].map(|()| f.rest_with_headers(app, "PUT", &path, &key, Some(&mia)));
    assert_eq!(first.body["person"]["name"], "Mia", "{}", first.text);
    assert_ne!(first.body["person"]["id"], lena["id"]);
    assert_eq!(again.body, first.body);
    let replayed = again.headers.get("idempotency-replayed");
    assert_eq!(replayed.map(String::as_str), Some("true"));
    assert_eq!(put(json!({"person": null})), json!(null));
}

#[tokio::test(flavor = "multi_thread")]
async fn assistants_correct_people_as_their_member_may() {
    let fake = fake_worker().await;
    let f = server(fake.url(), TOKEN).await;
    f.own_home().await;
    let (bob, guest) = (f.new_member().await, f.new_member().await);
    sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
        .bind(guest.uuid())
        .execute(&f.admin_pool().await)
        .await
        .unwrap();
    f.approve_account(bob).await;
    f.approve_account(guest).await;
    let app = f.token("user", SCOPES, "/api", f.home);
    let faces = json!({"face_recognition": true});
    let settings = "/api/v1/settings/photos/household";
    assert_eq!(f.rest(&app, "PATCH", settings, Some(faces)).status, 200);
    let anna = anna_in_three_photos(&f).await;
    let get = |id: &Value, more: &str| {
        let id = id.as_str().unwrap().rsplit(':').next().unwrap().to_owned();
        f.rest(
            &app,
            "GET",
            &format!("/api/photos/v1/persons/{id}{more}"),
            None,
        )
    };
    let hers = json!(anna);
    let moved = get(&hers, "/faces").body["items"][0]["id"].clone();
    others_are_refused(&f, [bob, guest], &anna, moved.as_str().unwrap());

    let (yes, no) = (
        json!({"action": "accept", "content": {"confirm": true}}),
        json!({"action": "decline"}),
    );
    // Each is sent twice, as after an answer that got lost, and happens once.
    let twice = |tool: &str, mut args: Value| {
        args["idempotency_key"] = json!(tool);
        let first = told(&f, f.account, tool, &args, &yes);
        let again = told(&f, f.account, tool, &args, &yes);
        assert_eq!(first.structured(), again.structured(), "{}", again.text);
        assert!(first.structured().is_object(), "{}", first.text);
        first.structured().clone()
    };
    let ben = twice(
        "split_person",
        json!({"person": anna, "faces": [moved], "name": "Ben"}),
    );
    assert_eq!(ben["name"], "Ben");
    assert_eq!(ben, get(&ben["id"], "").body);
    assert_eq!(people(&f, f.account).len(), 2);

    // The question says who it is, and nothing about somebody the caller does not see.
    let question = |account: AccountId, tool: &str, mut args: Value| {
        args["idempotency_key"] = json!("asked");
        let assistant = f.token_for(account, "agent", SCOPES, "/mcp");
        let able = json!({"elicitation": {}});
        let asked = f.mcp_call_as(&assistant, &format!("photos_{tool}"), &args, &able);
        let message = &asked.body["result"]["inputRequests"]["confirm"]["params"]["message"];
        let message = message.as_str().unwrap_or(&asked.text);
        message.replace(args["person"].as_str().unwrap(), "<id>")
    };
    let delete = |person: &Value| json!({"person": person});
    let bens = question(f.account, "delete_person", delete(&ben["id"]));
    assert!(bens.contains("Ben"), "{bens}");
    let merge = json!({"person": anna, "sources": [ben["id"]]});
    let both = question(f.account, "merge_persons", merge);
    assert!(both.contains("Ben into Somebody without a name"), "{both}");
    let unseen = question(bob, "delete_person", delete(&ben["id"]));
    assert!(unseen.contains("Unknown person"), "{unseen}");
    let nobody = json!("stube:photos:person:0190aa00-0000-7000-8000-000000000001");
    assert_eq!(question(bob, "delete_person", delete(&nobody)), unseen);

    // Nothing is lost until the person says yes.
    let merge = json!({"person": anna, "sources": [ben["id"]]});
    let delete = json!({"person": anna});
    let assistant = f.token("agent", SCOPES, "/mcp", f.home);
    for (tool, args) in [("merge_persons", &merge), ("delete_person", &delete)] {
        let mut args = args.clone();
        args["idempotency_key"] = json!("not yet");
        let declined = told(&f, f.account, tool, &args, &no);
        let unasked = f.mcp_call(&assistant, &format!("photos_{tool}"), &args);
        for (refused, why) in [(declined, "declined"), (unasked, "required")] {
            let problem = format!("urn:stube:problem:mcp:confirmation-{why}");
            assert_eq!(refused.tool_problem()["type"], problem, "{}", refused.text);
        }
    }
    assert_eq!(people(&f, f.account).len(), 2);

    let merged = twice("merge_persons", merge);
    assert_eq!(merged, get(&hers, "").body);
    assert_eq!(people(&f, f.account), [anna.as_str()]);
    let nobodys = twice("assign_face", json!({"face": moved, "person": null}));
    assert_eq!(nobodys["person"], json!(null));
    somebody_new_either_way(&f, &app, moved.as_str().unwrap());
    let left = photos(&f, f.account, &anna);
    assert_eq!(left.len(), 2);
    let off = json!({"person": anna, "assets": [left[0]]});
    let off = twice("take_off_person", off);
    assert_eq!(off, json!({"assets": [left[0]]}));
    assert_eq!(photos(&f, f.account, &anna), left[1..]);
    assert_eq!(twice("delete_person", delete), json!({"deleted": true}));
    assert_eq!(people(&f, f.account), Vec::<String>::new());
    f.stop().await;
}
