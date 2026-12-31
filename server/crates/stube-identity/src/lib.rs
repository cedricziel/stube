//! Identity for the Stube core: accounts, households and memberships,
//! authentication, the OAuth 2.1/OpenID Connect provider and token
//! verification (the `identity` change).

pub mod accounts;
pub mod api;
pub mod authn;
pub mod bootstrap;
pub mod clock;
pub mod config;
pub mod crypto;
pub mod device_setup;
pub mod egress;
pub mod events;
pub mod federation;
pub mod household;
pub mod invitations;
pub mod join_rules;
pub mod oauth;
pub mod pages;
pub mod service_accounts;
mod sign_out;
pub mod tokens;
pub mod web;

pub use config::{HouseholdCreation, IdentityConfig};

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

/// The migrations of `core/identity`, applied after `core/db`.
const MIGRATIONS: [Migration; 21] = [
    Migration {
        version: 1,
        name: "accounts",
        sql: include_str!("../migrations/0001_accounts.sql"),
    },
    Migration {
        version: 2,
        name: "credentials",
        sql: include_str!("../migrations/0002_credentials.sql"),
    },
    Migration {
        version: 3,
        name: "rate_limits",
        sql: include_str!("../migrations/0003_rate_limits.sql"),
    },
    Migration {
        version: 4,
        name: "passkeys",
        sql: include_str!("../migrations/0004_passkeys.sql"),
    },
    Migration {
        version: 5,
        name: "sessions",
        sql: include_str!("../migrations/0005_sessions.sql"),
    },
    Migration {
        version: 6,
        name: "oauth",
        sql: include_str!("../migrations/0006_oauth.sql"),
    },
    Migration {
        version: 7,
        name: "cimd_recency",
        sql: include_str!("../migrations/0007_cimd_recency.sql"),
    },
    Migration {
        version: 8,
        name: "token_amr",
        sql: include_str!("../migrations/0008_token_amr.sql"),
    },
    Migration {
        version: 9,
        name: "invitation_created_at",
        sql: include_str!("../migrations/0009_invitation_created_at.sql"),
    },
    Migration {
        version: 10,
        name: "app_passwords",
        sql: include_str!("../migrations/0010_app_passwords.sql"),
    },
    Migration {
        version: 11,
        name: "household_join_rules",
        sql: include_str!("../migrations/0011_household_join_rules.sql"),
    },
    Migration {
        version: 12,
        name: "consent_grant_resource",
        sql: include_str!("../migrations/0012_consent_grant_resource.sql"),
    },
    Migration {
        version: 13,
        name: "refresh_family_parent",
        sql: include_str!("../migrations/0013_refresh_family_parent.sql"),
    },
    Migration {
        version: 14,
        name: "federated_identities",
        sql: include_str!("../migrations/0014_federated_identities.sql"),
    },
    Migration {
        version: 15,
        name: "federated_flows",
        sql: include_str!("../migrations/0015_federated_flows.sql"),
    },
    Migration {
        version: 16,
        name: "memberships_signed_out_at",
        sql: include_str!("../migrations/0016_memberships_signed_out_at.sql"),
    },
    Migration {
        version: 17,
        name: "host_recovery_links",
        sql: include_str!("../migrations/0017_host_recovery_links.sql"),
    },
    Migration {
        version: 18,
        name: "refresh_retry",
        sql: include_str!("../migrations/0018_refresh_retry.sql"),
    },
    Migration {
        version: 19,
        name: "device_setups",
        sql: include_str!("../migrations/0019_device_setups.sql"),
    },
    Migration {
        version: 20,
        name: "account_language",
        sql: include_str!("../migrations/0020_account_language.sql"),
    },
    Migration {
        version: 21,
        name: "watch_sign_ins",
        sql: include_str!("../migrations/0021_watch_sign_ins.sql"),
    },
];

/// The identity tables' migrations, tracked as `core/identity` in schema
/// `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("identity", &MIGRATIONS)
}

/// Where identity runs, from the `[server]` section.
#[derive(Clone)]
#[non_exhaustive]
pub struct ServerSettings {
    /// `server.public_url`, validated.
    pub public_url: webauthn_rs::prelude::Url,
    /// `server.data_dir`; holds the setup-token file.
    pub data_dir: std::path::PathBuf,
    /// `server.trusted_proxies`.
    pub trusted_proxies: Vec<ipnet::IpNet>,
    /// The enabled modules (not `core`), whose `<id>:read` and
    /// `<id>:write` scopes clients may request.
    pub modules: std::collections::BTreeSet<String>,
    /// The modules each household has on, so the web desktop's grants
    /// leave out the others' scopes; `None` treats every module in
    /// `modules` as on.
    pub household_modules:
        Option<std::sync::Arc<dyn stube_sdk::household_modules::HouseholdModules>>,
    /// The enabled modules that a device's own apps can use.
    pub device_apps: Vec<device_setup::DeviceApp>,
    /// What each enabled module is called.
    pub module_names: pages::ModuleNames,
}

impl std::fmt::Debug for ServerSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerSettings")
            .field("public_url", &self.public_url.as_str())
            .field("data_dir", &self.data_dir)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("modules", &self.modules)
            .finish_non_exhaustive()
    }
}

impl ServerSettings {
    /// Settings for an instance at `public_url` with its data in `data_dir`
    /// and no trusted proxy.
    #[must_use]
    pub fn new(public_url: webauthn_rs::prelude::Url, data_dir: std::path::PathBuf) -> Self {
        Self {
            public_url,
            data_dir,
            trusted_proxies: Vec::new(),
            modules: std::collections::BTreeSet::new(),
            household_modules: None,
            device_apps: Vec::new(),
            module_names: pages::ModuleNames::new(),
        }
    }
}

/// Identity could not start.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StartError {
    /// `public_url` has a domain name that cannot serve passkeys.
    #[error(transparent)]
    Passkeys(#[from] authn::passkey::PasskeyError),
    /// The first-run bootstrap failed.
    #[error(transparent)]
    Bootstrap(#[from] bootstrap::BootstrapError),
    /// The token signing keys could not be created.
    #[error(transparent)]
    Keys(#[from] tokens::keys::KeyError),
    /// The first-party OAuth clients could not be written.
    #[error(transparent)]
    Clients(#[from] oauth::clients::ClientError),
    /// The outbound client for client metadata documents could not be built.
    #[error(transparent)]
    Egress(#[from] egress::EgressError),
    /// The household transactions of the core tables could not be set up.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
}

/// How often expired throttle counters, unused dynamic clients and expired
/// token revocations are deleted.
const SWEEP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15 * 60);
/// How often the signing keys are checked for rotation (design.md §9).
const ROTATION_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The paths of identity's pages, for the binary to mount
/// [`Identity::protocol_router`] at (axum path syntax). axum passes the
/// parameters of the outer mount on to the inner router's extractors, so a
/// parameter here is `{*rest}`, which no page route uses, and page handlers
/// extract named structs (`tests/page_paths.rs` checks both).
pub const PAGE_PATHS: &[&str] = &[
    "/login",
    "/login/{*rest}",
    "/logout",
    "/oauth/authorize",
    "/setup",
    "/invite/{*rest}",
    "/recover/{*rest}",
    "/device",
    "/device/{*rest}",
    "/device-setup",
    "/device-setup/{*rest}",
    "/account/security",
    "/account/security/{*rest}",
    "/account/link/{*rest}",
    "/static/{*rest}",
    "/oauth/jwks.json",
    "/oauth/register",
    "/oauth/token",
    "/oauth/revoke",
    "/oauth/introspect",
    "/oauth/userinfo",
    "/oauth/device_authorization",
    "/.well-known/oauth-authorization-server",
    "/.well-known/openid-configuration",
    "/.well-known/oauth-protected-resource/api",
    "/.well-known/assetlinks.json",
    "/.well-known/apple-app-site-association",
];

/// The running identity services the server binary wires into its routers.
#[derive(Debug, Clone)]
pub struct Identity {
    pages: pages::Pages,
    consent: oauth::consent::ConsentExtensions,
    protocol: axum::Router,
    web_tokens: web::WebTokenService,
    verifiers: tokens::verify::TokenVerifiers,
    app_passwords: tokens::app_passwords::AppPasswords,
    api: api::ApiServices,
    _background: std::sync::Arc<Background>,
}

/// Stops identity's background tasks when the last [`Identity`] is dropped.
#[derive(Debug)]
struct Background(Vec<tokio::task::AbortHandle>);

impl Background {
    /// Starts the hourly signing key rotation and the 15-minute sweep of
    /// expired throttle counters, unused dynamic clients, token
    /// revocations, device setup links and device requests.
    fn spawn(
        keys: tokens::keys::SigningKeys,
        throttle: authn::throttle::Throttle,
        clients: oauth::clients::Clients,
        verifiers: tokens::verify::TokenVerifiers,
        device_setups: device_setup::DeviceSetups,
        devices: oauth::token::device::DeviceGrants,
        clock: std::sync::Arc<dyn clock::Clock>,
    ) -> Self {
        let rotation = tokio::spawn(async move {
            let mut every = tokio::time::interval(ROTATION_INTERVAL);
            every.tick().await;
            loop {
                every.tick().await;
                if let Err(error) = keys.rotate().await {
                    tracing::error!(%error, "signing key rotation failed");
                }
            }
        });
        let sweep = tokio::spawn(async move {
            let mut every = tokio::time::interval(SWEEP_INTERVAL);
            loop {
                every.tick().await;
                match throttle.sweep(clock.now()).await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired throttle counters"),
                    Err(error) => tracing::warn!(%error, "could not sweep throttle counters"),
                }
                match clients.sweep_unused().await {
                    Ok(deleted) => tracing::debug!(deleted, "swept unused dynamic clients"),
                    Err(error) => tracing::warn!(%error, "could not sweep unused clients"),
                }
                match verifiers.sweep().await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired token revocations"),
                    Err(error) => tracing::warn!(%error, "could not sweep token revocations"),
                }
                match device_setups.sweep().await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired device setup links"),
                    Err(error) => tracing::warn!(%error, "could not sweep device setup links"),
                }
                match devices.sweep().await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired device requests"),
                    Err(error) => tracing::warn!(%error, "could not sweep device requests"),
                }
            }
        });
        Self(vec![sweep.abort_handle(), rotation.abort_handle()])
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// The device setup links of `server`.
fn device_setups(
    db: &stube_db::Db,
    server: &ServerSettings,
    clock: &std::sync::Arc<dyn clock::Clock>,
) -> device_setup::DeviceSetups {
    let setups =
        device_setup::DeviceSetups::new(db.clone(), server.public_url.clone(), clock.clone())
            .with_apps(server.device_apps.clone());
    match &server.household_modules {
        Some(modules) => setups.with_modules(modules.clone()),
        None => setups,
    }
}

/// Sign-in with a password or a recovery code.
fn login(
    db: &stube_db::Db,
    sealer: &std::sync::Arc<dyn stube_sdk::sealer::Sealer>,
    clock: &std::sync::Arc<dyn clock::Clock>,
) -> authn::login::Login {
    let passwords = authn::password::Passwords::new(db.clone(), sealer.clone(), clock.clone());
    let recovery = authn::recovery::RecoveryCodes::new(db.clone(), sealer.clone());
    authn::login::Login::new(db.clone(), passwords, recovery, clock.clone())
}

/// The signing keys. One exists before anything is served; afterwards `Background` checks hourly.
async fn signing_keys(
    db: &stube_db::Db,
    sealer: &std::sync::Arc<dyn stube_sdk::sealer::Sealer>,
    clock: &std::sync::Arc<dyn clock::Clock>,
) -> Result<tokens::keys::SigningKeys, StartError> {
    let keys = tokens::keys::SigningKeys::new(db.clone(), sealer.clone(), clock.clone());
    keys.rotate().await?;
    Ok(keys)
}

async fn method_not_allowed() -> stube_sdk::problem::Problem {
    stube_sdk::problem::Problem::core(stube_sdk::problem::CoreProblem::MethodNotAllowed)
}

/// The first-run setup, with its URL logged while nobody has an account.
async fn first_run(
    db: &stube_db::Db,
    server: &ServerSettings,
) -> Result<bootstrap::Bootstrap, StartError> {
    let bootstrap = bootstrap::Bootstrap::new(
        db.clone(),
        server.data_dir.clone(),
        server.public_url.clone(),
    );
    if let Some(url) = bootstrap.prepare().await? {
        tracing::warn!(%url, "Stube is not set up yet; open this URL to create the first account");
    }
    Ok(bootstrap)
}

/// The authorization endpoint's services. Client metadata documents are
/// fetched only through the guarded client, which also refuses
/// `identity.egress_deny`.
fn authorizer_parts(
    db: &stube_db::Db,
    clients: &oauth::clients::Clients,
    egress: std::sync::Arc<egress::Egress>,
    server: &ServerSettings,
    sealer: &std::sync::Arc<dyn stube_sdk::sealer::Sealer>,
    clock: &std::sync::Arc<dyn clock::Clock>,
) -> Result<oauth::authorize::AuthorizerParts, StartError> {
    let cimd = oauth::cimd::Cimd::new(
        clients.clone(),
        egress,
        authn::throttle::Throttle::new(db.clone()),
        clock.clone(),
    );
    let mut parts = oauth::authorize::AuthorizerParts::new(
        db.clone(),
        clients.clone(),
        cimd,
        std::sync::Arc::new(stube_db::ModuleTxSource::new(db.clone(), "core")?),
        server.public_url.clone(),
        sealer.clone(),
        clock.clone(),
    );
    parts.modules.clone_from(&server.modules);
    parts
        .household_modules
        .clone_from(&server.household_modules);
    Ok(parts)
}

impl Identity {
    /// Starts identity on a migrated database: builds the services, runs
    /// the first-run bootstrap (logging the `/setup` URL while setup is not
    /// done), writes the first-party OAuth clients, creates or rotates the token signing keys (then hourly) and
    /// starts the sweep of expired throttle counters and unused dynamic
    /// clients every 15 minutes.
    ///
    /// # Errors
    ///
    /// [`StartError`] when passkeys cannot serve a domain-name `public_url`,
    /// the bootstrap fails, or the first-party clients or the token signing
    /// keys cannot be written.
    pub async fn start(
        db: stube_db::Db,
        sealer: std::sync::Arc<dyn stube_sdk::sealer::Sealer>,
        config: &IdentityConfig,
        server: ServerSettings,
        clock: std::sync::Arc<dyn clock::Clock>,
    ) -> Result<Self, StartError> {
        let login = login(&db, &sealer, &clock);
        let passkeys =
            authn::passkey::Passkeys::new(db.clone(), &server.public_url, clock.clone())?;
        let egress = std::sync::Arc::new(egress::Egress::new(config.egress_deny.clone())?);
        let federation = federation::flow::Federation::new(
            db.clone(),
            sealer.clone(),
            egress.clone(),
            server.public_url.clone(),
            clock.clone(),
        );
        let device_setups = device_setups(&db, &server, &clock);
        let api = api::ApiServices::with_passkeys(
            db.clone(),
            sealer.clone(),
            passkeys.clone(),
            &server.public_url,
            clock.clone(),
        )
        .with_household_creation(config.household_creation)
        .with_device_setups(device_setups.clone())
        .with_federation(federation.clone());
        let sessions = authn::session::Sessions::new(db.clone(), clock.clone());
        let bootstrap = first_run(&db, &server).await?;
        let clients = oauth::clients::Clients::new(db.clone(), clock.clone());
        clients.seed_first_party(&server.public_url).await?;
        let client_ip =
            authn::ip::ClientIpConfig::new(server.trusted_proxies.clone(), config.forwarded_header);
        let registration = oauth::register::router(
            clients.clone(),
            authn::throttle::Throttle::new(db.clone()),
            clock.clone(),
            client_ip.clone(),
        );
        let authorizer = authorizer_parts(&db, &clients, egress, &server, &sealer, &clock)?;
        let consent = authorizer.consent.clone();
        let server_url = server.public_url.clone();
        let keys = signing_keys(&db, &sealer, &clock).await?;
        let token_endpoint = oauth::token::TokenEndpoint::with_consent_extensions(
            db.clone(),
            clients.clone(),
            keys.clone(),
            &server_url,
            clock.clone(),
            consent.clone(),
        );
        let devices = oauth::token::device::DeviceGrants::new(
            token_endpoint.clone(),
            server.modules,
            sealer.clone(),
        );
        let page_config =
            pages::PagesConfig::new(server.public_url).with(client_ip.clone(), server.module_names);
        let pages = pages::Pages::new(
            page_config,
            pages::PageServices::new(
                sessions,
                login,
                passkeys,
                accounts::Accounts::new(db.clone()),
                sealer.clone(),
                bootstrap,
                clock.clone(),
            )
            .with_authorizer(oauth::authorize::Authorizer::new(authorizer))
            .with_invitations(api.invitations())
            .with_device_setups(device_setups.clone())
            .with_devices(devices.clone())
            .with_federation(federation),
        );
        let web_tokens = token_endpoint.web_token_service();
        let verifiers = token_endpoint.token_verifiers();
        let protocol = oauth::metadata::router(&server_url, keys.clone())
            .merge(registration)
            .merge(token_endpoint.router())
            .merge(devices.clone().router(client_ip.clone()))
            .merge(pages::app_links::router(config.app_links.as_ref()))
            .method_not_allowed_fallback(method_not_allowed);
        let app_passwords = tokens::app_passwords::AppPasswords::new(db.clone(), clock.clone());
        let background = Background::spawn(
            keys,
            authn::throttle::Throttle::new(db),
            clients,
            verifiers.clone(),
            device_setups,
            devices.clone(),
            clock,
        );
        Ok(Self {
            pages,
            consent,
            protocol,
            web_tokens,
            verifiers,
            app_passwords,
            api: api.with_devices(devices),
            _background: std::sync::Arc::new(background),
        })
    }

    /// The pages (sign-in, setup, account security and their static files),
    /// the discovery documents, the JWK Set, dynamic client registration and
    /// the app-link association files, to mount at [`PAGE_PATHS`].
    pub fn protocol_router(&self) -> axum::Router {
        self.pages.router().merge(self.protocol.clone())
    }

    /// The in-process token service of the web desktop's client `stube-web`
    /// (client-architecture amendment I2).
    #[must_use]
    pub fn web_token_service(&self) -> web::WebTokenService {
        self.web_tokens.clone()
    }

    /// The bearer token verifier for `resource`, which accepts only tokens
    /// issued for it (design.md §4).
    #[must_use]
    pub fn token_verifier(
        &self,
        resource: tokens::verify::Resource,
    ) -> std::sync::Arc<dyn stube_sdk::TokenVerifier> {
        self.verifiers.verifier(resource)
    }

    /// Attaches the consent extensions the authorization page and the token
    /// exchange consult for `/mcp`: they decide whether a grant needs the
    /// person's consent, add their sections to the page and record what was
    /// approved with the grant. Later calls replace the earlier extensions.
    pub fn set_consent_extensions(
        &self,
        extensions: Vec<std::sync::Arc<dyn stube_sdk::mcp::ConsentExtension>>,
    ) {
        self.consent.set(extensions);
    }

    /// Makes the `/api` verifier accept link tokens, using authorization's lookup
    /// (R61). Later calls change nothing.
    pub fn attach_link_lookup(&self, links: std::sync::Arc<dyn stube_sdk::LinkLookup>) {
        self.verifiers.attach_link_lookup(links);
    }

    /// The issuer of link tokens (`LinkTokenIssuer`), for the redeem route.
    #[must_use]
    pub fn link_token_issuer(&self) -> std::sync::Arc<dyn stube_sdk::LinkTokenIssuer> {
        std::sync::Arc::new(self.verifiers.clone())
    }

    /// The HTTP Basic verifier for app passwords, wired only into the protocol routes
    /// under `/dav/` (design.md §4).
    #[must_use]
    pub fn app_password_verifier(&self) -> std::sync::Arc<dyn stube_sdk::AppPasswordVerifier> {
        std::sync::Arc::new(self.app_passwords.clone())
    }

    /// The services behind the `/api/v1` routes; fill the
    /// [`api::ApiHandle`] the routes were contributed with.
    #[must_use]
    pub fn api_services(&self) -> api::ApiServices {
        self.api.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::MIGRATIONS;
    use sqlx::{Connection, PgConnection};
    use stube_db::migrate::{MigrationSource, migrate};
    use stube_db::testing::TestDb;
    use stube_sdk::Migration;

    /// A grant recorded before `0012` stays, bound to no resource, and the table then takes
    /// an `api` and an `mcp` grant for the same person, client and household beside it.
    #[tokio::test]
    async fn old_consent_grants_survive_as_legacy_beside_per_resource_grants() {
        let all: &'static [Migration] = &MIGRATIONS;
        let before = &all[..11];
        let test_db = TestDb::new().await.unwrap();
        migrate(test_db.db(), &[stube_db::core_migrations()])
            .await
            .unwrap();
        migrate(test_db.db(), &[MigrationSource::core("identity", before)])
            .await
            .unwrap();

        let mut conn = PgConnection::connect(test_db.admin_url()).await.unwrap();
        for setup in [
            "INSERT INTO core.households (id, name) \
             VALUES ('00000000-0000-7000-8000-00000000000a', 'A')",
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ('00000000-0000-7000-8000-0000000000a1', 'person', 'alice', 'Alice', now())",
            "INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, \
               auth_method, created_at) VALUES ('app', 'dynamic', 'App', '{}', '{}', 'none', now())",
            "INSERT INTO core.consent_grants (account_id, client_id, household_id, scopes, \
               updated_at) VALUES ('00000000-0000-7000-8000-0000000000a1', 'app', \
               '00000000-0000-7000-8000-00000000000a', '{files:read}', now())",
        ] {
            sqlx::query(setup).execute(&mut conn).await.unwrap();
        }

        migrate(test_db.db(), &[super::migrations()]).await.unwrap();

        let kept: Vec<(String, Vec<String>)> =
            sqlx::query_as("SELECT resource, scopes FROM core.consent_grants")
                .fetch_all(&mut conn)
                .await
                .unwrap();
        assert_eq!(kept, [("legacy".to_owned(), vec!["files:read".to_owned()])]);

        for resource in ["api", "mcp"] {
            sqlx::query(
                "INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, \
                   scopes, updated_at) VALUES ('00000000-0000-7000-8000-0000000000a1', 'app', \
                   '00000000-0000-7000-8000-00000000000a', $1, '{files:read}', now())",
            )
            .bind(resource)
            .execute(&mut conn)
            .await
            .unwrap();
        }
        let resources: Vec<(String,)> =
            sqlx::query_as("SELECT resource FROM core.consent_grants ORDER BY resource")
                .fetch_all(&mut conn)
                .await
                .unwrap();
        assert_eq!(
            resources,
            [
                ("api".to_owned(),),
                ("legacy".to_owned(),),
                ("mcp".to_owned(),)
            ]
        );

        let unknown = sqlx::query(
            "INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, \
               scopes, updated_at) VALUES ('00000000-0000-7000-8000-0000000000a1', 'app', \
               '00000000-0000-7000-8000-00000000000a', 'other', '{}', now())",
        )
        .execute(&mut conn)
        .await;
        assert!(unknown.is_err(), "an unknown resource was accepted");
    }
}
