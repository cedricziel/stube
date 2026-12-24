//! The membership events identity writes to the outbox, in the transaction that changes
//! the membership (task 27.1, membership part).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use serde_json::{Value, json};
use stube_identity::accounts::{AccountKind, Accounts, NewAccount};
use stube_identity::service_accounts::ServiceAccounts;
use stube_sdk::{AccountId, HouseholdId, Role};

use common::Fixture;

fn new_robot() -> NewAccount {
    let mut robot = NewAccount::person("robot", "Robot");
    robot.kind = AccountKind::Service;
    robot
}

/// A person in a new household of `owner`'s, as `member`.
async fn person(accounts: &Accounts, name: &str) -> AccountId {
    accounts
        .create(NewAccount::person(name, name))
        .await
        .unwrap()
        .id
}

async fn household(accounts: &Accounts, owner: AccountId) -> HouseholdId {
    accounts.create_household(owner, "Home").await.unwrap().id
}

/// Every event in the outbox: its household, type, subject and data, oldest first.
async fn events(fx: &Fixture) -> Vec<(HouseholdId, String, String, Value)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<(HouseholdId, String, String, Value)> = sqlx::query_as(
        "SELECT household_id, type, subject, envelope->'data' FROM core.events ORDER BY seq",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

/// [`events`] without the arrivals, for the tests about what happens to a member later.
async fn changes(fx: &Fixture) -> Vec<(HouseholdId, String, String, Value)> {
    let mut all = events(fx).await;
    all.retain(|(_, type_, ..)| type_ != "dev.stube.core.membership.created");
    all
}

fn membership(
    household: HouseholdId,
    change: &str,
    account: AccountId,
    role: &str,
) -> (HouseholdId, String, String, Value) {
    let id = format!("stube:core:account:{}", account.uuid());
    (
        household,
        format!("dev.stube.core.membership.{change}"),
        id.clone(),
        json!({"account": id, "role": role}),
    )
}

#[tokio::test]
async fn role_change_and_removal_emit_one_event_each() {
    let fx = Fixture::new().await;
    let accounts = Accounts::new(fx.db().clone());
    let (alice, bob) = (
        person(&accounts, "alice").await,
        person(&accounts, "bob").await,
    );
    let home = household(&accounts, alice).await;
    accounts.add_member(home, bob, Role::Member).await.unwrap();

    // The same role again changes nothing and says nothing.
    accounts
        .change_role(home, alice, bob, Role::Member)
        .await
        .unwrap();
    accounts
        .change_role(home, alice, bob, Role::Guest)
        .await
        .unwrap();
    accounts.remove_member(home, bob, bob).await.unwrap();

    assert_eq!(
        changes(&fx).await,
        [
            membership(home, "updated", bob, "guest"),
            membership(home, "removed", bob, "guest"),
        ]
    );
}

#[tokio::test]
async fn account_deletion_emits_removed_per_household() {
    let fx = Fixture::new().await;
    let accounts = Accounts::new(fx.db().clone());
    let (alice, bea, carl) = (
        person(&accounts, "alice").await,
        person(&accounts, "bea").await,
        person(&accounts, "carl").await,
    );
    let (a, b) = (
        household(&accounts, alice).await,
        household(&accounts, bea).await,
    );
    accounts.add_member(a, carl, Role::Member).await.unwrap();
    accounts.add_member(b, carl, Role::Admin).await.unwrap();

    accounts.delete(carl).await.unwrap();

    let mut got = changes(&fx).await;
    got.retain(|(_, type_, ..)| type_ != "dev.stube.core.account.deleted");
    got.sort_by_key(|(household, ..)| household.uuid());
    let mut expected = [
        membership(a, "removed", carl, "member"),
        membership(b, "removed", carl, "admin"),
    ];
    expected.sort_by_key(|(household, ..)| household.uuid());
    assert_eq!(got, expected);
}

#[tokio::test]
async fn deleting_a_service_account_emits_removed() {
    let fx = Fixture::new().await;
    let accounts = Accounts::new(fx.db().clone());
    let alice = person(&accounts, "alice").await;
    let home = household(&accounts, alice).await;
    let robot = accounts.create(new_robot()).await.unwrap().id;
    accounts.add_member(home, robot, Role::Guest).await.unwrap();

    ServiceAccounts::new(fx.db().clone())
        .delete(home, robot)
        .await
        .unwrap();

    assert_eq!(
        changes(&fx).await,
        [
            membership(home, "removed", robot, "guest"),
            deleted(home, robot),
        ]
    );
}

#[tokio::test]
async fn rolled_back_removal_emits_nothing() {
    let fx = Fixture::new().await;
    let accounts = Accounts::new(fx.db().clone());
    let (alice, bob) = (
        person(&accounts, "alice").await,
        person(&accounts, "bob").await,
    );
    let home = household(&accounts, alice).await;
    accounts.add_member(home, bob, Role::Member).await.unwrap();
    // A step of the removal after the membership is gone fails.
    let mut tx = fx.db().instance_tx().await.unwrap();
    for statement in [
        "CREATE FUNCTION core.refuse() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'refused'; END $$",
        "CREATE TRIGGER refuse BEFORE INSERT ON core.join_blocks \
         FOR EACH ROW EXECUTE FUNCTION core.refuse()",
    ] {
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
    }
    tx.commit().await.unwrap();

    accounts.remove_member(home, alice, bob).await.unwrap_err();

    assert_eq!(changes(&fx).await, []);
    assert_eq!(accounts.role(home, bob).await.unwrap(), Some(Role::Member));
}

fn deleted(household: HouseholdId, account: AccountId) -> (HouseholdId, String, String, Value) {
    let id = format!("stube:core:account:{}", account.uuid());
    (
        household,
        "dev.stube.core.account.deleted".to_owned(),
        id.clone(),
        json!({"account": id}),
    )
}

#[tokio::test]
async fn joining_emits_membership_created() {
    let fx = Fixture::new().await;
    let accounts = Accounts::new(fx.db().clone());
    let (alice, bob) = (
        person(&accounts, "alice").await,
        person(&accounts, "bob").await,
    );
    let home = household(&accounts, alice).await;
    accounts.add_member(home, bob, Role::Member).await.unwrap();

    assert_eq!(
        events(&fx).await,
        [
            membership(home, "created", alice, "owner"),
            membership(home, "created", bob, "member"),
        ]
    );
}

/// A household the person has left keeps things of theirs, so it has to hear that the
/// account is gone for good.
#[tokio::test]
async fn account_deletion_is_told_to_former_households_too() {
    let fx = Fixture::new().await;
    let accounts = Accounts::new(fx.db().clone());
    let (alice, bea, carl) = (
        person(&accounts, "alice").await,
        person(&accounts, "bea").await,
        person(&accounts, "carl").await,
    );
    let (a, b) = (
        household(&accounts, alice).await,
        household(&accounts, bea).await,
    );
    accounts.add_member(a, carl, Role::Member).await.unwrap();
    accounts.add_member(b, carl, Role::Member).await.unwrap();
    accounts.remove_member(a, carl, carl).await.unwrap();

    accounts.delete(carl).await.unwrap();

    let mut got = events(&fx).await;
    got.retain(|(_, type_, ..)| type_ == "dev.stube.core.account.deleted");
    got.sort_by_key(|(household, ..)| household.uuid());
    let mut expected = [deleted(a, carl), deleted(b, carl)];
    expected.sort_by_key(|(household, ..)| household.uuid());
    assert_eq!(got, expected);
}
