//! Links that set up a device's own calendar and contacts apps (one-tap-device-setup).
//! A link holds a random token, stored as its hash, and works once. Its app password is
//! made only when it is redeemed, so none is ever stored readable. Used, replaced,
//! expired and unknown links, and those whose owner lost access, are told apart nowhere.

pub(crate) mod apple;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use qrcode::QrCode;
use qrcode::render::svg;
use qrcode::types::QrError;
use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{AccountId, HouseholdId, Problem, Role, SessionId};
use time::{Duration, OffsetDateTime};
use url::{Host, Url};
use uuid::Uuid;

use crate::authn::throttle::{Bucket, RateLimited, Throttle, ThrottleError};
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError};
use crate::oauth::token::standing_since;
use crate::tokens::app_passwords::{
    AppPasswordError, AppPasswords, CreatedAppPassword, NewAppPassword,
};
use crate::tokens::pat::{PersonalTokenError, valid_name};

/// How long a link works.
pub const LIFETIME: Duration = Duration::minutes(10);
/// How soon after a link was used another request for it is worth a log line.
const REPEATED_WITHIN: Duration = Duration::minutes(1);

/// The protocol of a device's account for an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Protocol {
    /// Calendars (RFC 4791).
    CalDav,
    /// Contacts (RFC 6352).
    CardDav,
}

impl Protocol {
    /// The protocol a module's manifest calls `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "caldav" => Some(Self::CalDav),
            "carddav" => Some(Self::CardDav),
            _ => None,
        }
    }
}

/// A module that a device's own apps can use.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeviceApp {
    /// The module's id.
    pub id: String,
    /// Its name for people, in English and in every language without one of its own.
    pub name: String,
    /// Its name in other languages, by BCP 47 tag such as `de`.
    pub names: BTreeMap<String, String>,
    /// The account it needs on the device.
    pub protocol: Protocol,
    /// Whether the address of `/.well-known/` for its protocol leads to it. A device that
    /// knows only the server finds no other app of the same protocol.
    pub found: bool,
}

impl DeviceApp {
    /// The module `id`, called `name`, behind an account of `protocol`.
    #[must_use]
    pub fn new(id: &str, name: &str, protocol: Protocol) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            names: BTreeMap::new(),
            protocol,
            found: true,
        }
    }

    /// The same app, called `name` in `language`.
    #[must_use]
    pub fn named(mut self, language: &str, name: &str) -> Self {
        self.names.insert(language.to_owned(), name.to_owned());
        self
    }

    /// Its name in `language`.
    #[must_use]
    pub fn called(&self, language: &str) -> &str {
        self.names.get(language).unwrap_or(&self.name)
    }

    /// The same app, which a device finds only at its own address.
    #[must_use]
    pub fn at_its_own_address(mut self) -> Self {
        self.found = false;
        self
    }
}

/// `apps` in a sentence of `language`, such as "Calendar, Contacts and Tasks".
pub(crate) fn names<'a>(
    apps: impl IntoIterator<Item = &'a DeviceApp>,
    language: &str,
    and: &str,
) -> String {
    let names: Vec<&str> = apps.into_iter().map(|app| app.called(language)).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} {and} {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

/// What a link is asked for.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NewSetup<'a> {
    /// The device's name.
    pub name: &'a str,
    /// The ids of the modules to set up.
    pub apps: &'a [String],
    /// The app passwords of the same device that the new one ends. None of them may open an
    /// app that is not set up now.
    pub replaces: &'a [Uuid],
}

impl<'a> NewSetup<'a> {
    /// A setup of `apps` for the device `name`.
    #[must_use]
    pub const fn new(name: &'a str, apps: &'a [String], replaces: &'a [Uuid]) -> Self {
        Self {
            name,
            apps,
            replaces,
        }
    }
}

/// A new link, shown once.
#[non_exhaustive]
pub struct CreatedSetup {
    /// `<public_url>/device-setup#<token>`.
    pub url: String,
    /// The link as a QR code, an SVG image.
    pub qr_svg: String,
    /// When it stops working.
    pub expires_at: OffsetDateTime,
}

impl fmt::Debug for CreatedSetup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreatedSetup")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// Whom and what a living link is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// The account.
    pub account: AccountId,
    /// Its username.
    pub username: String,
    /// The household.
    pub household: HouseholdId,
    /// The household's name.
    pub household_name: String,
    /// The device's name.
    pub device: String,
    /// The apps to set up.
    pub apps: Vec<DeviceApp>,
}

impl Account {
    /// The apps' names in an English sentence, for the Apple setup file.
    pub(crate) fn app_names(&self) -> String {
        names(&self.apps, "en", "and")
    }
}

/// A redeemed link.
#[derive(Debug)]
#[non_exhaustive]
pub struct Redeemed {
    /// What the link was for.
    pub account: Account,
    /// The app password it made.
    pub password: CreatedAppPassword,
}

/// Making or redeeming a link failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DeviceSetupError {
    /// The device's name is empty, too long or has control characters.
    #[error("a name is 1 to 100 characters")]
    Name,
    /// No app was named.
    #[error("choose at least one app")]
    NoApp,
    /// The app at this position is off or needs no account on a device.
    #[error("this app cannot be set up on a device")]
    App(usize),
    /// A device cannot use the server's public address.
    #[error("a device cannot use this server's address")]
    Address,
    /// An app password to replace is not the account's own in this household.
    #[error("no such app password")]
    Unknown,
    /// The app password to replace at this position opens an app that is not set up now.
    #[error("this app password also opens another app")]
    Wider(usize),
    /// The account made too many links.
    #[error("too many device setup links")]
    RateLimited(RateLimited),
    /// The link does not work.
    #[error("this link does not work")]
    Dead,
    /// The link was used less than a minute ago.
    #[error("this link was just used")]
    Repeated,
    /// The household's modules could not be read.
    #[error("could not read the household's modules")]
    Modules(Problem),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The link could not be drawn as a QR code.
    #[error("could not draw the link")]
    Code(QrError),
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
}

impl From<sqlx::Error> for DeviceSetupError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

impl From<ThrottleError> for DeviceSetupError {
    fn from(error: ThrottleError) -> Self {
        match error {
            ThrottleError::Limited(limited) => Self::RateLimited(limited),
            ThrottleError::Db(error) => Self::Db(error),
        }
    }
}

impl From<AppPasswordError> for DeviceSetupError {
    fn from(error: AppPasswordError) -> Self {
        match error {
            AppPasswordError::Token(PersonalTokenError::InvalidName) => Self::Name,
            AppPasswordError::Db(error) => Self::Db(error),
            AppPasswordError::Random(error) => Self::Random(error),
            _ => Self::Dead,
        }
    }
}

/// Whether a phone or another computer can use `url`: `https`, and not the server's own
/// loopback address.
fn reachable(url: &Url) -> bool {
    let loopback = match url.host() {
        Some(Host::Domain(name)) => name == "localhost" || name.ends_with(".localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_unspecified(),
        Some(Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unspecified(),
        None => true,
    };
    url.scheme() == "https" && !loopback
}

/// A living link's row: account, household, sign-in, the household's name, the device's
/// name, apps, expiry, created.
type LiveRow = (
    AccountId,
    HouseholdId,
    Uuid,
    String,
    String,
    Vec<String>,
    OffsetDateTime,
    OffsetDateTime,
);

/// Device setup links in `core.device_setups`.
#[derive(Clone)]
pub struct DeviceSetups {
    db: Db,
    public_url: Url,
    clock: Arc<dyn Clock>,
    throttle: Throttle,
    passwords: AppPasswords,
    apps: Vec<DeviceApp>,
    modules: Option<Arc<dyn HouseholdModules>>,
}

impl fmt::Debug for DeviceSetups {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceSetups")
            .field("apps", &self.apps)
            .finish_non_exhaustive()
    }
}

impl DeviceSetups {
    /// Links to `public_url`, with no app to set up yet.
    #[must_use]
    pub fn new(db: Db, public_url: Url, clock: Arc<dyn Clock>) -> Self {
        Self {
            throttle: Throttle::new(db.clone()),
            passwords: AppPasswords::new(db.clone(), clock.clone()),
            db,
            public_url,
            clock,
            apps: Vec::new(),
            modules: None,
        }
    }

    /// The same links, offering `apps`.
    #[must_use]
    pub fn with_apps(mut self, apps: Vec<DeviceApp>) -> Self {
        self.apps = apps;
        self
    }

    /// The same links, only for the apps `modules` has on in the household. Without it
    /// every app is on.
    #[must_use]
    pub fn with_modules(mut self, modules: Arc<dyn HouseholdModules>) -> Self {
        self.modules = Some(modules);
        self
    }

    /// The offered apps `ids` names, once each and in their order; the position of the
    /// first one that is off or not offered.
    async fn offered(
        &self,
        household: HouseholdId,
        ids: &[String],
    ) -> Result<Vec<DeviceApp>, DeviceSetupError> {
        let on = match &self.modules {
            Some(modules) => Some(
                modules
                    .enabled_set(household)
                    .await
                    .map_err(DeviceSetupError::Modules)?,
            ),
            None => None,
        };
        let mut apps: Vec<DeviceApp> = Vec::new();
        for (at, id) in ids.iter().enumerate() {
            let app = self
                .apps
                .iter()
                .find(|app| app.id == *id && on.as_ref().is_none_or(|on| on.contains(id)))
                .ok_or(DeviceSetupError::App(at))?;
            if !apps.contains(app) {
                apps.push(app.clone());
            }
        }
        Ok(apps)
    }

    /// Makes `account`'s link in `household`, ending its last one there. The link ends with
    /// the sign-in `session`. The caller has checked that the account may use the apps' data
    /// and signed in recently.
    ///
    /// # Errors
    ///
    /// What the request got wrong, [`DeviceSetupError::Address`],
    /// [`DeviceSetupError::RateLimited`], or a failure.
    pub async fn create(
        &self,
        account: AccountId,
        household: HouseholdId,
        session: SessionId,
        request: &NewSetup<'_>,
    ) -> Result<CreatedSetup, DeviceSetupError> {
        if !reachable(&self.public_url) {
            return Err(DeviceSetupError::Address);
        }
        let name = valid_name(request.name).map_err(|_| DeviceSetupError::Name)?;
        if request.apps.is_empty() {
            return Err(DeviceSetupError::NoApp);
        }
        let apps: Vec<String> = self
            .offered(household, request.apps)
            .await?
            .into_iter()
            .map(|app| app.id)
            .collect();
        let now = self.clock.now();
        // Every link counts, used or not.
        let _counted = self
            .throttle
            .reserve(Bucket::DeviceSetupAccount, &account.to_string(), now)
            .await?;
        let token = OpaqueToken::generate(OpaqueKind::Bare)?;
        let expires_at = now + LIFETIME;
        let mut tx = self.db.instance_tx().await?;
        let own: Vec<(Uuid, Vec<String>)> = sqlx::query_as(
            "SELECT id, scopes FROM core.app_passwords \
             WHERE id = ANY($1) AND account_id = $2 AND household_id = $3",
        )
        .bind(request.replaces)
        .bind(account)
        .bind(household)
        .fetch_all(tx.conn())
        .await?;
        let allowed = scopes_of(&apps);
        for (at, replaced) in request.replaces.iter().enumerate() {
            let (_, scopes) = own
                .iter()
                .find(|(id, _)| id == replaced)
                .ok_or(DeviceSetupError::Unknown)?;
            if !scopes.iter().all(|scope| allowed.contains(scope)) {
                return Err(DeviceSetupError::Wider(at));
            }
        }
        sqlx::query(
            "INSERT INTO core.device_setups \
               (account_id, household_id, token_hash, name, apps, replaces, created_at, \
                expires_at, session_id) \
             VALUES ($1, $2, $3, $4, $5, $6, now(), $7, $8) \
             ON CONFLICT (account_id, household_id) DO UPDATE SET \
               session_id = EXCLUDED.session_id, \
               token_hash = EXCLUDED.token_hash, name = EXCLUDED.name, apps = EXCLUDED.apps, \
               replaces = EXCLUDED.replaces, created_at = EXCLUDED.created_at, \
               expires_at = EXCLUDED.expires_at, used_at = NULL",
        )
        .bind(account)
        .bind(household)
        .bind(token.hash().as_bytes().as_slice())
        .bind(name)
        .bind(&apps)
        .bind(request.replaces)
        .bind(expires_at)
        .bind(session.uuid())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        let mut url = self.public_url.clone();
        url.set_path("/device-setup");
        url.set_fragment(Some(token.expose()));
        // A link this short always fits.
        let code = QrCode::new(url.as_str()).map_err(DeviceSetupError::Code)?;
        Ok(CreatedSetup {
            url: url.into(),
            qr_svg: code.render::<svg::Color<'_>>().build(),
            expires_at,
        })
    }

    /// Whom and what the living link `token` is for; the link keeps working.
    ///
    /// # Errors
    ///
    /// [`DeviceSetupError::Dead`] for every link that does not work, or a failure.
    pub async fn details(&self, token: &str) -> Result<Account, DeviceSetupError> {
        let token = OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(DeviceSetupError::Dead)?;
        self.live(&token).await
    }

    async fn live(&self, token: &OpaqueToken) -> Result<Account, DeviceSetupError> {
        let mut tx = self.db.instance_tx().await?;
        let row: Option<LiveRow> = sqlx::query_as(
            "SELECT s.account_id, s.household_id, s.session_id, h.name, s.name, s.apps, \
               s.expires_at, s.created_at \
             FROM core.device_setups s JOIN core.households h ON h.id = s.household_id \
             WHERE s.token_hash = $1 AND s.used_at IS NULL AND s.expires_at > $2",
        )
        .bind(token.hash().as_bytes().as_slice())
        .bind(self.clock.now())
        .fetch_optional(tx.conn())
        .await?;
        let (account, household, session, household_name, device, apps, expires_at, created_at) =
            row.ok_or(DeviceSetupError::Dead)?;
        let username = member(&mut tx, account, household, session, expires_at, created_at).await?;
        tx.commit().await?;
        let apps = self
            .offered(household, &apps)
            .await
            .map_err(|error| match error {
                DeviceSetupError::App(_) => DeviceSetupError::Dead,
                error => error,
            })?;
        Ok(Account {
            account,
            username,
            household,
            household_name,
            device,
            apps,
        })
    }

    /// Uses up the link `token` and makes its app password, both or neither.
    ///
    /// # Errors
    ///
    /// [`DeviceSetupError::Dead`] for every link that does not work,
    /// [`DeviceSetupError::Repeated`] for one used within the last minute, or a failure,
    /// after which the link still works.
    pub async fn redeem(&self, token: &str) -> Result<Redeemed, DeviceSetupError> {
        let token = OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(DeviceSetupError::Dead)?;
        let account = match self.live(&token).await {
            Ok(account) => account,
            Err(DeviceSetupError::Dead) => return Err(self.dead(&token).await?),
            Err(error) => return Err(error),
        };
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let claimed: Option<(Vec<Uuid>, Uuid, OffsetDateTime, OffsetDateTime)> = sqlx::query_as(
            "UPDATE core.device_setups SET used_at = $2 \
             WHERE token_hash = $1 AND used_at IS NULL AND expires_at > $2 \
             RETURNING replaces, session_id, expires_at, created_at",
        )
        .bind(token.hash().as_bytes().as_slice())
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        let Some((replaces, session, expires_at, created_at)) = claimed else {
            drop(tx);
            return Err(self.dead(&token).await?);
        };
        // Again: access may have ended since, and a removal now waits for this transaction.
        member(
            &mut tx,
            account.account,
            account.household,
            session,
            expires_at,
            created_at,
        )
        .await?;
        let scopes = scopes_of(account.apps.iter().map(|app| &app.id));
        let replaces = supersede(&mut tx, &account, &scopes, replaces).await?;
        let scopes: Vec<&str> = scopes.iter().map(String::as_str).collect();
        let password = self
            .passwords
            .create_in(
                &mut tx,
                account.account,
                account.household,
                &NewAppPassword {
                    name: &account.device,
                    scopes: &scopes,
                },
                &replaces,
            )
            .await?;
        tx.commit().await?;
        Ok(Redeemed { account, password })
    }

    /// Which dead link `token` is. One that was just used is logged: a browser that asks
    /// twice for its download would show up here.
    async fn dead(&self, token: &OpaqueToken) -> Result<DeviceSetupError, DeviceSetupError> {
        let mut tx = self.db.instance_tx().await?;
        let repeated: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.device_setups \
               WHERE token_hash = $1 AND used_at > $2)",
        )
        .bind(token.hash().as_bytes().as_slice())
        .bind(self.clock.now() - REPEATED_WITHIN)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        if repeated {
            tracing::info!("a device setup link was requested again within a minute of its use");
            return Ok(DeviceSetupError::Repeated);
        }
        Ok(DeviceSetupError::Dead)
    }

    /// Deletes expired links; returns how many.
    ///
    /// # Errors
    ///
    /// [`DbError`] when the database fails.
    pub async fn sweep(&self) -> Result<u64, DbError> {
        let mut tx = self.db.instance_tx().await?;
        let deleted = sqlx::query("DELETE FROM core.device_setups WHERE expires_at <= $1")
            .bind(self.clock.now())
            .execute(tx.conn())
            .await
            .map_err(DbError::Sqlx)?
            .rows_affected();
        tx.commit().await?;
        Ok(deleted)
    }
}

/// The username of the `account` that made a link, while it may still use the apps of
/// `household` and its sign-in `session` has not ended. `created_at` is the database's time,
/// like the membership's; a member's sign-out has the server's, like `expires_at`.
async fn member(
    tx: &mut InstanceTx,
    account: AccountId,
    household: HouseholdId,
    session: Uuid,
    expires_at: OffsetDateTime,
    created_at: OffsetDateTime,
) -> Result<String, DeviceSetupError> {
    let signed_out: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM core.revoked_sids WHERE sid = $1)")
            .bind(session)
            .fetch_one(tx.conn())
            .await?;
    if signed_out {
        return Err(DeviceSetupError::Dead);
    }
    standing_since(tx, account, Some(household), Some(expires_at - LIFETIME))
        .await?
        .filter(|standing| standing.covers(created_at))
        // Guests may not use the apps; the modules check it again on every request.
        .filter(|standing| !matches!(standing.role, None | Some(Role::Guest)))
        .map(|standing| standing.username().to_owned())
        .ok_or(DeviceSetupError::Dead)
}

/// The scopes that an app password for `apps` gets.
fn scopes_of<'a>(apps: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    apps.into_iter()
        .flat_map(|app| [format!("{app}:read"), format!("{app}:write")])
        .collect()
}

/// The passwords a device really uses, looking behind `replaced` and whatever those were to
/// replace. Those that were never used are deleted, and so are others that wait to replace
/// the same ones, unless they open more than `scopes`. A device set up several times then
/// keeps only what it uses.
async fn supersede(
    tx: &mut InstanceTx,
    account: &Account,
    scopes: &[String],
    replaced: Vec<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut used = Vec::new();
    let mut next = replaced;
    while !next.is_empty() {
        while let Some(id) = next.pop() {
            let row: Option<(bool, Vec<Uuid>)> = sqlx::query_as(
                "SELECT last_used_at IS NOT NULL, replaces FROM core.app_passwords \
                 WHERE id = $1 AND account_id = $2 AND household_id = $3 FOR UPDATE",
            )
            .bind(id)
            .bind(account.account)
            .bind(account.household)
            .fetch_optional(tx.conn())
            .await?;
            match row {
                Some((true, _)) if !used.contains(&id) => used.push(id),
                Some((false, before)) => {
                    sqlx::query("DELETE FROM core.app_passwords WHERE id = $1")
                        .bind(id)
                        .execute(tx.conn())
                        .await?;
                    next.extend(before);
                }
                _ => {}
            }
        }
        next = sqlx::query_scalar(
            "SELECT id FROM core.app_passwords \
             WHERE replaces && $1 AND account_id = $2 AND household_id = $3 \
               AND last_used_at IS NULL AND scopes <@ $4",
        )
        .bind(&used)
        .bind(account.account)
        .bind(account.household)
        .bind(scopes)
        .fetch_all(tx.conn())
        .await?;
    }
    Ok(used)
}
