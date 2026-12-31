//! Which requested scopes a grant carries.
//!
//! Every client gets `core:admin` only as a household owner or admin. The
//! web desktop's client `stube-web` asks for every module's scopes at once,
//! so for it scopes the household does not allow are left out of the grant
//! (RFC 6749 §3.3) instead of failing the request with `invalid_scope`
//! (client-architecture amendment I3); other clients keep that error.

use std::collections::BTreeSet;

use stube_sdk::principal::{Role, UPLOAD_SCOPE};

use crate::oauth::clients::WEB_CLIENT_ID;

/// Household administration.
pub const CORE_ADMIN: &str = "core:admin";
/// Instance administration.
pub use stube_sdk::principal::INSTANCE_ADMIN_SCOPE as INSTANCE_ADMIN;

/// The scopes every client may request, whatever modules are enabled.
const BASE_SCOPES: &[&str] = &[
    "openid",
    "profile",
    "email",
    "offline_access",
    "core:read",
    "core:write",
    UPLOAD_SCOPE,
    CORE_ADMIN,
    INSTANCE_ADMIN,
];

/// The module a `<module>:read` or `<module>:write` scope is for, where
/// `<module>` is a well-formed module id; `None` for any other scope,
/// `core`'s included.
fn module_of(scope: &str) -> Option<&str> {
    scope
        .split_once(':')
        .filter(|(module, access)| {
            matches!(*access, "read" | "write")
                && *module != "core"
                && stube_sdk::ids::is_valid_segment(module)
        })
        .map(|(module, _)| module)
}

/// The scopes in the space-separated `scope`, without duplicates; `None`
/// (`invalid_scope`) for a scope that is neither a base scope nor the read
/// or write scope of a module in `modules`. For `stube-web`, a module scope
/// of a module the instance does not enable is left out instead.
pub(crate) fn requested(
    client: &str,
    scope: Option<&str>,
    modules: &BTreeSet<String>,
) -> Option<Vec<String>> {
    let mut scopes: Vec<String> = Vec::new();
    for scope in scope.unwrap_or_default().split(' ') {
        if scope.is_empty() || scopes.iter().any(|s| s == scope) {
            continue;
        }
        if BASE_SCOPES.contains(&scope) {
            scopes.push(scope.to_owned());
            continue;
        }
        match module_of(scope) {
            Some(module) if modules.contains(module) => scopes.push(scope.to_owned()),
            Some(_) if client == WEB_CLIENT_ID => {}
            _ => return None,
        }
    }
    Some(scopes)
}

/// `scopes` as a member with `role` may hold them: `core:admin` only for
/// owners and admins.
pub(crate) fn for_role(mut scopes: Vec<String>, role: Option<Role>) -> Vec<String> {
    let admin = matches!(role, Some(Role::Owner | Role::Admin));
    scopes.retain(|s| admin || s != CORE_ADMIN);
    scopes
}

/// `scopes` without the module scopes of modules not in `enabled`, the
/// household's enabled modules; only `stube-web` grants are narrowed so.
pub(crate) fn for_household(scopes: &[String], enabled: &BTreeSet<String>) -> Vec<String> {
    scopes
        .iter()
        .filter(|s| module_of(s).is_none_or(|m| enabled.contains(m)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|&s| s.to_owned()).collect()
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|&s| s.to_owned()).collect()
    }

    #[test]
    fn stube_web_member_gets_no_core_admin() {
        let requested = requested(
            WEB_CLIENT_ID,
            Some("openid offline_access core:read core:write core:admin files:read"),
            &set(&["files"]),
        );
        assert_eq!(
            requested,
            Some(list(&[
                "openid",
                "offline_access",
                "core:read",
                "core:write",
                "core:admin",
                "files:read"
            ]))
        );
        let requested = requested.unwrap_or_default();
        for role in [None, Some(Role::Member), Some(Role::Guest)] {
            let granted = for_role(requested.clone(), role);
            assert!(!granted.iter().any(|s| s == CORE_ADMIN), "{role:?}");
            assert!(granted.iter().any(|s| s == "files:read"), "{role:?}");
        }
        for role in [Role::Owner, Role::Admin] {
            assert_eq!(
                for_role(requested.clone(), Some(role)),
                requested,
                "{role:?}"
            );
        }
    }

    #[test]
    fn stube_web_drops_disabled_module_scope() {
        // Off for the whole instance: left out of the request.
        assert_eq!(
            requested(
                WEB_CLIENT_ID,
                Some("openid core:read files:read photos:read photos:write"),
                &set(&["files"]),
            ),
            Some(list(&["openid", "core:read", "files:read"]))
        );
        // Off in the household: left out of the grant; `core` stays.
        let scopes = list(&[
            "openid",
            "core:read",
            "core:write",
            "files:read",
            "files:write",
            "photos:read",
        ]);
        assert_eq!(
            for_household(&scopes, &set(&["photos"])),
            list(&["openid", "core:read", "core:write", "photos:read"])
        );
        // A scope that names no module is still an error.
        assert_eq!(
            requested(WEB_CLIENT_ID, Some("openid everything"), &set(&[])),
            None
        );
        for malformed in ["files:delete", ":read", "a:b:write", "Files:read"] {
            assert_eq!(
                requested(WEB_CLIENT_ID, Some(malformed), &set(&["files"])),
                None,
                "{malformed}"
            );
        }
    }

    #[test]
    fn other_clients_still_get_invalid_scope() {
        for client in ["stube-app", "https://tool.example/client.json", "dyn-1"] {
            for scope in ["photos:read", "files:delete", "everything"] {
                assert_eq!(
                    requested(client, Some(scope), &set(&["files"])),
                    None,
                    "{client} {scope}"
                );
            }
        }
    }
}
