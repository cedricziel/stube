//! The Photos manifest (design D1).

use stube_sdk::{Capability, Manifest};

/// The module id, also the `<module>` segment of the global IDs Photos mints.
pub const MODULE_ID: &str = "photos";

/// The object types whose content Photos reads through the core's content service: every
/// original, managed or on an external mount (design D2).
pub const CONTENT_READS: &[&str] = &["files/file"];

/// The `photos` manifest.
#[must_use]
pub fn manifest() -> Manifest {
    Manifest::new(MODULE_ID, env!("CARGO_PKG_VERSION"))
        .contract("^1")
        .content_reads(CONTENT_READS)
        .capabilities(&[
            Capability::Db,
            Capability::Blobs,
            Capability::Events,
            Capability::Jobs,
            Capability::Mcp,
            Capability::Authz,
            Capability::Scratch,
        ])
        .default_enabled(true)
        .secret_keys(&[])
}

#[cfg(test)]
mod tests {
    use stube_sdk::contributions::{
        AllContributions, ContributionError, ContributionValidator, collect,
    };
    use stube_sdk::surface::ClientSurface;
    use stube_sdk::{ModulesConfig, Registry, RouteSpec, Validators};

    use super::*;
    use crate::Photos;

    struct AuthzTypes;

    impl ContributionValidator for AuthzTypes {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    struct RestRoutes;

    impl ContributionValidator for RestRoutes {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    struct WebBundles;

    impl ContributionValidator for WebBundles {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    #[test]
    fn declares_expected_capabilities() {
        let manifest = manifest();

        assert_eq!(manifest.id, "photos");
        assert_eq!(manifest.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(manifest.contract, "^1");
        assert!(manifest.default_enabled);
        assert_eq!(manifest.requires, [""; 0]);
        assert_eq!(manifest.protocols, [""; 0]);
        assert_eq!(manifest.secret_keys, [""; 0]);
        // Every original is read through the content service, never by referencing the
        // file's blob (design D2).
        assert_eq!(manifest.content_reads, CONTENT_READS);
        // Readings and edits arrive as Files events, so Photos never needs outbound
        // mail, notifications or HTTP hosts.
        assert_eq!(
            manifest.capabilities,
            [
                Capability::Db,
                Capability::Blobs,
                Capability::Events,
                Capability::Jobs,
                Capability::Mcp,
                Capability::Authz,
                Capability::Scratch,
            ]
        );
    }

    #[test]
    fn registry_accepts_photos_module_with_display_surface() {
        let manifest = manifest();
        let mut registry = Registry::default();
        for capability in manifest.capabilities {
            registry.provide(*capability);
        }
        registry.register(Box::new(Photos::default())).unwrap();

        let order = registry.resolve(&ModulesConfig::default()).unwrap();

        assert_eq!(order.ids().collect::<Vec<_>>(), [MODULE_ID]);

        let mut validators = Validators::new();
        validators
            .register::<stube_sdk::authz::AuthzTypeDef>(Box::new(AuthzTypes))
            .unwrap();
        validators
            .register::<RouteSpec>(Box::new(RestRoutes))
            .unwrap();
        validators
            .register::<stube_sdk::web::WebBundle>(Box::new(WebBundles))
            .unwrap();
        let collected = collect(&order, &validators).unwrap();
        let surface = collected
            .contributions
            .get::<ClientSurface>()
            .find(|(module, _)| *module == MODULE_ID)
            .map(|(_, surface)| surface)
            .expect("Photos has no client surface");
        assert_eq!(surface.nav.as_ref().map(|nav| nav.name), Some("Photos"));

        let bundles: Vec<_> = collected
            .contributions
            .get::<stube_sdk::web::WebBundle>()
            .collect();
        assert_eq!(
            bundles.len(),
            1,
            "Photos contributes exactly one web bundle"
        );
        let (module, bundle) = bundles[0];
        assert_eq!(module, MODULE_ID);
        if bundle.meta.built {
            assert_eq!(bundle.module, MODULE_ID);
            assert!(bundle.file(bundle.meta.entry).is_some());
        } else {
            assert_eq!(bundle.module, "stube-photos/web/dist");
            assert!(bundle.files.is_empty());
        }
    }
}
