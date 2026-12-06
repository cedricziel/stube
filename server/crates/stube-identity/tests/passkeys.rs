//! Passkeys: registration, discoverable sign-in, signature counters and the
//! possibly-cloned flag (WebAuthn Level 3 §6.1.1, §7.2).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use stube_identity::accounts::{AccountStatus, Accounts, NewAccount};
use stube_identity::authn::passkey::{PasskeyError, PasskeyId, Passkeys};
use stube_sdk::AccountId;

use common::Fixture;
use common::authenticator::SoftKey;

async fn person(fx: &Fixture, username: &str) -> AccountId {
    Accounts::new(fx.db().clone())
        .create(NewAccount::person(username, username))
        .await
        .unwrap()
        .id
}

/// Registers a new software passkey for `account`.
async fn register(passkeys: &Passkeys, account: AccountId, seed: u8) -> (PasskeyId, SoftKey) {
    let (ceremony, options) = passkeys.start_registration(account).await.unwrap();
    let (key, response) = SoftKey::register(seed, &options);
    let id = passkeys
        .finish_registration(account, ceremony, "Phone", &response)
        .await
        .unwrap();
    (id, key)
}

/// Signs in with `key` through a fresh discoverable ceremony.
async fn sign_in(passkeys: &Passkeys, key: &mut SoftKey) -> Result<AccountId, PasskeyError> {
    let (ceremony, options) = passkeys.start_authentication().await.unwrap();
    passkeys
        .finish_authentication(ceremony, &key.assert(&options))
        .await
}

/// `(sign_count, possibly_cloned)` of the stored passkey.
async fn stored(fx: &Fixture, id: PasskeyId) -> (i64, bool) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row = sqlx::query_as("SELECT sign_count, possibly_cloned FROM core.passkeys WHERE id = $1")
        .bind(id.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    row
}

fn failed(result: &Result<AccountId, PasskeyError>) -> bool {
    matches!(result, Err(PasskeyError::LoginFailed))
}

#[tokio::test]
async fn registration_round_trip_with_soft_authenticator() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;

    let (ceremony, options) = passkeys.start_registration(alice).await.unwrap();
    let json = serde_json::to_value(&options).unwrap();
    let public_key = &json["publicKey"];
    assert_eq!(public_key["rp"]["id"], "home.example");
    assert_eq!(
        public_key["authenticatorSelection"]["residentKey"],
        "required"
    );
    assert_eq!(
        public_key["authenticatorSelection"]["userVerification"],
        "required"
    );
    let (key, response) = SoftKey::register(7, &options);
    // Another account cannot finish alice's ceremony.
    let bob = person(&fx, "bob").await;
    assert!(
        passkeys
            .finish_registration(bob, ceremony, "Phone", &response)
            .await
            .is_err()
    );
    let id = passkeys
        .finish_registration(alice, ceremony, "Phone", &response)
        .await
        .unwrap();
    assert_eq!(stored(&fx, id).await, (0, false));
    // A ceremony is used once.
    assert!(
        passkeys
            .finish_registration(alice, ceremony, "Phone", &response)
            .await
            .is_err()
    );
    // The same credential cannot be registered twice: for its own account
    // the exclude list refuses it (a real authenticator would not even
    // answer), for another account the unique credential ID does.
    let (again, options) = passkeys.start_registration(alice).await.unwrap();
    let (_, response) = SoftKey::register(7, &options);
    let err = passkeys
        .finish_registration(alice, again, "Phone", &response)
        .await
        .unwrap_err();
    assert!(
        matches!(err, PasskeyError::RegistrationFailed(_)),
        "{err:?}"
    );
    let (for_bob, options) = passkeys.start_registration(bob).await.unwrap();
    let (_, response) = SoftKey::register(7, &options);
    let err = passkeys
        .finish_registration(bob, for_bob, "Phone", &response)
        .await
        .unwrap_err();
    assert!(matches!(err, PasskeyError::AlreadyRegistered), "{err:?}");
    let listed = passkeys.list(alice).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Phone");
    let _ = key;
}

#[tokio::test]
async fn usernameless_login_resolves_account() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;

    assert_eq!(sign_in(&passkeys, &mut key).await.unwrap(), alice);
    assert_eq!(stored(&fx, id).await, (1, false));
    assert_eq!(sign_in(&passkeys, &mut key).await.unwrap(), alice);
    assert_eq!(stored(&fx, id).await, (2, false));

    // An assertion without user verification fails.
    key.verified = false;
    assert!(failed(&sign_in(&passkeys, &mut key).await));
    key.verified = true;
    // A user handle naming another account fails.
    let bob = person(&fx, "bob").await;
    let handle = std::mem::replace(&mut key.user_handle, bob.uuid().as_bytes().to_vec());
    assert!(failed(&sign_in(&passkeys, &mut key).await));
    key.user_handle = handle;
    // A disabled account fails like an unknown credential.
    Accounts::new(fx.db().clone())
        .set_status(alice, AccountStatus::Disabled)
        .await
        .unwrap();
    assert!(failed(&sign_in(&passkeys, &mut key).await));
}

#[tokio::test]
async fn deleted_credential_fails_generically() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (first, mut key) = register(&passkeys, alice, 1).await;
    register(&passkeys, alice, 2).await;

    passkeys.delete(alice, first).await.unwrap();
    assert!(failed(&sign_in(&passkeys, &mut key).await));
    // A credential that was never registered fails the same way.
    let (_, options) = passkeys.start_registration(alice).await.unwrap();
    let (mut stranger, _) = SoftKey::register(3, &options);
    assert!(failed(&sign_in(&passkeys, &mut stranger).await));
}

#[tokio::test]
async fn counter_regression_flags_clone() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;

    // A copy of the key signs with counter 1 but submits later.
    let (lagging, lagging_options) = passkeys.start_authentication().await.unwrap();
    let mut clone = key.clone();
    let stale = clone.assert(&lagging_options);
    key.counter = 9;
    assert_eq!(sign_in(&passkeys, &mut key).await.unwrap(), alice);
    assert_eq!(stored(&fx, id).await, (9, false));

    let result = passkeys.finish_authentication(lagging, &stale).await;
    assert!(failed(&result), "{result:?}");
    assert_eq!(stored(&fx, id).await, (9, true));
    assert!(passkeys.list(alice).await.unwrap()[0].possibly_cloned);
}

#[tokio::test]
async fn flagged_passkey_rejects_higher_counter() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;
    key.counter = 9;
    sign_in(&passkeys, &mut key).await.unwrap();
    let mut clone = key.clone();
    clone.counter = 5;
    assert!(failed(&sign_in(&passkeys, &mut clone).await));
    assert_eq!(stored(&fx, id).await, (9, true));

    key.counter = 12;
    assert!(failed(&sign_in(&passkeys, &mut key).await));
    assert_eq!(stored(&fx, id).await, (9, true), "counter must not move");
}

#[tokio::test]
async fn zero_counter_passkey_not_flagged() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;
    key.counter = 0;
    key.frozen = true;

    for _ in 0..3 {
        assert_eq!(sign_in(&passkeys, &mut key).await.unwrap(), alice);
    }
    assert_eq!(stored(&fx, id).await, (0, false));
}

#[tokio::test]
async fn flagged_last_passkey_can_be_deleted() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;

    // Unflagged, the only credential cannot be deleted.
    let err = passkeys.delete(alice, id).await.unwrap_err();
    assert!(matches!(err, PasskeyError::LastCredential), "{err:?}");

    key.counter = 9;
    sign_in(&passkeys, &mut key).await.unwrap();
    key.counter = 3;
    assert!(failed(&sign_in(&passkeys, &mut key).await));
    passkeys.delete(alice, id).await.unwrap();
    assert_eq!(passkeys.list(alice).await.unwrap(), []);
    key.counter = 20;
    assert!(failed(&sign_in(&passkeys, &mut key).await));
}

#[tokio::test]
async fn foreign_flagged_passkey_delete_is_404() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let bob = person(&fx, "bob").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;
    key.counter = 9;
    sign_in(&passkeys, &mut key).await.unwrap();
    key.counter = 3;
    assert!(failed(&sign_in(&passkeys, &mut key).await));

    let err = passkeys.delete(bob, id).await.unwrap_err();
    assert!(matches!(err, PasskeyError::NotFound), "{err:?}");
    assert_eq!(stored(&fx, id).await, (9, true));
}

#[tokio::test]
async fn password_counts_as_remaining_credential() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, _) = register(&passkeys, alice, 1).await;
    let secret = stube_identity::authn::totp::TotpSecret::generate().unwrap();
    let code = secret.code_at(stube_identity::clock::Clock::now_unix(&*fx.clock));
    fx.passwords()
        .set(alice, "correct horse battery", &secret, &code)
        .await
        .unwrap();

    passkeys.delete(alice, id).await.unwrap();
}

#[tokio::test]
async fn zero_counter_after_nonzero_flags_clone() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (id, mut key) = register(&passkeys, alice, 1).await;
    key.counter = 9;
    sign_in(&passkeys, &mut key).await.unwrap();

    // WebAuthn L3 §6.1.1: a stored counter above 0 and an asserted 0 is a
    // clone signal, like any counter that does not grow.
    key.counter = 0;
    assert!(failed(&sign_in(&passkeys, &mut key).await));
    assert_eq!(stored(&fx, id).await, (9, true));
}

#[tokio::test]
async fn non_discoverable_registration_refused() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (ceremony, options) = passkeys.start_registration(alice).await.unwrap();
    let (_, response) = SoftKey::register(1, &options);
    let mut json = serde_json::to_value(&response).unwrap();
    json["extensions"]["credProps"] = serde_json::json!({ "rk": false });
    let response = serde_json::from_value(json).unwrap();

    let err = passkeys
        .finish_registration(alice, ceremony, "Key", &response)
        .await
        .unwrap_err();
    assert!(
        matches!(err, PasskeyError::RegistrationFailed(_)),
        "{err:?}"
    );
    assert_eq!(passkeys.list(alice).await.unwrap(), []);
}

#[tokio::test]
async fn disabled_account_cannot_finish_registration() {
    let fx = Fixture::new().await;
    let passkeys = fx.passkeys();
    let alice = person(&fx, "alice").await;
    let (ceremony, options) = passkeys.start_registration(alice).await.unwrap();
    let (_, response) = SoftKey::register(1, &options);
    Accounts::new(fx.db().clone())
        .set_status(alice, AccountStatus::Disabled)
        .await
        .unwrap();

    let err = passkeys
        .finish_registration(alice, ceremony, "Key", &response)
        .await
        .unwrap_err();
    assert!(matches!(err, PasskeyError::NotFound), "{err:?}");
}

#[tokio::test]
async fn ip_address_public_url_disables_ceremonies_only() {
    let fx = Fixture::new().await;
    let alice = person(&fx, "alice").await;
    let local = Passkeys::new(
        fx.db().clone(),
        &"http://127.0.0.1:8080".parse().unwrap(),
        fx.clock.clone(),
    )
    .unwrap();
    assert!(!local.available());
    assert!(matches!(
        local.start_registration(alice).await,
        Err(PasskeyError::Config(_))
    ));
    assert!(matches!(
        local.start_authentication().await,
        Err(PasskeyError::Config(_))
    ));
    assert_eq!(local.list(alice).await.unwrap(), []);
    assert!(fx.passkeys().available());
}
