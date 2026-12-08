//! Music's authorization types (music design D7): a track is visible exactly when its
//! source file is, albums and artists when at least one of their tracks is, and
//! playlists through their owner and sharees.

use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};

/// `music/track`, `music/album`, `music/artist` and `music/playlist`.
///
/// Tracks, albums and artists are not shareable in Music: sharing the source file shares
/// the music (D7). Playlists are shared through authorization's sharing endpoints.
#[must_use]
pub fn types() -> [AuthzTypeDef; 4] {
    [
        AuthzTypeDef::new("track")
            .relation("source", [S::type_("files/file")])
            .permission("view", ["source->view"])
            .visibility("view"),
        AuthzTypeDef::new("album")
            .relation("track", [S::type_("music/track")])
            .permission("view", ["track->view"])
            .visibility("view"),
        AuthzTypeDef::new("artist")
            .relation("track", [S::type_("music/track")])
            .permission("view", ["track->view"])
            .visibility("view"),
        AuthzTypeDef::new("playlist")
            .relation("owner", [S::ACCOUNT])
            .relation("editor", S::SHAREES)
            .relation("viewer", S::SHAREES)
            .permission("edit", ["owner", "editor"])
            .permission("view", ["viewer", "edit"])
            .permission("delete", ["owner"])
            .permission("share", ["owner", "household:manage"])
            .visibility("view")
            .share_role("viewer", "view")
            .share_role("editor", "edit"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_parse_without_errors() {
        for def in types() {
            assert_eq!(def.errors, [], "{}", def.name);
            assert_eq!(def.visibility, "view", "{}", def.name);
        }
    }

    #[test]
    fn only_playlists_are_shareable() {
        let shareable: Vec<_> = types()
            .into_iter()
            .filter(|def| !def.share_roles.is_empty())
            .map(|def| def.name)
            .collect();

        assert_eq!(shareable, ["playlist"]);
    }
}
