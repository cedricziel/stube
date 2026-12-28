//! The Files authorization types (files design D6).

use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};

/// `files/folder`, `files/file` and `files/mount`.
///
/// Every node except a space root has one `parent` tuple; only home roots have an
/// `owner`, so in shared spaces only household admins can share (`household:manage`).
/// `delete` equals `edit` today, kept apart so an upload-only role can differ later.
#[must_use]
pub fn types() -> [AuthzTypeDef; 4] {
    [
        AuthzTypeDef::new("folder")
            .relation("parent", [S::type_("files/folder")])
            .structural_relation("parent")
            .relation("owner", [S::ACCOUNT])
            .permission("own", ["owner", "parent->own"])
            .relation("uploader", [S::LINK])
            .permission("submit", ["edit", "uploader"])
            .share_role("uploader", "submit")
            .relation("editor", S::SHAREES)
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("edit", ["owner", "editor", "parent->edit"])
            .permission("view", ["viewer", "edit", "parent->view"])
            .permission("delete", ["edit", "parent->delete"])
            .permission("share", ["owner", "parent->share", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit"),
        AuthzTypeDef::new("file")
            .relation("parent", [S::type_("files/folder")])
            .structural_relation("parent")
            .relation("editor", S::SHAREES)
            .relation("viewer", S::SHAREES_AND_LINK)
            .permission("own", ["parent->own"])
            .permission("edit", ["editor", "parent->edit"])
            .permission("view", ["viewer", "edit", "parent->view"])
            .permission("delete", ["edit", "parent->delete"])
            .permission("share", ["parent->share", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit"),
        // A save has no parent except inside a restore, which puts it beside the
        // file, or under it for someone who may edit only the file.
        AuthzTypeDef::new("history")
            .relation("parent", [S::type_("files/folder"), S::type_("files/file")])
            .structural_relation("parent")
            .permission("view", ["parent->own", "parent->edit"])
            .visibility("view"),
        AuthzTypeDef::new("mount")
            .relation("folder", [S::type_("files/folder")])
            .permission("view", ["household:manage"])
            .permission("manage", ["household:manage"])
            .visibility("view"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_is_structural_so_nodes_do_not_reset_sync_states() {
        for def in types() {
            if def.name == "folder" || def.name == "file" {
                assert_eq!(def.structural_relations, ["parent"], "{}", def.name);
            }
        }
    }

    #[test]
    fn types_parse_without_errors() {
        for def in types() {
            assert_eq!(def.errors, [], "{}", def.name);
        }
    }
}
