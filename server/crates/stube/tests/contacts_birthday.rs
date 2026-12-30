//! What Contacts notes of a birthday, whoever writes the contact.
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

use household::{BOOK, BOOKS, CARDS, Phone, books, callers, enabled};
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use uuid::Uuid;

fn send(f: &Fixture, token: &str, method: &str, path: &str, tag: &Value, body: &Value) -> Reply {
    let mut headers = vec![
        ("Content-Type", "application/json".to_owned()),
        ("Idempotency-Key", format!("\"{}\"", Uuid::now_v7())),
    ];
    if let Some(tag) = tag.as_str() {
        headers.push(("If-Match", format!("\"{tag}\"")));
    }
    let done = f.rest_with_headers(token, method, path, &headers, Some(&body.to_string()));
    assert!((200..300).contains(&done.status), "{}", done.text);
    done
}

fn card(uid: &str, birthday: &str) -> String {
    format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:{uid}\r\nN:{uid};;;;\r\nFN:{uid}\r\n{birthday}END:VCARD\r\n"
    )
}

/// The birthday that is noted for each contact, by name.
async fn noted(f: &Fixture) -> Vec<(String, Option<String>)> {
    let pool = f.admin_pool().await;
    let rows = sqlx::query_as(
        "SELECT summary->>'name',birthday FROM m_contacts.cards ORDER BY summary->>'name'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    pool.close().await;
    rows
}

async fn assert_noted(f: &Fixture, wanted: &[(&str, &str)]) {
    let wanted: Vec<_> = wanted
        .iter()
        .map(|(name, day)| ((*name).to_owned(), Some((*day).to_owned())))
        .collect();
    assert_eq!(noted(f).await, wanted);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_write_notes_the_birthday() {
    let f = enabled().await;
    let who = callers(&f);
    let [shared, private] = books(&f, &who);
    let new = json!({"book": shared, "first_name": "Form", "birthday": "1987-04-12"});
    let made = send(&f, &who.0, "POST", CARDS, &Value::Null, &new).body;
    let phone = Phone::new(&f, f.account).await;
    let tag = phone.save("phone.vcf", &card("Phone", "BDAY:--0229\r\n"));
    let file = card("File", "BDAY:1990-01-31\r\n") + &card("Plain", "");
    let import = |query: &str, file: &str| {
        let id = shared.rsplit(':').next().unwrap();
        let headers = [("Content-Type", "text/vcard".to_owned())];
        let path = format!("{BOOKS}/{id}/import{query}");
        let done = f.rest_with_headers(&who.0, "POST", &path, &headers, Some(file));
        assert_eq!(done.status, 200, "{}", done.text);
    };
    import("", &file);
    let first = [
        ("File", "1990-01-31"),
        ("Form", "1987-04-12"),
        ("Phone", "--02-29"),
        ("Plain", ""),
    ];
    assert_noted(&f, &first).await;

    // Corrected and removed.
    let path = format!("{CARDS}/{}?book={shared}", made["href"].as_str().unwrap());
    let change = json!({"birthday": "1988-04-13"});
    let changed = send(&f, &who.0, "PATCH", &path, &made["revision"], &change).body;
    let tag = format!("\"{tag}\"");
    let headers = [("If-Match", tag.as_str()), ("Content-Type", "text/vcard")];
    let saved = phone.send(
        "PUT",
        &format!("{BOOK}phone.vcf"),
        &headers,
        &card("Phone", ""),
    );
    assert_eq!(saved.status, 204, "{}", saved.text);
    import("?replace=true", &card("File", "BDAY:1991-02-28\r\n"));
    let second = [
        ("File", "1991-02-28"),
        ("Form", "1988-04-13"),
        ("Phone", ""),
        ("Plain", ""),
    ];
    assert_noted(&f, &second).await;

    // A move writes the contact into the other book.
    let path = path.replace('?', "/move?");
    let to = json!({"to": private});
    send(&f, &who.0, "POST", &path, &changed["revision"], &to);
    assert_noted(&f, &second).await;
}
