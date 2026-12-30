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
        .contract("^1.35")
        .content_reads(CONTENT_READS)
        .capabilities(&[
            Capability::Db,
            Capability::Blobs,
            Capability::Events,
            Capability::Jobs,
            Capability::Mcp,
            Capability::Authz,
            Capability::Scratch,
            Capability::Activity,
            Capability::Search,
            Capability::Thumbnails,
            Capability::Notify,
        ])
        .default_enabled(true)
        .secret_keys(&["ml_token"])
}

#[cfg(test)]
mod tests {
    use stube_sdk::contributions::collect;
    use stube_sdk::surface::ClientSurface;
    use stube_sdk::{ModulesConfig, Registry};

    use super::*;
    use crate::Photos;

    #[test]
    fn declares_expected_capabilities() {
        let manifest = manifest();

        assert_eq!(manifest.id, "photos");
        assert_eq!(manifest.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(manifest.contract, "^1.35");
        assert!(manifest.default_enabled);
        assert_eq!(manifest.requires, [""; 0]);
        assert_eq!(manifest.protocols, [""; 0]);
        assert_eq!(manifest.secret_keys, ["ml_token"]);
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
                Capability::Activity,
                Capability::Search,
                Capability::Thumbnails,
                Capability::Notify,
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

        let validators = crate::test_support::unchecked_validators();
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
