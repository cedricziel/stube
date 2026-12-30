//! The household's search language (search-and-activity D4, D8): read with `view`, write
//! with `manage`, and a write starts a reindex run.

use http::StatusCode;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::{ObjectRef, Principal, PrincipalKind, TxScope, TxSource as _};

use crate::index::SearchService;
use crate::language;

/// The household's search settings, as the settings route returns them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Settings {
    /// The language name, one of [`language::LANGUAGES`].
    pub language: String,
}

/// The language a caller named is not one Stube advertises.
const UNSUPPORTED_LANGUAGE: &str = "unsupported-language";

impl SearchService {
    /// The household's search language (D8). Needs `view` on the household; a share-link
    /// principal is refused.
    ///
    /// # Errors
    ///
    /// `forbidden` for a share-link principal or without `view`, `household-required`
    /// for a token without a household, and `internal` when the database fails.
    pub async fn settings(&self, principal: &Principal) -> Result<Settings, Problem> {
        refuse_link(principal)?;
        let scope = TxScope::from_principal(principal)?;
        let mut tx = self.begin(&scope).await?;
        if !self
            .permission(&mut tx, principal, "view", scope.household())
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let language = crate::query::household_language(&mut tx)
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        Ok(Settings { language })
    }

    /// Sets the household's search language and marks its documents for reindexing
    /// (D4, D8). Needs `manage` on the household; a share-link principal is refused.
    ///
    /// The generation the drain stamps moves past the one every indexed document
    /// carries, which is what the reindex sweep ends on. The settings update and durable
    /// run enqueue share one transaction so a generation cannot advance without work
    /// scheduled to rebuild the index.
    ///
    /// # Errors
    ///
    /// `forbidden` for a share-link principal, without `manage`, or for a principal with
    /// no account to record as the requester; `household-required` for a token without a
    /// household; `search:unsupported-language` for a language Stube does not advertise;
    /// and `internal` when the database fails.
    pub async fn put_settings(
        &self,
        principal: &Principal,
        language: &str,
    ) -> Result<Settings, Problem> {
        refuse_link(principal)?;
        let language = language::parse(language).ok_or_else(|| {
            Problem::module(
                "search",
                UNSUPPORTED_LANGUAGE,
                StatusCode::BAD_REQUEST,
                "Unsupported language",
            )
        })?;
        let scope = TxScope::from_principal(principal)?;
        // A reindex is always requested by an account; a credential that carries none
        // (an app password issued against nobody) has no business here.
        if principal.account_id().is_none() {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let mut tx = self.begin(&scope).await?;
        if !self
            .permission(&mut tx, principal, "manage", scope.household())
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        // Bump the generation the drain stamps so the final sweep removes documents
        // that the source scan did not resubmit. The default is 1, so a household that
        // never chose a language moves to 2 on its first reindex.
        let generation: i64 = sqlx::query_scalar(
            "INSERT INTO core.search_settings (household_id, lang, generation) \
             VALUES ($1, $2::regconfig, 2) \
             ON CONFLICT (household_id) DO UPDATE \
                SET lang = EXCLUDED.lang, \
                    generation = core.search_settings.generation + 1, \
                    updated_at = now() \
             RETURNING generation",
        )
        .bind(scope.household().uuid())
        .bind(language)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let requester = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        self.enqueue_reindex(&mut tx, requester.uuid(), generation, None)
            .await?;
        tx.commit().await?;
        Ok(Settings {
            language: language.to_owned(),
        })
    }

    /// A transaction of `scope`.
    async fn begin(&self, scope: &TxScope) -> Result<stube_sdk::HouseholdTx, Problem> {
        self.tx_source.begin(scope).await
    }

    /// Whether `principal` holds `permission` on the household, in `tx`.
    pub(crate) async fn permission(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        principal: &Principal,
        permission: &str,
        household: stube_sdk::HouseholdId,
    ) -> Result<bool, Problem> {
        let object = ObjectRef::new("core/household", household.uuid());
        self.authz
            .check(tx, principal, permission, &object)
            .await
            .map_err(|error| Problem::internal(&error))
    }
}

/// Refuses a share-link principal: search settings are a household member's, never a
/// link's (D8).
fn refuse_link(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_db::Db;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_sdk::contributions::{self, AllContributions, Validators};
    use stube_sdk::jobs::{JobHandler, JobKind, JobOutcome};
    use stube_sdk::{
        AccountId, BoxFuture, Contributions, HouseholdId, Manifest, Module, ModuleError,
        ModulesConfig, Principal, Registry, Scopes, SharedMetrics, TxScope,
    };

    use super::*;
    use crate::config::SearchConfig;
    use crate::testing::Grants;

    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(
            &self,
            _ctx: stube_sdk::jobs::JobCtx,
            _payload: String,
        ) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    const NOTE: &str = "notes/note";

    /// A module that declares the `notes/note` search source, so the service builds.
    struct Notes;

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(&[stube_sdk::Capability::Search])
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                stube_sdk::search::SearchSource::new(NOTE, Arc::new(NoDocuments))
                    .space(stube_sdk::search::EmbeddingSpace::new("clip", 4, 0.3)),
            );
            Ok(())
        }
    }

    /// A source no test pages.
    struct NoDocuments;

    impl stube_sdk::search::DocumentSource for NoDocuments {
        fn page<'a>(
            &'a self,
            _scope: &'a TxScope,
            _cursor: Option<String>,
        ) -> BoxFuture<'a, Result<stube_sdk::search::DocumentPage, Problem>> {
            Box::pin(async { Ok(stube_sdk::search::DocumentPage::new(Vec::new(), None)) })
        }
    }

    fn contributions() -> AllContributions {
        let mut registry = Registry::default();
        registry.provide(stube_sdk::Capability::Search);
        registry.register(Box::new(Notes)).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        contributions::collect(&order, &Validators::new())
            .unwrap()
            .contributions
    }

    struct Fixture {
        test_db: TestDb,
        household: HouseholdId,
    }

    impl Fixture {
        /// The service, granting `permissions` on the household.
        fn service(&self, permissions: &[&'static str]) -> SearchService {
            let contributions = contributions();
            let mut kinds = KindRegistry::default();
            kinds.register(
                stube_sdk::CORE_ID,
                JobKind::new(crate::reindex::RUN_JOB, Arc::new(Noop)),
            );
            SearchService::new(
                self.test_db.db().clone(),
                Arc::new(kinds),
                &contributions,
                &SharedMetrics::default(),
                &SearchConfig::default(),
                Arc::new(Grants::allowing(permissions)),
                Arc::new(crate::testing::EnabledModules::for_sources(&contributions)),
            )
        }

        fn db(&self) -> &Db {
            self.test_db.db()
        }

        async fn new() -> Self {
            let test_db = TestDb::with_max_connections(5).await.unwrap();
            migrate(
                test_db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_jobs::migrations(),
                    crate::migrations(),
                ],
            )
            .await
            .unwrap();
            let household = Households::new(test_db.db().clone())
                .create("home")
                .await
                .unwrap()
                .id;
            Self { test_db, household }
        }

        fn member(&self) -> Principal {
            Principal::mint(
                PrincipalKind::User,
                stube_sdk::Jti::new("test"),
                Scopes::default(),
            )
            .with_account_id(AccountId::new())
            .with_household_id(self.household)
            .with_membership_role(stube_sdk::Role::Member)
        }

        fn admin(&self) -> Principal {
            self.member().with_membership_role(stube_sdk::Role::Owner)
        }

        /// A transaction of the household, the only scope in which RLS shows its rows.
        async fn begin(&self) -> stube_sdk::HouseholdTx {
            stube_db::ModuleTxSource::core(self.db().clone())
                .begin(&TxScope::for_job(self.household, "test"))
                .await
                .unwrap()
        }

        /// `(lang, generation)` of the household's settings row.
        async fn stored(&self) -> Option<(String, i64)> {
            let mut tx = self.begin().await;
            let row = sqlx::query_as("SELECT lang::text, generation FROM core.search_settings")
                .fetch_optional(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            row
        }

        /// The reindex runs as `(state, generation)`.
        async fn runs(&self) -> Vec<(String, i64)> {
            let mut tx = self.begin().await;
            let runs = sqlx::query_as(
                "SELECT state, generation FROM core.search_reindex_runs ORDER BY created_at",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            runs
        }
    }

    #[tokio::test]
    async fn unknown_language_is_unsupported_language_problem() {
        let fx = Fixture::new().await;
        let error = fx
            .service(&["view", "manage"])
            .put_settings(&fx.admin(), "klingon")
            .await
            .unwrap_err();

        assert_eq!(error.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            error.type_uri(),
            "urn:stube:problem:search:unsupported-language"
        );
        assert_eq!(fx.stored().await, None);
    }

    #[tokio::test]
    async fn member_cannot_change_language() {
        let fx = Fixture::new().await;
        let service = fx.service(&["view"]);
        let error = service
            .put_settings(&fx.member(), "german")
            .await
            .unwrap_err();

        assert_eq!(error.status(), StatusCode::FORBIDDEN);
        assert_eq!(error.type_uri(), "urn:stube:problem:forbidden");
        assert_eq!(fx.stored().await, None);
    }

    #[tokio::test]
    async fn changing_language_starts_reindex() {
        let fx = Fixture::new().await;
        let service = fx.service(&["view", "manage"]);

        let settings = service.put_settings(&fx.admin(), "german").await.unwrap();

        assert_eq!(settings.language, "german");
        assert_eq!(
            fx.stored().await,
            Some(("german".to_owned(), 2)),
            "the generation the drain stamps moves past the schema's default of 1"
        );
        assert_eq!(
            fx.runs().await,
            [("queued".to_owned(), 2)],
            "changing the language persists a reindex run at its new generation"
        );

        // Reading it back needs `view` only.
        assert_eq!(service.settings(&fx.member()).await.unwrap(), settings);
    }

    #[tokio::test]
    async fn link_cannot_read_or_change_the_language() {
        let fx = Fixture::new().await;
        let service = fx.service(&["view", "manage"]);
        let link = stube_sdk::Principal::mint_link(
            stube_sdk::GlobalId::from_parts("core", "search", fx.household.uuid()).unwrap(),
            fx.household,
            stube_sdk::Jti::new("share"),
            Scopes::default(),
        );

        for error in [
            service.settings(&link).await.unwrap_err(),
            service.put_settings(&link, "german").await.unwrap_err(),
        ] {
            assert_eq!(error.status(), StatusCode::FORBIDDEN);
            assert_eq!(error.type_uri(), "urn:stube:problem:forbidden");
        }
        assert_eq!(fx.stored().await, None);
    }
}
