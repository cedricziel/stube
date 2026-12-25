//! The upstream `OpenID` Providers of the instance (the `federation` spec,
//! "Upstream provider configuration"). The issuer is checked against its
//! discovery document when a provider is added, and the client secret is
//! sealed and never read back out.

use std::sync::Arc;

use stube_db::{Db, DbError};
use stube_sdk::sealer::{SealError, Sealer};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::{DiscoveryError, Upstream, discover};

/// `Sealer` purpose of a provider's client secret; the context is its ID.
const SECRET_SEAL_PURPOSE: &str = "identity/upstream-client-secret/v1";
/// Longest accepted text field.
const MAX_LEN: usize = 255;
/// Longest accepted slug.
const MAX_SLUG_LEN: usize = 32;
/// Most scopes a provider may be asked for.
const MAX_SCOPES: usize = 20;

/// A configured provider, without its client secret.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches, as the table and the API spell them"
)]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Provider {
    /// Its id.
    pub id: Uuid,
    /// Its name in `/login/federated/{slug}`.
    pub slug: String,
    /// The name shown to people.
    pub display_name: String,
    /// The issuer, as its discovery document spells it.
    pub issuer: String,
    /// Stube's client ID at the provider.
    pub client_id: String,
    /// Whether a client secret is set.
    pub has_client_secret: bool,
    /// The scopes requested at sign-in.
    pub scopes: Vec<String>,
    /// Whether people can sign in through it.
    pub enabled: bool,
    /// Whether it may create accounts.
    pub allow_account_creation: bool,
    /// Whether household join rules may name it.
    pub trusted_for_auto_join: bool,
}

/// A provider to add.
#[derive(Debug, Clone)]
pub struct NewProvider {
    /// Its name in `/login/federated/{slug}`.
    pub slug: String,
    /// The name shown to people.
    pub display_name: String,
    /// The issuer.
    pub issuer: String,
    /// The settings that can change later.
    pub settings: ProviderSettings,
}

/// The settings of a provider that can change after it was added. The slug
/// and issuer cannot: the provider's registered redirect names the one, and
/// links to accounts the other.
#[derive(Clone)]
pub struct ProviderSettings {
    /// Stube's client ID at the provider.
    pub client_id: String,
    /// The client secret; `None` for a public client.
    pub client_secret: Option<Zeroizing<String>>,
    /// The scopes requested at sign-in; `openid` is required.
    pub scopes: Vec<String>,
    /// Whether people can sign in through it.
    pub enabled: bool,
    /// Whether it may create accounts.
    pub allow_account_creation: bool,
    /// Whether household join rules may name it.
    pub trusted_for_auto_join: bool,
}

impl std::fmt::Debug for ProviderSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSettings")
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// A change of some settings; `None` keeps the current value.
#[derive(Clone, Default)]
pub struct ProviderChange {
    /// The name shown to people.
    pub display_name: Option<String>,
    /// Stube's client ID at the provider.
    pub client_id: Option<String>,
    /// The client secret; `Some(None)` removes it.
    pub client_secret: Option<Option<Zeroizing<String>>>,
    /// The scopes requested at sign-in.
    pub scopes: Option<Vec<String>>,
    /// Whether people can sign in through it.
    pub enabled: Option<bool>,
    /// Whether it may create accounts.
    pub allow_account_creation: Option<bool>,
    /// Whether household join rules may name it.
    pub trusted_for_auto_join: Option<bool>,
}

impl std::fmt::Debug for ProviderChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderChange").finish_non_exhaustive()
    }
}

/// A provider operation was refused or failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ProviderError {
    /// A field is not acceptable.
    #[error("{message}")]
    Validation {
        /// The JSON pointer of the offending field.
        pointer: &'static str,
        /// What is wrong.
        message: String,
    },
    /// The issuer's discovery document was refused.
    #[error(transparent)]
    Discovery(#[from] DiscoveryError),
    /// Another provider has the slug.
    #[error("another provider has this slug")]
    SlugTaken,
    /// Another provider has the issuer: a link is found by issuer and
    /// subject, so either provider would sign the same people in.
    #[error("another provider has this issuer")]
    IssuerTaken,
    /// Accounts are linked to identities of the provider.
    #[error("people still sign in through this provider; disable it instead")]
    InUse,
    /// The provider does not exist.
    #[error("not found")]
    NotFound,
    /// The client secret could not be sealed or opened.
    #[error(transparent)]
    Seal(#[from] SealError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for ProviderError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

fn invalid(pointer: &'static str, message: impl Into<String>) -> ProviderError {
    ProviderError::Validation {
        pointer,
        message: message.into(),
    }
}

type Row = (
    Uuid,
    String,
    String,
    String,
    String,
    bool,
    Vec<String>,
    bool,
    bool,
    bool,
);

/// The columns of [`Row`].
macro_rules! columns {
    () => {
        "id, slug, display_name, issuer, client_id, client_secret_sealed IS NOT NULL, scopes, \
         enabled, allow_account_creation, trusted_for_auto_join"
    };
}

fn provider(row: Row) -> Provider {
    let (
        id,
        slug,
        display_name,
        issuer,
        client_id,
        has_client_secret,
        scopes,
        enabled,
        allow_account_creation,
        trusted_for_auto_join,
    ) = row;
    Provider {
        id,
        slug,
        display_name,
        issuer,
        client_id,
        has_client_secret,
        scopes,
        enabled,
        allow_account_creation,
        trusted_for_auto_join,
    }
}

/// The upstream providers.
#[derive(Clone)]
pub struct Providers {
    db: Db,
    sealer: Arc<dyn Sealer>,
    upstream: Arc<dyn Upstream>,
}

impl std::fmt::Debug for Providers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Providers").finish_non_exhaustive()
    }
}

impl Providers {
    /// The providers stored in `db`, reached through `upstream`.
    #[must_use]
    pub fn new(db: Db, sealer: Arc<dyn Sealer>, upstream: Arc<dyn Upstream>) -> Self {
        Self {
            db,
            sealer,
            upstream,
        }
    }

    /// Every provider, by name.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Db`].
    pub async fn list(&self) -> Result<Vec<Provider>, ProviderError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM core.identity_providers ORDER BY display_name, id"
        ))
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().map(provider).collect())
    }

    /// The provider `id`.
    ///
    /// # Errors
    ///
    /// [`ProviderError::NotFound`] or [`ProviderError::Db`].
    pub async fn get(&self, id: Uuid) -> Result<Provider, ProviderError> {
        let mut tx = self.db.instance_tx().await?;
        let row: Option<Row> = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM core.identity_providers WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        row.map(provider).ok_or(ProviderError::NotFound)
    }

    /// The enabled provider `slug` and its client secret, if it has one.
    ///
    /// # Errors
    ///
    /// [`ProviderError::NotFound`] for an unknown or disabled provider, or
    /// [`ProviderError::Seal`].
    pub(super) async fn for_sign_in(
        &self,
        slug: &str,
    ) -> Result<(Provider, Option<Zeroizing<String>>), ProviderError> {
        let mut tx = self.db.instance_tx().await?;
        let found: Option<(Uuid, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT id, client_secret_sealed FROM core.identity_providers \
             WHERE slug = $1 AND enabled",
        )
        .bind(slug)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        let (id, sealed) = found.ok_or(ProviderError::NotFound)?;
        let secret = sealed
            .map(|sealed| {
                let opened = self
                    .sealer
                    .open(SECRET_SEAL_PURPOSE, id.as_bytes(), &sealed)?;
                String::from_utf8(opened)
                    .map(Zeroizing::new)
                    .map_err(|_| SealError::Invalid)
            })
            .transpose()?;
        Ok((self.get(id).await?, secret))
    }

    /// Adds `new` once its issuer serves a discovery document naming it.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Validation`], [`ProviderError::Discovery`],
    /// [`ProviderError::SlugTaken`] or [`ProviderError::IssuerTaken`].
    pub async fn create(&self, new: NewProvider) -> Result<Provider, ProviderError> {
        check_slug(&new.slug)?;
        let display_name = text("/display_name", &new.display_name)?;
        check_issuer(&new.issuer)?;
        let settings = new.settings;
        let client_id = text("/client_id", &settings.client_id)?;
        check_scopes(&settings.scopes)?;
        let id = Uuid::now_v7();
        let secret = settings
            .client_secret
            .as_ref()
            .map(|secret| self.seal(id, secret))
            .transpose()?;
        discover(self.upstream.as_ref(), &new.issuer).await?;
        let mut tx = self.db.instance_tx().await?;
        let row: Row = sqlx::query_as(concat!(
            "INSERT INTO core.identity_providers (id, slug, display_name, issuer, client_id, \
               client_secret_sealed, scopes, enabled, allow_account_creation, \
               trusted_for_auto_join) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING ",
            columns!()
        ))
        .bind(id)
        .bind(&new.slug)
        .bind(display_name)
        .bind(&new.issuer)
        .bind(client_id)
        .bind(secret)
        .bind(&settings.scopes)
        .bind(settings.enabled)
        .bind(settings.allow_account_creation)
        .bind(settings.trusted_for_auto_join)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| match error {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                if db.constraint() == Some("identity_providers_issuer_key") {
                    ProviderError::IssuerTaken
                } else {
                    ProviderError::SlugTaken
                }
            }
            error => error.into(),
        })?;
        tx.commit().await?;
        Ok(provider(row))
    }

    /// Changes the settings `change` names of the provider `id`.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Validation`] or [`ProviderError::NotFound`].
    pub async fn update(
        &self,
        id: Uuid,
        change: ProviderChange,
    ) -> Result<Provider, ProviderError> {
        let display_name = change
            .display_name
            .as_deref()
            .map(|name| text("/display_name", name))
            .transpose()?;
        let client_id = change
            .client_id
            .as_deref()
            .map(|client| text("/client_id", client))
            .transpose()?;
        if let Some(scopes) = &change.scopes {
            check_scopes(scopes)?;
        }
        let replaces_secret = change.client_secret.is_some();
        let secret = change
            .client_secret
            .flatten()
            .map(|secret| self.seal(id, &secret))
            .transpose()?;
        let mut tx = self.db.instance_tx().await?;
        let row: Option<Row> = sqlx::query_as(concat!(
            "UPDATE core.identity_providers SET \
               display_name = coalesce($2, display_name), \
               client_id = coalesce($3, client_id), \
               client_secret_sealed = CASE WHEN $4 THEN $5 ELSE client_secret_sealed END, \
               scopes = coalesce($6, scopes), \
               enabled = coalesce($7, enabled), \
               allow_account_creation = coalesce($8, allow_account_creation), \
               trusted_for_auto_join = coalesce($9, trusted_for_auto_join) \
             WHERE id = $1 RETURNING ",
            columns!()
        ))
        .bind(id)
        .bind(display_name)
        .bind(client_id)
        .bind(replaces_secret)
        .bind(secret)
        .bind(change.scopes)
        .bind(change.enabled)
        .bind(change.allow_account_creation)
        .bind(change.trusted_for_auto_join)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        row.map(provider).ok_or(ProviderError::NotFound)
    }

    /// Deletes the provider `id`, and with it the join rules that name it.
    ///
    /// # Errors
    ///
    /// [`ProviderError::InUse`] while accounts are linked to identities of
    /// it, or [`ProviderError::NotFound`].
    pub async fn delete(&self, id: Uuid) -> Result<(), ProviderError> {
        let mut tx = self.db.instance_tx().await?;
        let deleted = sqlx::query("DELETE FROM core.identity_providers WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .map_err(|error| match error {
                sqlx::Error::Database(db) if db.is_foreign_key_violation() => ProviderError::InUse,
                error => error.into(),
            })?;
        tx.commit().await?;
        if deleted.rows_affected() == 0 {
            return Err(ProviderError::NotFound);
        }
        Ok(())
    }

    fn seal(&self, id: Uuid, secret: &str) -> Result<Vec<u8>, ProviderError> {
        if secret.is_empty() || secret.len() > 1024 {
            return Err(invalid(
                "/client_secret",
                "a client secret has 1 to 1024 bytes; send null for a client without one",
            ));
        }
        Ok(self
            .sealer
            .seal(SECRET_SEAL_PURPOSE, id.as_bytes(), secret.as_bytes())?)
    }
}

/// `value`, trimmed, when it is a non-empty line of reasonable length.
fn text<'a>(pointer: &'static str, value: &'a str) -> Result<&'a str, ProviderError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(invalid(pointer, "this field is empty"));
    }
    if value.chars().count() > MAX_LEN || value.chars().any(char::is_control) {
        return Err(invalid(
            pointer,
            format!("use at most {MAX_LEN} characters on one line"),
        ));
    }
    Ok(value)
}

fn check_slug(slug: &str) -> Result<(), ProviderError> {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if slug.is_empty()
        || slug.len() > MAX_SLUG_LEN
        || slug.starts_with('-')
        || !slug.bytes().all(allowed)
    {
        return Err(invalid(
            "/slug",
            format!(
                "a slug has 1 to {MAX_SLUG_LEN} lowercase letters, digits or hyphens, and does \
                 not start with a hyphen"
            ),
        ));
    }
    Ok(())
}

/// An issuer is an `https` URL without credentials, query or fragment.
fn check_issuer(issuer: &str) -> Result<(), ProviderError> {
    let ok = Url::parse(issuer).is_ok_and(|url| {
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    });
    if ok && issuer.len() <= 1024 {
        Ok(())
    } else {
        Err(invalid(
            "/issuer",
            "an issuer is an https URL without a query or fragment",
        ))
    }
}

fn check_scopes(scopes: &[String]) -> Result<(), ProviderError> {
    // RFC 6749 §3.3 scope-token.
    let token = |scope: &String| {
        !scope.is_empty()
            && scope.len() <= MAX_LEN
            && scope
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
    };
    if !scopes.iter().any(|scope| scope == "openid") {
        return Err(invalid("/scopes", "the scopes must include `openid`"));
    }
    if scopes.len() > MAX_SCOPES || !scopes.iter().all(token) {
        return Err(invalid(
            "/scopes",
            format!("use at most {MAX_SCOPES} scope names without spaces or quotes"),
        ));
    }
    Ok(())
}
