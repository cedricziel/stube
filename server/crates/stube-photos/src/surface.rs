//! Photos' client surface (photos task 17.1c, design D19): where the shell puts Photos and
//! which module-qualified routes open it. Only routes the web bundle opens are declared;
//! `open_with` and `share_targets` are not, so Photos claims no image Files already opens.

use stube_sdk::surface::{ClientSurface, NavEntry};

/// The Photos navigation entry and deep-link routes. The asset, album and person routes
/// take the global id as `{id}`, as the bundle reads it.
#[must_use]
pub fn surface() -> ClientSurface {
    ClientSurface::new()
        .nav_entry(NavEntry::new("Photos", "photos").named("de", "Fotos"))
        .route("/photos")
        .route("/photos/asset/{id}")
        .route("/photos/albums")
        .route("/photos/album/{id}")
        .route("/photos/people")
        .route("/photos/person/{id}")
        .route("/photos/map")
        .route("/photos/map/area/{bbox}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_module_qualified() {
        let surface = surface();

        assert_eq!(surface.nav.as_ref().map(|nav| nav.name), Some("Photos"));
        assert_eq!(surface.nav.as_ref().map(|nav| nav.icon), Some("photos"));
        assert_eq!(
            surface.routes,
            [
                "/photos",
                "/photos/asset/{id}",
                "/photos/albums",
                "/photos/album/{id}",
                "/photos/people",
                "/photos/person/{id}",
                "/photos/map",
                "/photos/map/area/{bbox}"
            ]
        );
    }

    #[test]
    fn claims_no_image_and_takes_no_share() {
        let surface = surface();

        assert_eq!(surface.open_with.len() + surface.share_targets.len(), 0);
    }
}
