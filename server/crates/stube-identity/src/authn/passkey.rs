//! Passkeys (the `authentication` spec): registration and discoverable,
//! usernameless sign-in with user verification required, through
//! `webauthn-rs`. The relying party ID is the host of `public_url`.
//! Ceremony state lives in `core.webauthn_ceremonies` for 5 minutes and is
//! used once.
//!
//! Signature counters (WebAuthn Level 3 §6.1.1, §7.2): the assertion locks
//! the passkey row, rejects it outright when `possibly_cloned` is set, and
//! otherwise lets `webauthn-rs` compare counters after verifying the
//! signature. When either counter is non-zero and the asserted one does not
//! exceed the stored one (§6.1.1), `possibly_cloned` is set in the same
//! transaction and the assertion fails; a higher counter is never accepted
//! afterwards, since the server cannot tell which copy is genuine. Both
//! counters 0 (synced passkeys) is accepted. The counter inside the stored
//! `passkey` JSON decides; `sign_count` mirrors it for listings.

use std::sync::Arc;

use serde_json::Value;
use sha2::{Digest, Sha256};
use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::AccountId;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use webauthn_rs::prelude::{
    CreationChallengeResponse, DiscoverableAuthentication, Passkey, PasskeyRegistration,
    PublicKeyCredential, RegisterPublicKeyCredential, RequestChallengeResponse, Url, Webauthn,
    WebauthnBuilder, WebauthnError,
};

use crate::accounts::NewAccount;
use crate::clock::Clock;
use crate::invitations::FirstMethod;

/// How long a ceremony may take.
const CEREMONY_TTL: Duration = Duration::minutes(5);
/// Longest passkey name, in characters.
const MAX_NAME: usize = 100;

/// A stored passkey's ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PasskeyId(Uuid);

impl PasskeyId {
    /// A passkey ID read back from a page or URL.
    #[must_use]
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// The UUID.
    #[must_use]
    pub const fn uuid(self) -> Uuid {
        self.0
    }
}

/// An in-flight registration or authentication ceremony.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CeremonyId(Uuid);

impl CeremonyId {
    /// The UUID, carried by the page between start and finish.
    #[must_use]
    pub const fn uuid(self) -> Uuid {
        self.0
    }

    /// A ceremony ID read back from the page.
    #[must_use]
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

/// What a ceremony is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CeremonyKind {
    Registration,
    Authentication,
}

impl CeremonyKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Registration => "registration",
            Self::Authentication => "authentication",
        }
    }
}

/// A passkey as its owner lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PasskeyInfo {
    /// The ID.
    pub id: PasskeyId,
    /// The name its owner gave it.
    pub name: String,
    /// Whether a counter regression marked it as possibly cloned.
    pub possibly_cloned: bool,
    /// When it was registered.
    pub created_at: OffsetDateTime,
    /// When it last signed in.
    pub last_used_at: Option<OffsetDateTime>,
}

/// A passkey operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PasskeyError {
    /// The assertion did not sign anyone in; deliberately not more specific.
    #[error("sign-in failed")]
    LoginFailed,
    /// The ceremony is unknown, expired, used or not the caller's.
    #[error("the ceremony is unknown or expired")]
    CeremonyInvalid,
    /// The registration response did not verify.
    #[error("the passkey registration did not verify: {0}")]
    RegistrationFailed(String),
    /// The credential is already registered.
    #[error("this passkey is already registered")]
    AlreadyRegistered,
    /// The name is blank, longer than 100 characters or has control
    /// characters.
    #[error("a passkey name has 1 to 100 characters and no control characters")]
    InvalidName,
    /// No such account or passkey (of the caller).
    #[error("not found")]
    NotFound,
    /// It is the account's last sign-in method.
    #[error("the last sign-in method cannot be deleted")]
    LastCredential,
    /// `public_url` cannot serve as a relying party.
    #[error("passkeys cannot be configured for this public URL: {0}")]
    Config(String),
    /// Serializing state failed.
    #[error("passkey state could not be processed: {0}")]
    Internal(String),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for PasskeyError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

impl From<serde_json::Error> for PasskeyError {
    fn from(error: serde_json::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

/// A verified passkey, ready to be saved.
pub struct PreparedPasskey {
    id: PasskeyId,
    account: AccountId,
    credential_id: Vec<u8>,
    stored: Value,
    sign_count: i64,
    name: String,
}

impl std::fmt::Debug for PreparedPasskey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedPasskey").finish_non_exhaustive()
    }
}

impl PreparedPasskey {
    pub(crate) const fn account(&self) -> AccountId {
        self.account
    }

    /// Stores it; `false` when the credential is registered already.
    pub(crate) async fn insert_in(
        &self,
        tx: &mut InstanceTx,
        now: OffsetDateTime,
    ) -> Result<bool, sqlx::Error> {
        let inserted = sqlx::query(
            "INSERT INTO core.passkeys \
               (id, account_id, credential_id, passkey, name, sign_count, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (credential_id) DO NOTHING",
        )
        .bind(self.id.0)
        .bind(self.account)
        .bind(&self.credential_id)
        .bind(&self.stored)
        .bind(&self.name)
        .bind(self.sign_count)
        .bind(now)
        .execute(tx.conn())
        .await?;
        Ok(inserted.rows_affected() > 0)
    }
}

/// The state of a sign-up ceremony: the account does not exist yet.
#[derive(serde::Serialize, serde::Deserialize)]
struct SignUp {
    username: String,
    display_name: String,
    binding: Vec<u8>,
    registration: PasskeyRegistration,
}

fn binding_digest(binding: &str) -> Vec<u8> {
    Sha256::digest(binding.as_bytes()).to_vec()
}

/// Passkeys of accounts.
#[derive(Clone)]
pub struct Passkeys {
    db: Db,
    /// `None` when `public_url` cannot be a relying party (an IP address,
    /// say): ceremonies then fail with [`PasskeyError::Config`].
    webauthn: Option<Arc<Webauthn>>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for Passkeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Passkeys").finish_non_exhaustive()
    }
}

impl Passkeys {
    /// Passkeys for the relying party at `public_url`, whose host is the
    /// RP ID. WebAuthn needs a domain name there: with an IP address (the
    /// default on a loopback listener) passkey ceremonies are unavailable,
    /// which is logged; stored passkeys can still be listed and removed.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Config`] when `public_url` has a domain name that
    /// still cannot serve as a relying party.
    pub fn new(db: Db, public_url: &Url, clock: Arc<dyn Clock>) -> Result<Self, PasskeyError> {
        let webauthn = if let Some(rp_id) = public_url.domain() {
            Some(Arc::new(
                WebauthnBuilder::new(rp_id, public_url)
                    .and_then(|b| b.rp_name("Stube").build())
                    .map_err(|e| PasskeyError::Config(e.to_string()))?,
            ))
        } else {
            tracing::warn!(
                %public_url,
                "passkeys are unavailable: server.public_url has no domain name"
            );
            None
        };
        Ok(Self {
            db,
            webauthn,
            clock,
        })
    }

    /// Whether passkey ceremonies work at this `public_url`.
    #[must_use]
    pub fn available(&self) -> bool {
        self.webauthn.is_some()
    }

    fn webauthn(&self) -> Result<&Webauthn, PasskeyError> {
        self.webauthn.as_deref().ok_or_else(|| {
            PasskeyError::Config("passkeys need server.public_url with a domain name".into())
        })
    }

    /// Starts registering a passkey for `account`, an active person.
    /// Credentials the account already has are excluded, and the
    /// authenticator is asked for a discoverable credential with user
    /// verification.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::NotFound`] for an unknown, disabled or service
    /// account.
    pub async fn start_registration(
        &self,
        account: AccountId,
    ) -> Result<(CeremonyId, CreationChallengeResponse), PasskeyError> {
        let mut tx = self.db.instance_tx().await?;
        let (username, display_name): (String, String) = sqlx::query_as(
            "SELECT username, display_name FROM core.accounts \
             WHERE id = $1 AND kind = 'person' AND status = 'active'",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?
        .ok_or(PasskeyError::NotFound)?;
        let existing: Vec<Vec<u8>> =
            sqlx::query_scalar("SELECT credential_id FROM core.passkeys WHERE account_id = $1")
                .bind(account)
                .fetch_all(tx.conn())
                .await?;
        tx.commit().await?;
        let (options, state) = self
            .webauthn()?
            .start_passkey_registration(account.uuid(), &username, &display_name, Some(existing))
            .map_err(|e| PasskeyError::Internal(e.to_string()))?;
        let options = require_discoverable(options)?;
        let ceremony = self
            .store_ceremony(
                CeremonyKind::Registration,
                serde_json::to_value(&state)?,
                Some(account),
            )
            .await?;
        Ok((ceremony, options))
    }

    /// Finishes `ceremony` for `account` and stores the passkey as `name`.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::InvalidName`], [`PasskeyError::CeremonyInvalid`],
    /// [`PasskeyError::RegistrationFailed`] (also when the client reports
    /// the credential is not discoverable), [`PasskeyError::NotFound`] when
    /// the account is no longer an active person, or
    /// [`PasskeyError::AlreadyRegistered`].
    pub async fn finish_registration(
        &self,
        account: AccountId,
        ceremony: CeremonyId,
        name: &str,
        response: &RegisterPublicKeyCredential,
    ) -> Result<PasskeyId, PasskeyError> {
        let name =
            crate::accounts::normalize_label(name, MAX_NAME).ok_or(PasskeyError::InvalidName)?;
        let state: PasskeyRegistration = serde_json::from_value(
            self.take_ceremony(ceremony, CeremonyKind::Registration, Some(account))
                .await?
                .ok_or(PasskeyError::CeremonyInvalid)?,
        )?;
        let prepared = self.verify_registration(account, name, &state, response)?;
        let mut tx = self.db.instance_tx().await?;
        let active: Option<AccountId> = sqlx::query_scalar(
            "SELECT id FROM core.accounts \
             WHERE id = $1 AND kind = 'person' AND status = 'active' FOR SHARE",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        if active.is_none() {
            return Err(PasskeyError::NotFound);
        }
        let id = prepared.id;
        let inserted = prepared.insert_in(&mut tx, self.clock.now()).await?;
        tx.commit().await?;
        if !inserted {
            return Err(PasskeyError::AlreadyRegistered);
        }
        Ok(id)
    }

    /// Starts the passkey of somebody who has no account yet. `binding` is what the finish
    /// must present again (the invitation's token); nothing but the ceremony is stored.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Config`], [`PasskeyError::Db`] or [`PasskeyError::Internal`].
    pub async fn start_sign_up(
        &self,
        username: &str,
        display_name: &str,
        binding: &str,
    ) -> Result<(CeremonyId, CreationChallengeResponse), PasskeyError> {
        let account = AccountId::new();
        let (options, state) = self
            .webauthn()?
            .start_passkey_registration(account.uuid(), username, display_name, None)
            .map_err(|e| PasskeyError::Internal(e.to_string()))?;
        let options = require_discoverable(options)?;
        let state = serde_json::to_value(SignUp {
            username: username.to_owned(),
            display_name: display_name.to_owned(),
            binding: binding_digest(binding),
            registration: state,
        })?;
        let ceremony = self
            .store_ceremony(CeremonyKind::Registration, state, Some(account))
            .await?;
        Ok((ceremony, options))
    }

    /// Verifies the answer to [`Self::start_sign_up`]: who asked for the account, and the
    /// passkey to save with it. The ceremony is used up whatever the outcome.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::CeremonyInvalid`] or [`PasskeyError::RegistrationFailed`].
    pub async fn finish_sign_up(
        &self,
        ceremony: CeremonyId,
        binding: &str,
        response: &RegisterPublicKeyCredential,
    ) -> Result<(NewAccount, FirstMethod), PasskeyError> {
        let mut tx = self.db.instance_tx().await?;
        let row: Option<(AccountId, Value)> = sqlx::query_as(
            "DELETE FROM core.webauthn_ceremonies \
             WHERE id = $1 AND kind = $2 AND expires_at > $3 AND state ? 'binding' \
             RETURNING account_id, state",
        )
        .bind(ceremony.0)
        .bind(CeremonyKind::Registration.as_str())
        .bind(self.clock.now())
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        let (account, state) = row.ok_or(PasskeyError::CeremonyInvalid)?;
        let sign_up: SignUp = serde_json::from_value(state)?;
        if sign_up.binding != binding_digest(binding) {
            return Err(PasskeyError::CeremonyInvalid);
        }
        let prepared =
            self.verify_registration(account, "Passkey".into(), &sign_up.registration, response)?;
        Ok((
            NewAccount::person(&sign_up.username, &sign_up.display_name),
            FirstMethod::Passkey(prepared),
        ))
    }

    fn verify_registration(
        &self,
        account: AccountId,
        name: String,
        state: &PasskeyRegistration,
        response: &RegisterPublicKeyCredential,
    ) -> Result<PreparedPasskey, PasskeyError> {
        // An unsigned client hint, but an explicit "not discoverable" means
        // the passkey could never sign in without a username.
        if response
            .extensions
            .cred_props
            .as_ref()
            .and_then(|props| props.rk)
            == Some(false)
        {
            return Err(PasskeyError::RegistrationFailed(
                "the authenticator did not create a discoverable credential".into(),
            ));
        }
        let passkey = self
            .webauthn()?
            .finish_passkey_registration(response, state)
            .map_err(|e| PasskeyError::RegistrationFailed(e.to_string()))?;
        let stored = serde_json::to_value(&passkey)?;
        Ok(PreparedPasskey {
            id: PasskeyId(Uuid::now_v7()),
            account,
            credential_id: AsRef::<[u8]>::as_ref(passkey.cred_id()).to_vec(),
            sign_count: stored["cred"]["counter"].as_i64().unwrap_or(0),
            stored,
            name,
        })
    }

    /// Starts a discoverable sign-in: no username, any registered passkey.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Db`] or [`PasskeyError::Internal`].
    pub async fn start_authentication(
        &self,
    ) -> Result<(CeremonyId, RequestChallengeResponse), PasskeyError> {
        let (options, state) = self
            .webauthn()?
            .start_discoverable_authentication()
            .map_err(|e| PasskeyError::Internal(e.to_string()))?;
        let ceremony = self
            .store_ceremony(
                CeremonyKind::Authentication,
                serde_json::to_value(&state)?,
                None,
            )
            .await?;
        Ok((ceremony, options))
    }

    /// Finishes a discoverable sign-in and returns the account.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::LoginFailed`] for an unknown, expired or used
    /// ceremony, an unknown or deleted credential, a disabled account, a
    /// failed verification, a missing user verification, a possibly cloned
    /// passkey or a counter regression (which flags the passkey).
    pub async fn finish_authentication(
        &self,
        ceremony: CeremonyId,
        credential: &PublicKeyCredential,
    ) -> Result<AccountId, PasskeyError> {
        let Some(state) = self
            .take_ceremony(ceremony, CeremonyKind::Authentication, None)
            .await?
        else {
            return Err(PasskeyError::LoginFailed);
        };
        let state: DiscoverableAuthentication = serde_json::from_value(state)?;
        let Ok((user, credential_id)) = self
            .webauthn()?
            .identify_discoverable_authentication(credential)
        else {
            return Err(PasskeyError::LoginFailed);
        };
        let Ok(account) = AccountId::from_uuid(user) else {
            return Err(PasskeyError::LoginFailed);
        };
        let mut tx = self.db.instance_tx().await?;
        // The account first, then the passkey, as deletion does.
        let active: Option<AccountId> = sqlx::query_scalar(
            "SELECT id FROM core.accounts \
             WHERE id = $1 AND kind = 'person' AND status = 'active' FOR SHARE",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        let row: Option<(Uuid, Value, bool)> = sqlx::query_as(
            "SELECT id, passkey, possibly_cloned FROM core.passkeys \
             WHERE credential_id = $1 AND account_id = $2 FOR UPDATE",
        )
        .bind(credential_id)
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        let (Some(_), Some((id, passkey, false))) = (active, row) else {
            tx.commit().await?;
            return Err(PasskeyError::LoginFailed);
        };
        let mut passkey: Passkey = serde_json::from_value(passkey)?;
        let result = match self
            .webauthn()?
            .finish_discoverable_authentication_v2(credential, state, &passkey)
        {
            Ok(result) if result.user_verified() => result,
            Err(WebauthnError::CredentialPossibleCompromise) => {
                sqlx::query("UPDATE core.passkeys SET possibly_cloned = true WHERE id = $1")
                    .bind(id)
                    .execute(tx.conn())
                    .await?;
                tx.commit().await?;
                tracing::warn!(%account, passkey = %id, "passkey counter regressed; flagged as possibly cloned");
                return Err(PasskeyError::LoginFailed);
            }
            Ok(_) | Err(_) => {
                tx.commit().await?;
                return Err(PasskeyError::LoginFailed);
            }
        };
        passkey.update_credential(&result);
        sqlx::query(
            "UPDATE core.passkeys SET passkey = $2, sign_count = $3, last_used_at = $4 \
             WHERE id = $1",
        )
        .bind(id)
        .bind(serde_json::to_value(&passkey)?)
        .bind(i64::from(result.counter()))
        .bind(self.clock.now())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(account)
    }

    /// `account`'s passkeys, oldest first.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Db`].
    pub async fn list(&self, account: AccountId) -> Result<Vec<PasskeyInfo>, PasskeyError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<(Uuid, String, bool, OffsetDateTime, Option<OffsetDateTime>)> =
            sqlx::query_as(
                "SELECT id, name, possibly_cloned, created_at, last_used_at FROM core.passkeys \
                 WHERE account_id = $1 ORDER BY created_at, id",
            )
            .bind(account)
            .fetch_all(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name, possibly_cloned, created_at, last_used_at)| PasskeyInfo {
                    id: PasskeyId(id),
                    name,
                    possibly_cloned,
                    created_at,
                    last_used_at,
                },
            )
            .collect())
    }

    /// Deletes `account`'s passkey `id`. A passkey flagged possibly cloned
    /// may always be deleted; any other only while another sign-in method
    /// remains (an unflagged passkey or a password with TOTP).
    ///
    /// # Errors
    ///
    /// [`PasskeyError::NotFound`] unless `account` owns the passkey, or
    /// [`PasskeyError::LastCredential`].
    pub async fn delete(&self, account: AccountId, id: PasskeyId) -> Result<(), PasskeyError> {
        let mut tx = self.db.instance_tx().await?;
        // Serializes concurrent deletions of one account's credentials.
        let owner: Option<AccountId> =
            sqlx::query_scalar("SELECT id FROM core.accounts WHERE id = $1 FOR UPDATE")
                .bind(account)
                .fetch_optional(tx.conn())
                .await?;
        if owner.is_none() {
            return Err(PasskeyError::NotFound);
        }
        let flagged: bool = sqlx::query_scalar(
            "SELECT possibly_cloned FROM core.passkeys WHERE id = $1 AND account_id = $2",
        )
        .bind(id.0)
        .bind(account)
        .fetch_optional(tx.conn())
        .await?
        .ok_or(PasskeyError::NotFound)?;
        if !flagged {
            let others: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM core.passkeys \
                                WHERE account_id = $1 AND id <> $2 AND NOT possibly_cloned) \
                     OR EXISTS (SELECT 1 FROM core.password_credentials WHERE account_id = $1)",
            )
            .bind(account)
            .bind(id.0)
            .fetch_one(tx.conn())
            .await?;
            if !others {
                return Err(PasskeyError::LastCredential);
            }
        }
        sqlx::query("DELETE FROM core.passkeys WHERE id = $1 AND account_id = $2")
            .bind(id.0)
            .bind(account)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn store_ceremony(
        &self,
        kind: CeremonyKind,
        state: Value,
        account: Option<AccountId>,
    ) -> Result<CeremonyId, PasskeyError> {
        let id = CeremonyId(Uuid::now_v7());
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        sqlx::query("DELETE FROM core.webauthn_ceremonies WHERE expires_at <= $1")
            .bind(now)
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "INSERT INTO core.webauthn_ceremonies (id, kind, state, account_id, expires_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id.0)
        .bind(kind.as_str())
        .bind(state)
        .bind(account)
        .bind(now + CEREMONY_TTL)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Removes and returns the state of an unexpired ceremony of `kind`
    /// (for `account`, when given); each ceremony is taken once.
    async fn take_ceremony(
        &self,
        id: CeremonyId,
        kind: CeremonyKind,
        account: Option<AccountId>,
    ) -> Result<Option<Value>, PasskeyError> {
        let mut tx = self.db.instance_tx().await?;
        let state = sqlx::query_scalar(
            "DELETE FROM core.webauthn_ceremonies \
             WHERE id = $1 AND kind = $2 AND account_id IS NOT DISTINCT FROM $3 AND expires_at > $4 \
             RETURNING state",
        )
        .bind(id.0)
        .bind(kind.as_str())
        .bind(account)
        .bind(self.clock.now())
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(state)
    }
}

/// The registration options, asking for a discoverable credential so
/// sign-in needs no username. `webauthn-rs` leaves the choice to the
/// authenticator; the server side does not depend on it.
fn require_discoverable(
    options: CreationChallengeResponse,
) -> Result<CreationChallengeResponse, PasskeyError> {
    let mut json = serde_json::to_value(options)?;
    let selection = &mut json["publicKey"]["authenticatorSelection"];
    selection["residentKey"] = Value::from("required");
    selection["requireResidentKey"] = Value::from(true);
    Ok(serde_json::from_value(json)?)
}
