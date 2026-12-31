//! Accounts, households and memberships: creation and their invariants.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use stube_identity::accounts::{AccountError, AccountKind, AccountStatus, Accounts, NewAccount};
use stube_sdk::{AccountId, HouseholdId, Role};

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
        .create_household(AccountId::new(), "Ghosts")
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

/// A household owned by a fresh account, plus the service.
async fn household_with_owner(fx: &Fixture) -> (Accounts, HouseholdId, AccountId) {
    let accounts = accounts(fx);
    let owner = accounts
        .create(NewAccount::person("owner", "Owner"))
        .await
        .unwrap()
        .id;
    let household = accounts.create_household(owner, "Home").await.unwrap().id;
    (accounts, household, owner)
}

/// Adds a fresh account to `household` with `role`.
async fn join(
    accounts: &Accounts,
    household: HouseholdId,
    username: &str,
    role: Role,
) -> AccountId {
    let id = accounts
        .create(NewAccount::person(username, username))
        .await
        .unwrap()
        .id;
    accounts.add_member(household, id, role).await.unwrap();
    id
}

#[tokio::test]
async fn last_owner_cannot_be_demoted_concurrently() {
    let fx = Fixture::new().await;
    let (accounts, household, a) = household_with_owner(&fx).await;
    let b = join(&accounts, household, "second-owner", Role::Owner).await;

    for _ in 0..5 {
        let (ra, rb) = tokio::join!(
            accounts.change_role(household, a, a, Role::Member),
            accounts.change_role(household, b, b, Role::Member),
        );
        let refused = [&ra, &rb]
            .iter()
            .filter(|r| matches!(r, Err(AccountError::LastOwner { .. })))
            .count();
        assert_eq!(refused, 1, "{ra:?} {rb:?}");
        // Restore both owners for the next round.
        let demoted = if ra.is_ok() { a } else { b };
        let still = if ra.is_ok() { b } else { a };
        assert_eq!(
            accounts.role(household, still).await.unwrap(),
            Some(Role::Owner)
        );
        accounts
            .change_role(household, still, demoted, Role::Owner)
            .await
            .unwrap();
    }

    accounts
        .change_role(household, a, b, Role::Member)
        .await
        .unwrap();
    let err = accounts
        .change_role(household, a, a, Role::Admin)
        .await
        .unwrap_err();
    assert!(
        matches!(err, AccountError::LastOwner { household: h } if h == household),
        "{err}"
    );
    assert_eq!(
        accounts.role(household, a).await.unwrap(),
        Some(Role::Owner)
    );
}

#[tokio::test]
async fn last_instance_admin_cannot_disable_self() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let mut admin = NewAccount::person("root", "Root");
    admin.instance_admin = true;
    let root = accounts.create(admin.clone()).await.unwrap().id;

    for err in [
        accounts
            .set_status(root, AccountStatus::Disabled)
            .await
            .unwrap_err(),
        accounts.set_instance_admin(root, false).await.unwrap_err(),
        accounts.delete(root).await.unwrap_err(),
    ] {
        assert!(matches!(err, AccountError::LastInstanceAdmin), "{err}");
    }
    let root_now = accounts.get(root).await.unwrap().unwrap();
    assert!(root_now.instance_admin);
    assert_eq!(root_now.status, AccountStatus::Active);

    // With two active admins, concurrent self-disabling leaves exactly one.
    admin.username = "root2".into();
    let root2 = accounts.create(admin).await.unwrap().id;
    let (r1, r2) = tokio::join!(
        accounts.set_status(root, AccountStatus::Disabled),
        accounts.set_status(root2, AccountStatus::Disabled),
    );
    assert_eq!(
        [&r1, &r2].iter().filter(|r| r.is_ok()).count(),
        1,
        "{r1:?} {r2:?}"
    );

    // A disabled admin does not count and may be removed freely.
    let disabled = if r1.is_ok() { root } else { root2 };
    accounts.set_instance_admin(disabled, false).await.unwrap();
    accounts.delete(disabled).await.unwrap();
    assert_eq!(accounts.get(disabled).await.unwrap(), None);
}

#[tokio::test]
async fn admin_cannot_grant_admin() {
    let fx = Fixture::new().await;
    let (accounts, household, owner) = household_with_owner(&fx).await;
    let admin = join(&accounts, household, "admin", Role::Admin).await;
    let member = join(&accounts, household, "member", Role::Member).await;
    let guest = join(&accounts, household, "guest", Role::Guest).await;

    for (actor, target, role) in [
        (admin, member, Role::Admin),
        (admin, member, Role::Owner),
        (admin, owner, Role::Member),
        (admin, admin, Role::Owner),
        (member, guest, Role::Member),
        (guest, guest, Role::Member),
    ] {
        let err = accounts
            .change_role(household, actor, target, role)
            .await
            .unwrap_err();
        assert!(matches!(err, AccountError::Forbidden), "{role:?}: {err}");
    }
    assert_eq!(
        accounts.role(household, member).await.unwrap(),
        Some(Role::Member)
    );

    accounts
        .change_role(household, admin, member, Role::Guest)
        .await
        .unwrap();
    assert_eq!(
        accounts.role(household, member).await.unwrap(),
        Some(Role::Guest)
    );
    accounts
        .change_role(household, owner, member, Role::Admin)
        .await
        .unwrap();
    assert_eq!(
        accounts.role(household, member).await.unwrap(),
        Some(Role::Admin)
    );

    let stranger = accounts
        .create(NewAccount::person("stranger", "S"))
        .await
        .unwrap()
        .id;
    let err = accounts
        .change_role(household, owner, stranger, Role::Member)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::NotFound), "{err}");
    let err = accounts
        .change_role(household, stranger, member, Role::Guest)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");
}

#[tokio::test]
async fn deleting_last_owner_names_the_household() {
    let fx = Fixture::new().await;
    let (accounts, household, owner) = household_with_owner(&fx).await;

    let err = accounts.delete(owner).await.unwrap_err();

    assert!(
        matches!(err, AccountError::LastOwner { household: h } if h == household),
        "{err}"
    );
    // The words reach people in apps and tools, so no ID is in them.
    assert_eq!(
        err.to_string(),
        "the household would have no owner left: make someone else an owner first"
    );
    assert!(accounts.get(owner).await.unwrap().is_some());
}

/// The join-block reason recorded for `account` in `household`.
async fn join_block(fx: &Fixture, household: HouseholdId, account: AccountId) -> Option<String> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let reason = sqlx::query_scalar(
        "SELECT reason FROM core.join_blocks WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    reason
}

#[tokio::test]
async fn leaving_creates_join_block() {
    let fx = Fixture::new().await;
    let (accounts, household, owner) = household_with_owner(&fx).await;
    let admin = join(&accounts, household, "admin", Role::Admin).await;
    let member = join(&accounts, household, "member", Role::Member).await;
    let guest = join(&accounts, household, "guest", Role::Guest).await;

    accounts
        .remove_member(household, member, member)
        .await
        .unwrap();
    assert_eq!(accounts.role(household, member).await.unwrap(), None);
    assert_eq!(
        join_block(&fx, household, member).await.as_deref(),
        Some("left")
    );

    let err = accounts
        .remove_member(household, guest, admin)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");
    accounts
        .remove_member(household, admin, guest)
        .await
        .unwrap();
    assert_eq!(
        join_block(&fx, household, guest).await.as_deref(),
        Some("removed")
    );

    let err = accounts
        .remove_member(household, admin, owner)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");
    let err = accounts
        .remove_member(household, owner, owner)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::LastOwner { .. }), "{err}");
    assert_eq!(join_block(&fx, household, owner).await, None);

    // Rejoining is the invitation's business; the block stays a record.
    accounts
        .add_member(household, member, Role::Member)
        .await
        .unwrap();
    accounts
        .remove_member(household, owner, member)
        .await
        .unwrap();
    assert_eq!(
        join_block(&fx, household, member).await.as_deref(),
        Some("removed")
    );
}

#[tokio::test]
async fn add_member_refuses_disabled_and_misused_service_accounts() {
    let fx = Fixture::new().await;
    let (accounts, home, owner) = household_with_owner(&fx).await;
    let other = accounts.create_household(owner, "Other").await.unwrap().id;
    let mut service = NewAccount::person("robot", "Robot");
    service.kind = AccountKind::Service;
    let robot = accounts.create(service).await.unwrap().id;

    for role in [Role::Owner, Role::Admin] {
        let err = accounts.add_member(home, robot, role).await.unwrap_err();
        assert!(matches!(err, AccountError::Forbidden), "{role:?}: {err}");
    }
    accounts
        .add_member(home, robot, Role::Member)
        .await
        .unwrap();
    let err = accounts
        .add_member(other, robot, Role::Guest)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");

    let carol = accounts
        .create(NewAccount::person("carol", "Carol"))
        .await
        .unwrap()
        .id;
    accounts
        .set_status(carol, AccountStatus::Disabled)
        .await
        .unwrap();
    let err = accounts
        .add_member(home, carol, Role::Member)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");
}

#[tokio::test]
async fn disabled_owner_cannot_change_roles() {
    let fx = Fixture::new().await;
    let (accounts, household, owner) = household_with_owner(&fx).await;
    let member = join(&accounts, household, "member", Role::Member).await;
    accounts
        .set_status(owner, AccountStatus::Disabled)
        .await
        .unwrap();

    let err = accounts
        .change_role(household, owner, member, Role::Admin)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");
    let err = accounts
        .remove_member(household, owner, member)
        .await
        .unwrap_err();
    assert!(matches!(err, AccountError::Forbidden), "{err}");
}

#[tokio::test]
async fn deletion_racing_household_creation_leaves_no_ownerless_household() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    for round in 0..10 {
        let x = accounts
            .create(NewAccount::person(&format!("x{round}"), "X"))
            .await
            .unwrap()
            .id;
        let (deleted, created) =
            tokio::join!(accounts.delete(x), accounts.create_household(x, "Raced"));
        // Either order is fine; a committed household must keep its owner.
        if let Ok(household) = created {
            assert!(
                deleted.is_err(),
                "deleted the only owner of {}",
                household.id
            );
            assert_eq!(
                accounts.role(household.id, x).await.unwrap(),
                Some(Role::Owner)
            );
        } else {
            deleted.unwrap();
        }
    }
}

#[tokio::test]
async fn a_service_owner_does_not_keep_the_last_person_owner() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let alice = accounts
        .create(NewAccount::person("alice", "Alice Smith"))
        .await
        .unwrap();
    let household = accounts.create_household(alice.id, "Home").await.unwrap();
    // A service account that somehow holds `owner` is not a person who can take over.
    let service = AccountId::new();
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'service', $2, $2, now())",
    )
    .bind(service)
    .bind(format!("service-{}", service.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'owner', now())",
    )
    .bind(household.id)
    .bind(service)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let error = accounts.delete(alice.id).await.unwrap_err();

    assert!(
        matches!(error, AccountError::LastOwner { household: h } if h == household.id),
        "{error}"
    );
}

#[tokio::test]
async fn a_disabled_owner_does_not_block_demoting_another_owner() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let alice = accounts
        .create(NewAccount::person("alice", "Alice Smith"))
        .await
        .unwrap();
    let bob = accounts
        .create(NewAccount::person("bob", "Bob Smith"))
        .await
        .unwrap();
    let household = accounts.create_household(alice.id, "Home").await.unwrap();
    accounts
        .add_member(household.id, bob.id, Role::Owner)
        .await
        .unwrap();
    accounts
        .set_status(bob.id, AccountStatus::Disabled)
        .await
        .unwrap();

    // A disabled owner cannot take over, so demoting it must not need a third owner.
    accounts
        .change_role(household.id, alice.id, bob.id, Role::Member)
        .await
        .unwrap();
    assert_eq!(
        accounts.role(household.id, bob.id).await.unwrap(),
        Some(Role::Member)
    );
    // The sole active owner still cannot leave.
    let refused = accounts
        .change_role(household.id, alice.id, alice.id, Role::Member)
        .await
        .unwrap_err();
    assert!(
        matches!(refused, AccountError::LastOwner { household: h } if h == household.id),
        "{refused}"
    );
}

#[tokio::test]
async fn a_disabled_sole_owner_cannot_be_deleted() {
    let fx = Fixture::new().await;
    let accounts = accounts(&fx);
    let alice = accounts
        .create(NewAccount::person("alice", "Alice Smith"))
        .await
        .unwrap();
    let household = accounts.create_household(alice.id, "Home").await.unwrap();
    accounts
        .set_status(alice.id, AccountStatus::Disabled)
        .await
        .unwrap();

    // A disabled owner still has to be replaced before it can be deleted.
    let error = accounts.delete(alice.id).await.unwrap_err();

    assert!(
        matches!(error, AccountError::LastOwner { household: h } if h == household.id),
        "{error}"
    );
}
