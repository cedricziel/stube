//! A migrated test database with households, accounts and memberships.

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

/// A database with the `core/db`, `core/identity` and `core/authz` migrations.
pub(crate) struct Fixture {
    pub(crate) test_db: TestDb,
}

impl Fixture {
    pub(crate) async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        Self { test_db }
    }

    pub(crate) fn db(&self) -> &stube_db::Db {
        self.test_db.db()
    }

    pub(crate) async fn household(&self, name: &str) -> HouseholdId {
        Households::new(self.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    /// A principal with a fresh account and a membership row with `role` in `h`.
    pub(crate) async fn member(&self, h: HouseholdId, role: &str) -> stube_sdk::Principal {
        let p = user(h, role);
        let account = p.account_id().unwrap().uuid();
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, 'Test', now())",
        )
        .bind(account)
        .bind(format!("u{}", account.simple()))
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(h)
        .bind(account)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        p
    }

    /// A household transaction on the core tables.
    pub(crate) async fn tx(&self, household: HouseholdId) -> HouseholdTx {
        ModuleTxSource::new(self.db().clone(), "core")
            .unwrap()
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap()
    }
}

/// The core built-ins plus the design D2 folder and a note whose `commenter`
/// relation no visibility permission reads.
pub(crate) fn test_schema() -> crate::CompiledSchema {
    use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};

    let files = [
        AuthzTypeDef::new("folder")
            .relation("parent", [S::type_("files/folder")])
            .structural_relation("parent")
            .relation("owner", [S::ACCOUNT])
            .relation("editor", S::SHAREES)
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("edit", ["owner", "editor", "parent->edit"])
            .permission("view", ["viewer", "edit", "parent->view"])
            .permission("delete", ["owner", "parent->delete"])
            .permission("share", ["owner", "parent->share", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit"),
        AuthzTypeDef::new("note")
            .relation("folder", [S::type_("files/folder")])
            .relation("commenter", [S::ACCOUNT])
            .permission("view", ["folder->view"])
            .permission("comment", ["commenter", "folder->edit"])
            .permission("manage", ["folder->share"])
            .visibility("view"),
    ];
    let core = crate::builtins::builtins();
    crate::schema::compile(
        core.iter()
            .map(|d| (stube_sdk::CORE_ID, d))
            .chain(files.iter().map(|d| ("files", d))),
    )
    .unwrap()
}

/// A user principal of `household` with `role` and a fresh account.
pub(crate) fn user(household: HouseholdId, role: &str) -> stube_sdk::Principal {
    use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};

    let role = match role {
        "owner" => Role::Owner,
        "admin" => Role::Admin,
        "guest" => Role::Guest,
        _ => Role::Member,
    };
    stube_sdk::Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_account_id(stube_sdk::AccountId::new())
        .with_household_id(household)
        .with_membership_role(role)
}

/// A link principal of `household` for a fresh link.
pub(crate) fn link_principal(household: HouseholdId) -> stube_sdk::Principal {
    let link: stube_sdk::GlobalId = format!("stube:core:link:{}", uuid::Uuid::now_v7())
        .parse()
        .unwrap();
    stube_sdk::Principal::mint_link(
        link,
        household,
        stube_sdk::principal::Jti::new("link"),
        stube_sdk::principal::Scopes::default(),
    )
}

/// A stand-in for the gateway's sealed cursors (R30): a readable cursor bound to the
/// principal, operation and query, refused for any other.
#[derive(Debug, Default)]
pub(crate) struct TestCursors;

impl TestCursors {
    fn binding(principal: &stube_sdk::Principal, op: &str, query_fp: [u8; 32]) -> String {
        format!(
            "{:?}|{:?}|{:?}|{op}|{query_fp:?}",
            principal.account_id(),
            principal.link_id(),
            principal.household_id(),
        )
    }
}

impl stube_sdk::Cursors for TestCursors {
    fn seal(
        &self,
        principal: &stube_sdk::Principal,
        op: &str,
        query_fp: [u8; 32],
        keyset: &serde_json::Value,
    ) -> Result<String, stube_sdk::Problem> {
        Ok(serde_json::json!({ "bound": Self::binding(principal, op, query_fp), "keyset": keyset })
            .to_string())
    }

    fn open(
        &self,
        principal: &stube_sdk::Principal,
        op: &str,
        query_fp: [u8; 32],
        cursor: &str,
    ) -> Result<serde_json::Value, stube_sdk::Problem> {
        let refused = || {
            stube_sdk::Problem::validation([stube_sdk::FieldError::new(
                "/cursor",
                "the cursor is not valid for this request",
            )])
        };
        let mut sealed: serde_json::Value = serde_json::from_str(cursor).map_err(|_| refused())?;
        if sealed["bound"] != Self::binding(principal, op, query_fp).as_str() {
            return Err(refused());
        }
        Ok(sealed["keyset"].take())
    }
}
