//! Authorization contracts (authorization design D1, D2): object types declared as plain
//! data, and the references the engine evaluates. The engine itself is a core crate;
//! modules reach it through `ModuleCtx::authz()`.

use std::borrow::Cow;
use std::fmt;

use crate::contributions::Contribution;
use crate::module::Capability;

/// Whether `name` is a valid relation, permission or local type name:
/// `[a-z][a-z0-9_]*`.
#[must_use]
pub fn is_valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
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

#[cfg(test)]
mod tests {
    use super::*;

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
