//! `GET /api/v1/jobs` shows the work that somebody in the household asked for. What the
//! server does on its own, for a private entry too, is for its administrators only.
#![cfg(all(feature = "files", feature = "photos", feature = "music"))]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::collections::BTreeSet;
use std::time::Duration;

use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_testkit::media::{TiffValue, jpeg_with_exif, tag, tiff};
use uuid::Uuid;

const JOBS: &str = "/api/v1/jobs";
const STATES: [&str; 6] = [
    "scheduled",
    "pending",
    "running",
    "succeeded",
    "dead",
    "cancelled",
];
/// The kinds that people who manage the household see.
const SHOWN: [&str; 4] = [
    "core.module-purge",
    "core.search-run",
    "files.mount-detach",
    "music.rescan",
];

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> =
        ["FILES", "PHOTOS", "MUSIC", "CONTACTS", "CALENDAR", "TASKS"]
            .map(|module| (format!("STUBE_MODULES__{module}__ENABLED"), "true".into()))
            .into();
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let f = Fixture::with_modules_and_env(
        vec![
            Box::new(stube_files::Files::default()),
            Box::new(stube_photos::Photos::default()),
            Box::new(stube_music::Music::default()),
            Box::new(stube_contacts::Contacts::default()),
            Box::new(stube_calendar::Calendar::default()),
            Box::new(stube_tasks::Tasks::default()),
        ],
        &env,
    )
    .await;
    let pool = f.admin_pool().await;
    for statement in [
        "UPDATE core.memberships SET role = 'owner' WHERE account_id = $1",
        "UPDATE core.accounts SET instance_admin = true WHERE id = $1",
        "INSERT INTO core.household_modules (household_id, module_id, enabled, updated_by)
         SELECT household_id, module, true, account_id FROM core.memberships,
             unnest(ARRAY['files','photos','music','contacts','calendar','tasks']) module
         WHERE account_id = $1
         ON CONFLICT (household_id, module_id) DO UPDATE SET enabled = true",
    ] {
        sqlx::query(statement)
            .bind(f.account)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;
    // The server keeps for a few seconds what it read about the modules before.
    let token = manager(&f);
    for tries in 0.. {
        let modules = f.rest(&token, "GET", "/api/v1/household/modules", None);
        let items = modules.body["items"].as_array().unwrap();
        if items.iter().all(|module| module["enabled"] == true) {
            break;
        }
        assert!(tries < 120, "the server never saw the modules on");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    f
}

fn manager(f: &Fixture) -> String {
    f.token("user", "core:read core:write core:admin", "/api", f.home)
}

fn send(f: &Fixture, token: &str, method: &str, path: &str) -> Reply {
    let key = Uuid::now_v7().to_string();
    f.rest_with_idempotency(token, method, path, None, &key)
}

fn made(f: &Fixture, token: &str, path: &str, body: Value) -> Value {
    let key = Uuid::now_v7().to_string();
    let made = f.rest_with_idempotency(token, "POST", path, Some(body), &key);
    assert_eq!(made.status, 201, "{path} {}", made.text);
    made.body
}

/// Saves a file in the folder, sent like the apps do.
fn file(f: &Fixture, token: &str, folder: &Value, (name, media, bytes): (&str, &str, &[u8])) {
    let headers = [
        ("Authorization", format!("Bearer {token}")),
        ("Content-Length", bytes.len().to_string()),
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", bytes.len().to_string()),
        ("Content-Type", media.to_owned()),
    ]
    .map(|(name, value)| (name.to_owned(), value));
    let blob = parity::request_bytes(&f.addr, "POST", "/api/v1/uploads", &headers, bytes);
    assert_eq!(blob.status, 201, "{}", blob.text);
    let body = json!({"parent": folder, "name": name, "blob": blob.body["blake3"]});
    made(f, token, "/api/files/v1/files", body);
}

/// The private one of the lists, books or calendars that this path answers with.
fn own(f: &Fixture, token: &str, path: &str) -> Value {
    let listed = f.rest(token, "GET", path, None);
    assert_eq!(listed.status, 200, "{path} {}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    let own = items.iter().find(|item| item["kind"] == "private");
    own.unwrap()["id"].clone()
}

/// The household's jobs, as `(id, kind)`.
async fn jobs(f: &Fixture) -> Vec<(Uuid, String)> {
    let pool = f.admin_pool().await;
    let jobs = sqlx::query_as("SELECT id, kind FROM core.jobs WHERE household_id = $1")
        .bind(f.home)
        .fetch_all(&pool)
        .await
        .unwrap();
    pool.close().await;
    jobs
}

async fn insert(f: &Fixture, kind: &str, state: &str) -> Uuid {
    let id = Uuid::now_v7();
    let pool = f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, run_at,
                                lease_expires_at)
         VALUES ($1, $2, 'nobody', $3, 'core', '{}', $4::core.job_state,
                 now() + interval '1 day', now() + interval '1 day')",
    )
    .bind(id)
    .bind(f.home)
    .bind(kind)
    .bind(state)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    id
}

fn assert_not_found(f: &Fixture, token: &str, id: Uuid) {
    let nothing = Uuid::now_v7();
    for (method, end) in [("GET", ""), ("POST", "/retry"), ("POST", "/cancel")] {
        let [hidden, missing] = [id, nothing].map(|id| {
            let mut answer = send(f, token, method, &format!("{JOBS}/{id}{end}"));
            answer.body.as_object_mut().unwrap().remove("request_id");
            (answer.status, answer.body)
        });
        assert_eq!(hidden, missing, "{method} {end}");
        assert_eq!(hidden.0, 404);
        assert_eq!(hidden.1["type"], "urn:stube:problem:not-found");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn saved_entries_are_not_in_the_household_job_list() {
    let f = fixture().await;
    let anna = f.new_member().await;
    f.approve_account(anna).await;
    let scopes = "core:read core:write files:read files:write contacts:read contacts:write \
                  calendar:read calendar:write tasks:read tasks:write";
    let token = f.token_for(anna, "user", scopes, "/api");

    let spaces = f.rest(&token, "GET", "/api/files/v1/spaces", None);
    let root = &spaces.body["items"][0]["root"];
    let folder = json!({"parent": root, "name": "Mine"});
    let folder = made(&f, &token, "/api/files/v1/folders", folder)["id"].clone();
    let photo = jpeg_with_exif(&tiff(
        vec![(tag::MAKE, TiffValue::Ascii("Camera".into()))],
        Vec::new(),
        Vec::new(),
    ));
    for entry in [
        ("note.md", "text/markdown", b"# Harbour".as_slice()),
        ("photo.jpg", "image/jpeg", &photo),
        ("song.flac", "audio/flac", b"fLaC"),
    ] {
        file(&f, &token, &folder, entry);
    }
    let book = own(&f, &token, "/api/contacts/v1/books");
    let card = json!({"book": book, "first_name": "Robin"});
    made(&f, &token, "/api/contacts/v1/cards", card);
    let calendar = own(&f, &token, "/api/calendar/v1/calendars");
    let at = |time| json!({"date_time": time, "time_zone": "Europe/Berlin"});
    let event = json!({
        "calendar": calendar, "title": "Swimming",
        "start": at("2027-03-23T10:00:00"), "end": at("2027-03-23T11:00:00"),
    });
    made(&f, &token, "/api/calendar/v1/events", event);
    let list = own(&f, &token, "/api/tasks/v1/lists");
    let item = json!({"label": "Present", "list_id": list});
    made(&f, &token, "/api/tasks/v1/shopping", item);

    // Every module had work to do for them.
    let expected = [
        "core.search-index",
        "files.index",
        "photos.extract",
        "music.index",
    ];
    let mut seen = Vec::new();
    for _ in 0..200 {
        seen = jobs(&f).await;
        if expected
            .iter()
            .all(|kind| seen.iter().any(|(_, seen)| seen == kind))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let kinds: BTreeSet<_> = seen.iter().map(|(_, kind)| kind.as_str()).collect();
    for kind in expected {
        assert!(kinds.contains(kind), "{kind} is not in {kinds:?}");
    }

    let manager = manager(&f);
    let listed = send(&f, &manager, "GET", JOBS);
    assert_eq!(listed.status, 200, "{}", listed.text);
    assert_eq!(listed.body, json!({"items": [], "next_cursor": null}));
    for kind in &kinds {
        let listed = send(&f, &manager, "GET", &format!("{JOBS}?kind={kind}"));
        assert_eq!(listed.body, json!({"items": [], "next_cursor": null}));
        let (id, _) = seen.iter().find(|(_, seen)| seen == kind).unwrap();
        assert_not_found(&f, &manager, *id);
    }
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_household_job_list_shows_work_that_people_asked_for() {
    let f = fixture().await;
    // The server gives waiting jobs to the queue of their kind. Those of this test stay where
    // nobody runs them.
    f.admin_sql(&[
        "CREATE FUNCTION core.test_stay() RETURNS trigger LANGUAGE plpgsql \
         AS $$ BEGIN RETURN NULL; END $$",
        "CREATE TRIGGER test_stay BEFORE UPDATE OF queue ON core.jobs FOR EACH ROW \
         WHEN (OLD.queue = 'nobody') EXECUTE FUNCTION core.test_stay()",
    ])
    .await;
    let manager = manager(&f);
    let admin = f.instance_admin_token(Duration::ZERO);
    let hidden = [
        "core.export",
        "core.search-index",
        "core.search-reindex",
        "files.copy-tree",
        "files.mount-scan",
        "nobody.declares-this",
    ];
    for state in STATES {
        let mut shown = Vec::new();
        for kind in SHOWN {
            shown.push((insert(&f, kind, state).await, kind));
        }
        let mut others = Vec::new();
        for kind in hidden {
            others.push(insert(&f, kind, state).await);
        }
        // One to a page, so that the cursor walks over what is not shown.
        let (mut found, mut cursor) = (Vec::new(), String::new());
        loop {
            let path = format!("{JOBS}?state={state}&limit=1{cursor}");
            let page = send(&f, &manager, "GET", &path);
            assert_eq!(page.status, 200, "{}", page.text);
            for item in page.body["items"].as_array().unwrap() {
                found.push((item["id"].clone(), item["kind"].clone()));
            }
            let Some(next) = page.body["next_cursor"].as_str() else {
                break;
            };
            cursor = format!("&cursor={next}");
        }
        found.reverse();
        let wanted: Vec<_> = shown
            .iter()
            .map(|(id, kind)| (json!(id), json!(kind)))
            .collect();
        assert_eq!(found, wanted, "{state}");

        for id in &others {
            assert_not_found(&f, &manager, *id);
        }
        let path = format!(
            "/api/v1/admin/jobs?state={state}&household={}&limit=100",
            f.home.uuid()
        );
        let all = send(&f, &admin, "GET", &path);
        assert_eq!(all.status, 200, "{}", all.text);
        for id in others.iter().chain(shown.iter().map(|(id, _)| id)) {
            assert!(all.text.contains(&id.to_string()), "{state} {}", all.text);
        }
        if state != "dead" {
            continue;
        }
        for (id, kind) in shown {
            let retried = send(&f, &manager, "POST", &format!("{JOBS}/{id}/retry"));
            if kind == "core.module-purge" {
                assert_eq!(retried.status, 409, "{}", retried.text);
                continue;
            }
            assert_eq!(retried.status, 200, "{}", retried.text);
            assert_eq!(retried.body["id"], json!(id));
            assert_eq!(retried.body["kind"], kind);
        }
        for id in others {
            let path = format!("/api/v1/admin/jobs/{id}/retry");
            let retried = send(&f, &admin, "POST", &path);
            assert_eq!(retried.status, 200, "{}", retried.text);
        }
    }
    f.stop().await;
}
