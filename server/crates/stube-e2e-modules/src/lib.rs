//! Fixture modules for the web end-to-end tests (client-architecture group 18).
//!
//! `alpha` and `beta` exist to exercise the shell: their UIs offer drag sources and drop
//! targets for each other's objects, `alpha` allows several windows, and `beta` has a
//! `mini-player` background surface. The server registers them only with its `e2e`
//! feature, which an optimised build refuses, so they never ship.

use stube_sdk::surface::ClientSurface;
use stube_sdk::{Contributions, Manifest, Module, ModuleError};

/// Every fixture module.
#[must_use]
pub fn modules() -> Vec<Box<dyn Module>> {
    vec![Box::new(Alpha), Box::new(Beta)]
}

/// Lists `alpha/item` objects, drags them out and accepts `beta/*` drops; several windows.
#[derive(Debug)]
pub struct Alpha;

impl Module for Alpha {
    fn manifest(&self) -> Manifest {
        Manifest::new("alpha", env!("CARGO_PKG_VERSION")).contract("^1")
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        c.add(
            ClientSurface::new()
                .nav("Alpha", "files")
                .route("/alpha/item/{id}"),
        );
        c.add(stube_web_embed::bundle!("web/alpha/dist"));
        Ok(())
    }
}

/// Lists `beta/item` objects, drags them out and accepts `alpha/*` drops; one window and
/// a `mini-player` background surface.
#[derive(Debug)]
pub struct Beta;

impl Module for Beta {
    fn manifest(&self) -> Manifest {
        Manifest::new("beta", env!("CARGO_PKG_VERSION")).contract("^1")
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        c.add(
            ClientSurface::new()
                .nav("Beta", "music")
                .route("/beta/item/{id}"),
        );
        c.add(stube_web_embed::bundle!("web/beta/dist"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::web::WebBundle;

    use super::*;

    #[test]
    fn modules_are_alpha_and_beta() {
        let ids: Vec<_> = modules().iter().map(|m| m.manifest().id).collect();
        assert_eq!(ids, ["alpha", "beta"]);
        // Unbuilt fixtures still have distinct keys.
        let a = stube_web_embed::bundle!("web/alpha/dist");
        let b: WebBundle = stube_web_embed::bundle!("web/beta/dist");
        assert_ne!(a.module, b.module);
    }
}
