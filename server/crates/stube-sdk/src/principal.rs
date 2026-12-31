//! Who is calling: the [`Principal`] a token verifier mints for every authenticated
//! request (R20), and the verifier traits other changes implement.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::BoxFuture;
use crate::ids::{AccountId, GlobalId, HouseholdId, SessionId};
use crate::problem::{CoreProblem, Problem};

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

/// The scope to upload blobs and attach them. `core:write` includes it, so a client that
/// only saves files needs no say over the household, shares or tokens.
pub const UPLOAD_SCOPE: &str = "core:upload";

/// The scopes a token grants, e.g. `files:read`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Scopes(BTreeSet<String>);

impl Scopes {
    /// Whether `scope` is granted, by itself or by `core:write` for [`UPLOAD_SCOPE`].
    #[must_use]
    pub fn has(&self, scope: &str) -> bool {
        self.0.contains(scope) || (scope == UPLOAD_SCOPE && self.0.contains("core:write"))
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
    account_id: Option<AccountId>,
    household_id: Option<HouseholdId>,
    membership_role: Option<Role>,
    client_id: Option<ClientId>,
    scopes: Scopes,
    kind: PrincipalKind,
    link_id: Option<GlobalId>,
    token_id: Jti,
    session_id: Option<SessionId>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    auth_time: Option<OffsetDateTime>,
}

impl Principal {
    /// The account; `None` only for link principals.
    #[must_use]
    pub const fn account_id(&self) -> Option<AccountId> {
        self.account_id
    }

    /// The household the token is bound to; `None` only for instance-admin tokens.
    #[must_use]
    pub const fn household_id(&self) -> Option<HouseholdId> {
        self.household_id
    }

    /// The household the token is bound to.
    ///
    /// # Errors
    ///
    /// `403 household-required` when the token is not bound to a household.
    pub(crate) fn require_household(&self) -> Result<HouseholdId, Problem> {
        self.household_id
            .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))
    }

    /// The account's role in that household.
    #[must_use]
    pub const fn membership_role(&self) -> Option<Role> {
        self.membership_role
    }

    /// The client the token was issued to.
    #[must_use]
    pub const fn client_id(&self) -> Option<&ClientId> {
        self.client_id.as_ref()
    }

    /// The granted scopes.
    #[must_use]
    pub const fn scopes(&self) -> &Scopes {
        &self.scopes
    }

    /// What kind of caller this is.
    #[must_use]
    pub const fn kind(&self) -> PrincipalKind {
        self.kind
    }

    /// The share link, for link principals (`stube:core:link:<uuid>`).
    #[must_use]
    pub const fn link_id(&self) -> Option<&GlobalId> {
        self.link_id.as_ref()
    }

    /// The token's id.
    #[must_use]
    pub const fn token_id(&self) -> &Jti {
        &self.token_id
    }

    /// The login session the token belongs to.
    #[must_use]
    pub const fn session_id(&self) -> Option<SessionId> {
        self.session_id
    }

    /// When the account last authenticated, for step-up checks (R62).
    #[must_use]
    pub const fn auth_time(&self) -> Option<OffsetDateTime> {
        self.auth_time
    }

    /// Whether the caller is an instance administrator: an account holding the
    /// `instance:admin` scope. A link principal never is.
    #[must_use]
    pub fn is_instance_admin(&self) -> bool {
        self.kind != PrincipalKind::Link
            && self.account_id.is_some()
            && self.scopes.is_instance_admin()
    }

    /// A principal with the given kind, token id and scopes and nothing else; the
    /// `with_*` methods set the rest. Fields stay private so that no code outside the
    /// verifier can move a principal into another household.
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

    /// Replaces the scopes.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_scopes(mut self, value: Scopes) -> Self {
        self.scopes = value;
        self
    }

    /// Sets the field of the same name.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_account_id(mut self, value: AccountId) -> Self {
        self.account_id = Some(value);
        self
    }

    /// Sets the field of the same name.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_household_id(mut self, value: HouseholdId) -> Self {
        self.household_id = Some(value);
        self
    }

    /// Sets the field of the same name.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_membership_role(mut self, value: Role) -> Self {
        self.membership_role = Some(value);
        self
    }

    /// Sets the field of the same name.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_client_id(mut self, value: ClientId) -> Self {
        self.client_id = Some(value);
        self
    }

    /// Sets the field of the same name.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_session_id(mut self, value: SessionId) -> Self {
        self.session_id = Some(value);
        self
    }

    /// Sets the field of the same name.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_auth_time(mut self, value: OffsetDateTime) -> Self {
        self.auth_time = Some(value);
        self
    }
}

/// Verifies a bearer token and mints its principal; implemented by identity (R2).
pub trait TokenVerifier: Send + Sync {
    /// The principal for `bearer`, or `unauthenticated`.
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>>;

    /// What `bearer` alone tells, without a lookup or a password hash. Rate limits
    /// decide by it whether [`verify`](Self::verify) may run.
    ///
    /// # Errors
    ///
    /// A problem when the signing keys cannot be read.
    fn check_signature<'a>(
        &'a self,
        _bearer: &'a str,
    ) -> BoxFuture<'a, Result<SignatureCheck, Problem>> {
        Box::pin(std::future::ready(Ok(SignatureCheck::Unsigned)))
    }
}

/// What a bearer credential tells without a lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureCheck {
    /// It has no signature: only a lookup or a password hash can refuse it.
    Unsigned,
    /// This server did not issue it for this resource; `verify` refuses it.
    Forged,
    /// This server issued it for this resource and it has expired, so the client must
    /// refresh it; `verify` refuses it.
    Expired,
    /// This server issued it for this resource and it has not expired. It may still be
    /// revoked, which takes a lookup.
    Signed,
}

/// Verifies an app password for protocol clients (R60); implemented by identity.
pub trait AppPasswordVerifier: Send + Sync {
    /// The principal for `username` and `password`, or `unauthenticated`;
    /// `rate-limited` instead only for wrong ones, never for a valid password.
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
    fn write_access_to_the_core_includes_uploading_and_not_the_reverse() {
        let writer: Scopes = ["core:write"].into_iter().collect();
        let uploader: Scopes = ["core:upload"].into_iter().collect();

        assert!(writer.has(UPLOAD_SCOPE));
        assert!(uploader.has(UPLOAD_SCOPE));
        assert!(!uploader.has("core:write"));
        assert!(
            !["core:read"]
                .into_iter()
                .collect::<Scopes>()
                .has(UPLOAD_SCOPE)
        );
        // What was granted stays what it was.
        assert_eq!(writer.iter().collect::<Vec<_>>(), ["core:write"]);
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

        assert_eq!(principal.kind(), PrincipalKind::Link);
        assert_eq!(principal.account_id(), None);
        assert_eq!(principal.link_id(), Some(&link_id()));
        assert_eq!(principal.household_id(), Some(household));
        assert!(principal.scopes().has("files:read"));
        assert!(!principal.is_instance_admin());

        // Even a link whose scopes include `instance:admin` is not an instance admin.
        let admin_link = Principal::mint_link(
            link_id(),
            household,
            Jti::new("t1b"),
            ["instance:admin"].into_iter().collect(),
        );
        assert!(!admin_link.is_instance_admin());
    }

    #[test]
    fn instance_admin_is_scope_based() {
        let admin = Principal::mint(
            PrincipalKind::User,
            Jti::new("t2"),
            ["instance:admin", "files:read"].into_iter().collect(),
        )
        .with_account_id(Id::new());
        assert!(admin.is_instance_admin());
        assert_eq!(admin.household_id(), None);

        // A role, however high, does not make an instance admin.
        let owner = Principal::mint(
            PrincipalKind::User,
            Jti::new("t2b"),
            ["files:read"].into_iter().collect(),
        )
        .with_account_id(Id::new())
        .with_membership_role(Role::Owner);
        assert!(!owner.is_instance_admin());
    }

    #[test]
    fn auth_time_round_trips() {
        let principal = Principal::mint(PrincipalKind::User, Jti::new("t3"), Scopes::default())
            .with_auth_time(OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap());

        let mut json = serde_json::to_value(&principal).unwrap();
        assert_eq!(json["auth_time"], "2023-11-14T22:13:20Z");
        let back: Principal = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, principal);

        // A payload without `auth_time` reads as never authenticated interactively.
        json.as_object_mut().unwrap().remove("auth_time");
        let back: Principal = serde_json::from_value(json).unwrap();
        assert_eq!(back.auth_time(), None);
    }
}
