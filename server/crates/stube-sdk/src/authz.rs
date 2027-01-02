//! Authorization contracts (authorization design D1, D2): object types declared as plain
//! data, and the references the engine evaluates. The engine itself is a core crate;
//! modules reach it through `ModuleCtx::authz()`.

use std::borrow::Cow;
use std::fmt;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::BoxFuture;
use crate::contributions::Contribution;
use crate::ids::{AccountId, GlobalId, HouseholdId, IdError};
use crate::module::Capability;
use crate::principal::{Principal, Scopes};
use crate::problem::{CoreProblem, FieldError, Problem};
use crate::scope::{HouseholdTx, TxScope};

/// Whether `name` is a valid relation or permission name: `[a-z][a-z0-9_]*`. Local
/// type names follow the global ID type segment instead (`[a-z][a-z0-9-]*`, at most 32
/// characters; [`is_valid_type_name`]), so every declared type has global IDs.
#[must_use]
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Whether `name` is a valid local type name, i.e. a global ID type segment:
/// `[a-z][a-z0-9-]*`, at most 32 characters.
#[must_use]
pub const fn is_valid_type_name(name: &str) -> bool {
    crate::ids::is_valid_segment(name)
}

/// A subject type a relation accepts: a type (`core/account`) or a userset of it
/// (`core/group#member`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct SubjectType {
    /// The full type name, e.g. `core/account` or `files/folder`.
    pub type_name: Cow<'static, str>,
    /// The relation of a userset subject, e.g. `member`; `None` for a direct subject.
    pub relation: Option<Cow<'static, str>>,
}

impl SubjectType {
    /// An account.
    pub const ACCOUNT: Self = Self::fixed("core/account", None);
    /// A share link.
    pub const LINK: Self = Self::fixed("core/link", None);
    /// The members of a group.
    pub const GROUP_MEMBERS: Self = Self::fixed("core/group", Some("member"));
    /// Every household member except guests (`core/household#edit`).
    pub const HOUSEHOLD_EDIT: Self = Self::fixed("core/household", Some("edit"));
    /// Every household member, guests included (`core/household#view`).
    pub const HOUSEHOLD_VIEW: Self = Self::fixed("core/household", Some("view"));
    /// Everyone a share can name: an account, a group's members, the household's
    /// members or everyone in the household.
    pub const SHAREES: [Self; 4] = [
        Self::ACCOUNT,
        Self::GROUP_MEMBERS,
        Self::HOUSEHOLD_EDIT,
        Self::HOUSEHOLD_VIEW,
    ];
    /// [`SubjectType::SHAREES`] plus share links.
    pub const SHAREES_AND_LINK: [Self; 5] = [
        Self::ACCOUNT,
        Self::GROUP_MEMBERS,
        Self::HOUSEHOLD_EDIT,
        Self::HOUSEHOLD_VIEW,
        Self::LINK,
    ];

    const fn fixed(type_name: &'static str, relation: Option<&'static str>) -> Self {
        Self {
            type_name: Cow::Borrowed(type_name),
            relation: match relation {
                Some(r) => Some(Cow::Borrowed(r)),
                None => None,
            },
        }
    }

    /// Objects of `type_name` (e.g. `files/folder`) as direct subjects.
    #[must_use]
    pub fn type_(type_name: impl Into<String>) -> Self {
        Self {
            type_name: Cow::Owned(type_name.into()),
            relation: None,
        }
    }

    /// The userset `type_name#relation`.
    #[must_use]
    pub fn userset(type_name: impl Into<String>, relation: impl Into<String>) -> Self {
        Self {
            type_name: Cow::Owned(type_name.into()),
            relation: Some(Cow::Owned(relation.into())),
        }
    }
}

impl fmt::Display for SubjectType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.relation {
            Some(relation) => write!(f, "{}#{relation}", self.type_name),
            None => f.write_str(&self.type_name),
        }
    }
}

/// A relation: tuples `object#relation@subject` may name any of `allowed`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RelationDef {
    /// The relation's name.
    pub name: String,
    /// The subject types it accepts.
    pub allowed: Vec<SubjectType>,
}

/// One term of a permission's union.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Term {
    /// A relation (direct) or permission (computed userset) of the same object: `"rel"`.
    Ref(String),
    /// Tuple to userset: permission `computed` on each object the relation `tupleset`
    /// names: `"parent->view"`.
    Arrow {
        /// The relation leading to the other objects.
        tupleset: String,
        /// The permission evaluated on them.
        computed: String,
    },
    /// A permission on the object's own household: `"household:manage"`.
    Household(String),
}

/// A malformed permission term.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "malformed term `{term}`: expected `rel`, `rel->permission` or `household:permission` \
     with names matching `[a-z][a-z0-9_]*`"
)]
pub struct TermError {
    /// The term as written.
    pub term: String,
}

impl Term {
    /// Parses `"rel"`, `"rel->perm"` or `"household:perm"`.
    ///
    /// # Errors
    ///
    /// [`TermError`] for anything else, e.g. `"parent->"`.
    pub fn parse(term: &str) -> Result<Self, TermError> {
        let error = || TermError {
            term: term.to_owned(),
        };
        let name = |s: &str| {
            if is_valid_name(s) {
                Ok(s.to_owned())
            } else {
                Err(error())
            }
        };
        if let Some((tupleset, computed)) = term.split_once("->") {
            Ok(Self::Arrow {
                tupleset: name(tupleset)?,
                computed: name(computed)?,
            })
        } else if let Some((prefix, permission)) = term.split_once(':') {
            if prefix != "household" {
                return Err(error());
            }
            Ok(Self::Household(name(permission)?))
        } else {
            Ok(Self::Ref(name(term)?))
        }
    }
}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ref(name) => f.write_str(name),
            Self::Arrow { tupleset, computed } => write!(f, "{tupleset}->{computed}"),
            Self::Household(permission) => write!(f, "household:{permission}"),
        }
    }
}

/// A permission: the union of its terms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PermissionDef {
    /// The permission's name.
    pub name: String,
    /// The terms; the permission holds when any of them does.
    pub union: Vec<Term>,
}

/// A share role: sharing with role `relation` writes a tuple of that relation and
/// needs the sharer to hold `implies` (no escalation).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShareRole {
    /// The relation a share of this role writes, e.g. `viewer`.
    pub relation: String,
    /// The permission the role grants, e.g. `view`.
    pub implies: String,
    /// Only a share link may hold the role: no account, group or household.
    pub link_only: bool,
}

/// An object type a module declares, as plain data (design D2). Its local name is
/// registered as `<module>/<name>`. Malformed terms passed to the builder are kept in
/// [`AuthzTypeDef::errors`] and fail startup.
///
/// ```
/// use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};
///
/// let folder = AuthzTypeDef::new("folder")
///     .relation("parent", [S::type_("files/folder")])
///     .structural_relation("parent")
///     .relation("owner", [S::ACCOUNT])
///     .relation("viewer", S::SHAREES_AND_LINK)
///     .permission("edit", ["owner", "parent->edit"])
///     .permission("view", ["viewer", "edit", "parent->view"])
///     .permission("share", ["owner", "parent->share", "household:manage"])
///     .visibility("view")
///     .share_role("viewer", "view");
/// assert!(folder.errors.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AuthzTypeDef {
    /// The local name, e.g. `folder`.
    pub name: String,
    /// The relations, in declaration order.
    pub relations: Vec<RelationDef>,
    /// The permissions, in declaration order.
    pub permissions: Vec<PermissionDef>,
    /// The permission that decides not-found versus forbidden (design D10).
    pub visibility: String,
    /// The roles objects of this type can be shared with; empty means not shareable.
    pub share_roles: Vec<ShareRole>,
    /// Relations that evidence structure (a node's `parent`), not a grant: they stay in
    /// the check and list closures but not in the visibility closure, so writing them
    /// does not move the household ACL epoch (authorization D16).
    pub structural_relations: Vec<String>,
    /// Relations that grant guests nothing through their account: a `core/account` tuple
    /// on one is ignored while the account is a guest of the household, also when it
    /// became one after the tuple was written. They accept neither `core/household#view`
    /// nor a group, which guests can be part of.
    pub members_only_relations: Vec<String>,
    /// Whether a member may leave a share with the household of an object of this type:
    /// that share then grants them nothing, and every other member what it did before.
    pub leavable: bool,
    /// Terms the builder could not parse.
    pub errors: Vec<TermError>,
}

impl AuthzTypeDef {
    /// A type with no relations or permissions yet.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            relations: Vec::new(),
            permissions: Vec::new(),
            visibility: String::new(),
            share_roles: Vec::new(),
            structural_relations: Vec::new(),
            members_only_relations: Vec::new(),
            leavable: false,
            errors: Vec::new(),
        }
    }

    /// Adds relation `name` accepting `allowed`.
    #[must_use]
    pub fn relation(
        mut self,
        name: impl Into<String>,
        allowed: impl IntoIterator<Item = SubjectType>,
    ) -> Self {
        self.relations.push(RelationDef {
            name: name.into(),
            allowed: allowed.into_iter().collect(),
        });
        self
    }

    /// Marks `name` as a members-only relation: see
    /// [`AuthzTypeDef::members_only_relations`]. Its share roles need to accept accounts
    /// only, not every sharee.
    #[must_use]
    pub fn members_only_relation(mut self, name: impl Into<String>) -> Self {
        self.members_only_relations.push(name.into());
        self
    }

    /// Lets a member leave a household share of this type: see [`AuthzTypeDef::leavable`].
    #[must_use]
    pub fn leavable(mut self) -> Self {
        self.leavable = true;
        self
    }

    /// Marks `name` as a structural relation: it is read by permissions like any other
    /// (inheritance via `parent->view` keeps working) but is excluded from the visibility
    /// closure, so writing or removing it does not move the household ACL epoch. A change
    /// of structure is reported by the module's own change log, not by a full resync.
    #[must_use]
    pub fn structural_relation(mut self, name: impl Into<String>) -> Self {
        self.structural_relations.push(name.into());
        self
    }

    /// Adds permission `name` as the union of `terms`, each `"rel"`, `"rel->perm"` or
    /// `"household:perm"`.
    #[must_use]
    pub fn permission<'t>(
        mut self,
        name: impl Into<String>,
        terms: impl IntoIterator<Item = &'t str>,
    ) -> Self {
        let mut union = Vec::new();
        for term in terms {
            match Term::parse(term) {
                Ok(term) => union.push(term),
                Err(error) => self.errors.push(error),
            }
        }
        self.permissions.push(PermissionDef {
            name: name.into(),
            union,
        });
        self
    }

    /// Sets the visibility permission.
    #[must_use]
    pub fn visibility(mut self, permission: impl Into<String>) -> Self {
        self.visibility = permission.into();
        self
    }

    /// Adds share role `relation`, which grants `implies`.
    #[must_use]
    pub fn share_role(mut self, relation: impl Into<String>, implies: impl Into<String>) -> Self {
        self.share_roles.push(ShareRole {
            relation: relation.into(),
            implies: implies.into(),
            link_only: false,
        });
        self
    }

    /// Adds a share role that only a share link may hold. Its relation must accept links
    /// and nothing else, so that no share, role change or tuple write gives it to a person,
    /// a group or a household.
    #[must_use]
    pub fn link_share_role(
        mut self,
        relation: impl Into<String>,
        implies: impl Into<String>,
    ) -> Self {
        self = self.share_role(relation, implies);
        if let Some(role) = self.share_roles.last_mut() {
            role.link_only = true;
        }
        self
    }

    /// The relation called `name`.
    #[must_use]
    pub fn find_relation(&self, name: &str) -> Option<&RelationDef> {
        self.relations.iter().find(|r| r.name == name)
    }

    /// The permission called `name`.
    #[must_use]
    pub fn find_permission(&self, name: &str) -> Option<&PermissionDef> {
        self.permissions.iter().find(|p| p.name == name)
    }
}

impl Contribution for AuthzTypeDef {
    const KIND: &'static str = "authz-type";

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Authz)
    }
}

/// An object the engine evaluates: type `<module>/<type>` and its UUID. The global ID
/// `stube:files:folder:<uuid>` is `files/folder` with that UUID (design D4).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectRef {
    /// The full type name, e.g. `files/folder`.
    pub type_name: String,
    /// The object's UUID.
    pub id: Uuid,
}

impl ObjectRef {
    /// The object `id` of type `type_name` (`<module>/<type>`).
    #[must_use]
    pub fn new(type_name: impl Into<String>, id: Uuid) -> Self {
        Self {
            type_name: type_name.into(),
            id,
        }
    }

    /// The object's global ID.
    ///
    /// # Errors
    ///
    /// [`IdError`] when the type is not `<module>/<type>` with valid segments, or the
    /// UUID is not version 7.
    pub fn to_global_id(&self) -> Result<GlobalId, IdError> {
        global_id(&self.type_name, self.id)
    }
}

fn global_id(type_name: &str, id: Uuid) -> Result<GlobalId, IdError> {
    let (module, ty) = type_name.split_once('/').ok_or(IdError::Segments)?;
    GlobalId::from_parts(module, ty, id)
}

/// Writes the global ID form `stube:<module>:<type>:<uuid>`, which `FromStr` reads back.
fn write_global(f: &mut fmt::Formatter<'_>, type_name: &str, id: Uuid) -> fmt::Result {
    write!(
        f,
        "stube:{}:{}",
        type_name.replacen('/', ":", 1),
        id.hyphenated()
    )
}

impl From<&GlobalId> for ObjectRef {
    fn from(id: &GlobalId) -> Self {
        Self::new(format!("{}/{}", id.module(), id.type_name()), id.uuid())
    }
}

impl From<GlobalId> for ObjectRef {
    fn from(id: GlobalId) -> Self {
        Self::from(&id)
    }
}

impl TryFrom<&ObjectRef> for GlobalId {
    type Error = IdError;

    fn try_from(object: &ObjectRef) -> Result<Self, IdError> {
        object.to_global_id()
    }
}

impl std::str::FromStr for ObjectRef {
    type Err = IdError;

    /// Parses a global ID.
    fn from_str(s: &str) -> Result<Self, IdError> {
        s.parse::<GlobalId>().map(Self::from)
    }
}

impl fmt::Display for ObjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_global(f, &self.type_name, self.id)
    }
}

/// A tuple's subject: an object (`core/account:X`) or a userset of one
/// (`core/group:G#member`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubjectRef {
    /// The full type name, e.g. `core/account`.
    pub type_name: String,
    /// The subject's UUID.
    pub id: Uuid,
    /// The relation of a userset subject; `None` for a direct subject.
    pub relation: Option<String>,
}

impl SubjectRef {
    /// The direct subject `id` of type `type_name`.
    #[must_use]
    pub fn new(type_name: impl Into<String>, id: Uuid) -> Self {
        Self {
            type_name: type_name.into(),
            id,
            relation: None,
        }
    }

    /// This subject's userset `relation`, e.g. `core/group:G#member`.
    #[must_use]
    pub fn with_relation(mut self, relation: impl Into<String>) -> Self {
        self.relation = Some(relation.into());
        self
    }

    /// The subject as an object (without its relation).
    #[must_use]
    pub fn object(&self) -> ObjectRef {
        ObjectRef::new(self.type_name.clone(), self.id)
    }

    /// The subject's global ID (without its relation).
    ///
    /// # Errors
    ///
    /// As [`ObjectRef::to_global_id`].
    pub fn to_global_id(&self) -> Result<GlobalId, IdError> {
        global_id(&self.type_name, self.id)
    }
}

impl From<&GlobalId> for SubjectRef {
    fn from(id: &GlobalId) -> Self {
        Self::new(format!("{}/{}", id.module(), id.type_name()), id.uuid())
    }
}

impl From<GlobalId> for SubjectRef {
    fn from(id: GlobalId) -> Self {
        Self::from(&id)
    }
}

impl std::str::FromStr for SubjectRef {
    type Err = IdError;

    /// Parses a global ID, optionally followed by `#<relation>`.
    fn from_str(s: &str) -> Result<Self, IdError> {
        match s.split_once('#') {
            Some((id, relation)) if is_valid_name(relation) => {
                Ok(Self::from(id.parse::<GlobalId>()?).with_relation(relation))
            }
            Some(_) => Err(IdError::Relation),
            None => Ok(Self::from(s.parse::<GlobalId>()?)),
        }
    }
}

impl fmt::Display for SubjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_global(f, &self.type_name, self.id)?;
        if let Some(relation) = &self.relation {
            write!(f, "#{relation}")?;
        }
        Ok(())
    }
}

/// The most objects one `check_batch` takes.
pub const MAX_BATCH: usize = 1000;

/// A relationship tuple `object#relation@subject`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TupleKey {
    /// The object.
    pub object: ObjectRef,
    /// The relation (never a permission).
    pub relation: String,
    /// The subject.
    pub subject: SubjectRef,
}

impl TupleKey {
    /// The tuple `object#relation@subject`.
    #[must_use]
    pub fn new(object: ObjectRef, relation: impl Into<String>, subject: SubjectRef) -> Self {
        Self {
            object,
            relation: relation.into(),
            subject,
        }
    }
}

impl fmt::Display for TupleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}@{}", self.object, self.relation, self.subject)
    }
}

/// A tuple to add, with its expiry; adding an existing tuple sets its expiry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TupleWrite {
    /// The tuple.
    pub key: TupleKey,
    /// When it stops granting anything; `None` = permanent.
    pub expires_at: Option<OffsetDateTime>,
}

impl TupleWrite {
    /// A permanent tuple.
    #[must_use]
    pub const fn permanent(key: TupleKey) -> Self {
        Self {
            key,
            expires_at: None,
        }
    }

    /// A tuple that expires at `expires_at`.
    #[must_use]
    pub const fn expiring(key: TupleKey, expires_at: OffsetDateTime) -> Self {
        Self {
            key,
            expires_at: Some(expires_at),
        }
    }
}

/// One page of `list_objects` (design D7).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct ListedObjects {
    /// The principal holds the permission on every object of the type (through a
    /// household permission); `items` is empty and the module enumerates its own table.
    pub all_objects: bool,
    /// The UUIDs of the objects on this page, ascending.
    pub items: Vec<Uuid>,
    /// The sealed cursor of the next page, if any.
    pub next_cursor: Option<String>,
}

impl ListedObjects {
    /// Every object of the type.
    #[must_use]
    pub fn all() -> Self {
        Self {
            all_objects: true,
            ..Self::default()
        }
    }

    /// One page of objects.
    #[must_use]
    pub const fn page(items: Vec<Uuid>, next_cursor: Option<String>) -> Self {
        Self {
            all_objects: false,
            items,
            next_cursor,
        }
    }
}

/// The outcome of [`Authz::access`] (design D10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The principal holds the required permission.
    Allowed,
    /// The principal sees the object but lacks the required permission.
    Forbidden,
    /// The principal does not see the object (or it does not exist).
    NotFound,
}

impl Access {
    /// `Ok` when allowed, otherwise the `forbidden` or `not-found` problem.
    ///
    /// # Errors
    ///
    /// 403 `forbidden` or 404 `not-found`.
    pub fn require(self) -> Result<(), Problem> {
        match self {
            Self::Allowed => Ok(()),
            Self::Forbidden => Err(Problem::core(CoreProblem::Forbidden)),
            Self::NotFound => Err(Problem::core(CoreProblem::NotFound)),
        }
    }
}

/// Why an authorization call failed. Every error denies: none of them grants access.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AuthzError {
    /// The request is invalid, e.g. a tuple whose relation is a permission or does not
    /// accept the subject type.
    #[error("invalid authorization request: {}", .0.iter().map(|e| format!("{} {}", e.pointer, e.detail)).collect::<Vec<_>>().join("; "))]
    Invalid(Vec<FieldError>),
    /// More objects than [`MAX_BATCH`] in one call.
    #[error("{got} objects in one call; at most {MAX_BATCH} are allowed")]
    BatchTooLarge {
        /// The number of objects given.
        got: usize,
    },
    /// The type, or the relation or permission on it, is not declared: the call fails
    /// closed.
    #[error("`{}` is not declared", match name { Some(name) => format!("{type_name}#{name}"), None => type_name.clone() })]
    Undeclared {
        /// The type.
        type_name: String,
        /// The relation or permission; `None` when the type itself is undeclared.
        name: Option<String>,
    },
    /// The principal is bound to no household.
    #[error("the principal is bound to no household")]
    HouseholdRequired,
    /// The principal may not perform this operation (e.g. a link principal writing).
    #[error("the principal may not perform this operation")]
    Forbidden,
    /// Another request holds back changes of access for longer than a statement may wait.
    /// The same call can succeed later.
    #[error("another change was not finished in time")]
    Busy,
    /// The engine failed (e.g. the database); details are logged.
    #[error("authorization engine failure: {0}")]
    Internal(String),
}

impl AuthzError {
    /// Why waiting for the access of a household failed: [`AuthzError::Busy`] when it took too
    /// long.
    #[doc(hidden)]
    #[must_use]
    pub fn of_wait(error: &sqlx::Error) -> Self {
        let code = error
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::code);
        match code.as_deref() {
            // `query_canceled` by the statement timeout, `lock_not_available`.
            Some("57014" | "55P03") => Self::Busy,
            _ => {
                crate::database::note(error);
                Self::Internal(error.to_string())
            }
        }
    }
}

impl From<AuthzError> for Problem {
    fn from(error: AuthzError) -> Self {
        match error {
            AuthzError::Invalid(errors) => Self::validation(errors),
            AuthzError::BatchTooLarge { got } => Self::validation([FieldError::new(
                "/objects",
                format!("{got} objects given; at most {MAX_BATCH} are allowed"),
            )]),
            AuthzError::HouseholdRequired => Self::core(CoreProblem::HouseholdRequired),
            AuthzError::Forbidden => Self::core(CoreProblem::Forbidden),
            AuthzError::Busy => Self::core(CoreProblem::NotReady)
                .with_detail("Something else is still being saved. Try again in a moment."),
            error @ (AuthzError::Undeclared { .. } | AuthzError::Internal(_)) => {
                Self::internal(&error)
            }
        }
    }
}

/// The authorization engine (design D1, D5). Every call runs in the caller's household
/// transaction, so tuple writes commit or roll back with the data they protect, and
/// checks see the transaction's own writes.
pub trait Authz: Send + Sync {
    /// Whether `p` holds `permission` on `object`.
    fn check<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>>;

    /// [`Authz::check`] for up to [`MAX_BATCH`] objects, in order.
    fn check_batch<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>>;

    /// Of up to [`MAX_BATCH`] objects, in order, whether `account` holds `permission` on
    /// each as a member of the transaction's household, as [`Authz::check`] would answer
    /// for it, read for all the objects at once. For a job or event handler, which knows
    /// an account but has no principal of it; a request checks its own principal. An
    /// account that is no member holds nothing. The default denies every object.
    fn check_batch_as<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        account: AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        let _ = (tx, account, permission);
        Box::pin(async move { Ok(vec![false; objects.len()]) })
    }

    /// [`Authz::check_batch_as`], also over what removed objects granted when they were
    /// removed, as [`Authz::check_removed`] answers: for a handler asking who held an
    /// object that is going away. The default denies every object.
    fn check_removed_batch_as<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        account: AccountId,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        let _ = (tx, account, permission);
        Box::pin(async move { Ok(vec![false; objects.len()]) })
    }

    /// Whether `p` holds `required` on `object`, and if not, whether it sees the object
    /// at all (the type's visibility permission).
    fn access<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        required: &'a str,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<Access, AuthzError>>;

    /// The objects of `type_name` on which `p` holds `permission`, one page of at most
    /// `limit` after the sealed `cursor`.
    fn list_objects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        type_name: &'a str,
        cursor: Option<&'a str>,
        limit: u16,
    ) -> BoxFuture<'a, Result<ListedObjects, AuthzError>>;

    /// The accounts and links holding `permission` on `object`, deduplicated.
    fn list_subjects<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        permission: &'a str,
    ) -> BoxFuture<'a, Result<Vec<SubjectRef>, AuthzError>>;

    /// Adds and removes tuples in the transaction's household, all or nothing.
    /// Even an empty batch serializes with household authorization writes through
    /// commit, so a caller can check the audience before publishing private data.
    fn write<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        add: &'a [TupleWrite],
        remove: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>>;

    /// Removes every tuple naming `object` as object or subject and revokes its share
    /// links; call it in the transaction that deletes the object.
    fn remove_object<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        actor: &'a Principal,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>>;

    /// [`Authz::write`] for a job or event scope of the transaction's household (files
    /// design D24): the audit rows say `system` with client `module:<id>`, and every
    /// written or removed tuple's object must belong to the calling module. A request
    /// scope, another household or a foreign object type is `Forbidden` and writes
    /// nothing. The default refuses every call.
    fn write_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        add: &'a [TupleWrite],
        remove: &'a [TupleKey],
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        let _ = (tx, scope, add, remove);
        Box::pin(async { Err(AuthzError::Forbidden) })
    }

    /// [`Authz::remove_object`] for a job or event scope, whose `object` must belong to
    /// the calling module (files design D24). The default refuses every call.
    fn remove_object_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        object: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<(), AuthzError>> {
        let _ = (tx, scope, object);
        Box::pin(async { Err(AuthzError::Forbidden) })
    }

    /// Whether any unexpired tuple of `object` names `subject` as its direct subject,
    /// whatever the relation. `Content::read_for` uses one such probe to authorize a
    /// read through a related object without a permission check on the subject. The
    /// default answers `false`.
    fn has_direct_subject<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a ObjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        let _ = (tx, object, subject);
        Box::pin(async { Ok(false) })
    }

    /// Whether an unexpired tuple of `object` names exactly `subject`, its relation
    /// included, whatever the tuple's own relation: how a module tells that an audience is
    /// a set such as `core/household#edit`, which [`Authz::list_subjects`] expands into
    /// accounts. The default answers `false`.
    fn has_subject<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        object: &'a ObjectRef,
        subject: &'a SubjectRef,
    ) -> BoxFuture<'a, Result<bool, AuthzError>> {
        let _ = (tx, object, subject);
        Box::pin(async { Ok(false) })
    }

    /// The ACL epoch of the transaction's household; it rises whenever visibility may
    /// have changed (design D16).
    fn acl_epoch<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<u64, AuthzError>>;

    /// For up to [`MAX_BATCH`] removed objects, whether `p` held `permission` on each
    /// when it was removed (design D11); the change filter asks with `view` for its
    /// destroyed ids. The default denies every object.
    fn check_removed<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        permission: &'a str,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, AuthzError>> {
        let _ = (tx, p, permission);
        Box::pin(async move { Ok(vec![false; objects.len()]) })
    }
}

/// A short-lived access token minted for a redeemed share link. Deliberately not
/// `PartialEq`: a bearer token is never compared with `==`.
#[derive(Clone)]
#[non_exhaustive]
pub struct IssuedToken {
    /// The bearer token.
    pub access_token: String,
    /// When it expires.
    pub expires_at: OffsetDateTime,
}

impl IssuedToken {
    /// A token that expires at `expires_at`.
    #[must_use]
    pub const fn new(access_token: String, expires_at: OffsetDateTime) -> Self {
        Self {
            access_token,
            expires_at,
        }
    }
}

impl fmt::Debug for IssuedToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuedToken")
            .field("access_token", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Mints link tokens (implemented by identity): `kind=link`,
/// `sub=stube:core:link:<id>`, the household, `aud=<public_url>/api`, the given scopes,
/// valid for 10 minutes, without a refresh token.
pub trait LinkTokenIssuer: Send + Sync {
    /// A token for link `link_id` of `household` with `scopes`.
    fn issue<'a>(
        &'a self,
        household: HouseholdId,
        link_id: &'a GlobalId,
        scopes: &'a Scopes,
    ) -> BoxFuture<'a, Result<IssuedToken, Problem>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOLDER: &str = "stube:files:folder:01890a5d-ac96-774b-bcce-b302099a8057";

    #[test]
    fn object_ref_round_trips_global_id() {
        let id: GlobalId = FOLDER.parse().unwrap();

        let object = ObjectRef::from(&id);

        assert_eq!(object.type_name, "files/folder");
        assert_eq!(object.id, id.uuid());
        assert_eq!(object.to_global_id().unwrap(), id);
        assert_eq!(FOLDER.parse::<ObjectRef>().unwrap(), object);
        assert_eq!(object.to_string(), FOLDER);
        assert_eq!(object.to_string().parse::<ObjectRef>().unwrap(), object);
        assert!(is_valid_type_name("photo-album") && !is_valid_type_name("photo_album"));

        let group = format!("stube:core:group:{}#member", id.uuid());
        let subject: SubjectRef = group.parse().unwrap();
        assert_eq!(subject.type_name, "core/group");
        assert_eq!(subject.relation.as_deref(), Some("member"));
        assert_eq!(
            subject.to_global_id().unwrap().to_string(),
            group.trim_end_matches("#member")
        );
        assert_eq!(SubjectRef::from(&id).relation, None);
        assert_eq!(subject.to_string(), group);
        assert_eq!(subject.to_string().parse::<SubjectRef>().unwrap(), subject);
    }

    #[test]
    fn rejects_non_global_id() {
        for bad in [
            "files-folder-123",
            "stube:files:folder:not-a-uuid",
            // Version 4, not 7.
            "stube:files:folder:9b2e7c4e-3f0a-4d6b-8a1e-2c5f6d7e8f90",
            "stube:Files:folder:01890a5d-ac96-774b-bcce-b302099a8057",
        ] {
            assert!(bad.parse::<ObjectRef>().is_err(), "{bad}");
            assert!(bad.parse::<SubjectRef>().is_err(), "{bad}");
        }
        assert_eq!(
            format!("{FOLDER}#").parse::<SubjectRef>(),
            Err(IdError::Relation)
        );
        assert_eq!(
            format!("{FOLDER}#Member").parse::<SubjectRef>(),
            Err(IdError::Relation)
        );

        let id: GlobalId = FOLDER.parse().unwrap();
        for bad_type in ["files", "files/folder/x", "files:x/folder", "/folder"] {
            let object = ObjectRef::new(bad_type, id.uuid());
            assert!(object.to_global_id().is_err(), "{bad_type}");
        }
        assert!(
            ObjectRef::new("files/folder", Uuid::nil())
                .to_global_id()
                .is_err()
        );
    }

    #[test]
    fn access_maps_to_problem_types() {
        assert!(Access::Allowed.require().is_ok());
        assert_eq!(
            Access::Forbidden.require().unwrap_err().type_uri(),
            "urn:stube:problem:forbidden"
        );
        assert_eq!(
            Access::NotFound.require().unwrap_err().type_uri(),
            "urn:stube:problem:not-found"
        );

        let cases = [
            (
                AuthzError::Invalid(vec![FieldError::new("/relation", "is a permission")]),
                "urn:stube:problem:validation",
                400,
            ),
            (
                AuthzError::BatchTooLarge { got: 1001 },
                "urn:stube:problem:validation",
                400,
            ),
            (
                AuthzError::Undeclared {
                    type_name: "core/account".into(),
                    name: Some("view".into()),
                },
                "urn:stube:problem:internal",
                500,
            ),
            (
                AuthzError::HouseholdRequired,
                "urn:stube:problem:household-required",
                403,
            ),
            (AuthzError::Forbidden, "urn:stube:problem:forbidden", 403),
            (
                AuthzError::Internal("db down".into()),
                "urn:stube:problem:internal",
                500,
            ),
        ];
        for (error, type_uri, status) in cases {
            let problem = Problem::from(error.clone());
            assert_eq!(
                (problem.type_uri(), problem.status().as_u16()),
                (type_uri, status),
                "{error}"
            );
        }
        let problem = Problem::from(AuthzError::Invalid(vec![FieldError::new("/object", "bad")]));
        assert_eq!(problem.extensions()["errors"][0]["pointer"], "/object");
    }

    #[test]
    fn builder_parses_union_with_arrow_and_household() {
        let def = AuthzTypeDef::new("folder")
            .relation("parent", [SubjectType::type_("files/folder")])
            .relation("owner", [SubjectType::ACCOUNT])
            .relation("viewer", SubjectType::SHAREES_AND_LINK)
            .permission("share", ["owner", "parent->share", "household:manage"])
            .visibility("share")
            .share_role("viewer", "share");

        assert!(def.errors.is_empty(), "{:?}", def.errors);
        assert_eq!(
            def.find_permission("share").unwrap().union,
            [
                Term::Ref("owner".into()),
                Term::Arrow {
                    tupleset: "parent".into(),
                    computed: "share".into(),
                },
                Term::Household("manage".into()),
            ]
        );
        assert_eq!(
            def.find_relation("parent").unwrap().allowed,
            [SubjectType::type_("files/folder")]
        );
        assert_eq!(def.find_relation("viewer").unwrap().allowed.len(), 5);
        assert_eq!(SubjectType::GROUP_MEMBERS.to_string(), "core/group#member");
        assert_eq!(def.visibility, "share");
        assert_eq!(def.share_roles[0].implies, "share");
        let rendered: Vec<String> = def.permissions[0]
            .union
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(rendered, ["owner", "parent->share", "household:manage"]);
    }

    #[test]
    fn builder_rejects_malformed_term() {
        for bad in [
            "parent->",
            "->view",
            "a->b->c",
            "household:",
            "group:manage",
            "",
            "Owner",
            "own er",
        ] {
            assert!(Term::parse(bad).is_err(), "{bad:?} parsed");
        }

        let def = AuthzTypeDef::new("folder").permission("view", ["owner", "parent->"]);

        assert_eq!(
            def.errors,
            [TermError {
                term: "parent->".into()
            }]
        );
        assert!(def.errors[0].to_string().contains("`parent->`"));
        assert_eq!(def.permissions[0].union, [Term::Ref("owner".into())]);
    }
}
