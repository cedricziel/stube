//! Invitation links (the `accounts` spec, "Invitations"): created by owners
//! and admins, shown once as `<public_url>/invite/<token>`, stored as the
//! token's hash. Expired, revoked, used-up and unknown tokens are told apart
//! nowhere: each is [`AccountError::NotFound`].

use std::sync::Arc;

use stube_db::Db;
use stube_sdk::{AccountId, HouseholdId, Role};
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

use crate::accounts::{AccountError, Accounts, parse_role, role_str};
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
        let hash = token.hash();
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        // Every invalid token is refused here, before membership is looked
        // at, so an existing member learns nothing about a dead link.
        let row: Option<(HouseholdId, String)> = sqlx::query_as(
            "SELECT i.household_id, i.role FROM core.invitations i \
             JOIN core.households h ON h.id = i.household_id \
             LEFT JOIN core.household_settings s ON s.household_id = h.id \
             WHERE i.token_hash = $1 AND h.deleted_at IS NULL AND s.suspended_at IS NULL \
               AND i.revoked_at IS NULL AND i.expires_at > $2 AND i.uses < i.max_uses",
        )
        .bind(hash.as_bytes().as_slice())
        .bind(now)
        .fetch_optional(tx.conn())
        .await?;
        let (household, role) = row.ok_or(AccountError::NotFound)?;
        let role = parse_role(&role)?;
        // Account, then household (the lock order every operation
        // follows), then the invitation: the conditional update counts
        // the use only while one is left, so of concurrent accepts of the
        // last use one wins and the others roll their membership back.
        Accounts::add_member_in(&mut tx, household, account, role).await?;
        let counted = sqlx::query(
            "UPDATE core.invitations SET uses = uses + 1 \
             WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > $2 \
               AND uses < max_uses",
        )
        .bind(hash.as_bytes().as_slice())
        .bind(now)
        .execute(tx.conn())
        .await?;
        if counted.rows_affected() == 0 {
            return Err(AccountError::NotFound);
        }
        tx.commit().await?;
        Ok(Accepted { household, role })
    }
}
