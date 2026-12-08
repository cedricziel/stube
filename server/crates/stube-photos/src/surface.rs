//! Photos' client metadata, including its name in household app settings.

use stube_sdk::surface::ClientSurface;

/// The Photos navigation metadata shared with household app settings.
#[must_use]
pub fn surface() -> ClientSurface {
    ClientSurface::new().nav("Photos", "photos")
}
