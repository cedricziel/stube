//! A Live Photo as an iPhone backup uploads it, `IMG_0100.HEIC` and `IMG_0100.MOV` through
//! `WebDAV`, becomes one item whose clip plays through `GET /assets/{id}/motion`, with
//! `live_photos_pairing` on in this test only.
//!
//! Real: the upload, Files' `file.created` events, the ingest and extract jobs (the clip's
//! etag and Apple content identifier are stored from the real bytes), the pairing job, the
//! `has_motion` flag and the ranged stream of the clip. Simulated: the step to `ready`. The
//! media tools of this server are inert stubs, because derivation needs `vips`, which CI does
//! not have, so the test marks both assets `ready` as derivation would after it stored its
//! thumbnails, and then renames the still, which is the event that asks for pairing again.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use parity::Fixture;
use stube_db::ModuleTxSource;
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_testkit::media::{Movie, TiffValue, heic_with_exif, movie, tag, tiff};
use uuid::Uuid;

const SCOPES: &str = "core:read photos:read";
const IDENTIFIER: &str = "6B5A1F3C-2D4E-4A7B-9C8D-0E1F2A3B4C5D";
const DEADLINE: Duration = Duration::from_secs(60);

/// The still as an iPhone writes it: the Apple `MakerNote` carries the content identifier.
fn still() -> Vec<u8> {
    let mut note = b"Apple iOS\0\0\x01MM\0\x01\0\x11\0\x02".to_vec();
    note.extend_from_slice(&37_u32.to_be_bytes());
    note.extend_from_slice(&28_u32.to_be_bytes());
    note.extend_from_slice(IDENTIFIER.as_bytes());
    note.push(0);
    heic_with_exif(&tiff(
        vec![],
        vec![
            (
                tag::DATE_TIME_ORIGINAL,
                TiffValue::Ascii("2024:07:15 12:00:00".into()),
            ),
            (tag::MAKER_NOTE, TiffValue::Undefined(note)),
        ],
        vec![],
    ))
}

/// The clip: a short `QuickTime` movie with the same identifier.
fn clip() -> Vec<u8> {
    let mut spec = Movie::default();
    spec.brand = "qt  ";
    spec.content_identifier = Some(IDENTIFIER);
    spec.creation = 3_803_889_600;
    spec.duration = 1500;
    spec.filler = 4096;
    movie(&spec)
}

/// One HTTP/1.1 request with Basic credentials; returns the status code.
fn dav(addr: &str, method: &str, path: &str, basic: &str, extra: &[String], body: &[u8]) -> u16 {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Basic {basic}\r\n\
         Content-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for line in extra {
        head.push_str(line);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap()
}

async fn tx(f: &Fixture) -> stube_sdk::HouseholdTx {
    ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "photos.live-pair-test"))
        .await
        .unwrap()
}

/// `(id, kind, state, etag stored, identifier stored, paired still)` of every asset by name.
type Row = (Uuid, String, String, bool, Option<String>, Option<Uuid>);

async fn assets(f: &Fixture) -> Vec<(String, Row)> {
    let mut tx = tx(f).await;
    let rows = sqlx::query_as::<
        _,
        (
            String,
            Uuid,
            String,
            String,
            bool,
            Option<String>,
            Option<Uuid>,
        ),
    >(
        "SELECT file_name, id, kind, state, file_etag IS NOT NULL, content_identifier, motion_of \
         FROM m_photos.assets ORDER BY file_name",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows.into_iter()
        .map(|(name, id, kind, state, etag, identifier, motion_of)| {
            (name, (id, kind, state, etag, identifier, motion_of))
        })
        .collect()
}

/// Polls until `done` holds for the assets or the deadline passes; returns the last reading.
async fn until(f: &Fixture, done: impl Fn(&[(String, Row)]) -> bool) -> Vec<(String, Row)> {
    let started = Instant::now();
    loop {
        let rows = assets(f).await;
        if done(&rows) || started.elapsed() >= DEADLINE {
            return rows;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// A server with Files and Photos, pairing on, and the fixture account as its owner; returns
/// the `Basic` credentials of an app password that may upload.
async fn server() -> (Fixture, String) {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
        (
            "STUBE_MODULES__PHOTOS__LIVE_PHOTOS_PAIRING".into(),
            "true".into(),
        ),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let f = Fixture::with_modules_and_env(
        vec![
            Box::new(stube_files::Files::default()),
            Box::new(stube_photos::Photos::default()),
        ],
        &env,
    )
    .await;
    let mut admin = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'owner' WHERE account_id = $1")
        .bind(f.account)
        .execute(admin.conn())
        .await
        .unwrap();
    admin.commit().await.unwrap();
    let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
        .create(
            f.account,
            f.home,
            &NewAppPassword {
                name: "iphone",
                scopes: &["files:read", "files:write"],
            },
        )
        .await
        .unwrap();
    let basic = base64::engine::general_purpose::STANDARD
        .encode(format!("parity:{}", password.value.as_str()));
    (f, basic)
}

/// The backup puts both files of one Live Photo next to each other, under one stem.
async fn upload(f: &Fixture, basic: &str) {
    let (addr, auth) = (f.addr.clone(), basic.to_owned());
    let statuses = tokio::task::spawn_blocking(move || {
        [
            ("IMG_0100.HEIC", "image/heic", still()),
            ("IMG_0100.MOV", "video/quicktime", clip()),
        ]
        .map(|(name, media, bytes)| {
            dav(
                &addr,
                "PUT",
                &format!("/dav/files/home/{name}"),
                &auth,
                &[format!("Content-Type: {media}")],
                &bytes,
            )
        })
    })
    .await
    .unwrap();
    assert_eq!(statuses, [201, 201], "both files are created");
}

fn by_name<'a>(rows: &'a [(String, Row)], name: &str) -> &'a Row {
    &rows.iter().find(|(file, _)| file == name).unwrap().1
}

/// Simulated: derivation, which needs vips, would store thumbnails and mark both ready.
/// Real again: the rename of a ready still asks for pairing, as a ready asset does.
async fn ready_then_rename(f: &Fixture, basic: &str, ids: [Uuid; 2]) {
    let mut write = tx(f).await;
    sqlx::query("UPDATE m_photos.assets SET state = 'ready', error_code = NULL WHERE id = ANY($1)")
        .bind(ids.as_slice())
        .execute(write.conn())
        .await
        .unwrap();
    write.commit().await.unwrap();

    let (addr, auth) = (f.addr.clone(), basic.to_owned());
    let moved = tokio::task::spawn_blocking(move || {
        dav(
            &addr,
            "MOVE",
            "/dav/files/home/IMG_0100.HEIC",
            &auth,
            &[format!(
                "Destination: http://{addr}/dav/files/home/IMG_0100.heif"
            )],
            b"",
        )
    })
    .await
    .unwrap();
    assert!(matches!(moved, 201 | 204), "the rename succeeded: {moved}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_iphone_live_photo_is_one_item_and_its_clip_plays() {
    let (f, basic) = server().await;
    upload(&f, &basic).await;

    // The real extraction stores what pairing needs: the clip's etag, ready to be served, and
    // the identifier of each file.
    let rows = until(&f, |rows| {
        rows.len() == 2
            && rows
                .iter()
                .all(|(_, row)| row.3 && row.4.as_deref() == Some(IDENTIFIER))
    })
    .await;
    assert_eq!(rows.len(), 2, "{rows:?}");
    for (name, row) in &rows {
        assert!(
            row.3,
            "{name} has its etag before it can be ready: {rows:?}"
        );
        assert_eq!(row.4.as_deref(), Some(IDENTIFIER), "{name}: {rows:?}");
    }
    let still_id = by_name(&rows, "IMG_0100.HEIC").0;
    let clip_id = by_name(&rows, "IMG_0100.MOV").0;
    assert_eq!(by_name(&rows, "IMG_0100.MOV").1, "video");

    ready_then_rename(&f, &basic, [still_id, clip_id]).await;
    let rows = until(&f, |rows| {
        rows.iter().any(|(_, row)| row.5 == Some(still_id))
    })
    .await;
    assert_eq!(
        by_name(&rows, "IMG_0100.MOV").5,
        Some(still_id),
        "the clip is paired: {rows:?}"
    );

    let token = f.token_for(f.account, "user", SCOPES, "/api");
    let path = format!("/api/photos/v1/assets/{still_id}");
    let detail = f.rest(&token, "GET", &path, None);
    assert_eq!(detail.status, 200, "{}", detail.text);
    assert_eq!(detail.body["has_motion"], true, "{}", detail.text);

    let whole = f.rest(&token, "GET", &format!("{path}/motion"), None);
    assert_eq!(whole.status, 200, "{}", whole.text);
    assert_eq!(whole.headers["content-length"], clip().len().to_string());
    assert!(
        whole.headers["content-type"].starts_with("video/"),
        "{:?}",
        whole.headers
    );

    let part = f.rest_with_headers(
        &token,
        "GET",
        &format!("{path}/motion"),
        &[("Range", "bytes=0-15".to_owned())],
        None,
    );
    assert_eq!(part.status, 206, "{}", part.text);
    assert_eq!(
        part.headers["content-range"],
        format!("bytes 0-15/{}", clip().len())
    );
    assert_eq!(part.text.as_bytes(), &clip()[..16]);

    // One item: the month's bucket lists the still and not the clip, and counts one.
    let buckets = f.rest(&token, "GET", "/api/photos/v1/timeline/buckets", None);
    assert_eq!(buckets.status, 200, "{}", buckets.text);
    let month = buckets.body["buckets"][0]["key"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(buckets.body["buckets"][0]["count"], 1, "{}", buckets.text);
    let items = f.rest(
        &token,
        "GET",
        &format!("/api/photos/v1/timeline/buckets/{month}"),
        None,
    );
    assert_eq!(items.status, 200, "{}", items.text);
    let listed = items.body["items"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{}", items.text);
    assert!(
        listed[0]["id"]
            .as_str()
            .unwrap()
            .ends_with(&still_id.to_string())
    );
    assert_eq!(listed[0]["has_motion"], true);

    // The clip is not an item of its own.
    let alone = f.rest(
        &token,
        "GET",
        &format!("/api/photos/v1/assets/{clip_id}"),
        None,
    );
    assert_eq!(alone.status, 404, "{}", alone.text);
    f.stop().await;
}
