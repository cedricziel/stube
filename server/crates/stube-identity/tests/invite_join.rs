//! An invitation makes an account only together with its first way to sign in.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use stube_identity::accounts::{AccountError, Accounts, NewAccount};
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock;
use stube_identity::invitations::{FirstMethod, Invitations};
use stube_sdk::{AccountId, Role};

use common::Fixture;
use common::authenticator::SoftKey;

const PASSWORD: &str = "correct horse battery staple";

fn invitations(f: &Fixture) -> Invitations {
    Invitations::new(
        f.db().clone(),
        "https://home.example".parse().unwrap(),
        f.clock.clone(),
    )
}

/// The token of a new single-use invitation to "Home".
async fn invitation(f: &Fixture) -> String {
    let home = f.household("Home").await;
    let owner = f.account("olga").await;
    f.member(home, owner, "owner").await;
    let created = invitations(f)
        .create(home, owner, Role::Member, 7, 1)
        .await
        .unwrap();
    created.url.rsplit('/').next().unwrap().to_owned()
}

async fn password_of(f: &Fixture, account: AccountId) -> (FirstMethod, TotpSecret) {
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(f.clock.now_unix());
    let prepared = f
        .login()
        .passwords()
        .prepare_first(account, PASSWORD, &secret, &code)
        .await
        .unwrap();
    (FirstMethod::Password(prepared), secret)
}

async fn count(f: &Fixture, table: &str) -> i64 {
    let mut tx = f.db().instance_tx().await.unwrap();
    let count = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

async fn exists(f: &Fixture, username: &str) -> bool {
    Accounts::new(f.db().clone())
        .id_by_username(username)
        .await
        .unwrap()
        .is_some()
}

#[tokio::test]
async fn a_password_and_its_account_are_saved_together() {
    let f = Fixture::new().await;
    let token = invitation(&f).await;
    let id = AccountId::new();
    let (method, secret) = password_of(&f, id).await;

    let (account, _) = invitations(&f)
        .join_with(&token, NewAccount::person("nina", "Nina"), method)
        .await
        .unwrap();

    assert_eq!(account, id);
    f.clock.advance(time::Duration::seconds(30));
    let code = secret.code_at(f.clock.now_unix());
    let signed_in = f.login().passwords().verify("nina", PASSWORD, &code).await;
    assert_eq!(signed_in.unwrap(), id);
}

#[tokio::test]
async fn a_passkey_and_its_account_are_saved_together() {
    let f = Fixture::new().await;
    let token = invitation(&f).await;
    let passkeys = f.passkeys();
    let (ceremony, options) = passkeys
        .start_sign_up("Nina", "Nina", &token)
        .await
        .unwrap();
    let (_, response) = SoftKey::register(3, &options);
    // Another invitation's page cannot finish it, and nothing exists yet.
    assert!(
        passkeys
            .finish_sign_up(ceremony, "another", &response)
            .await
            .is_err()
    );
    assert!(!exists(&f, "nina").await);
    let (ceremony, options) = passkeys
        .start_sign_up("Nina", "Nina", &token)
        .await
        .unwrap();
    let (mut key, response) = SoftKey::register(3, &options);

    let (new, method) = passkeys
        .finish_sign_up(ceremony, &token, &response)
        .await
        .unwrap();
    let (account, _) = invitations(&f)
        .join_with(&token, new, method)
        .await
        .unwrap();

    let (ceremony, options) = passkeys.start_authentication().await.unwrap();
    let signed_in = passkeys
        .finish_authentication(ceremony, &key.assert(&options))
        .await;
    assert_eq!(signed_in.unwrap(), account);
}

#[tokio::test]
async fn a_taken_username_saves_nothing_and_keeps_the_invitation() {
    let f = Fixture::new().await;
    let token = invitation(&f).await;
    let (method, _) = password_of(&f, AccountId::new()).await;
    let refused = invitations(&f)
        .join_with(&token, NewAccount::person("olga", "Olga"), method)
        .await;

    assert!(matches!(refused, Err(AccountError::UsernameTaken)));
    assert_eq!(count(&f, "core.password_credentials").await, 0);
    assert!(invitations(&f).preview(&token).await.unwrap().is_some());
}

#[tokio::test]
async fn of_two_at_once_one_gets_the_single_use_invitation() {
    let f = Fixture::new().await;
    let token = invitation(&f).await;
    let (one, _) = password_of(&f, AccountId::new()).await;
    let (two, _) = password_of(&f, AccountId::new()).await;
    let service = invitations(&f);

    let (a, b) = tokio::join!(
        service.join_with(&token, NewAccount::person("nina", "Nina"), one),
        service.join_with(&token, NewAccount::person("noor", "Noor"), two),
    );

    assert!(a.is_ok() != b.is_ok(), "exactly one joins");
    assert_eq!(
        usize::from(exists(&f, "nina").await) + usize::from(exists(&f, "noor").await),
        1
    );
    assert_eq!(count(&f, "core.password_credentials").await, 1);
}
