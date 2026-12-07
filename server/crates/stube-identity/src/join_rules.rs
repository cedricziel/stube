//! Household join rules (the `federation` spec, "Household join rules"): owners and
//! admins propose them, every rule starts `pending`, and only an instance admin's
//! approval makes it admit anybody at login.

use stube_db::{Db, DbError};
use stube_sdk::{HouseholdId, Role};
use uuid::Uuid;

/// What a rule matches on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// A verified email address at the domain in `value`.
    EmailDomain,
    /// A claim named `claim` with the value in `value`.
    Claim,
}

impl MatchKind {
    /// The stored spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EmailDomain => "email_domain",
            Self::Claim => "claim",
        }
    }

    /// The kind spelled `kind`.
    ///
    /// # Errors
    ///
    /// [`JoinRuleError::Validation`] for any other spelling.
    pub fn parse(kind: &str) -> Result<Self, JoinRuleError> {
        match kind {
            "email_domain" => Ok(Self::EmailDomain),
            "claim" => Ok(Self::Claim),
            _ => Err(JoinRuleError::Validation {
                pointer: "/match_kind",
                message: "the match kind is `email_domain` or `claim`".to_owned(),
            }),
        }
    }
}

/// Whether a rule is waiting for an instance admin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleStatus {
    /// It admits nobody yet.
    Pending,
    /// It admits matching people at login.
    Active,
}

/// One household join rule.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JoinRule {
    /// Its id.
    pub id: Uuid,
    /// The trusted provider it names.
    pub provider_id: Uuid,
    /// What it matches on.
    pub match_kind: MatchKind,
    /// The claim's name, for [`MatchKind::Claim`].
    pub claim: Option<String>,
    /// The domain or claim value.
    pub value: String,
    /// The role it grants.
    pub role: Role,
    /// Whether an instance admin approved it.
    pub status: RuleStatus,
}

/// A provider a rule may name.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Provider {
    /// Its id.
    pub id: Uuid,
    /// The name shown to people.
    pub display_name: String,
}

/// A proposed rule.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NewRule {
    /// The trusted provider.
    pub provider_id: Uuid,
    /// What it matches on.
    pub match_kind: MatchKind,
    /// The claim's name, for [`MatchKind::Claim`].
    pub claim: Option<String>,
    /// The domain or claim value.
    pub value: String,
    /// The role it grants; only `member` and `guest` are allowed.
    pub role: Role,
}

/// A join rule operation was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum JoinRuleError {
    /// The rule names a provider that is not trusted (or not enabled).
    #[error("the provider is not trusted for joining households")]
    Provider,
    /// A field is empty, too long or does not fit the match kind.
    #[error("{message}")]
    Validation {
        /// The JSON pointer of the offending field.
        pointer: &'static str,
        /// What is wrong.
        message: String,
    },
    /// The rule does not exist in this household.
    #[error("not found")]
    NotFound,
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for JoinRuleError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::from(error))
    }
}

/// The longest value or claim a rule may carry.
pub const MAX_VALUE_LEN: usize = 255;

/// The household join rules service.
#[derive(Debug, Clone)]
pub struct JoinRules {
    db: Db,
}

type Row = (Uuid, Uuid, String, Option<String>, String, String, String);

impl JoinRules {
    /// The service on `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// The rules of `household`, oldest first, and the providers they may name.
    ///
    /// # Errors
    ///
    /// [`JoinRuleError::Db`] when the database fails.
    pub async fn list(
        &self,
        household: HouseholdId,
    ) -> Result<(Vec<JoinRule>, Vec<Provider>), JoinRuleError> {
        let mut tx = self.db.instance_tx().await?;
        let rules: Vec<Row> = sqlx::query_as(
            "SELECT id, provider_id, match_kind, claim, value, role, status \
             FROM core.household_join_rules WHERE household_id = $1 ORDER BY id",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await?;
        let providers: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, display_name FROM core.identity_providers \
             WHERE trusted_for_auto_join AND enabled ORDER BY display_name, id",
        )
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        let rules = rules.into_iter().map(rule).collect::<Result<Vec<_>, _>>()?;
        let providers = providers
            .into_iter()
            .map(|(id, display_name)| Provider { id, display_name })
            .collect();
        Ok((rules, providers))
    }

    /// Proposes `new` in `household`; the rule is `pending` until an instance admin
    /// approves it.
    ///
    /// # Errors
    ///
    /// [`JoinRuleError::Provider`] for a provider that is not trusted, and
    /// [`JoinRuleError::Validation`] for a field that does not fit the match kind.
    pub async fn create(
        &self,
        household: HouseholdId,
        new: NewRule,
    ) -> Result<JoinRule, JoinRuleError> {
        validate(&new)?;
        let mut tx = self.db.instance_tx().await?;
        let trusted: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM core.identity_providers \
             WHERE id = $1 AND trusted_for_auto_join AND enabled",
        )
        .bind(new.provider_id)
        .fetch_optional(tx.conn())
        .await?;
        if trusted.is_none() {
            return Err(JoinRuleError::Provider);
        }
        let id = Uuid::now_v7();
        let row: Row = sqlx::query_as(
            "INSERT INTO core.household_join_rules \
               (id, household_id, provider_id, match_kind, claim, value, role, status) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending') \
             RETURNING id, provider_id, match_kind, claim, value, role, status",
        )
        .bind(id)
        .bind(household)
        .bind(new.provider_id)
        .bind(new.match_kind.as_str())
        .bind(new.claim.as_deref())
        .bind(trimmed(&new.value))
        .bind(role_str(new.role))
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        rule(row)
    }

    /// Deletes the rule `id` of `household`.
    ///
    /// # Errors
    ///
    /// [`JoinRuleError::NotFound`] for a rule of another household or none.
    pub async fn delete(&self, household: HouseholdId, id: Uuid) -> Result<(), JoinRuleError> {
        let mut tx = self.db.instance_tx().await?;
        let deleted = sqlx::query(
            "DELETE FROM core.household_join_rules WHERE id = $1 AND household_id = $2",
        )
        .bind(id)
        .bind(household)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        if deleted.rows_affected() == 0 {
            return Err(JoinRuleError::NotFound);
        }
        Ok(())
    }
}

/// The rule in `row`.
fn rule(row: Row) -> Result<JoinRule, JoinRuleError> {
    let (id, provider_id, match_kind, claim, value, role, status) = row;
    Ok(JoinRule {
        id,
        provider_id,
        match_kind: MatchKind::parse(&match_kind)?,
        claim,
        value,
        role: parse_role(&role)?,
        status: match status.as_str() {
            "pending" => RuleStatus::Pending,
            "active" => RuleStatus::Active,
            other => {
                return Err(JoinRuleError::Validation {
                    pointer: "/status",
                    message: format!("unknown rule status `{other}`"),
                });
            }
        },
    })
}

/// `role`, from its stored spelling.
fn parse_role(role: &str) -> Result<Role, JoinRuleError> {
    match role {
        "member" => Ok(Role::Member),
        "guest" => Ok(Role::Guest),
        other => Err(JoinRuleError::Validation {
            pointer: "/role",
            message: format!("unknown rule role `{other}`"),
        }),
    }
}

/// The stored spelling of a rule's role.
fn role_str(role: Role) -> &'static str {
    match role {
        Role::Guest => "guest",
        _ => "member",
    }
}

/// `value`, trimmed.
fn trimmed(value: &str) -> &str {
    value.trim()
}

/// Whether `new` is a rule the service accepts.
fn validate(new: &NewRule) -> Result<(), JoinRuleError> {
    if !matches!(new.role, Role::Member | Role::Guest) {
        return Err(JoinRuleError::Validation {
            pointer: "/role",
            message: "a rule grants `member` or `guest`".to_owned(),
        });
    }
    let value = trimmed(&new.value);
    if value.is_empty() {
        return Err(JoinRuleError::Validation {
            pointer: "/value",
            message: "the value is empty".to_owned(),
        });
    }
    if value.chars().count() > MAX_VALUE_LEN {
        return Err(JoinRuleError::Validation {
            pointer: "/value",
            message: format!("the value is longer than {MAX_VALUE_LEN} characters"),
        });
    }
    match new.match_kind {
        MatchKind::EmailDomain => {
            if new
                .claim
                .as_deref()
                .is_some_and(|claim| !claim.trim().is_empty())
            {
                return Err(JoinRuleError::Validation {
                    pointer: "/claim",
                    message: "an email domain rule has no claim".to_owned(),
                });
            }
        }
        MatchKind::Claim => {
            let claim = new.claim.as_deref().map(str::trim).unwrap_or_default();
            if claim.is_empty() {
                return Err(JoinRuleError::Validation {
                    pointer: "/claim",
                    message: "a claim rule names its claim".to_owned(),
                });
            }
            if claim.chars().count() > MAX_VALUE_LEN {
                return Err(JoinRuleError::Validation {
                    pointer: "/claim",
                    message: format!("the claim is longer than {MAX_VALUE_LEN} characters"),
                });
            }
        }
    }
    Ok(())
}
