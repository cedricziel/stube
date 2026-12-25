//! Client ID Metadata Documents: `https` client IDs resolved by fetching
//! the document they name.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use stube_identity::authn::throttle::Throttle;
use stube_identity::egress::{EgressError, Fetched};
use stube_identity::oauth::cimd::{Cimd, CimdError, DocumentSource, FetchFuture};
use stube_identity::oauth::clients::{ClientKind, Clients};
use url::Url;

use common::Fixture;

/// Serves documents from a map and counts fetches.
#[derive(Default)]
struct Documents {
    docs: Mutex<HashMap<String, (Value, Option<u64>)>>,
    fetches: Mutex<u32>,
}

impl Documents {
    fn serve(&self, url: &str, doc: Value, max_age: Option<u64>) {
        self.docs
            .lock()
            .unwrap()
            .insert(url.to_owned(), (doc, max_age));
    }

    fn fetches(&self) -> u32 {
        *self.fetches.lock().unwrap()
    }
}

impl DocumentSource for Documents {
    fn fetch<'a>(&'a self, url: &'a Url) -> FetchFuture<'a> {
        Box::pin(async move {
            *self.fetches.lock().unwrap() += 1;
            let docs = self.docs.lock().unwrap();
            let (doc, max_age) = docs.get(url.as_str()).ok_or(EgressError::Status(404))?;
            Ok(Fetched::new(doc.to_string().into_bytes(), *max_age))
        })
    }
}

fn document(url: &str) -> Value {
    json!({
        "client_id": url,
        "client_name": "Tool",
        "redirect_uris": ["https://tool.example/cb"],
        "token_endpoint_auth_method": "none",
    })
}

const URL: &str = "https://tool.example/client.json";
const IP: &str = "192.0.2.10";

fn cimd(fx: &Fixture, docs: &Arc<Documents>) -> Cimd {
    Cimd::new(
        Clients::new(fx.db().clone(), fx.clock.clone()),
        docs.clone(),
        Throttle::new(fx.db().clone()),
        fx.clock.clone(),
    )
}

fn ip() -> IpAddr {
    IP.parse().unwrap()
}

#[tokio::test]
async fn valid_document_becomes_a_cimd_client() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    docs.serve(URL, document(URL), None);
    let client = cimd(&fx, &docs).resolve(URL, ip()).await.unwrap();
    assert_eq!(client.id, URL);
    assert_eq!(client.kind, ClientKind::Cimd);
    assert_eq!(client.name, "Tool");
    assert!(client.redirect_matches("https://tool.example/cb"));
    assert_eq!(client.auth_method, "none");
    let stored = Clients::new(fx.db().clone(), fx.clock.clone())
        .get(URL)
        .await
        .unwrap();
    assert!(stored.is_some());
}

#[tokio::test]
async fn grants_stube_does_not_offer_are_left_out() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let mut doc = document(URL);
    doc["grant_types"] = json!([
        "authorization_code",
        "refresh_token",
        "urn:ietf:params:oauth:grant-type:jwt-bearer",
    ]);
    docs.serve(URL, doc, None);
    let client = cimd(&fx, &docs).resolve(URL, ip()).await.unwrap();
    assert_eq!(client.grant_types, ["authorization_code", "refresh_token"]);
}

#[tokio::test]
async fn localhost_redirect_works_on_any_port() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let mut doc = document(URL);
    doc["redirect_uris"] = json!(["http://localhost/callback", "http://127.0.0.1/callback"]);
    docs.serve(URL, doc, None);
    let client = cimd(&fx, &docs).resolve(URL, ip()).await.unwrap();
    assert!(client.redirect_matches("http://localhost:51234/callback"));
    assert!(!client.redirect_matches("http://localhost.evil.example:51234/callback"));
}

#[tokio::test]
async fn mismatched_client_id_is_invalid_client() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    docs.serve(URL, document("https://other.example/client.json"), None);
    let cimd = cimd(&fx, &docs);
    assert!(matches!(
        cimd.resolve(URL, ip()).await,
        Err(CimdError::InvalidClient(_))
    ));

    for bad in [
        json!({"client_id": URL, "redirect_uris": ["http://tool.example/cb"]}),
        json!({"client_id": URL, "redirect_uris": ["https://tool.example/cb"], "token_endpoint_auth_method": "client_secret_basic"}),
        json!({"client_id": URL, "redirect_uris": ["https://tool.example/cb"], "grant_types": ["client_credentials"]}),
        json!({"client_id": URL, "redirect_uris": ["https://tool.example/cb"], "jwks_uri": "https://tool.example/jwks"}),
        json!("not an object"),
        json!({"client_id": URL, "redirect_uris": ["https://tool.example/cb"], "client_secret": "s3cr3t"}),
    ] {
        docs.serve(URL, bad.clone(), None);
        assert!(
            matches!(
                cimd.resolve(URL, ip()).await,
                Err(CimdError::InvalidClient(_))
            ),
            "{bad}"
        );
    }
    for not_a_document in [
        "http://tool.example/client.json",
        "https://tool.example/",
        "https://tool.example/client.json#frag",
        "https://user@tool.example/client.json",
        "https://tool.example:8443/client.json",
    ] {
        assert!(
            matches!(
                cimd.resolve(not_a_document, ip()).await,
                Err(CimdError::InvalidClient(_))
            ),
            "{not_a_document}"
        );
    }
    // Fetch failures, SSRF refusals included, are invalid_client too.
    assert!(matches!(
        cimd.resolve("https://missing.example/client.json", ip())
            .await,
        Err(CimdError::InvalidClient(_))
    ));
    assert!(
        Clients::new(fx.db().clone(), fx.clock.clone())
            .get(URL)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn cache_respects_max_age_bounds() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let cimd = cimd(&fx, &docs);

    // max-age below 5 minutes still caches for 5 minutes.
    docs.serve(URL, document(URL), Some(10));
    cimd.resolve(URL, ip()).await.unwrap();
    fx.clock.advance_secs(299);
    cimd.resolve(URL, ip()).await.unwrap();
    assert_eq!(docs.fetches(), 1);
    fx.clock.advance_secs(2);
    cimd.resolve(URL, ip()).await.unwrap();
    assert_eq!(docs.fetches(), 2);

    // max-age above 24 hours caches for 24 hours.
    docs.serve(URL, document(URL), Some(30 * 86_400));
    fx.clock.advance_secs(301);
    cimd.resolve(URL, ip()).await.unwrap();
    assert_eq!(docs.fetches(), 3);
    fx.clock.advance_secs(86_399);
    cimd.resolve(URL, ip()).await.unwrap();
    assert_eq!(docs.fetches(), 3);
    fx.clock.advance_secs(2);
    cimd.resolve(URL, ip()).await.unwrap();
    assert_eq!(docs.fetches(), 4);

    // Without max-age the minimum applies; a refetch picks up changes.
    let mut changed = document(URL);
    changed["client_name"] = "Tool 2".into();
    docs.serve(URL, changed, None);
    fx.clock.advance_secs(86_401);
    assert_eq!(cimd.resolve(URL, ip()).await.unwrap().name, "Tool 2");
}

#[tokio::test]
async fn store_is_capped() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let cimd = cimd(&fx, &docs).with_store_cap(3);
    let url = |n: u32| format!("https://tool{n}.example/client.json");
    for n in 0..5 {
        docs.serve(&url(n), document(&url(n)), None);
    }
    let account = fx.account("alice").await;
    for n in 0..3 {
        cimd.resolve(&url(n), ip()).await.unwrap();
        fx.clock.advance_secs(1);
    }
    // Client 0 holds a grant: it is never evicted, however old.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.refresh_families (id, client_id, account_id, resource, scopes, \
         auth_time, created_at, absolute_expires_at) \
         VALUES (gen_random_uuid(), $1, $2, 'https://home.example/api', '{}', now(), now(), \
         now() + interval '90 days')",
    )
    .bind(url(0))
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // Using client 1 again makes client 2 the least recently used.
    cimd.resolve(&url(1), ip()).await.unwrap();
    fx.clock.advance_secs(1);
    cimd.resolve(&url(3), ip()).await.unwrap();
    fx.clock.advance_secs(1);
    cimd.resolve(&url(4), ip()).await.unwrap();

    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    let present: Vec<bool> = {
        let mut present = Vec::new();
        for n in 0..5 {
            present.push(clients.get(&url(n)).await.unwrap().is_some());
        }
        present
    };
    assert_eq!(present, [true, false, false, true, true]);
}

#[tokio::test]
async fn twenty_first_fetch_is_rate_limited() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let cimd = cimd(&fx, &docs);
    let url = |n: u32| format!("https://tool{n}.example/client.json");
    for n in 0..21 {
        docs.serve(&url(n), document(&url(n)), None);
    }
    for n in 0..20 {
        cimd.resolve(&url(n), ip()).await.unwrap();
    }
    assert!(matches!(
        cimd.resolve(&url(20), ip()).await,
        Err(CimdError::RateLimited(_))
    ));
    // Cached documents need no fetch and are not limited.
    cimd.resolve(&url(0), ip()).await.unwrap();
    cimd.resolve(&url(20), "198.51.100.1".parse().unwrap())
        .await
        .unwrap();
    assert_eq!(docs.fetches(), 21);
}

async fn grant(fx: &Fixture, client_id: &str) {
    let account = fx.account(&format!("u{}", client_id.len())).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.refresh_families (id, client_id, account_id, resource, scopes, \
         auth_time, created_at, absolute_expires_at) \
         VALUES (gen_random_uuid(), $1, $2, 'https://home.example/api', '{}', now(), now(), \
         now() + interval '90 days')",
    )
    .bind(client_id)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn full_store_refuses_new_documents() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let cimd = cimd(&fx, &docs).with_store_cap(1);
    let other = "https://other.example/client.json";
    docs.serve(URL, document(URL), None);
    docs.serve(other, document(other), None);
    cimd.resolve(URL, ip()).await.unwrap();
    grant(&fx, URL).await;
    assert!(matches!(
        cimd.resolve(other, ip()).await,
        Err(CimdError::InvalidClient(_))
    ));
    // The stored client still refreshes in place.
    fx.clock.advance_secs(301);
    cimd.resolve(URL, ip()).await.unwrap();
}

#[tokio::test]
async fn granted_client_survives_a_failed_refetch() {
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let resolver = cimd(&fx, &docs);
    let ungranted = "https://plain.example/client.json";
    docs.serve(URL, document(URL), None);
    docs.serve(ungranted, document(ungranted), None);
    resolver.resolve(URL, ip()).await.unwrap();
    resolver.resolve(ungranted, ip()).await.unwrap();
    grant(&fx, URL).await;

    // The document host goes away after the cache expired.
    docs.docs.lock().unwrap().clear();
    fx.clock.advance_secs(301);
    assert_eq!(resolver.resolve(URL, ip()).await.unwrap().id, URL);
    assert!(matches!(
        resolver.resolve(ungranted, ip()).await,
        Err(CimdError::InvalidClient(_))
    ));
    // Only for a day past expiry.
    fx.clock.advance_secs(86_400);
    assert!(matches!(
        resolver.resolve(URL, ip()).await,
        Err(CimdError::InvalidClient(_))
    ));

    // A document that fetches but no longer validates is not replaced by
    // the stored copy.
    let fx = Fixture::new().await;
    let docs = Arc::new(Documents::default());
    let resolver = cimd(&fx, &docs);
    docs.serve(URL, document(URL), None);
    resolver.resolve(URL, ip()).await.unwrap();
    grant(&fx, URL).await;
    docs.serve(URL, document("https://evil.example/client.json"), None);
    fx.clock.advance_secs(301);
    assert!(matches!(
        resolver.resolve(URL, ip()).await,
        Err(CimdError::InvalidClient(_))
    ));
}
