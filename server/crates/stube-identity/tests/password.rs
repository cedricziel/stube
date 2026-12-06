//! Password plus TOTP credentials: hashing, sealing and sign-in.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use stube_identity::accounts::{Accounts, NewAccount};
use stube_identity::authn::password::{PasswordError, Passwords};
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock;
use stube_sdk::AccountId;

use common::Fixture;

const PASSWORD: &str = "correct horse battery";

async fn person(fx: &Fixture, username: &str) -> AccountId {
    Accounts::new(fx.db().clone())
        .create(NewAccount::person(username, username))
        .await
        .unwrap()
        .id
}

/// Enrols `PASSWORD` with a fresh TOTP secret for `account`.
async fn enrol(fx: &Fixture, passwords: &Passwords, account: AccountId) -> TotpSecret {
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(fx.clock.now_unix());
    passwords
        .set(account, PASSWORD, &secret, &code)
        .await
        .unwrap();
    // Sign-ins below use the next step; the enrolment code is spent.
    fx.clock.advance_secs(30);
    secret
}

#[tokio::test]
async fn unknown_user_still_hashes() {
    let fx = Fixture::new().await;
    let passwords = fx.passwords();
    let alice = person(&fx, "alice").await;
    let secret = enrol(&fx, &passwords, alice).await;
    person(&fx, "bob").await; // no password credential
    let code = secret.code_at(fx.clock.now_unix());

    for (username, password) in [
        ("nobody", PASSWORD),
        ("bob", PASSWORD),
        ("alice", "wrong password!"),
        ("not a valid username", PASSWORD),
    ] {
        let before = passwords.hash_verifications();
        let result = passwords.verify(username, password, &code).await;
        assert!(result.is_err(), "{username}");
        assert_eq!(passwords.hash_verifications(), before + 1, "{username}");
    }

    let before = passwords.hash_verifications();
    assert_eq!(
        passwords.verify("ALICE", PASSWORD, &code).await.unwrap(),
        alice
    );
    assert_eq!(passwords.hash_verifications(), before + 1);
}

#[tokio::test]
async fn totp_secret_is_sealed_at_rest() {
    let fx = Fixture::new().await;
    let passwords = fx.passwords();
    let alice = person(&fx, "alice").await;
    let bob = person(&fx, "bob").await;
    let secret = enrol(&fx, &passwords, alice).await;

    let mut tx = fx.db().instance_tx().await.unwrap();
    let (phc, sealed): (String, Vec<u8>) = sqlx::query_as(
        "SELECT phc, totp_secret_sealed FROM core.password_credentials WHERE account_id = $1",
    )
    .bind(alice)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert!(phc.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{phc}");
    assert!(!phc.contains(PASSWORD));
    let raw = secret.as_bytes();
    assert!(
        !sealed.windows(raw.len()).any(|w| w == raw),
        "secret stored in the clear"
    );
    let purpose = stube_identity::authn::password::TOTP_SEAL_PURPOSE;
    let opened = fx
        .sealer
        .open(purpose, alice.uuid().as_bytes(), &sealed)
        .unwrap();
    assert_eq!(opened, raw);
    assert!(
        fx.sealer
            .open(purpose, bob.uuid().as_bytes(), &sealed)
            .is_err()
    );
}

#[tokio::test]
async fn password_without_totp_rejected() {
    let fx = Fixture::new().await;
    let passwords = fx.passwords();
    let alice = person(&fx, "alice").await;
    let secret = TotpSecret::generate().unwrap();
    let now = fx.clock.now_unix();
    let good = secret.code_at(now);
    let wrong = if good == "000000" { "000001" } else { "000000" };

    for (password, code, expected) in [
        (PASSWORD, "", "InvalidTotpCode"),
        (PASSWORD, wrong, "InvalidTotpCode"),
        (PASSWORD, &secret.code_at(now + 60), "InvalidTotpCode"),
        ("eleven char", good.as_str(), "TooShort"),
        (&"x".repeat(129), good.as_str(), "TooLong"),
    ] {
        let err = passwords
            .set(alice, password, &secret, code)
            .await
            .unwrap_err();
        assert_eq!(format!("{err:?}"), expected, "{password:?} {code:?}");
    }
    let mut tx = fx.db().instance_tx().await.unwrap();
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM core.password_credentials")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stored, 0);

    // 12 and 128 characters (not bytes) are both accepted; each enrolment
    // spends its code.
    passwords
        .set(alice, "twelve chars", &secret, &good)
        .await
        .unwrap();
    fx.clock.advance_secs(30);
    let long = "ü".repeat(128);
    let next = secret.code_at(fx.clock.now_unix());
    passwords.set(alice, &long, &secret, &next).await.unwrap();
    fx.clock.advance_secs(30);
    let code = secret.code_at(fx.clock.now_unix());
    assert_eq!(
        passwords.verify("alice", &long, &code).await.unwrap(),
        alice
    );
}

#[tokio::test]
async fn replayed_totp_code_fails_sign_in() {
    let fx = Fixture::new().await;
    let passwords = fx.passwords();
    let alice = person(&fx, "alice").await;
    let secret = enrol(&fx, &passwords, alice).await;
    let code = secret.code_at(fx.clock.now_unix());

    passwords.verify("alice", PASSWORD, &code).await.unwrap();
    let err = passwords
        .verify("alice", PASSWORD, &code)
        .await
        .unwrap_err();
    assert!(matches!(err, PasswordError::LoginFailed), "{err:?}");

    // Re-enrolling the same authenticator cannot replay the spent code.
    let err = passwords
        .set(alice, PASSWORD, &secret, &code)
        .await
        .unwrap_err();
    assert!(matches!(err, PasswordError::InvalidTotpCode), "{err:?}");

    // A disabled account fails like an unknown one.
    fx.clock.advance_secs(30);
    let code = secret.code_at(fx.clock.now_unix());
    Accounts::new(fx.db().clone())
        .set_status(alice, stube_identity::accounts::AccountStatus::Disabled)
        .await
        .unwrap();
    let err = passwords
        .verify("alice", PASSWORD, &code)
        .await
        .unwrap_err();
    assert!(matches!(err, PasswordError::LoginFailed), "{err:?}");
}

#[tokio::test]
async fn changed_password_invalidates_old_one() {
    let fx = Fixture::new().await;
    let passwords = fx.passwords();
    let alice = person(&fx, "alice").await;
    let secret = enrol(&fx, &passwords, alice).await;
    let code = secret.code_at(fx.clock.now_unix());
    passwords
        .set(alice, "a brand new password", &secret, &code)
        .await
        .unwrap();
    fx.clock.advance_secs(30);
    let code = secret.code_at(fx.clock.now_unix());

    let err = passwords
        .verify("alice", PASSWORD, &code)
        .await
        .unwrap_err();
    assert!(matches!(err, PasswordError::LoginFailed), "{err:?}");
    assert_eq!(
        passwords
            .verify("alice", "a brand new password", &code)
            .await
            .unwrap(),
        alice
    );
}

#[tokio::test]
async fn new_authenticator_is_not_held_to_the_old_replay_floor() {
    let fx = Fixture::new().await;
    let passwords = fx.passwords();
    let alice = person(&fx, "alice").await;
    let old = enrol(&fx, &passwords, alice).await;
    // Sign in one step ahead (allowed drift), raising the floor past now.
    let now = fx.clock.now_unix();
    passwords
        .verify("alice", PASSWORD, &old.code_at(now + 30))
        .await
        .unwrap();

    // A new authenticator's current code works at once.
    let new = TotpSecret::generate().unwrap();
    passwords
        .set(alice, "a brand new password", &new, &new.code_at(now))
        .await
        .unwrap();
}
