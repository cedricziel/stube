//! Shared fixtures for the identity integration tests. Each test binary
//! declares it `pub mod common;`, so helpers one binary leaves unused are
//! not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

pub mod api;
pub mod authenticator;
pub mod consent;
pub mod device;
pub mod log;
pub mod oauth;
pub mod qr;
pub mod upstream;
pub mod watch;

use std::sync::Arc;

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_db::{InstanceTx, ModuleTxSource};
use stube_identity::authn::login::Login;
use stube_identity::authn::passkey::Passkeys;
use stube_identity::authn::password::Passwords;
use stube_identity::authn::recovery::RecoveryCodes;
use stube_identity::authn::session::Sessions;
use stube_identity::bootstrap::Bootstrap;
use stube_identity::clock::ManualClock;
use stube_identity::pages::{PageServices, Pages, PagesConfig};
use stube_sdk::sealer::Sealer;
use stube_sdk::{AccountId, HouseholdId};

/// A test database with the `core/db` and `core/identity` migrations.
pub struct Fixture {
    /// The database.
    pub test_db: TestDb,
    /// The master key ring the sealer uses.
    pub keys: KeyRing,
    /// The key file text of [`Self::keys`].
    pub keys_text: zeroize::Zeroizing<String>,
    /// A sealer under [`Self::keys`].
    pub sealer: Arc<dyn Sealer>,
    /// A clock the test moves by hand.
    pub clock: Arc<ManualClock>,
    /// The server's data directory.
    pub data_dir: tempfile::TempDir,
    /// The consent extensions of `/mcp` the authorization pages and the token
    /// endpoint of this fixture consult; none until a test attaches one.
    pub consent: stube_identity::oauth::consent::ConsentExtensions,
    /// What [`Self::db`] answers after [`Self::narrow`].
    narrow: Option<stube_db::Db>,
}

impl std::fmt::Debug for Fixture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fixture").finish_non_exhaustive()
    }
}

/// Waits until another transaction on the database of `tx` is blocked on a
/// lock, and fails the test after ten seconds.
pub async fn wait_for_lock(tx: &mut InstanceTx) {
    let blocked = async {
        loop {
            // A transaction keeps the activity it saw first.
            sqlx::query("SELECT pg_stat_clear_snapshot()")
                .execute(tx.conn())
                .await
                .unwrap();
            let found: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock')",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            if found {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), blocked)
        .await
        .unwrap();
}

impl Fixture {
    /// A fresh, migrated database.
    pub async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_authz::migrations(),
                stube_jobs::migrations(),
            ],
        )
        .await
        .unwrap();
        let (keys, keys_text) = KeyRing::generate(1).unwrap();
        Self {
            data_dir: tempfile::TempDir::new().unwrap(),
            test_db,
            keys_text,
            sealer: Arc::new(PgSealer::new(keys.clone())),
            keys,
            clock: Arc::new(ManualClock::new(
                time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
            )),
            consent: stube_identity::oauth::consent::ConsentExtensions::default(),
            narrow: None,
        }
    }

    /// The recovery-code service on this database and sealer.
    #[must_use]
    pub fn recovery_codes(&self) -> RecoveryCodes {
        RecoveryCodes::new(self.db().clone(), self.sealer.clone())
    }

    /// The sign-in service with throttling, on this database, sealer and
    /// clock.
    #[must_use]
    pub fn login(&self) -> Login {
        Login::new(
            self.db().clone(),
            self.passwords(),
            self.recovery_codes(),
            self.clock.clone(),
        )
    }

    /// The passkey service for `https://home.example` on this database and
    /// clock.
    #[must_use]
    pub fn passkeys(&self) -> Passkeys {
        Passkeys::new(
            self.db().clone(),
            &authenticator::ORIGIN.parse().unwrap(),
            self.clock.clone(),
        )
        .unwrap()
    }

    /// The browser-session service on this database and clock.
    #[must_use]
    pub fn sessions(&self) -> Sessions {
        Sessions::new(self.db().clone(), self.clock.clone())
    }

    /// The sign-in pages for `https://home.example`, trusting no proxy.
    pub fn pages(&self) -> axum::Router {
        self.pages_with(None)
    }

    /// [`Self::pages`], signing in through `federation` too.
    pub fn pages_with(
        &self,
        federation: Option<stube_identity::federation::flow::Federation>,
    ) -> axum::Router {
        let mut services = self.page_services();
        services.federation = federation;
        Pages::new(
            PagesConfig::new(authenticator::ORIGIN.parse().unwrap()),
            services,
        )
        .router()
    }

    /// What [`Self::pages`] calls.
    #[must_use]
    pub fn page_services(&self) -> PageServices {
        PageServices::new(
            self.sessions(),
            self.login(),
            self.passkeys(),
            stube_identity::accounts::Accounts::new(self.db().clone()),
            self.sealer.clone(),
            self.bootstrap(),
            self.clock.clone(),
        )
        .with_invitations(stube_identity::invitations::Invitations::new(
            self.db().clone(),
            authenticator::ORIGIN.parse().unwrap(),
            self.clock.clone(),
        ))
    }

    /// The sign-in pages for `public_url` serving `/oauth/authorize`, with the `files` module enabled,
    /// `notes` enabled on the instance but off in every household by default, and client metadata
    /// documents served by `documents`.
    pub fn authorize_pages(
        &self,
        documents: Arc<dyn stube_identity::oauth::cimd::DocumentSource>,
        public_url: &str,
    ) -> axum::Router {
        Pages::new(
            PagesConfig::new(public_url.parse().unwrap()),
            self.authorize_services(documents, public_url),
        )
        .router()
    }

    /// What [`Self::authorize_pages`] calls.
    pub fn authorize_services(
        &self,
        documents: Arc<dyn stube_identity::oauth::cimd::DocumentSource>,
        public_url: &str,
    ) -> PageServices {
        use stube_identity::oauth::authorize::{Authorizer, AuthorizerParts};
        use stube_identity::oauth::clients::Clients;
        let clients = Clients::new(self.db().clone(), self.clock.clone());
        let cimd = stube_identity::oauth::cimd::Cimd::new(
            clients.clone(),
            documents,
            stube_identity::authn::throttle::Throttle::new(self.db().clone()),
            self.clock.clone(),
        );
        let mut parts = AuthorizerParts::new(
            self.db().clone(),
            clients,
            cimd,
            Arc::new(self.tx_source()),
            public_url.parse().unwrap(),
            self.sealer.clone(),
            self.clock.clone(),
        );
        parts.consent = self.consent.clone();
        parts.modules.insert("files".into());
        parts.modules.insert("notes".into());
        parts.household_modules = Some(Arc::new(
            stube_db::household_modules::HouseholdModulesStore::new(
                self.db().clone(),
                [("files", true), ("notes", false)].map(|(id, default_enabled)| {
                    stube_db::household_modules::ModuleAvailability {
                        id: id.into(),
                        default_enabled,
                        instance_enabled: true,
                    }
                }),
            ),
        ));
        PageServices::new(
            self.sessions(),
            self.login(),
            self.passkeys(),
            stube_identity::accounts::Accounts::new(self.db().clone()),
            self.sealer.clone(),
            self.bootstrap(),
            self.clock.clone(),
        )
        .with_authorizer(Authorizer::new(parts))
    }

    /// The signing keys on this database and sealer.
    #[must_use]
    pub fn signing_keys(&self) -> stube_identity::tokens::keys::SigningKeys {
        stube_identity::tokens::keys::SigningKeys::new(
            self.db().clone(),
            self.sealer.clone(),
            self.clock.clone(),
        )
    }

    /// `/oauth/token` and `/oauth/userinfo` for `https://home.example`, with
    /// signing keys created.
    pub async fn token_endpoint(&self) -> axum::Router {
        self.token_service().await.router()
    }

    /// What [`Self::token_endpoint`] serves.
    pub async fn token_service(&self) -> stube_identity::oauth::token::TokenEndpoint {
        let keys = self.signing_keys();
        keys.rotate().await.unwrap();
        stube_identity::oauth::token::TokenEndpoint::with_consent_extensions(
            self.db().clone(),
            stube_identity::oauth::clients::Clients::new(self.db().clone(), self.clock.clone()),
            keys,
            &oauth::ISSUER.parse().unwrap(),
            self.clock.clone(),
            self.consent.clone(),
        )
    }

    /// Identity's bearer token verifier for `resource` at
    /// `https://home.example`.
    #[must_use]
    pub fn token_verifier(
        &self,
        resource: stube_identity::tokens::verify::Resource,
    ) -> Arc<dyn stube_sdk::TokenVerifier> {
        stube_identity::tokens::verify::TokenVerifiers::new(
            self.db().clone(),
            self.signing_keys(),
            &oauth::ISSUER.parse().unwrap(),
            self.clock.clone(),
        )
        .verifier(resource)
    }

    /// The web client's in-process token service for `https://home.example`,
    /// with signing keys created.
    pub async fn web_token_service(&self) -> stube_identity::web::WebTokenService {
        let keys = self.signing_keys();
        keys.rotate().await.unwrap();
        stube_identity::oauth::token::TokenEndpoint::new(
            self.db().clone(),
            stube_identity::oauth::clients::Clients::new(self.db().clone(), self.clock.clone()),
            keys,
            &oauth::ISSUER.parse().unwrap(),
            self.clock.clone(),
        )
        .web_token_service()
    }

    /// The published JWK Set's keys.
    pub async fn jwks(&self) -> Vec<serde_json::Value> {
        self.signing_keys().jwks().await.unwrap()["keys"]
            .as_array()
            .unwrap()
            .clone()
    }

    /// The first-run bootstrap for `https://home.example` with
    /// [`Self::data_dir`].
    #[must_use]
    pub fn bootstrap(&self) -> Bootstrap {
        Bootstrap::new(
            self.db().clone(),
            self.data_dir.path().to_path_buf(),
            authenticator::ORIGIN.parse().unwrap(),
        )
    }

    /// The password service on this database, sealer and clock.
    #[must_use]
    pub fn passwords(&self) -> Passwords {
        Passwords::new(self.db().clone(), self.sealer.clone(), self.clock.clone())
    }

    /// The pool, as the test role.
    #[must_use]
    pub fn db(&self) -> &stube_db::Db {
        self.narrow.as_ref().unwrap_or_else(|| self.test_db.db())
    }

    /// Gives everything built from here on a pool of one connection, so that
    /// a transaction that waits for a second one never gets it.
    pub fn narrow(&mut self) {
        self.narrow = Some(
            stube_db::Db::connect_lazy(&stube_db::DbSettings {
                url: self.test_db.url().to_owned(),
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_secs(5),
            })
            .unwrap(),
        );
    }

    /// Household transactions on the core tables.
    #[must_use]
    pub fn tx_source(&self) -> ModuleTxSource {
        ModuleTxSource::new(self.db().clone(), "core").unwrap()
    }

    /// Creates a household.
    pub async fn household(&self, name: &str) -> HouseholdId {
        Households::new(self.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    /// Inserts a person account directly, in instance scope.
    pub async fn account(&self, username: &str) -> AccountId {
        let id = AccountId::new();
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, $2, now())",
        )
        .bind(id)
        .bind(username)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// Inserts a membership directly, in instance scope.
    pub async fn member(&self, household: HouseholdId, account: AccountId, role: &str) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(household)
        .bind(account)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Inserts a pending invitation directly, in instance scope.
    pub async fn invitation(&self, household: HouseholdId) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.invitations \
               (id, household_id, token_hash, role, max_uses, expires_at, created_by) \
             VALUES (gen_random_uuid(), $1, gen_random_uuid()::text::bytea, 'member', 1, \
                     now() + interval '7 days', gen_random_uuid())",
        )
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}
