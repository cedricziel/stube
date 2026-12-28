//! Taking a whole address book out as one file.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/contacts.rs"]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use household::{BOOKS, CARDS, PHONE_A, PHONE_B, Phone, books, callers, enabled, set_role};
use parity::{Fixture, Reply};
use serde_json::json;
use std::{io::Read as _, io::Write as _, net::TcpStream, time::Duration};
use uuid::Uuid;

const NOT_FOUND: &str = "urn:stube:problem:not-found";
const GROUP: &str = include_str!("../../../../docs/contacts/samples/group.vcf");

fn path(book: &str, end: &str) -> String {
    format!("{BOOKS}/{}/{end}", book.rsplit(':').next().unwrap())
}

fn export(f: &Fixture, token: &str, book: &str) -> Reply {
    let mut reply = f.rest(token, "GET", &path(book, "export"), None);
    if reply.headers.contains_key("transfer-encoding") {
        reply.text = whole(&reply.bytes);
    }
    reply
}

/// The text of a chunked body, which has to be complete.
fn whole(mut body: &[u8]) -> String {
    let mut text = Vec::new();
    loop {
        let end = body.windows(2).position(|w| w == b"\r\n").unwrap();
        let size = std::str::from_utf8(&body[..end]).unwrap();
        let size = usize::from_str_radix(size, 16).unwrap();
        body = &body[end + 2..];
        if size == 0 {
            return String::from_utf8(text).unwrap();
        }
        text.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

/// The cards of a file in an order of their own.
fn cards(file: &str) -> Vec<&str> {
    let mut cards: Vec<_> = file.split_inclusive("END:VCARD\r\n").collect();
    cards.sort_unstable();
    cards
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_file_round_trips_every_card() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let empty = export(&f, &who.0, &private);
    assert_eq!((empty.status, empty.text.as_str()), (200, ""));

    let phone = Phone::new(&f, f.account).await;
    // More than one part, and a line that no program here knows.
    let large = |n: u8| {
        format!(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{n}\r\nFN:J\u{f6}rg {n}\r\nN:J;;;;\r\nitem1.X-OWN;X-P=\"a,b\":1\\;2;{}\r\nEND:VCARD\r\n",
            "x".repeat(900_000)
        )
    };
    let mut all: Vec<String> = (0..20).map(large).collect();
    all.extend([PHONE_A, PHONE_B, GROUP].map(str::to_owned));
    for (n, card) in all.iter().enumerate() {
        phone.save(&format!("{n}.vcf"), card);
    }

    let file = export(&f, &who.0, &shared);
    assert_eq!(file.status, 200);
    for (name, value) in [
        ("content-type", "text/vcard; charset=utf-8"),
        (
            "content-disposition",
            "attachment; filename=\"Household contacts.vcf\"",
        ),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", "sandbox"),
        ("cache-control", "private, no-store"),
    ] {
        assert_eq!(file.headers[name], value, "{name}");
    }
    assert!(cards(&file.text) == cards(&all.concat()), "a card changed");

    let headers = [("Content-Type", "text/vcard".to_owned())];
    let into = path(&private, "import");
    let report = f.rest_with_headers(&who.0, "POST", &into, &headers, Some(&file.text));
    assert_eq!(report.body["counts"]["added"], 23, "{}", report.text);
    let again = export(&f, &who.0, &private);
    assert!(
        again.headers["content-disposition"].contains("Private contacts.vcf"),
        "{:?}",
        again.headers
    );
    assert!(cards(&again.text) == cards(&file.text), "a card changed");
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_largest_photo_comes_back() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let mut photo = b"\x89PNG\r\n\x1a\n".to_vec();
    photo.resize(512 * 1024, 7);
    let new = json!({"book": shared, "first_name": "Ada", "photo": STANDARD.encode(&photo)});
    let key = [("Idempotency-Key", "\"largest\"".to_owned())];
    let made = f.rest_with_headers(&who.0, "POST", CARDS, &key, Some(&new.to_string()));
    assert_eq!(made.status, 201, "{}", made.text);

    let file = export(&f, &who.0, &shared).text;
    let headers = [("Content-Type", "text/vcard".to_owned())];
    let into = path(&private, "import");
    let report = f.rest_with_headers(&who.0, "POST", &into, &headers, Some(&file));
    assert_eq!(report.body["counts"]["added"], 1, "{}", report.text);
    assert!(
        export(&f, &who.0, &private).text == file,
        "the card changed"
    );

    let list = f.rest(&who.0, "GET", &format!("{CARDS}?book={private}"), None);
    let href = list.body["items"][0]["href"].as_str().unwrap();
    let shown = format!("{CARDS}/{href}/photo?book={private}");
    assert!(
        f.rest(&who.0, "GET", &shown, None).bytes == photo,
        "the photo changed"
    );
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_book_cannot_be_saved() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let member = f.new_member().await;
    f.approve_account(member).await;
    let scopes = "core:read contacts:read contacts:write";
    let other = (
        f.token_for(member, "user", scopes, "/api"),
        f.token_for(member, "agent", scopes, "/mcp"),
    );
    let [_, foreign] = books(&f, &other);
    let phone = Phone::new(&f, member).await;
    let secret = PHONE_A.replace("Ada", "Secret");
    phone.save("a.vcf", &secret);
    let nobody = format!("stube:contacts:book:{}", Uuid::now_v7());
    // The household's owner asks.
    let answers = [&foreign, &nobody].map(|book| {
        let refused = export(&f, &who.0, book);
        assert_eq!((refused.status, refused.problem()), (404, NOT_FOUND));
        let mut body = refused.body;
        body.as_object_mut().unwrap().remove("request_id");
        body
    });
    assert_eq!(answers[0], answers[1]);

    // What a host shows and names the file by.
    let resolve = |token: &str| {
        let ids = json!({"ids": [shared, foreign, nobody]});
        let found = f.rest(token, "POST", "/api/v1/objects/resolve", Some(ids));
        let mut titles: Vec<_> = found.body["items"]
            .as_array()
            .unwrap_or_else(|| panic!("{}", found.text))
            .iter()
            .map(|object| {
                assert_eq!(object["type"], "contacts/book");
                object["title"].as_str().unwrap().to_owned()
            })
            .collect();
        titles.sort_unstable();
        titles
    };
    assert_eq!(resolve(&who.0), ["Household contacts"]);
    assert_eq!(
        resolve(&other.0),
        ["Household contacts", "Private contacts"]
    );

    let writer = f.token("user", "core:read contacts:write", "/api", f.home);
    assert_eq!(export(&f, &writer, &shared).status, 403);
    set_role(&f, member, "guest").await;
    assert_eq!(export(&f, &other.0, &shared).status, 404);
    assert_eq!(export(&f, &other.0, &foreign).status, 200);
    assert_eq!(resolve(&other.0), ["Private contacts"]);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_breaks_off_when_access_ends() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, _] = books(&f, &who);
    let member = f.new_member().await;
    f.admin_sql(&[
        "INSERT INTO m_contacts.cards (household_id,href,uid,etag,payload) \
         SELECT household_id,n||'.vcf','u-'||n,gen_random_uuid(),repeat('x',1000000) \
         FROM m_contacts.books, generate_series(1,200) n WHERE account_id IS NULL",
    ])
    .await;
    let token = f.token_for(member, "user", "core:read contacts:read", "/api");
    let mut stream = TcpStream::connect(&f.addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "GET {} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n",
        path(&shared, "export"),
        f.addr
    )
    .unwrap();
    let mut start = [0; 1000];
    stream.read_exact(&mut start).unwrap();
    assert!(start.starts_with(b"HTTP/1.1 200"));
    set_role(&f, member, "guest").await;
    let mut rest = Vec::new();
    // It may also end in an error, which is as clear to a browser.
    let _ = stream.read_to_end(&mut rest);
    assert!(rest.len() < 200_000_000, "{}", rest.len());
    assert!(
        !rest.ends_with(b"\r\n0\r\n\r\n"),
        "looks complete at {}",
        rest.len()
    );
    f.stop().await;
}
