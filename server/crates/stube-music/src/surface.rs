//! Music's client surface (music task 4.2, design D15): where the shell puts Music and
//! which routes it can open.

use stube_sdk::surface::{ClientSurface, NavEntry};

/// The navigation entry, the deep-link routes and the audio "open with" handler of
/// design D15.
#[must_use]
pub fn surface() -> ClientSurface {
    ClientSurface::new()
        .nav_entry(NavEntry::new("Music", "music").named("de", "Musik"))
        .route("/music")
        .route("/music/albums")
        .route("/music/artists")
        .route("/music/tracks")
        .route("/music/genres")
        .route("/music/playlists")
        .route("/music/favourites")
        .route("/music/history")
        .route("/music/album/{id}")
        .route("/music/artist/{id}")
        .route("/music/playlist/{id}")
        .route("/music/track/{id}")
        .route("/music/queue")
        .route("/music/play/file/{id}")
        .open_with("audio/*", "/music/play/file/{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_with_audio_routes_to_play_file() {
        let surface = surface();

        let handler = surface
            .open_with
            .iter()
            .find(|handler| handler.mime == "audio/*")
            .expect("no audio open-with handler");
        assert_eq!(handler.route, "/music/play/file/{id}");
        assert!(
            surface.routes.contains(&handler.route),
            "the open-with route is not among the deep links"
        );
    }

    #[test]
    fn the_surface_lists_every_documented_route() {
        let surface = surface();

        assert_eq!(surface.nav.as_ref().map(|nav| nav.name), Some("Music"));
        assert_eq!(surface.nav.as_ref().map(|nav| nav.icon), Some("music"));
        assert_eq!(
            surface.routes,
            [
                "/music",
                "/music/albums",
                "/music/artists",
                "/music/tracks",
                "/music/genres",
                "/music/playlists",
                "/music/favourites",
                "/music/history",
                "/music/album/{id}",
                "/music/artist/{id}",
                "/music/playlist/{id}",
                "/music/track/{id}",
                "/music/queue",
                "/music/play/file/{id}",
            ]
        );
        assert!(surface.share_targets.is_empty(), "Music accepts no drops");
    }
}
