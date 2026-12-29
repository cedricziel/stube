//! What a person is asked before an assistant changes who may see an object.

use serde_json::Value;
use stube_sdk::{AccountId, GlobalId};

use crate::core_tools::{SHARE_NAME, UNSHARE_NAME, UPDATE_SHARE_NAME};

/// The question of a share tool with only schema-validated IDs and the role enum, never a
/// user-authored title. `None` for every other tool.
pub(super) fn question(tool: &str, args: &Value) -> Option<String> {
    let field = |key: &str| args[key].as_str().unwrap_or_default();
    Some(match tool {
        SHARE_NAME => format!(
            "Give {} {} access to {} without an expiry?",
            field("subject"),
            field("role"),
            field("object")
        ),
        UPDATE_SHARE_NAME => format!(
            "Change grant {} for {} on {} from {} to {} and keep its expiry?",
            field("id"),
            field("subject"),
            field("object"),
            field("role"),
            field("new_role")
        ),
        UNSHARE_NAME => format!(
            "Remove the direct {} grant {} for {} on {}? Other grants may still give access.",
            field("role"),
            field("id"),
            field("subject"),
            field("object")
        ),
        _ => return None,
    })
}

/// A call after which someone can do more with an object.
pub(super) struct Gain<'a> {
    pub(super) object: GlobalId,
    /// The person, or `None` for the household's members.
    pub(super) account: Option<AccountId>,
    /// The grant that changes, or `None` for a new one.
    grant: Option<&'a str>,
    role: &'a str,
}

impl<'a> Gain<'a> {
    /// `None` for the end of a share, for a smaller role, and for IDs that the tool refuses.
    /// The role that a change names is not checked yet. The tool refuses a wrong one.
    pub(super) fn of(tool: &str, args: &'a Value) -> Option<Self> {
        let field = |key: &str| args[key].as_str();
        let (grant, role) = match tool {
            SHARE_NAME => (None, field("role")?),
            UPDATE_SHARE_NAME if (field("role")?, field("new_role")?) == ("viewer", "editor") => {
                (Some(field("id")?), field("new_role")?)
            }
            _ => return None,
        };
        let subject: GlobalId = field("subject")?.parse().ok()?;
        let account = match (subject.module(), subject.type_name()) {
            ("core", "account") => Some(AccountId::from_uuid(subject.uuid()).ok()?),
            ("core", "household") => None,
            _ => return None,
        };
        Some(Self {
            object: field("object")?.parse().ok()?,
            account,
            grant,
            role,
        })
    }

    /// `said` is the module's word for what can be seen or changed. Whatever a person wrote
    /// comes after everything else, so that it cannot push the consequences out. Every object
    /// that gets this far is for members only, so a `guest` has nothing from it yet.
    pub(super) fn question(&self, said: &str, guest: bool, name: Option<&str>) -> String {
        let Self { object, role, .. } = self;
        let who = match (self.account, name) {
            (None, _) => "everyone in the household except guests".to_owned(),
            (Some(account), name) => {
                let guest = if guest {
                    ", a guest who cannot see it for now"
                } else {
                    ""
                };
                let name = name.map_or_else(String::new, |name| {
                    format!(", a person who chose the name \"{name}\"")
                });
                format!("{account}{guest}{name}")
            }
        };
        match self.grant {
            None => format!("{said}. Give {role} access to {object} without an expiry to {who}"),
            Some(grant) => {
                format!(
                    "{said}. Raise grant {grant} on {object} to {role}, keeping its expiry, for {who}"
                )
            }
        }
    }
}
