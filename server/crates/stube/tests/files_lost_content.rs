//! Rebuilding the search index when the content of files is lost, and when storage is away
//! (files D16), through the real server and its blobs on disk.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/files_search.rs"]
#[expect(
    dead_code,
    reason = "the helpers for PDFs and shares are not used here"
)]
mod files_search;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::path::PathBuf;
use std::time::Duration;

use files_search::{SCOPES, find, fixture, member_token, none, root_of, wait_for_hit};
use parity::Fixture;
use serde_json::json;
use stube_sdk::BlobHash;
use stube_sdk::db::sqlx;
use uuid::Uuid;

struct Text {
    id: Uuid,
    hash: BlobHash,
}

fn upload(f: &Fixture, token: &str, content: &str) -> String {
    let reply = f.rest_with_headers(
        token,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "text/plain".to_owned()),
        ],
        Some(content),
    );
    assert_eq!(reply.status, 201, "{}", reply.text);
    reply.body["blake3"].as_str().unwrap().to_owned()
}

/// A text file in `root` that is found by `content`'s first word.
async fn text(f: &Fixture, token: &str, root: &str, name: &str, content: &str) -> Text {
    let hash = upload(f, token, content);
    let file = f.rest_with_idempotency(
        token,
        "POST",
        "/api/files/v1/files",
        Some(json!({"parent": root, "name": name, "blob": hash})),
        &format!("text-{}", Uuid::now_v7()),
    );
    assert_eq!(file.status, 201, "{}", file.text);
    let id = file.body["id"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap();
    let id = Uuid::parse_str(id).unwrap();
    let word = content.split_whitespace().next().unwrap();
    wait_for_hit(f, token, word, id).await;
    Text {
        id,
        hash: hash.parse().unwrap(),
    }
}

fn blobs(f: &Fixture) -> PathBuf {
    f.data_dir().join("blobs")
}

fn object(f: &Fixture, text: &Text) -> PathBuf {
    let object = blobs(f).join(stube_blobs::layout::object_key(f.home, &text.hash).as_ref());
    assert!(object.is_file(), "{}", object.display());
    object
}

/// Starts a rebuild of the whole index, as an owner; its ID.
fn rebuild(f: &Fixture) -> Uuid {
    let manager = f.token("user", "core:write core:admin", "/api", f.home);
    let started = f.rest(&manager, "POST", "/api/v1/search/reindex", Some(json!({})));
    assert_eq!(started.status, 202, "{}", started.text);
    started.body["id"].as_str().unwrap().parse().unwrap()
}

/// Waits until `query`, about the rebuild `run`, answers yes.
async fn wait_until(f: &Fixture, run: Uuid, query: &'static str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
    let pool = f.admin_pool().await;
    loop {
        let yes: bool = sqlx::query_scalar(query)
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
        if yes {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "never: {query}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

const ENDED: &str = "SELECT state = 'completed' FROM core.search_reindex_runs WHERE id = $1";
const ON_FIRST_ATTEMPT: &str = "SELECT count(*) = 1 FROM core.jobs \
     WHERE payload ->> 'run_id' = $1::uuid::text AND attempt = 1 AND state = 'succeeded'";
const FAILED_ONCE: &str = "SELECT count(*) = 1 FROM core.jobs \
     WHERE payload ->> 'run_id' = $1::uuid::text AND error_code = 'reindex-failed'";

fn ids(f: &Fixture, token: &str, query: &str) -> Vec<String> {
    let hits = find(f, token, query).into_iter();
    hits.map(|hit| hit["id"].as_str().unwrap().to_owned())
        .collect()
}

fn only(text: &Text) -> Vec<String> {
    vec![format!("stube:files:file:{}", text.id)]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rebuild_goes_on_after_lost_files_and_keeps_the_text_of_the_others() {
    let f = fixture().await;
    f.own_home().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let other = member_token(&f, f.new_member().await);
    let root = root_of(&f, &owner);
    let before = text(&f, &owner, &root, "Anfang.txt", "Zaunpfosten im Garten").await;
    let gone = text(&f, &owner, &root, "Verloren.txt", "Regenrinne am Haus").await;
    let altered = text(&f, &owner, &root, "Kaputt.txt", "Dachziegel auf dem Dach").await;
    let long = format!("Kellertreppe {}", "wort ".repeat(80_000));
    let cut = text(&f, &owner, &root, "Halb.txt", &long).await;
    let unreferenced = text(&f, &owner, &root, "Namenlos.txt", "Gartentor am Weg").await;
    let after = text(&f, &owner, &root, "Ende.txt", "Fensterbank im Zimmer").await;
    std::fs::remove_file(object(&f, &gone)).unwrap();
    std::fs::write(object(&f, &altered), "Dachziegel auf dem Dacg").unwrap();
    std::fs::write(object(&f, &cut), "").unwrap();
    sqlx::query("DELETE FROM core.blob_refs WHERE owner_id = $1")
        .bind(unreferenced.id)
        .execute(&f.admin_pool().await)
        .await
        .unwrap();

    let run = rebuild(&f);
    wait_until(&f, run, ENDED).await;

    wait_until(&f, run, ON_FIRST_ATTEMPT).await;
    assert_eq!(ids(&f, &owner, "Zaunpfosten"), only(&before));
    assert_eq!(ids(&f, &owner, "Fensterbank"), only(&after));
    for (lost, name, word) in [
        (&gone, "Verloren", "Regenrinne"),
        (&altered, "Kaputt", "Dachziegel"),
        (&cut, "Halb", "Kellertreppe"),
        (&unreferenced, "Namenlos", "Gartentor"),
    ] {
        assert_eq!(ids(&f, &owner, name), only(lost), "{name}");
        assert_eq!(find(&f, &owner, word), none(), "{word}");
        assert_eq!(find(&f, &other, name), none(), "{name} for another member");
    }

    // A good version brings the text back.
    let blob = upload(&f, &owner, "Regentonne am Haus");
    let path = format!("/api/files/v1/files/{}/content", gone.id);
    let saved = f.rest_with_headers(
        &owner,
        "PUT",
        &path,
        &[
            ("If-Match", "\"1\"".to_owned()),
            ("Content-Type", "application/json".to_owned()),
        ],
        Some(&json!({"blob": blob}).to_string()),
    );
    assert_eq!(saved.status, 200, "{}", saved.text);
    wait_for_hit(&f, &owner, "Regentonne", gone.id).await;
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rebuild_while_storage_is_away_takes_no_text_and_ends_when_it_is_back() {
    let f = fixture().await;
    f.own_home().await;
    let owner = f.token("user", SCOPES, "/api", f.home);
    let root = root_of(&f, &owner);
    let kept = text(&f, &owner, &root, "Anfang.txt", "Zaunpfosten im Garten").await;
    // What a disk that is not mounted leaves: an empty directory.
    let disk = f.data_dir().join("disk");
    std::fs::rename(blobs(&f), &disk).unwrap();
    std::fs::create_dir(blobs(&f)).unwrap();

    let run = rebuild(&f);
    wait_until(&f, run, FAILED_ONCE).await;

    assert_eq!(ids(&f, &owner, "Zaunpfosten"), only(&kept));

    std::fs::remove_dir_all(blobs(&f)).unwrap();
    std::fs::rename(&disk, blobs(&f)).unwrap();
    wait_until(&f, run, ENDED).await;
    assert_eq!(ids(&f, &owner, "Zaunpfosten"), only(&kept));
    f.stop().await;
}
