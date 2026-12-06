//! Accounts, households and memberships: creation and their invariants.

pub mod common;

use stube_identity::accounts::{AccountError, AccountKind, Accounts, NewAccount};
use stube_sdk::Role;

use common::Fixture;

fn accounts(fx: &Fixture) -> Accounts {
    Accounts::new(fx.db().clone())
}

#[tokio::test]
async fn creator_becomes_owner() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let alice = accounts
        .create(NewAccount::person("Alice", "Alice Smith"))
        .await
        .unwrap();
    assert_eq!(alice.username, "alice");

    let household = accounts
        .create_household(alice.id, "  Smiths ")
        .await
        .unwrap();

    assert_eq!(household.name, "Smiths");
    assert_eq!(
        accounts.role(household.id, alice.id).await.unwrap(),
        Some(Role::Owner)
    );
    let settings: i64 = {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let n = sqlx::query_scalar(
            "SELECT count(*) FROM core.household_settings WHERE household_id = $1 \
             AND suspended_at IS NULL",
        )
        .bind(household.id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        n
    };
    assert_eq!(settings, 1);
}

#[tokio::test]
async fn creating_household_for_unknown_account_creates_nothing() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);

    let err = accounts
        .create_household(stube_sdk::AccountId::new(), "Ghosts")
        .await
        .unwrap_err();

    assert!(matches!(err, AccountError::NotFound), "{err}");
    let households = stube_db::households::Households::new(fx.db().clone());
    assert_eq!(households.list_active().await.unwrap(), []);
}

#[tokio::test]
async fn duplicate_username_conflicts() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    accounts
        .create(NewAccount::person("alice", "Alice"))
        .await
        .unwrap();

    for taken in ["alice", " ALICE "] {
        let err = accounts
            .create(NewAccount::person(taken, "Another Alice"))
            .await
            .unwrap_err();
        assert!(matches!(err, AccountError::UsernameTaken), "{taken}: {err}");
    }
    let mut tx = fx.db().instance_tx().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.accounts")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn invalid_usernames_are_rejected() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);

    for bad in [
        "",
        "   ",
        "-alice",
        "al ice",
        "alice/x",
        "älice",
        "\u{212A}elvin",
        &"a".repeat(65),
    ] {
        let err = accounts
            .create(NewAccount::person(bad, "X"))
            .await
            .unwrap_err();
        assert!(
            matches!(err, AccountError::InvalidUsername),
            "{bad:?}: {err}"
        );
    }
    for bad in ["", "  ", "a\u{0}b", &"x".repeat(201)] {
        let err = accounts
            .create(NewAccount::person("ok", bad))
            .await
            .unwrap_err();
        assert!(
            matches!(err, AccountError::InvalidDisplayName),
            "{bad:?}: {err}"
        );
    }
}

#[tokio::test]
async fn only_active_people_create_households() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let mut service = NewAccount::person("robot", "Robot");
    service.kind = AccountKind::Service;
    let robot = accounts.create(service).await.unwrap().id;
    let carol = accounts
        .create(NewAccount::person("carol", "Carol"))
        .await
        .unwrap()
        .id;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET status = 'disabled' WHERE id = $1")
        .bind(carol)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for creator in [robot, carol] {
        let err = accounts
            .create_household(creator, "Nope")
            .await
            .unwrap_err();
        assert!(matches!(err, AccountError::Forbidden), "{err}");
    }
    let households = stube_db::households::Households::new(fx.db().clone());
    assert_eq!(households.list_active().await.unwrap(), []);
}

#[tokio::test]
async fn blank_email_is_stored_as_none() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let mut new = NewAccount::person("dave", "Dave");
    new.email = Some("   ".into());
    assert_eq!(accounts.create(new).await.unwrap().email, None);
    let mut new = NewAccount::person("erin", "Erin");
    new.email = Some(" erin@example.org ".into());
    assert_eq!(
        accounts.create(new).await.unwrap().email.as_deref(),
        Some("erin@example.org")
    );
}
