//! The core's own object types (design D2), contributed through `CoreModule`.

use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};
use stube_sdk::{Contributions, ModuleError};

/// The household's role relations. They are virtual: evaluated from the caller's
/// membership (design D3), never stored as tuples.
pub const HOUSEHOLD_ROLES: [&str; 4] = ["owner", "admin", "member", "guest"];

/// `core/household` permissions and the roles holding each.
pub const HOUSEHOLD_PERMISSIONS: [(&str, &[&str]); 12] = [
    ("view", &["owner", "admin", "member", "guest"]),
    ("view_members", &["owner", "admin", "member", "guest"]),
    ("edit", &["owner", "admin", "member"]),
    ("manage", &["owner", "admin"]),
    ("manage_members", &["owner", "admin"]),
    ("manage_join_rules", &["owner", "admin"]),
    ("manage_service_accounts", &["owner", "admin"]),
    ("manage_groups", &["owner", "admin"]),
    ("view_audit", &["owner", "admin"]),
    ("own", &["owner"]),
    ("manage_owners", &["owner"]),
    ("delete", &["owner"]),
];

/// `core/household`, `core/group`, `core/account` and `core/link`.
#[must_use]
pub fn builtins() -> Vec<AuthzTypeDef> {
    let mut household = AuthzTypeDef::new("household");
    for role in HOUSEHOLD_ROLES {
        household = household.relation(role, []);
    }
    for (permission, roles) in HOUSEHOLD_PERMISSIONS {
        household = household.permission(permission, roles.iter().copied());
    }
    vec![
        household.visibility("view"),
        AuthzTypeDef::new("group")
            .relation("member", [S::ACCOUNT, S::GROUP_MEMBERS])
            .relation("manager", [S::ACCOUNT])
            .permission("view", ["member", "manager", "household:manage"])
            .permission("manage", ["manager", "household:manage"])
            .visibility("view"),
        AuthzTypeDef::new("account"),
        AuthzTypeDef::new("link"),
    ]
}

/// Adds the built-in types to the core's contributions.
///
/// # Errors
///
/// Never; the signature matches a `CoreModule` part.
pub fn contribute(contributions: &mut Contributions) -> Result<(), ModuleError> {
    for def in builtins() {
        contributions.add(def);
    }
    Ok(())
}
