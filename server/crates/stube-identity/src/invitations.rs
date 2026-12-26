//! Invitation links (the `accounts` spec, "Invitations"): created by owners
//! and admins, shown once as `<public_url>/invite/<token>`, stored as the
//! token's hash. Expired, revoked, used-up and unknown tokens are told apart
//! nowhere: each is [`AccountError::NotFound`].

use std::sync::Arc;

use stube_db::{Db, InstanceTx};
use stube_sdk::{AccountId, HouseholdId, Role};
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use crate::accounts::{AccountError, Accounts, NewAccount, parse_role, role_str};
use crate::authn::passkey::PreparedPasskey;
use crate::authn::password::PreparedPassword;
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken};

/// The validity of a new invitation unless the creator picks one.
pub const DEFAULT_VALIDITY_DAYS: i64 = 7;
/// The longest validity.
pub const MAX_VALIDITY_DAYS: i64 = 30;
/// The most uses one invitation may allow.
pub const MAX_USES: i32 = 100;

/// A pending invitation, without its token.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Invitation {
    /// Its id.
    pub id: Uuid,
    /// The role it grants.
    pub role: Role,
    /// When it stops admitting anyone.
    pub expires_at: OffsetDateTime,
    /// How many accounts it admits.
    pub max_uses: i32,
    /// How many it has admitted.
    pub uses: i32,
    /// When it was created.
    pub created_at: OffsetDateTime,
}

/// A new invitation and its link, shown once.
#[derive(Debug)]
#[non_exhaustive]
pub struct Created {
    /// The invitation.
    pub invitation: Invitation,
    /// `<public_url>/invite/<token>`.
    pub url: String,
}

/// What an accepted invitation admitted the account to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Accepted {
    /// The household.
    pub household: HouseholdId,
    /// The role the account now holds there.
    pub role: Role,
}

/// Creates, lists, revokes and accepts invitations.
#[derive(Debug, Clone)]
pub struct Invitations {
    db: Db,
    public_url: Url,
    clock: Arc<dyn Clock>,
}

type Row = (Uuid, String, OffsetDateTime, i32, i32, OffsetDateTime);

fn invitation(
    (id, role, expires_at, max_uses, uses, created_at): Row,
) -> Result<Invitation, AccountError> {
    Ok(Invitation {
        id,
        role: parse_role(&role)?,
        expires_at,
        max_uses,
        uses,
        created_at,
    })
}

impl Invitations {
    /// The service on `db`, linking to `public_url`.
    #[must_use]
    pub fn new(db: Db, public_url: Url, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            public_url,
            clock,
        }
    }

    /// Creates an invitation to `household` by `creator` for `role`, valid
    /// for `days` and `max_uses` accounts. The caller has checked that
    /// `creator` may grant `role`.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an unknown or deleted household.
    pub async fn create(
        &self,
        household: HouseholdId,
        creator: AccountId,
        role: Role,
        days: i64,
        max_uses: i32,
    ) -> Result<Created, AccountError> {
        let token = OpaqueToken::generate(OpaqueKind::Bare)?;
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let row: Option<Row> = sqlx::query_as(
            "INSERT INTO core.invitations \
               (id, household_id, token_hash, role, max_uses, expires_at, created_by, created_at) \
             SELECT $1, h.id, $3, $4, $5, $6, $7, $8 FROM core.households h \
             WHERE h.id = $2 AND h.deleted_at IS NULL \
             RETURNING id, role, expires_at, max_uses, uses, created_at",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(token.hash().as_bytes().as_slice())
        .bind(role_str(role))
        .bind(max_uses)
        .bind(now + Duration::days(days))
        .bind(creator)
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        let invitation = invitation(row.ok_or(AccountError::NotFound)?)?;
        tx.commit().await?;
        let url = format!(
            "{}/invite/{}",
            self.public_url.as_str().trim_end_matches('/'),
            token.expose()
        );
        Ok(Created { invitation, url })
    }

    /// The pending invitations of `household`, newest first.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn pending(&self, household: HouseholdId) -> Result<Vec<Invitation>, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, role, expires_at, max_uses, uses, created_at FROM core.invitations \
             WHERE household_id = $1 AND revoked_at IS NULL AND expires_at > $2 \
               AND uses < max_uses \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(household)
        .bind(self.clock.now())
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        rows.into_iter().map(invitation).collect()
    }

    /// Revokes invitation `id` of `household`; revoking it again changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] when `household` has no such invitation.
    pub async fn revoke(&self, household: HouseholdId, id: Uuid) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let updated = sqlx::query(
            "UPDATE core.invitations SET revoked_at = coalesce(revoked_at, $3) \
             WHERE id = $1 AND household_id = $2",
        )
        .bind(id)
        .bind(household)
        .bind(self.clock.now())
        .execute(tx.conn())
        .await?;
        if updated.rows_affected() == 0 {
            return Err(AccountError::NotFound);
        }
        tx.commit().await?;
        Ok(())
    }

    /// The household name and role of the live invitation `token` names,
    /// for the invitation page; `None` for every invalid token alike.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn preview(&self, token: &str) -> Result<Option<Preview>, AccountError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::Bare, token) else {
            return Ok(None);
        };
        let mut tx = self.db.instance_tx().await?;
        let live = live(&mut tx, &token, self.clock.now()).await?;
        tx.commit().await?;
        let Some(live) = live else {
            return Ok(None);
        };
        Ok(Some(Preview {
            household_name: live.household_name,
            role: live.role,
        }))
    }

    /// Admits `account` with the invitation `token` names, counting one use
    /// in the same transaction.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for a malformed, unknown, expired,
    /// revoked or used-up token or a deleted or suspended household, alike;
    /// [`AccountError::AlreadyMember`] (the use is not counted) and the
    /// refusals of [`Accounts::add_member`].
    pub async fn accept(&self, token: &str, account: AccountId) -> Result<Accepted, AccountError> {
        let token = OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(AccountError::NotFound)?;
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let live = live(&mut tx, &token, now)
            .await?
            .ok_or(AccountError::NotFound)?;
        let accepted = admit(&mut tx, &token, now, &live, account).await?;
        tx.commit().await?;
        Ok(accepted)
    }

    /// Creates the account `new` and admits it with the invitation `token`
    /// names, all in one transaction: a dead link creates no account, and
    /// a taken username admits nobody.
    ///
    /// # Errors
    ///
    /// As [`Self::accept`], and the refusals of [`Accounts::create`].
    pub async fn join(
        &self,
        token: &str,
        new: NewAccount,
    ) -> Result<(AccountId, Accepted), AccountError> {
        let token = OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(AccountError::NotFound)?;
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let live = live(&mut tx, &token, now)
            .await?
            .ok_or(AccountError::NotFound)?;
        let account = Accounts::create_in(&mut tx, new).await?.id;
        let accepted = admit(&mut tx, &token, now, &live, account).await?;
        tx.commit().await?;
        Ok((account, accepted))
    }

    /// [`Self::join`] with the account's first sign-in method: account, membership, the use
    /// of the invitation and the method are saved in one transaction, or none of them.
    ///
    /// # Errors
    ///
    /// As [`Self::join`], and [`AccountError::CredentialInUse`].
    pub async fn join_with(
        &self,
        token: &str,
        new: NewAccount,
        method: FirstMethod,
    ) -> Result<(AccountId, Accepted), AccountError> {
        let token = OpaqueToken::parse(OpaqueKind::Bare, token).ok_or(AccountError::NotFound)?;
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let live = live(&mut tx, &token, now)
            .await?
            .ok_or(AccountError::NotFound)?;
        let account = Accounts::create_as_in(&mut tx, method.account(), new)
            .await?
            .id;
        let accepted = admit(&mut tx, &token, now, &live, account).await?;
        match method {
            FirstMethod::Password(password) => password.insert_in(&mut tx, now).await?,
            FirstMethod::Passkey(passkey) => {
                if !passkey.insert_in(&mut tx, now).await? {
                    return Err(AccountError::CredentialInUse);
                }
            }
        }
        tx.commit().await?;
        Ok((account, accepted))
    }
}

/// The first way to sign in of an account an invitation makes, checked and not yet stored.
#[derive(Debug)]
#[non_exhaustive]
pub enum FirstMethod {
    /// A password with its authenticator.
    Password(PreparedPassword),
    /// A passkey.
    Passkey(PreparedPasskey),
}

impl FirstMethod {
    /// The account the method was made for.
    #[must_use]
    pub const fn account(&self) -> AccountId {
        match self {
            Self::Password(password) => password.account(),
            Self::Passkey(passkey) => passkey.account(),
        }
    }
}

/// What the invitation page shows before anyone accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Preview {
    /// The household's name.
    pub household_name: String,
    /// The role the invitation grants.
    pub role: Role,
}

/// A live invitation, read without a lock.
struct Live {
    household: HouseholdId,
    household_name: String,
    role: Role,
}

/// The live invitation `token` names. Every invalid token is refused here,
/// before membership is looked at, so an existing member learns nothing
/// about a dead link.
async fn live(
    tx: &mut InstanceTx,
    token: &OpaqueToken,
    now: OffsetDateTime,
) -> Result<Option<Live>, AccountError> {
    let row: Option<(HouseholdId, String, String)> = sqlx::query_as(
        "SELECT i.household_id, h.name, i.role FROM core.invitations i \
         JOIN core.households h ON h.id = i.household_id \
         LEFT JOIN core.household_settings s ON s.household_id = h.id \
         WHERE i.token_hash = $1 AND h.deleted_at IS NULL AND s.suspended_at IS NULL \
           AND i.revoked_at IS NULL AND i.expires_at > $2 AND i.uses < i.max_uses",
    )
    .bind(token.hash().as_bytes().as_slice())
    .bind(now)
    .fetch_optional(tx.conn())
    .await?;
    row.map(|(household, household_name, role)| {
        Ok(Live {
            household,
            household_name,
            role: parse_role(&role)?,
        })
    })
    .transpose()
}

/// Adds `account` to the household of `live` and counts the use.
async fn admit(
    tx: &mut InstanceTx,
    token: &OpaqueToken,
    now: OffsetDateTime,
    live: &Live,
    account: AccountId,
) -> Result<Accepted, AccountError> {
    // Account, then household (the lock order every operation follows),
    // then the invitation: the conditional update counts the use only
    // while one is left, so of concurrent accepts of the last use one wins
    // and the others roll their membership back.
    Accounts::add_member_in(tx, live.household, account, live.role).await?;
    // With the household locked, this statement sees a deletion or
    // suspension that committed after `live` read it.
    let counted = sqlx::query(
        "UPDATE core.invitations i SET uses = uses + 1 \
         WHERE i.token_hash = $1 AND i.revoked_at IS NULL AND i.expires_at > $2 \
           AND i.uses < i.max_uses \
           AND EXISTS (SELECT 1 FROM core.households h \
             LEFT JOIN core.household_settings s ON s.household_id = h.id \
             WHERE h.id = i.household_id AND h.deleted_at IS NULL \
               AND s.suspended_at IS NULL)",
    )
    .bind(token.hash().as_bytes().as_slice())
    .bind(now)
    .execute(tx.conn())
    .await?;
    if counted.rows_affected() == 0 {
        return Err(AccountError::NotFound);
    }
    Ok(Accepted {
        household: live.household,
        role: live.role,
    })
}
