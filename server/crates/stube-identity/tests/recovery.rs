//! Recovery codes: single use, replaced as a set, stored as keyed tags.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use sha2::{Digest, Sha256};
use stube_db::sealer::{KeyRing, PgSealer};
use stube_identity::accounts::{Accounts, NewAccount};
use stube_identity::authn::recovery::{RecoveryCodes, normalize};
use stube_sdk::AccountId;

use common::Fixture;

async fn person(fx: &Fixture, username: &str) -> AccountId {
    Accounts::new(fx.db().clone())
        .create(NewAccount::person(username, username))
        .await
        .unwrap()
        .id
}

async fn stored_tags(fx: &Fixture, account: AccountId) -> Vec<Vec<u8>> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let tags = sqlx::query_scalar(
        "SELECT code_mac FROM core.recovery_codes WHERE account_id = $1 ORDER BY code_mac",
    )
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    tags
}

#[tokio::test]
async fn code_consumed_once() {
    let fx = Fixture::new().await;
    let codes = fx.recovery_codes();
    let alice = person(&fx, "alice").await;
    let set = codes.regenerate(alice).await.unwrap();
    assert_eq!(set.len(), 10);

    assert!(codes.consume(alice, &set[3]).await.unwrap());
    assert!(!codes.consume(alice, &set[3]).await.unwrap());
    // Lowercase, hyphens and the Crockford look-alikes are accepted.
    let typed = set[4].to_lowercase().replace('1', "l").replace('0', "o");
    let typed = format!("{}-{}", &typed[..6], &typed[6..]);
    assert!(codes.consume(alice, &typed).await.unwrap());
    assert!(!codes.consume(alice, "not a code").await.unwrap());

    // Concurrent use of one code succeeds once.
    let (a, b) = tokio::join!(codes.consume(alice, &set[5]), codes.consume(alice, &set[5]));
    assert_eq!([a.unwrap(), b.unwrap()].iter().filter(|ok| **ok).count(), 1);
}

#[tokio::test]
async fn regeneration_invalidates_old_set() {
    let fx = Fixture::new().await;
    let codes = fx.recovery_codes();
    let alice = person(&fx, "alice").await;
    let old = codes.regenerate(alice).await.unwrap();
    let new = codes.regenerate(alice).await.unwrap();

    assert_eq!(stored_tags(&fx, alice).await.len(), 10);
    for code in &old {
        assert!(!new.contains(code));
        assert!(!codes.consume(alice, code).await.unwrap());
    }
    assert!(codes.consume(alice, &new[0]).await.unwrap());
}

#[tokio::test]
async fn stored_value_is_keyed_mac_not_sha256() {
    let fx = Fixture::new().await;
    let codes = fx.recovery_codes();
    let alice = person(&fx, "alice").await;
    let set = codes.regenerate(alice).await.unwrap();
    let tags = stored_tags(&fx, alice).await;

    let key = fx.sealer.derive(
        stube_identity::authn::recovery::MAC_PURPOSE,
        alice.uuid().as_bytes(),
    );
    for code in &set {
        let normalized = normalize(code).unwrap();
        for unkeyed in [
            Sha256::digest(code.as_bytes()).to_vec(),
            Sha256::digest(normalized.as_bytes()).to_vec(),
            code.as_bytes().to_vec(),
        ] {
            assert!(
                !tags.iter().any(|t| t.ends_with(&unkeyed)),
                "unkeyed value stored"
            );
        }
        assert!(
            tags.iter()
                .any(|t| key.verify_mac(normalized.as_bytes(), t))
        );
    }
    // Under another instance's master key the tags verify nothing.
    let (other, _) = KeyRing::generate(1).unwrap();
    let foreign = PgSealer::new(other);
    let foreign_key = stube_sdk::sealer::Sealer::derive(
        &foreign,
        stube_identity::authn::recovery::MAC_PURPOSE,
        alice.uuid().as_bytes(),
    );
    let normalized = normalize(&set[0]).unwrap();
    assert!(
        !tags
            .iter()
            .any(|t| foreign_key.verify_mac(normalized.as_bytes(), t))
    );
}

#[tokio::test]
async fn code_verifies_after_master_key_rotation() {
    let fx = Fixture::new().await;
    let alice = person(&fx, "alice").await;
    let set = fx.recovery_codes().regenerate(alice).await.unwrap();

    // Version 2 joins the key file; version 1 stays for existing values.
    let (v2, v2_text) = KeyRing::generate(2).unwrap();
    assert_eq!(v2.versions(), [2]);
    let rotated =
        KeyRing::parse(&format!("{}\n{}", fx.keys_text.as_str(), v2_text.as_str())).unwrap();
    let codes = RecoveryCodes::new(fx.db().clone(), Arc::new(PgSealer::new(rotated)));

    assert!(codes.consume(alice, &set[0]).await.unwrap());
    // New sets are tagged under the newest version and verify too.
    let new = codes.regenerate(alice).await.unwrap();
    for tag in stored_tags(&fx, alice).await {
        assert_eq!(
            tag[..4],
            2u32.to_be_bytes(),
            "new tags use the newest key version"
        );
    }
    assert!(codes.consume(alice, &new[0]).await.unwrap());
}

#[tokio::test]
async fn disabled_account_code_rejected() {
    let fx = Fixture::new().await;
    let codes = fx.recovery_codes();
    let alice = person(&fx, "alice").await;
    let set = codes.regenerate(alice).await.unwrap();
    let accounts = Accounts::new(fx.db().clone());
    accounts
        .set_status(alice, stube_identity::accounts::AccountStatus::Disabled)
        .await
        .unwrap();

    assert!(!codes.consume(alice, &set[0]).await.unwrap());
    assert!(codes.regenerate(alice).await.is_err());
    accounts
        .set_status(alice, stube_identity::accounts::AccountStatus::Active)
        .await
        .unwrap();
    // The refused attempt did not spend the code.
    assert!(codes.consume(alice, &set[0]).await.unwrap());
}

#[tokio::test]
async fn other_accounts_code_rejected() {
    let fx = Fixture::new().await;
    let codes = fx.recovery_codes();
    let alice = person(&fx, "alice").await;
    let bob = person(&fx, "bob").await;
    codes.regenerate(alice).await.unwrap();
    let bobs = codes.regenerate(bob).await.unwrap();

    assert!(!codes.consume(alice, &bobs[0]).await.unwrap());
    // Bob's code stays unused.
    assert!(codes.consume(bob, &bobs[0]).await.unwrap());
}
