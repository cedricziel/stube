//! Authorization contracts (authorization design D1, D2): object types declared as plain
//! data, and the references the engine evaluates. The engine itself is a core crate;
//! modules reach it through `ModuleCtx::authz()`.

use std::borrow::Cow;
use std::fmt;

use uuid::Uuid;

use crate::contributions::Contribution;
use crate::ids::{GlobalId, IdError};
use crate::module::Capability;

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
        });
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
    if ty.contains(['/', ':']) || module.contains(':') {
        return Err(IdError::Segments);
    }
    format!("stube:{module}:{ty}:{}", id.hyphenated()).parse()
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
