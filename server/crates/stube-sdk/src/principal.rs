//! Who is calling: the [`Principal`] a token verifier mints for every authenticated
//! request (R20), and the verifier traits other changes implement.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::BoxFuture;
use crate::ids::{AccountId, GlobalId, HouseholdId, SessionId};
use crate::problem::Problem;

/// A member's role in a household.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Owns the household.
    Owner,
    /// Manages the household.
    Admin,
    /// A regular member.
    Member,
    /// A guest with limited access.
    Guest,
}

/// What kind of caller a principal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrincipalKind {
    /// A person.
    User,
    /// A service account.
    Service,
    /// An AI agent acting for an account.
    Agent,
    /// Someone holding a share link; has no account.
    Link,
}

/// The OAuth client a token was issued to, e.g. `stube-files-app`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientId(String);

impl ClientId {
    /// A client id.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A token's unique id (`jti`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Jti(String);

impl Jti {
    /// A token id.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The scope that marks an instance administrator (R34).
pub const INSTANCE_ADMIN_SCOPE: &str = "instance:admin";

/// The scopes a token grants, e.g. `files:read`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Scopes(BTreeSet<String>);

impl Scopes {
    /// Whether `scope` is granted.
    #[must_use]
    pub fn has(&self, scope: &str) -> bool {
        self.0.contains(scope)
    }

    /// Whether the token carries the `instance:admin` scope.
    #[must_use]
    pub fn is_instance_admin(&self) -> bool {
        self.has(INSTANCE_ADMIN_SCOPE)
    }

    /// The granted scopes in order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

impl<S: Into<String>> FromIterator<S> for Scopes {
    fn from_iter<I: IntoIterator<Item = S>>(iter: I) -> Self {
        Self(iter.into_iter().map(Into::into).collect())
    }
}

/// The authenticated caller of a request. Minted only by token verifiers (behind
/// `core-mint`); modules read its fields but cannot build one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "core-mint"), derive(Deserialize))]
#[non_exhaustive]
pub struct Principal {
    /// The account; `None` only for link principals.
    pub account_id: Option<AccountId>,
    /// The household the token is bound to; `None` only for instance-admin tokens.
    pub household_id: Option<HouseholdId>,
    /// The account's role in that household.
    pub membership_role: Option<Role>,
    /// The client the token was issued to.
    pub client_id: Option<ClientId>,
    /// The granted scopes.
    pub scopes: Scopes,
    /// What kind of caller this is.
    pub kind: PrincipalKind,
    /// The share link, for link principals (`stube:core:link:<uuid>`).
    pub link_id: Option<GlobalId>,
    /// The token's id.
    pub token_id: Jti,
    /// The login session the token belongs to.
    pub session_id: Option<SessionId>,
    /// When the account last authenticated, for step-up checks (R62).
    #[serde(with = "time::serde::rfc3339::option")]
    pub auth_time: Option<OffsetDateTime>,
}

impl Principal {
    /// Whether the caller is an instance administrator (the `instance:admin` scope).
    #[must_use]
    pub fn is_instance_admin(&self) -> bool {
        self.scopes.is_instance_admin()
    }

    /// A principal with the given kind, token id and scopes and nothing else; the caller
    /// sets the remaining fields.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn mint(kind: PrincipalKind, token_id: Jti, scopes: Scopes) -> Self {
        Self {
            account_id: None,
            household_id: None,
            membership_role: None,
            client_id: None,
            scopes,
            kind,
            link_id: None,
            token_id,
            session_id: None,
            auth_time: None,
        }
    }

    /// A link principal: bound to the link's household, with no account.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn mint_link(
        link_id: GlobalId,
        household_id: HouseholdId,
        token_id: Jti,
        scopes: Scopes,
    ) -> Self {
        let mut principal = Self::mint(PrincipalKind::Link, token_id, scopes);
        principal.link_id = Some(link_id);
        principal.household_id = Some(household_id);
        principal
    }
}

/// Verifies a bearer token and mints its principal; implemented by identity (R2).
pub trait TokenVerifier: Send + Sync {
    /// The principal for `bearer`, or `unauthenticated`.
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>>;
}

/// Verifies an app password for protocol clients (R60); implemented by identity.
pub trait AppPasswordVerifier: Send + Sync {
    /// The principal for `username` and `password`, or `unauthenticated`.
    fn verify<'a>(
        &'a self,
        username: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<Principal, Problem>>;
}

/// The current state of a share link (R61).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinkState {
    /// The household that owns the link.
    pub household_id: HouseholdId,
    /// Whether the link was revoked.
    pub revoked: bool,
    /// When the link expires, if ever.
    pub expires_at: Option<OffsetDateTime>,
    /// What the link grants.
    pub scopes: Scopes,
}

impl LinkState {
    /// A link state, built by the link store.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn new(
        household_id: HouseholdId,
        revoked: bool,
        expires_at: Option<OffsetDateTime>,
        scopes: Scopes,
    ) -> Self {
        Self {
            household_id,
            revoked,
            expires_at,
            scopes,
        }
    }
}

/// Looks up share links (R61); implemented by authorization, called by identity's link
/// token verifier.
pub trait LinkLookup: Send + Sync {
    /// The link's state, or `None` if it does not exist.
    fn lookup<'a>(
        &'a self,
        link_id: &'a GlobalId,
    ) -> BoxFuture<'a, Result<Option<LinkState>, Problem>>;
}

impl PrincipalKind {
    /// The kind's name, as serialized: `user`, `service`, `agent` or `link`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Service => "service",
            Self::Agent => "agent",
            Self::Link => "link",
        }
    }
}

impl fmt::Display for PrincipalKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Id;

    fn link_id() -> GlobalId {
        "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
            .parse()
            .unwrap()
    }

    #[test]
    fn link_principal_has_no_account() {
        let household = HouseholdId::new();
        let principal = Principal::mint_link(
            link_id(),
            household,
            Jti::new("t1"),
            ["files:read"].into_iter().collect(),
        );

        assert_eq!(principal.kind, PrincipalKind::Link);
        assert_eq!(principal.account_id, None);
        assert_eq!(principal.link_id, Some(link_id()));
        assert_eq!(principal.household_id, Some(household));
        assert!(principal.scopes.has("files:read"));
        assert!(!principal.is_instance_admin());
    }

    #[test]
    fn instance_admin_is_scope_based() {
        let mut principal = Principal::mint(
            PrincipalKind::User,
            Jti::new("t2"),
            ["instance:admin", "files:read"].into_iter().collect(),
        );
        principal.account_id = Some(Id::new());
        assert!(principal.is_instance_admin());
        assert_eq!(principal.household_id, None);

        principal.scopes = ["files:read"].into_iter().collect();
        assert!(!principal.is_instance_admin());

        // A role, however high, does not make an instance admin.
        principal.membership_role = Some(Role::Owner);
        assert!(!principal.is_instance_admin());
    }

    #[test]
    fn auth_time_round_trips() {
        let mut principal = Principal::mint(PrincipalKind::User, Jti::new("t3"), Scopes::default());
        principal.auth_time = Some(OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap());

        let json = serde_json::to_value(&principal).unwrap();
        assert_eq!(json["auth_time"], "2023-11-14T22:13:20Z");
        let back: Principal = serde_json::from_value(json).unwrap();
        assert_eq!(back, principal);

        principal.auth_time = None;
        let back: Principal =
            serde_json::from_value(serde_json::to_value(&principal).unwrap()).unwrap();
        assert_eq!(back.auth_time, None);
    }
}
