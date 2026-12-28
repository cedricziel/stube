//! Upstream identities linked to accounts (the `federation` spec, "Linking by
//! issuer and subject").

use stube_db::DbError;
use stube_sdk::AccountId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::flow::Federation;

/// Why a link could not be made or removed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LinkError {
    /// The account has no such link, or the provider is gone.
    #[error("no such linked identity")]
    NotFound,
    /// The identity belongs to another account.
    #[error("the identity is linked to another account")]
    LinkedElsewhere,
    /// It is the account's last way to sign in.
    #[error("the only sign-in method cannot be unlinked")]
    OnlySignIn,
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for LinkError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

/// An identity linked to an account.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct LinkedIdentity {
    /// The link's ID.
    pub id: Uuid,
    /// The provider's name for people.
    pub provider_name: String,
    /// The provider's slug.
    pub provider_slug: String,
    /// The issuer.
    pub iss: String,
    /// The person there.
    pub sub: String,
    /// Their address there when it was linked.
    pub email: Option<String>,
    /// When it was linked.
    pub linked_at: OffsetDateTime,
}

/// The identity a person is about to link.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct NewLink {
    /// The provider that vouched for it.
    pub provider: Uuid,
    /// The person there.
    pub sub: String,
    /// Their address there.
    pub email: Option<String>,
    /// When the provider vouched for it.
    #[serde(with = "time::serde::timestamp")]
    pub at: OffsetDateTime,
}

type LinkRow = (
    Uuid,
    String,
    String,
    String,
    String,
    Option<String>,
    OffsetDateTime,
);

impl Federation {
    /// The identities linked to `account`, oldest first.
    ///
    /// # Errors
    ///
    /// [`LinkError::Db`].
    pub async fn linked(&self, account: AccountId) -> Result<Vec<LinkedIdentity>, LinkError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<LinkRow> = sqlx::query_as(
            "SELECT f.id, p.display_name, p.slug, f.iss, f.sub, f.email, f.linked_at \
             FROM core.federated_identities f \
             JOIN core.identity_providers p ON p.id = f.provider_id \
             WHERE f.account_id = $1 ORDER BY f.linked_at, f.id",
        )
        .bind(account)
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, provider_name, provider_slug, iss, sub, email, linked_at)| LinkedIdentity {
                    id,
                    provider_name,
                    provider_slug,
                    iss,
                    sub,
                    email,
                    linked_at,
                },
            )
            .collect())
    }

    /// Links `new` to `account`; linking it again changes nothing.
    ///
    /// # Errors
    ///
    /// [`LinkError::LinkedElsewhere`], or [`LinkError::NotFound`] when the
    /// provider was removed or disabled meanwhile.
    pub async fn link(&self, account: AccountId, new: &NewLink) -> Result<(), LinkError> {
        let mut tx = self.db.instance_tx().await?;
        let iss: Option<String> = sqlx::query_scalar(
            "SELECT issuer FROM core.identity_providers WHERE id = $1 AND enabled FOR SHARE",
        )
        .bind(new.provider)
        .fetch_optional(tx.conn())
        .await?;
        let iss = iss.ok_or(LinkError::NotFound)?;
        sqlx::query(
            "INSERT INTO core.federated_identities \
               (id, account_id, provider_id, iss, sub, email, linked_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (iss, sub) DO NOTHING",
        )
        .bind(Uuid::now_v7())
        .bind(account)
        .bind(new.provider)
        .bind(&iss)
        .bind(&new.sub)
        .bind(&new.email)
        .bind(self.clock.now())
        .execute(tx.conn())
        .await?;
        let owner: AccountId = sqlx::query_scalar(
            "SELECT account_id FROM core.federated_identities WHERE iss = $1 AND sub = $2",
        )
        .bind(&iss)
        .bind(&new.sub)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        if owner == account {
            Ok(())
        } else {
            Err(LinkError::LinkedElsewhere)
        }
    }

    /// Removes the link `id` of `account`.
    ///
    /// # Errors
    ///
    /// [`LinkError::NotFound`], also for another account's link, or
    /// [`LinkError::OnlySignIn`] when nothing else signs the account in: no
    /// intact passkey, no password and no identity at an enabled provider.
    pub async fn unlink(&self, account: AccountId, id: Uuid) -> Result<(), LinkError> {
        let mut tx = self.db.instance_tx().await?;
        // Serializes with the deletion of the account's other credentials.
        sqlx::query("SELECT 1 FROM core.accounts WHERE id = $1 FOR UPDATE")
            .bind(account)
            .execute(tx.conn())
            .await?;
        let deleted =
            sqlx::query("DELETE FROM core.federated_identities WHERE id = $1 AND account_id = $2")
                .bind(id)
                .bind(account)
                .execute(tx.conn())
                .await?;
        if deleted.rows_affected() == 0 {
            return Err(LinkError::NotFound);
        }
        let others: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.passkeys \
                            WHERE account_id = $1 AND NOT possibly_cloned) \
                 OR EXISTS (SELECT 1 FROM core.password_credentials WHERE account_id = $1) \
                 OR EXISTS (SELECT 1 FROM core.federated_identities f \
                            JOIN core.identity_providers p ON p.id = f.provider_id \
                            WHERE f.account_id = $1 AND p.enabled)",
        )
        .bind(account)
        .fetch_one(tx.conn())
        .await?;
        if !others {
            // Dropping the transaction brings the link back.
            return Err(LinkError::OnlySignIn);
        }
        tx.commit().await?;
        Ok(())
    }
}
