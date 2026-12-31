//! The OAuth client registry (`core.oauth_clients`) and the first-party
//! clients every instance preregisters.
//!
//! `stube-app` is the public client of the Flutter apps. Its redirects are
//! one private-use scheme per app (RFC 8252 §7.1), the claimed `https` app
//! links of builds from before those (§7.2), and the scheme of early desktop
//! builds; it has no loopback redirect. `stube-web` is the web desktop's backend-for-frontend
//! (client-architecture amendment I1): confidential, with the single
//! redirect `<public_url>/bff/callback`, and with no secret anyone could
//! present, because it obtains tokens only in process through
//! [`crate::web::WebTokenService`]; over HTTP it is `invalid_client`.
//! `stube-tv` is the TV app, public too: it signs in with a device code, has
//! no redirects and cannot switch households. `stube-watch` is Hub on Apple
//! Watch, and `stube-files-provider` is Stube in the Files app and Finder: each
//! redeems a code Hub asked for and cannot start a device request.
//! `stube-cli` names the tokens the `stube` binary mints offline
//! and has no redirects and no grants. First-party clients are rewritten at
//! every start and cannot be deleted. Which redirects are claimed is part
//! of this build's first-party definitions, never read from client-supplied
//! metadata.

use std::sync::Arc;

use stube_db::{Db, DbError};
use time::OffsetDateTime;

use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError, TokenHash};
use crate::oauth::redirect;
use crate::tokens::keys::KeyAlg;

/// The mobile and desktop apps' client ID.
pub const APP_CLIENT_ID: &str = "stube-app";
/// The web desktop's client ID.
pub const WEB_CLIENT_ID: &str = "stube-web";
/// The path of `stube-web`'s redirect, on the instance's own origin.
pub const WEB_CALLBACK_PATH: &str = "/bff/callback";
/// The TV app's client ID.
pub const TV_CLIENT_ID: &str = "stube-tv";
/// The client ID of Hub on Apple Watch.
pub const WATCH_CLIENT_ID: &str = "stube-watch";
/// The client ID of Stube's place in the Files app and Finder.
pub const FILES_PROVIDER_CLIENT_ID: &str = "stube-files-provider";
/// The command-line client ID.
pub const CLI_CLIENT_ID: &str = "stube-cli";
/// The path of `stube-app`'s claimed redirect, on the app-link host.
pub const APP_CALLBACK_PATH: &str = "/oauth/app-callback";
/// The Photos app's callback path on the app-link host.
pub const APP_PHOTOS_CALLBACK_PATH: &str = "/oauth/app-callback/photos";
/// The General app's callback path on the app-link host.
pub const APP_GENERAL_CALLBACK_PATH: &str = "/oauth/app-callback/general";
/// `stube-app`'s claimed `https` redirect (RFC 8252 §7.2), for builds from
/// before the apps claimed one path each.
pub const APP_CLAIMED_REDIRECT: &str = "https://stube.58lab.org/oauth/app-callback";
/// The Photos app's claimed redirect, for builds from before the apps used a
/// scheme each.
pub const APP_PHOTOS_CLAIMED_REDIRECT: &str = "https://stube.58lab.org/oauth/app-callback/photos";
/// The General app's claimed redirect, for builds from before the apps used a
/// scheme each.
pub const APP_GENERAL_CLAIMED_REDIRECT: &str = "https://stube.58lab.org/oauth/app-callback/general";
/// The Photos app's private-use redirect (RFC 8252 §7.1). Any app can register
/// a scheme, so it proves nothing about which app gets the code.
pub const APP_PHOTOS_SCHEME_REDIRECT: &str = "dev.stube.photos.auth:/oauth/callback";
/// The General app's private-use redirect, apart from `dev.stube.general:`,
/// which takes links from other apps.
pub const APP_GENERAL_SCHEME_REDIRECT: &str = "dev.stube.general.auth:/oauth/callback";
/// The private-use redirect of early desktop builds.
pub const APP_PRIVATE_USE_REDIRECT: &str = "dev.stube.app:/oauth/callback";

/// The `authorization_code` grant.
pub const GRANT_AUTHORIZATION_CODE: &str = "authorization_code";
/// The `refresh_token` grant.
pub const GRANT_REFRESH_TOKEN: &str = "refresh_token";
/// The token exchange grant (RFC 8693), used to switch households.
pub const GRANT_TOKEN_EXCHANGE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
/// A public client: no client authentication.
pub const AUTH_NONE: &str = "none";
/// HTTP Basic client authentication with a secret.
pub const AUTH_CLIENT_SECRET_BASIC: &str = "client_secret_basic";

/// The device authorization grant (RFC 8628).
pub const GRANT_DEVICE_CODE: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// How long past its expiry a document client holding a grant is still
/// served when its document cannot be refetched.
pub const STALE_GRACE: time::Duration = time::Duration::hours(24);

/// A dynamic client that never obtained a token is deleted this long after
/// it registered (design.md, open DCR risk).
pub const UNUSED_CLIENT_TTL: time::Duration = time::Duration::days(30);

/// How a client came to be registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientKind {
    /// Preregistered by the server.
    FirstParty,
    /// Registered through `POST /oauth/register`; unverified.
    Dynamic,
    /// A Client ID Metadata Document.
    Cimd,
    /// A household service account's client.
    Service,
}

impl ClientKind {
    /// The `kind` column value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FirstParty => "first_party",
            Self::Dynamic => "dynamic",
            Self::Cimd => "cimd",
            Self::Service => "service",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "first_party" => Self::FirstParty,
            "dynamic" => Self::Dynamic,
            "cimd" => Self::Cimd,
            "service" => Self::Service,
            _ => return None,
        })
    }
}

/// A registered client.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Client {
    /// The client ID.
    pub id: String,
    /// How it was registered.
    pub kind: ClientKind,
    /// Its display name.
    pub name: String,
    /// Registered redirect URIs.
    pub redirect_uris: Vec<String>,
    /// The redirects among [`Self::redirect_uris`] that the OS delivers only
    /// to the verified app (claimed `https` links); first-party clients only.
    pub claimed_redirect_uris: &'static [&'static str],
    /// Grants it may use.
    pub grant_types: Vec<String>,
    /// [`AUTH_NONE`] (public) or [`AUTH_CLIENT_SECRET_BASIC`].
    pub auth_method: String,
    /// The algorithm its ID tokens are signed with.
    pub id_token_alg: KeyAlg,
    /// When it was registered.
    pub created_at: OffsetDateTime,
    /// When it last obtained a token.
    pub last_used_at: Option<OffsetDateTime>,
}

impl Client {
    /// Whether the client is registered for `grant_type`.
    #[must_use]
    pub fn may_use(&self, grant_type: &str) -> bool {
        self.grant_types.iter().any(|g| g == grant_type)
    }

    /// Whether the authorization request's `redirect_uri` matches one this
    /// client registered: exactly for first-party clients, whose redirects
    /// this build defines, so `stube-web`'s callback on a loopback
    /// `public_url` gets no port exemption.
    #[must_use]
    pub fn redirect_matches(&self, requested: &str) -> bool {
        self.redirect_uris.iter().any(|registered| {
            if self.kind == ClientKind::FirstParty {
                registered == requested
            } else {
                redirect::matches(registered, requested)
            }
        })
    }

    /// Whether `uri` is one of this client's claimed redirects.
    #[must_use]
    pub fn is_claimed_redirect(&self, uri: &str) -> bool {
        self.claimed_redirect_uris.contains(&uri)
    }
}

/// A registry operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ClientError {
    /// No such client.
    #[error("no such client")]
    NotFound,
    /// First-party clients cannot be deleted.
    #[error("first-party clients cannot be deleted")]
    FirstParty,
    /// A client of another kind holds a first-party client ID.
    #[error("the first-party client ID {0} belongs to another client")]
    IdTaken(&'static str),
    /// No random bytes for an ID or secret.
    #[error(transparent)]
    Random(#[from] RandomError),
    /// The document store is full and holds nothing evictable.
    #[error("the client metadata document store is full")]
    StoreFull,
    /// A stored row does not decode.
    #[error("client {0} has an invalid row")]
    Corrupt(String),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for ClientError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

struct Seed {
    id: &'static str,
    name: &'static str,
    redirect_uris: &'static [&'static str],
    claimed: &'static [&'static str],
    grant_types: &'static [&'static str],
    /// [`AUTH_NONE`], or [`AUTH_CLIENT_SECRET_BASIC`] without a secret for a
    /// client served only in process.
    auth_method: &'static str,
    /// Whether [`WEB_CALLBACK_PATH`] on the instance's origin is its redirect.
    own_callback: bool,
}

const FIRST_PARTY: [Seed; 6] = [
    Seed {
        id: APP_CLIENT_ID,
        name: "Stube",
        redirect_uris: &[
            APP_CLAIMED_REDIRECT,
            APP_PHOTOS_CLAIMED_REDIRECT,
            APP_GENERAL_CLAIMED_REDIRECT,
            APP_PHOTOS_SCHEME_REDIRECT,
            APP_GENERAL_SCHEME_REDIRECT,
            APP_PRIVATE_USE_REDIRECT,
        ],
        claimed: &[
            APP_CLAIMED_REDIRECT,
            APP_PHOTOS_CLAIMED_REDIRECT,
            APP_GENERAL_CLAIMED_REDIRECT,
        ],
        grant_types: &[
            GRANT_AUTHORIZATION_CODE,
            GRANT_REFRESH_TOKEN,
            GRANT_TOKEN_EXCHANGE,
        ],
        auth_method: AUTH_NONE,
        own_callback: false,
    },
    Seed {
        id: WEB_CLIENT_ID,
        name: "Stube",
        redirect_uris: &[],
        claimed: &[],
        grant_types: &[
            GRANT_AUTHORIZATION_CODE,
            GRANT_REFRESH_TOKEN,
            GRANT_TOKEN_EXCHANGE,
        ],
        auth_method: AUTH_CLIENT_SECRET_BASIC,
        own_callback: true,
    },
    Seed {
        id: TV_CLIENT_ID,
        name: "Stube TV",
        redirect_uris: &[],
        claimed: &[],
        grant_types: &[GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN],
        auth_method: AUTH_NONE,
        own_callback: false,
    },
    Seed {
        id: WATCH_CLIENT_ID,
        name: "Stube on Apple Watch",
        redirect_uris: &[],
        claimed: &[],
        grant_types: &[GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN],
        auth_method: AUTH_NONE,
        own_callback: false,
    },
    Seed {
        id: FILES_PROVIDER_CLIENT_ID,
        name: "Stube in Files and Finder",
        redirect_uris: &[],
        claimed: &[],
        grant_types: &[GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN],
        auth_method: AUTH_NONE,
        own_callback: false,
    },
    Seed {
        id: CLI_CLIENT_ID,
        name: "Stube command line",
        redirect_uris: &[],
        claimed: &[],
        grant_types: &[],
        auth_method: AUTH_NONE,
        own_callback: false,
    },
];

type Row = (
    String,
    String,
    String,
    Vec<String>,
    Vec<String>,
    String,
    String,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

/// A dynamic client to register (RFC 7591), validated by
/// [`crate::oauth::register`].
#[derive(Debug, Clone)]
pub(crate) struct NewDynamicClient {
    pub name: String,
    pub redirect_uris: Vec<String>,
    pub grant_types: Vec<String>,
    /// [`AUTH_NONE`] or [`AUTH_CLIENT_SECRET_BASIC`].
    pub auth_method: &'static str,
    pub id_token_alg: KeyAlg,
}

/// SQL: client `c` holds no grant (consent, code, refresh family or device
/// authorization), so deleting it revokes nothing.
macro_rules! holds_no_grant {
    () => {
        "NOT EXISTS (SELECT 1 FROM core.consent_grants g WHERE g.client_id = c.id) \
         AND NOT EXISTS (SELECT 1 FROM core.authorization_codes a WHERE a.client_id = c.id) \
         AND NOT EXISTS (SELECT 1 FROM core.refresh_families f WHERE f.client_id = c.id) \
         AND NOT EXISTS (SELECT 1 FROM core.device_authorizations d WHERE d.client_id = c.id)"
    };
}

/// Deletes the authorization codes that expired unused, and used ones once
/// the refresh family they began has ended in any case: until then a
/// replayed code must still find its row to revoke the family.
async fn delete_expired_codes(
    tx: &mut stube_db::InstanceTx,
    now: OffsetDateTime,
) -> Result<(), ClientError> {
    sqlx::query(
        "DELETE FROM core.authorization_codes \
         WHERE (used_at IS NULL AND expires_at <= $1) OR used_at <= $2",
    )
    .bind(now)
    .bind(now - crate::oauth::token::REFRESH_ABSOLUTE)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// The columns a [`Row`] decodes.
macro_rules! client_columns {
    () => {
        "id, kind, name, redirect_uris, grant_types, auth_method, id_token_alg, created_at, \
         last_used_at"
    };
}

/// The client registry.
#[derive(Clone)]
pub struct Clients {
    db: Db,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for Clients {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clients").finish_non_exhaustive()
    }
}

impl Clients {
    /// A registry over `db`.
    #[must_use]
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Writes the first-party clients as this build defines them for the
    /// instance at `public_url` (run at every start), keeping their creation
    /// and last-use times.
    ///
    /// # Errors
    ///
    /// [`ClientError::IdTaken`] when another kind of client holds a
    /// first-party ID, or [`ClientError::Db`].
    pub async fn seed_first_party(&self, public_url: &url::Url) -> Result<(), ClientError> {
        let now = self.clock.now();
        let callback = format!(
            "{}{WEB_CALLBACK_PATH}",
            crate::oauth::metadata::issuer(public_url)
        );
        let mut tx = self.db.instance_tx().await?;
        for seed in &FIRST_PARTY {
            let redirect_uris = if seed.own_callback {
                vec![callback.as_str()]
            } else {
                seed.redirect_uris.to_vec()
            };
            let written = sqlx::query(
                "INSERT INTO core.oauth_clients \
                 (id, kind, name, redirect_uris, grant_types, auth_method, metadata, created_at) \
                 VALUES ($1, $2, $3, $4, $5, $7, '{}', $6) \
                 ON CONFLICT (id) DO UPDATE SET kind = EXCLUDED.kind, name = EXCLUDED.name, \
                 redirect_uris = EXCLUDED.redirect_uris, grant_types = EXCLUDED.grant_types, \
                 auth_method = EXCLUDED.auth_method, secret_hash = NULL, service_account_id = NULL, \
                 allowed_scopes = NULL, metadata = EXCLUDED.metadata, metadata_expires_at = NULL, \
                 id_token_alg = DEFAULT \
                 WHERE oauth_clients.kind = EXCLUDED.kind",
            )
            .bind(seed.id)
            .bind(ClientKind::FirstParty.as_str())
            .bind(seed.name)
            .bind(&redirect_uris)
            .bind(seed.grant_types)
            .bind(now)
            .bind(seed.auth_method)
            .execute(tx.conn())
            .await?;
            // Another kind of client holding a first-party ID is never taken over.
            if written.rows_affected() != 1 {
                return Err(ClientError::IdTaken(seed.id));
            }
        }
        tx.commit().await?;
        Ok(())
    }

    /// Registers a dynamic client under a fresh random ID. A confidential
    /// client's secret is returned once; only its hash is stored.
    ///
    /// # Errors
    ///
    /// [`ClientError::Random`] or [`ClientError::Db`].
    pub(crate) async fn register_dynamic(
        &self,
        new: NewDynamicClient,
    ) -> Result<(Client, Option<OpaqueToken>), ClientError> {
        let id = OpaqueToken::generate(OpaqueKind::Bare)?;
        let secret = if new.auth_method == AUTH_CLIENT_SECRET_BASIC {
            Some(OpaqueToken::generate(OpaqueKind::ClientSecret)?)
        } else {
            None
        };
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        sqlx::query(
            "INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, \
             auth_method, id_token_alg, secret_hash, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id.expose())
        .bind(ClientKind::Dynamic.as_str())
        .bind(&new.name)
        .bind(&new.redirect_uris)
        .bind(&new.grant_types)
        .bind(new.auth_method)
        .bind(new.id_token_alg.as_str())
        .bind(secret.as_ref().map(|s| s.hash().as_bytes().to_vec()))
        .bind(now)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        let client = Client {
            id: id.expose().to_owned(),
            kind: ClientKind::Dynamic,
            name: new.name,
            redirect_uris: new.redirect_uris,
            claimed_redirect_uris: &[],
            grant_types: new.grant_types,
            auth_method: new.auth_method.to_owned(),
            id_token_alg: new.id_token_alg,
            created_at: now,
            last_used_at: None,
        };
        Ok((client, secret))
    }

    /// Deletes dynamic clients that never obtained a token within
    /// [`UNUSED_CLIENT_TTL`] of registering; returns how many. A client with
    /// any grant (a consent, a code, a refresh family or a device
    /// authorization) counts as used even before `last_used_at` is set.
    ///
    /// # Errors
    ///
    /// [`ClientError::Db`].
    pub async fn sweep_unused(&self) -> Result<u64, ClientError> {
        let mut tx = self.db.instance_tx().await?;
        delete_expired_codes(&mut tx, self.clock.now()).await?;
        let candidates: Vec<String> = sqlx::query_scalar(concat!(
            "SELECT id FROM core.oauth_clients c \
             WHERE kind = $1 AND last_used_at IS NULL AND created_at < $2 AND ",
            holds_no_grant!()
        ))
        .bind(ClientKind::Dynamic.as_str())
        .bind(self.clock.now() - UNUSED_CLIENT_TTL)
        .fetch_all(tx.conn())
        .await?;
        let deleted = delete_without_grants(&mut tx, &candidates).await?;
        tx.commit().await?;
        Ok(deleted)
    }

    /// The client `id`, if registered.
    ///
    /// # Errors
    ///
    /// [`ClientError::Db`] or [`ClientError::Corrupt`].
    pub async fn get(&self, id: &str) -> Result<Option<Client>, ClientError> {
        let mut tx = self.db.instance_tx().await?;
        let row: Option<Row> = sqlx::query_as(concat!(
            "SELECT ",
            client_columns!(),
            " FROM core.oauth_clients WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        row.map(decode).transpose()
    }

    /// Whether `presented` is the secret of the confidential client `id`,
    /// compared in constant time against the stored hash.
    ///
    /// # Errors
    ///
    /// [`ClientError::Db`].
    pub async fn verify_secret(&self, id: &str, presented: &str) -> Result<bool, ClientError> {
        let mut tx = self.db.instance_tx().await?;
        let stored: Option<Option<Vec<u8>>> =
            sqlx::query_scalar("SELECT secret_hash FROM core.oauth_clients WHERE id = $1")
                .bind(id)
                .fetch_optional(tx.conn())
                .await?;
        tx.commit().await?;
        let stored = stored.flatten().and_then(|h| TokenHash::from_slice(&h));
        let presented = OpaqueToken::parse(OpaqueKind::ClientSecret, presented);
        Ok(match (stored, presented) {
            (Some(stored), Some(presented)) => stored.matches(&presented.hash()),
            _ => false,
        })
    }

    /// The Client ID Metadata Document client `id` while its cached document
    /// is fresh, marked as used now (for least-recently-used eviction).
    ///
    /// # Errors
    ///
    /// [`ClientError::Db`] or [`ClientError::Corrupt`].
    pub(crate) async fn fresh_cimd(&self, id: &str) -> Result<Option<Client>, ClientError> {
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let row: Option<Row> = sqlx::query_as(concat!(
            "UPDATE core.oauth_clients SET resolved_at = $3 \
             WHERE id = $1 AND kind = $2 AND metadata_expires_at > $3 RETURNING ",
            client_columns!()
        ))
        .bind(id)
        .bind(ClientKind::Cimd.as_str())
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        row.map(decode).transpose()
    }

    /// The stored document client `id` whose document expired less than
    /// [`STALE_GRACE`] ago and that holds a grant: served when a refetch
    /// fails, so a document host's outage does not lock out users who
    /// already authorized the client.
    ///
    /// # Errors
    ///
    /// [`ClientError::Db`] or [`ClientError::Corrupt`].
    pub(crate) async fn stale_cimd(&self, id: &str) -> Result<Option<Client>, ClientError> {
        let mut tx = self.db.instance_tx().await?;
        let row: Option<Row> = sqlx::query_as(concat!(
            "SELECT ",
            client_columns!(),
            " FROM core.oauth_clients c WHERE id = $1 AND kind = $2 \
             AND metadata_expires_at > $3 AND NOT (",
            holds_no_grant!(),
            ")"
        ))
        .bind(id)
        .bind(ClientKind::Cimd.as_str())
        .bind(self.clock.now() - STALE_GRACE)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        row.map(decode).transpose()
    }

    /// Stores a fetched Client ID Metadata Document as client `id` until
    /// `expires_at`. A new document first makes room under `cap` by
    /// evicting the least recently resolved documents that hold no grant,
    /// so eviction never revokes access.
    ///
    /// # Errors
    ///
    /// [`ClientError::StoreFull`] when nothing is evictable,
    /// [`ClientError::Db`], or [`ClientError::Corrupt`] when a client of
    /// another kind holds `id` (impossible for an `https` URL).
    pub(crate) async fn store_cimd(
        &self,
        id: &str,
        new: NewDynamicClient,
        expires_at: OffsetDateTime,
        cap: u32,
    ) -> Result<Client, ClientError> {
        let now = self.clock.now();
        // An expired, unused code grants nothing and must not keep its
        // client from eviction. Deleted in a transaction of its own, so no
        // code-row lock is held while the store below waits for client rows
        // (`delete` locks the client first, then its codes).
        let mut cleanup = self.db.instance_tx().await?;
        delete_expired_codes(&mut cleanup, now).await?;
        cleanup.commit().await?;
        let mut tx = self.db.instance_tx().await?;
        // One writer at a time, so concurrent stores cannot both skip eviction.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('stube/identity/cimd', 0))")
            .execute(tx.conn())
            .await?;
        let stored: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.oauth_clients WHERE id = $1 AND kind = $2)",
        )
        .bind(id)
        .bind(ClientKind::Cimd.as_str())
        .fetch_one(tx.conn())
        .await?;
        if !stored {
            let count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM core.oauth_clients WHERE kind = $1")
                    .bind(ClientKind::Cimd.as_str())
                    .fetch_one(tx.conn())
                    .await?;
            let overflow = count + 1 - i64::from(cap);
            if overflow > 0 {
                let candidates: Vec<String> = sqlx::query_scalar(concat!(
                    "SELECT id FROM core.oauth_clients c WHERE kind = $1 AND ",
                    holds_no_grant!(),
                    " ORDER BY resolved_at NULLS FIRST, id LIMIT $2"
                ))
                .bind(ClientKind::Cimd.as_str())
                .bind(overflow)
                .fetch_all(tx.conn())
                .await?;
                let deleted = delete_without_grants(&mut tx, &candidates).await?;
                if i64::try_from(deleted).unwrap_or(i64::MAX) < overflow {
                    return Err(ClientError::StoreFull);
                }
            }
        }
        let row: Option<Row> = sqlx::query_as(concat!(
            "INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, \
             auth_method, id_token_alg, metadata_expires_at, created_at, resolved_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9) \
             ON CONFLICT (id) DO UPDATE SET name = EXCLUDED.name, \
             redirect_uris = EXCLUDED.redirect_uris, grant_types = EXCLUDED.grant_types, \
             auth_method = EXCLUDED.auth_method, id_token_alg = EXCLUDED.id_token_alg, \
             metadata_expires_at = EXCLUDED.metadata_expires_at, resolved_at = EXCLUDED.resolved_at \
             WHERE oauth_clients.kind = EXCLUDED.kind RETURNING ",
            client_columns!()
        ))
        .bind(id)
        .bind(ClientKind::Cimd.as_str())
        .bind(&new.name)
        .bind(&new.redirect_uris)
        .bind(&new.grant_types)
        .bind(new.auth_method)
        .bind(new.id_token_alg.as_str())
        .bind(expires_at)
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        let Some(row) = row else {
            return Err(ClientError::Corrupt(id.to_owned()));
        };
        tx.commit().await?;
        decode(row)
    }

    /// Deletes the client `id` and, through the foreign keys, its consent
    /// grants, codes and token families. First-party clients are refused.
    ///
    /// # Errors
    ///
    /// [`ClientError::NotFound`], [`ClientError::FirstParty`] or
    /// [`ClientError::Db`].
    pub async fn delete(&self, id: &str) -> Result<(), ClientError> {
        let mut tx = self.db.instance_tx().await?;
        let kind: Option<String> =
            sqlx::query_scalar("SELECT kind FROM core.oauth_clients WHERE id = $1 FOR UPDATE")
                .bind(id)
                .fetch_optional(tx.conn())
                .await?;
        match kind.as_deref().map(ClientKind::parse) {
            None => return Err(ClientError::NotFound),
            Some(None) => return Err(ClientError::Corrupt(id.to_owned())),
            Some(Some(ClientKind::FirstParty)) => return Err(ClientError::FirstParty),
            Some(Some(_)) => {}
        }
        sqlx::query("DELETE FROM core.oauth_clients WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

/// Deletes those of `candidates` that hold no grant. The rows are locked
/// first, which waits for transactions adding a grant (their foreign key
/// locks the client row); the grant check then runs on a fresh snapshot
/// (READ COMMITTED), so a just-committed grant is seen and never cascaded
/// away.
async fn delete_without_grants(
    tx: &mut stube_db::InstanceTx,
    candidates: &[String],
) -> Result<u64, ClientError> {
    if candidates.is_empty() {
        return Ok(0);
    }
    sqlx::query("SELECT id FROM core.oauth_clients WHERE id = ANY($1) FOR UPDATE")
        .bind(candidates)
        .execute(tx.conn())
        .await?;
    let deleted = sqlx::query(concat!(
        "DELETE FROM core.oauth_clients c WHERE id = ANY($1) AND ",
        holds_no_grant!()
    ))
    .bind(candidates)
    .execute(tx.conn())
    .await?
    .rows_affected();
    Ok(deleted)
}

fn decode(row: Row) -> Result<Client, ClientError> {
    let (
        id,
        kind,
        name,
        redirect_uris,
        grant_types,
        auth_method,
        id_token_alg,
        created_at,
        last_used_at,
    ) = row;
    let (Some(kind), Some(id_token_alg)) =
        (ClientKind::parse(&kind), KeyAlg::from_jose(&id_token_alg))
    else {
        return Err(ClientError::Corrupt(id));
    };
    let claimed_redirect_uris = match kind {
        ClientKind::FirstParty => FIRST_PARTY
            .iter()
            .find(|seed| seed.id == id)
            .map_or(&[][..], |seed| seed.claimed),
        _ => &[],
    };
    Ok(Client {
        id,
        kind,
        name,
        redirect_uris,
        claimed_redirect_uris,
        grant_types,
        auth_method,
        id_token_alg,
        created_at,
        last_used_at,
    })
}
