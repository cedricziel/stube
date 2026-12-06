//! Token signing keys: one active key per algorithm, sealed at rest, rotated
//! with a published-ahead successor and a 24-hour retirement in the JWK Set.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use serde_json::Value;
use stube_identity::clock::Clock;
use stube_identity::tokens::keys::{KeyAlg, SEAL_PURPOSE, SigningKeys};

use common::Fixture;

fn keys(fx: &Fixture) -> SigningKeys {
    SigningKeys::new(fx.db().clone(), fx.sealer.clone(), fx.clock.clone())
}

/// `(kid, alg, sealed, jwk, active, retire_at)` of every stored key.
type Row = (
    String,
    String,
    Vec<u8>,
    Value,
    time::OffsetDateTime,
    Option<time::OffsetDateTime>,
);

async fn rows(fx: &Fixture) -> Vec<Row> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT kid, alg, private_key_sealed, public_jwk, activate_at, retire_at \
         FROM core.signing_keys ORDER BY alg, activate_at",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

fn kids(jwks: &Value) -> Vec<String> {
    jwks["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["kid"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn first_boot_creates_one_active_key_per_alg() {
    let fx = Fixture::new().await;
    let keys = keys(&fx);
    keys.rotate().await.unwrap();
    keys.rotate().await.unwrap();

    let rows = rows(&fx).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["EdDSA", "RS256"]
    );
    for (kid, alg, sealed, jwk, active, retire) in &rows {
        assert!(*active <= fx.clock.now(), "{alg} is active at once");
        assert_eq!(*retire, None);
        assert_eq!(jwk["kid"], kid.as_str());
        assert_eq!(jwk["alg"], alg.as_str());
        assert_eq!(jwk["use"], "sig");
        assert!(
            jwk.get("d").is_none() && jwk.get("p").is_none(),
            "no private parts"
        );
        // Sealed under the kid; the plaintext DER is not in the row.
        let der = fx
            .sealer
            .open(SEAL_PURPOSE, kid.as_bytes(), sealed)
            .unwrap();
        assert!(!sealed.windows(16).any(|w| der.windows(16).any(|d| d == w)));
    }
    let eddsa = &rows[0].3;
    assert_eq!(
        (eddsa["kty"].as_str(), eddsa["crv"].as_str()),
        (Some("OKP"), Some("Ed25519"))
    );
    let rsa = &rows[1].3;
    assert_eq!(
        (rsa["kty"].as_str(), rsa["e"].as_str()),
        (Some("RSA"), Some("AQAB"))
    );
    assert_eq!(rsa["n"].as_str().unwrap().len(), 342, "2048-bit modulus");

    for alg in KeyAlg::ALL {
        let active = keys.active(alg).await.unwrap();
        assert!(rows.iter().any(|r| r.0 == active.kid));
    }
    assert_eq!(kids(&keys.jwks().await.unwrap()).len(), 2);
}

#[tokio::test]
async fn hourly_checks_create_one_pending_key() {
    let fx = Fixture::new().await;
    let keys = keys(&fx);
    keys.rotate().await.unwrap();

    // Hourly checks for 29 days change nothing.
    for _ in 0..(29 * 24 - 1) {
        fx.clock.advance_secs(3600);
        keys.rotate().await.unwrap();
    }
    assert_eq!(rows(&fx).await.len(), 2);

    // The next check publishes one successor per algorithm; further and
    // concurrent checks add nothing.
    fx.clock.advance_secs(3600);
    let (a, b) = tokio::join!(keys.rotate(), keys.rotate());
    a.unwrap();
    b.unwrap();
    for _ in 0..5 {
        fx.clock.advance_secs(3600);
        keys.rotate().await.unwrap();
    }
    let rows = rows(&fx).await;
    assert_eq!(rows.len(), 4);
    let pending = rows.iter().filter(|r| r.4 > fx.clock.now()).count();
    assert_eq!(pending, 2);
}

#[tokio::test]
async fn next_key_published_before_use() {
    let fx = Fixture::new().await;
    let keys = keys(&fx);
    keys.rotate().await.unwrap();
    let first = keys.active(KeyAlg::EdDSA).await.unwrap().kid;
    fx.clock.advance_secs(29 * 24 * 3600);
    keys.rotate().await.unwrap();

    // Published, not yet signing.
    let published = kids(&keys.jwks().await.unwrap());
    assert_eq!(published.len(), 4);
    assert_eq!(keys.active(KeyAlg::EdDSA).await.unwrap().kid, first);

    fx.clock.advance_secs(24 * 3600);
    let next = keys.active(KeyAlg::EdDSA).await.unwrap().kid;
    assert_ne!(next, first);
    assert!(published.contains(&next));
}

#[tokio::test]
async fn retired_key_still_in_jwks_for_24h() {
    let fx = Fixture::new().await;
    let keys = keys(&fx);
    keys.rotate().await.unwrap();
    let first = keys.active(KeyAlg::RS256).await.unwrap().kid;
    fx.clock.advance_secs(29 * 24 * 3600);
    keys.rotate().await.unwrap();
    fx.clock.advance_secs(24 * 3600);
    keys.rotate().await.unwrap(); // the successor signs; the first retires

    assert!(kids(&keys.jwks().await.unwrap()).contains(&first));
    fx.clock.advance_secs(23 * 3600);
    keys.rotate().await.unwrap();
    assert!(kids(&keys.jwks().await.unwrap()).contains(&first));
    fx.clock.advance_secs(3600);
    keys.rotate().await.unwrap();
    let published = kids(&keys.jwks().await.unwrap());
    assert!(!published.contains(&first));
    assert_eq!(published.len(), 2);
    assert_eq!(rows(&fx).await.len(), 2, "unpublished keys are deleted");
}
