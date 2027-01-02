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
        Self::with_max_connections(5).await
    }

    pub(crate) async fn with_max_connections(connections: u32) -> Self {
        let test_db = TestDb::with_max_connections(connections).await.unwrap();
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

    /// Stores that the household turned `module` off, which [`Modules`] does not see:
    /// the view a request admitted before the change still has.
    pub(crate) async fn turn_off(&self, household: HouseholdId, module: &str) {
        let mut tx = self.tx(household).await;
        sqlx::query(
            "INSERT INTO core.household_modules (household_id, module_id, enabled) \
             VALUES ($1, $2, false)",
        )
        .bind(household)
        .bind(module)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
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
            .relation("uploader", [S::LINK])
            .permission("submit", ["edit", "uploader"])
            .share_role("uploader", "submit")
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("edit", ["owner", "editor", "parent->edit"])
            .permission("view", ["viewer", "edit", "parent->view"])
            .permission("delete", ["owner", "parent->delete"])
            .permission("share", ["owner", "parent->share", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit")
            .leavable(),
        AuthzTypeDef::new("note")
            .relation("folder", [S::type_("files/folder")])
            .relation("commenter", [S::ACCOUNT])
            .permission("view", ["folder->view"])
            .permission("comment", ["commenter", "folder->edit"])
            .permission("manage", ["folder->share"])
            .visibility("view"),
        AuthzTypeDef::new("shelf")
            .relation("owner", [S::ACCOUNT])
            .relation("viewer", [S::ACCOUNT, S::HOUSEHOLD_EDIT])
            .members_only_relation("viewer")
            .permission("view", ["viewer", "owner"])
            .permission("share", ["owner"])
            .visibility("view")
            .share_role("viewer", "view"),
        // `peek` is a role only a link may hold.
        AuthzTypeDef::new("print")
            .relation("owner", [S::ACCOUNT])
            .relation("peeker", [S::LINK])
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("view", ["viewer", "peeker", "owner"])
            .permission("share", ["owner"])
            .visibility("view")
            .share_role("viewer", "view")
            .link_share_role("peeker", "view"),
        AuthzTypeDef::new("book")
            .relation("shelf", [S::type_("files/shelf")])
            .permission("view", ["shelf->view"])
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

/// The core's context over `fx`'s database, with `disabled` modules off.
pub(crate) fn context(fx: &Fixture, disabled: &[&'static str]) -> stube_sdk::ModuleCtx {
    context_over(fx, std::sync::Arc::new(Modules(disabled.to_vec())))
}

/// [`context`] with these module switches.
pub(crate) fn context_over(
    fx: &Fixture,
    modules: std::sync::Arc<dyn stube_sdk::household_modules::HouseholdModules>,
) -> stube_sdk::ModuleCtx {
    use std::sync::Arc;

    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
    use stube_sdk::{Capability, Manifest, SharedMetrics};

    let manifest = Manifest::new(stube_sdk::CORE_ID, "0.0.0")
        .contract("^1")
        .capabilities(&[Capability::Db]);
    let source: Arc<dyn TxSource> =
        Arc::new(ModuleTxSource::new(fx.db().clone(), stube_sdk::CORE_ID).unwrap());
    ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(stube_sdk::CORE_ID, Arc::new(SharedMetrics::default())),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(modules)
    .cursors(Arc::new(TestCursors))
    .tx_source(source)
    .build()
    .unwrap()
}

/// The server's module switches as the pool sees them: every answer takes a connection.
/// Every module is on.
pub(crate) struct ReadingModules(pub(crate) stube_db::Db);

impl stube_sdk::household_modules::HouseholdModules for ReadingModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<bool, stube_sdk::Problem>> {
        unreachable!()
    }

    fn enabled_set(
        &self,
        _: HouseholdId,
    ) -> stube_sdk::BoxFuture<'_, Result<std::collections::BTreeSet<String>, stube_sdk::Problem>>
    {
        Box::pin(async move {
            let tx = self.0.instance_tx().await;
            tx.map_err(|error| stube_sdk::Problem::internal(&error))?;
            Ok(["files".to_owned()].into())
        })
    }
}

/// The household's modules: everything on unless listed.
pub(crate) struct Modules(pub(crate) Vec<&'static str>);

impl stube_sdk::household_modules::HouseholdModules for Modules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> stube_sdk::BoxFuture<'a, Result<bool, stube_sdk::Problem>> {
        Box::pin(async move { Ok(!self.0.contains(&module)) })
    }

    fn enabled_set(
        &self,
        _: HouseholdId,
    ) -> stube_sdk::BoxFuture<'_, Result<std::collections::BTreeSet<String>, stube_sdk::Problem>>
    {
        Box::pin(async move {
            Ok(["core", "files", "photos", "notes", "archive"]
                .into_iter()
                .filter(|module| !self.0.contains(module))
                .map(str::to_owned)
                .collect())
        })
    }
}

/// A sealer that refuses everything; tests do not seal through it.
pub(crate) struct NoSealer;

impl stube_sdk::sealer::KeyOps for NoSealer {
    fn seal(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, stube_sdk::sealer::SealError> {
        Err(stube_sdk::sealer::SealError::Failed)
    }
    fn open(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, stube_sdk::sealer::SealError> {
        Err(stube_sdk::sealer::SealError::Invalid)
    }
    fn mac(&self, _: &[u8]) -> Vec<u8> {
        Vec::new()
    }
    fn verify_mac(&self, _: &[u8], _: &[u8]) -> bool {
        false
    }
}

impl stube_sdk::sealer::Sealer for NoSealer {
    fn seal(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, stube_sdk::sealer::SealError> {
        Err(stube_sdk::sealer::SealError::Failed)
    }
    fn open(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, stube_sdk::sealer::SealError> {
        Err(stube_sdk::sealer::SealError::Invalid)
    }
    fn derive(&self, _: &str, _: &[u8]) -> stube_sdk::sealer::DerivedKey {
        stube_sdk::sealer::DerivedKey::new(std::sync::Arc::new(Self))
    }
}
